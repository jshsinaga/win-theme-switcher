//! System tray icon, its menu, and the actions behind every tray event.
//!
//! Left-click toggles Light/Dark. The right-click menu can set Light or Dark directly, toggle
//! the schedule, open the settings window, or quit. Icons, tooltip and check marks are rebuilt
//! from a [`Snapshot`] by [`TraySlot::refresh`].

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};

use rune::{AppHandle, Tray, TrayEvent, TrayItem, TraySpec};

use crate::app::State;
use crate::icons;
use crate::runner::SchedMsg;
use crate::shared::{Shared, Snapshot};
use crate::theme::Theme;
use crate::{APP_ID, APP_NAME, diag};

/// Menu item ids; also the `id` a [`TrayEvent::Menu`] carries back.
pub const MENU_LIGHT: &str = "light";
pub const MENU_DARK: &str = "dark";
pub const MENU_SCHEDULE: &str = "schedule";
pub const MENU_SETTINGS: &str = "settings";
pub const MENU_QUIT: &str = "quit";

/// Windows' notification-area tooltip is 128 UTF-16 units including the terminator; stay below.
const MAX_TOOLTIP_CHARS: usize = 120;

/// Cloneable handle to the live tray. Clones share one slot, so the settings window and the
/// scheduler thread update the same tray the event callback owns.
#[derive(Clone, Default)]
pub struct TraySlot {
    inner: Arc<Mutex<Option<Tray>>>,
}

impl TraySlot {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Option<Tray>> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn set(&self, tray: Tray) {
        *self.lock() = Some(tray);
    }

    /// Removes the tray icon (dropping the [`Tray`] unregisters it) and empties the slot.
    pub fn take(&self) -> Option<Tray> {
        self.lock().take()
    }

    pub fn with<R>(&self, f: impl FnOnce(&Tray) -> R) -> Option<R> {
        self.lock().as_ref().map(f)
    }

    /// Reflects `snap` in the tray icon, tooltip and menu. No-op before the tray is installed.
    ///
    /// A failed icon update is logged; the tooltip and menu are still refreshed.
    pub fn refresh(&self, snap: &Snapshot) {
        self.with(|tray| {
            let icon_theme = snap.theme.unwrap_or(Theme::Light);
            if let Err(err) = tray.set_icon(icons::tray_icon(icon_theme)) {
                diag::log(&format!("error: could not update the tray icon: {err}"));
            }
            tray.set_tooltip(tooltip(snap));
            tray.set_menu(menu(snap));
        });
    }
}

/// Right-click menu. `Light` and `Dark` show the current theme with a check mark; `Schedule`
/// shows the saved schedule flag.
pub fn menu(snap: &Snapshot) -> Vec<TrayItem> {
    vec![
        TrayItem::check(MENU_LIGHT, "Light", snap.theme == Some(Theme::Light)),
        TrayItem::check(MENU_DARK, "Dark", snap.theme == Some(Theme::Dark)),
        TrayItem::Separator,
        TrayItem::check(MENU_SCHEDULE, "Schedule", snap.config.schedule_enabled),
        TrayItem::action(MENU_SETTINGS, "Settings…"),
        TrayItem::Separator,
        TrayItem::action(MENU_QUIT, "Quit"),
    ]
}

/// Hover tooltip: current theme, what a click will do, and the latest error if there is one.
pub fn tooltip(snap: &Snapshot) -> String {
    let mut text = match snap.theme {
        Some(theme) => format!(
            "{APP_NAME}: {theme} theme — click to switch to {}",
            theme.other()
        ),
        None => format!("{APP_NAME}: click to switch the theme"),
    };
    if let Some(error) = &snap.error {
        let prefix = " — Error: ";
        let used = text.chars().count() + prefix.chars().count();
        let room = MAX_TOOLTIP_CHARS.saturating_sub(used);
        if room > 1 {
            text.push_str(prefix);
            text.push_str(&truncate(error, room));
        }
    }
    text
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut clipped: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    clipped.push('…');
    clipped
}

/// Installs the tray icon and starts routing its events. A failure to create the icon is
/// recorded as the shared error (and logged) so the settings window can show it.
pub fn install(slot: TraySlot, app: AppHandle<State>, shared: Arc<Shared>, wake: Sender<SchedMsg>) {
    let snap = shared.snapshot();
    let event_slot = slot.clone();
    let event_app = app.clone();
    let event_shared = shared.clone();
    let event_wake = wake.clone();
    let spec = TraySpec::new(
        APP_ID,
        APP_NAME,
        icons::tray_icon(snap.theme.unwrap_or(Theme::Light)),
    )
    .tooltip(tooltip(&snap))
    .menu(menu(&snap));
    let created = Tray::new(spec, move |event| {
        handle_event(event, &event_slot, &event_app, &event_shared, &event_wake);
    });
    match created {
        Ok(tray) => {
            slot.set(tray);
            // The scheduler thread may have switched the theme while the tray was being created.
            publish(&slot, &app, &shared);
        }
        Err(err) => shared.record_error(format!("system tray icon unavailable: {err}")),
    }
}

/// Applies one tray event. Shared operations record their own errors; this only publishes the
/// resulting state to the tray and the settings window.
fn handle_event(
    event: TrayEvent,
    slot: &TraySlot,
    app: &AppHandle<State>,
    shared: &Shared,
    wake: &Sender<SchedMsg>,
) {
    match event {
        TrayEvent::Activate { .. } => {
            // Left-click: toggle. The result is ignored on purpose; `Shared` already recorded
            // and logged any error, and `publish` below surfaces it in the tooltip and window.
            let _ = shared.toggle_theme();
            publish(slot, app, shared);
        }
        TrayEvent::MenuOpened => {
            // Refresh before Windows shows the menu so check marks are current.
            slot.refresh(&shared.snapshot());
        }
        TrayEvent::Menu(id) => match id.as_str() {
            MENU_LIGHT => {
                let _ = shared.apply_theme(Theme::Light);
                publish(slot, app, shared);
            }
            MENU_DARK => {
                let _ = shared.apply_theme(Theme::Dark);
                publish(slot, app, shared);
            }
            MENU_SCHEDULE => {
                let enable = !shared.snapshot().config.schedule_enabled;
                let _ = shared.set_schedule_enabled(enable);
                publish(slot, app, shared);
                wake_scheduler(wake);
            }
            MENU_SETTINGS => {
                app.open();
                // Pull fresh shared state so the window shows changes made while it was hidden.
                publish(slot, app, shared);
            }
            MENU_QUIT => app.quit(),
            other => diag::log(&format!(
                "warning: ignoring unknown tray menu item {other:?}"
            )),
        },
        TrayEvent::ThemeChanged(dark) => {
            // Someone changed the theme (possibly us; possibly Windows Settings). The registry
            // is the truth; `dark` is only a fallback if it cannot be read.
            let fallback = if dark { Theme::Dark } else { Theme::Light };
            let _ = shared.sync_theme_from_system(Some(fallback));
            publish(slot, app, shared);
        }
        TrayEvent::HostChanged(shown) => {
            diag::log(&format!(
                "tray icon {}",
                if shown {
                    "registered with the taskbar"
                } else {
                    "hidden until the taskbar is available"
                }
            ));
        }
        _ => {}
    }
}

/// Pushes the latest shared state to the tray and the settings window.
fn publish(slot: &TraySlot, app: &AppHandle<State>, shared: &Shared) {
    let snap = shared.snapshot();
    slot.refresh(&snap);
    app.update_if(|state, _| state.pull_from_shared());
}

fn wake_scheduler(wake: &Sender<SchedMsg>) {
    if let Err(err) = wake.send(SchedMsg::Wake) {
        diag::log(&format!("warning: scheduler wake-up failed: {err}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::platform::AutostartStatus;
    use crate::schedule::TimeOfDay;

    fn snapshot(theme: Option<Theme>, schedule: bool) -> Snapshot {
        Snapshot {
            config: Config {
                schedule_enabled: schedule,
                light_at: TimeOfDay::new(7, 0),
                dark_at: TimeOfDay::new(19, 0),
                autostart: false,
            },
            theme,
            autostart: AutostartStatus::Disabled,
            error: None,
            config_warning: None,
        }
    }

    fn check(items: &[TrayItem], wanted: &str) -> Option<bool> {
        items.iter().find_map(|item| match item {
            TrayItem::Check { id, checked, .. } if id == wanted => Some(*checked),
            _ => None,
        })
    }

    fn ids(items: &[TrayItem]) -> Vec<&str> {
        items
            .iter()
            .map(|item| match item {
                TrayItem::Action { id, .. } | TrayItem::Check { id, .. } => id.as_str(),
                TrayItem::Separator => "-",
                _ => "?",
            })
            .collect()
    }

    #[test]
    fn menu_order_is_stable() {
        let items = menu(&snapshot(Some(Theme::Light), false));
        assert_eq!(
            ids(&items),
            vec![
                MENU_LIGHT,
                MENU_DARK,
                "-",
                MENU_SCHEDULE,
                MENU_SETTINGS,
                "-",
                MENU_QUIT
            ]
        );
    }

    #[test]
    fn menu_checks_the_current_theme_and_schedule_flag() {
        let light = menu(&snapshot(Some(Theme::Light), true));
        assert_eq!(check(&light, MENU_LIGHT), Some(true));
        assert_eq!(check(&light, MENU_DARK), Some(false));
        assert_eq!(check(&light, MENU_SCHEDULE), Some(true));

        let dark = menu(&snapshot(Some(Theme::Dark), false));
        assert_eq!(check(&dark, MENU_LIGHT), Some(false));
        assert_eq!(check(&dark, MENU_DARK), Some(true));
        assert_eq!(check(&dark, MENU_SCHEDULE), Some(false));
    }

    #[test]
    fn unknown_theme_checks_neither_light_nor_dark() {
        let items = menu(&snapshot(None, false));
        assert_eq!(check(&items, MENU_LIGHT), Some(false));
        assert_eq!(check(&items, MENU_DARK), Some(false));
    }

    #[test]
    fn tooltip_describes_theme_and_click_action() {
        assert_eq!(
            tooltip(&snapshot(Some(Theme::Light), false)),
            "Theme Switcher: Light theme — click to switch to Dark"
        );
        assert_eq!(
            tooltip(&snapshot(Some(Theme::Dark), false)),
            "Theme Switcher: Dark theme — click to switch to Light"
        );
        assert_eq!(
            tooltip(&snapshot(None, false)),
            "Theme Switcher: click to switch the theme"
        );
    }

    #[test]
    fn tooltip_includes_the_error_and_stays_within_the_windows_limit() {
        let mut snap = snapshot(Some(Theme::Dark), false);
        snap.error = Some("short failure".to_owned());
        let short = tooltip(&snap);
        assert!(short.ends_with("— Error: short failure"), "{short}");

        snap.error = Some("a very long failure ".repeat(20));
        let long = tooltip(&snap);
        assert!(
            long.chars().count() <= MAX_TOOLTIP_CHARS,
            "{} chars",
            long.chars().count()
        );
        assert!(long.ends_with('…'), "{long}");
        assert!(long.starts_with("Theme Switcher: Dark theme"), "{long}");
    }
}
