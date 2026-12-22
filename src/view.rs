//! The settings window: header theme switch, current theme, schedule times, start-with-Windows,
//! Save / Quit / About, and the About page (version, author and repository links).
//!
//! Built from Rune primitives and `tok` colours, so the window follows the Windows light/dark
//! mode through `cx.system_dark()`. All labels and controls carry accessibility roles/names.

use rune::tok::{self, TextStyle, motion, radius, space, type_};
use rune::{Color, Cx, El, Tx, col, el, row, text};

use crate::app::{State, StatusKind};
use crate::platform::AutostartStatus;
use crate::schedule::TimeOfDay;
use crate::theme::Theme;
use crate::{APP_NAME, AUTHOR_NAME, AUTHOR_URL, REPO_URL, VERSION};

/// Colours shared by every part of the view.
#[derive(Clone, Copy)]
struct Palette {
    t: tok::Theme,
    accent: Color,
    error: Color,
    success: Color,
    /// Border width that stays one physical pixel at any display scale.
    hair: f32,
}

impl Palette {
    fn new(dark: bool, scale: f32) -> Self {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        Self {
            t: tok::theme(dark),
            accent: tok::accent(0, dark),
            error: if dark {
                rune::oklch(0.74, 0.16, 25.0)
            } else {
                rune::oklch(0.52, 0.19, 25.0)
            },
            success: tok::accent(4, dark),
            hair: 1.0 / scale,
        }
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = Palette::new(cx.system_dark(), cx.env().scale);
    if s.about_open {
        about_page(p)
    } else {
        settings_page(s, p)
    }
}

// --- Settings page -----------------------------------------------------------------------------

fn settings_page(s: &State, p: Palette) -> El {
    let mut root = col()
        .key("window")
        .w_full()
        .h_full()
        .fill(p.t.bg)
        .px(space::S6)
        .py(space::S6)
        .gap(space::S3)
        .child(header(s, p));
    if let Some(warning) = &s.warning {
        root = root.child(warning_banner(warning, p));
    }
    root.child(schedule_section(s, p))
        .child(startup_section(s, p))
        // Absorbs spare height so status and the footer buttons stay anchored to the bottom.
        .child(el().key("spacer").grow(1.0))
        .child(settings_footer(s, p))
}

fn header(s: &State, p: Palette) -> El {
    let theme_line = match s.theme {
        Some(theme) => format!("Current Windows theme: {theme}"),
        None => "Current Windows theme: unknown".to_owned(),
    };
    let dark_mode = s.theme == Some(Theme::Dark);
    row()
        .key("header")
        .w_full()
        .center_y()
        .justify_between()
        .child(
            col()
                .key("heading")
                .gap(2.0)
                .child(
                    text(APP_NAME)
                        .key("title")
                        .font(TextStyle::new(20.0, 600.0))
                        .color(p.t.text),
                )
                .child(
                    text(theme_line)
                        .key("current-theme")
                        .font(type_::LABEL)
                        .color(p.t.text_secondary),
                ),
        )
        // The window's own Light/Dark switch: flips the real Windows theme at once, like a tray
        // click. It is a manual switch, so an enabled schedule holds it until the next boundary.
        .child(
            el().key("theme-toggle")
                .role("switch")
                .label("Dark mode")
                .checked(dark_mode)
                .focusable(true)
                .h(28.0)
                .px(space::S2)
                .gap(space::S2)
                .center_y()
                .radius(radius::MD)
                .hover(p.t.hover)
                .press(p.t.press)
                .on_press(|st: &mut State| st.toggle_theme())
                .child(
                    text("Dark mode")
                        .key("label")
                        .font(type_::LABEL)
                        .color(p.t.text)
                        .a11y_hidden(),
                )
                .child(toggle_switch(p, dark_mode).a11y_hidden()),
        )
}

fn warning_banner(warning: &str, p: Palette) -> El {
    el().key("config-warning")
        .w_full()
        .px(space::S3)
        .py(space::S2)
        .radius(radius::MD)
        .fill(p.error.alpha(0.12))
        .child(
            text(format!("{warning}. Saving replaces it."))
                .key("text")
                .w_full()
                .wrap()
                .font(type_::LABEL)
                .color(p.error),
        )
}

/// Rounded card with hairline separators between rows.
fn card(p: Palette, rows: Vec<El>) -> El {
    let mut card = col()
        .key("card")
        .padding(space::S1)
        .fill(p.t.card)
        .radius(radius::LG)
        .border(p.hair, p.t.card_border)
        .shadow(1.0, 2.0, p.t.shadow)
        .shadow(8.0, 24.0, p.t.shadow_soft);
    for (index, row) in rows.into_iter().enumerate() {
        if let Some(previous) = index.checked_sub(1) {
            card = card.child(
                el().key(format!("sep{previous}"))
                    .h(p.hair)
                    .ml(space::S3)
                    .mr(space::S3)
                    .fill(p.t.separator)
                    .a11y_hidden(),
            );
        }
        card = card.child(row);
    }
    card
}

fn section(p: Palette, key: &'static str, title: &'static str, card: El) -> El {
    col()
        .key(key)
        .gap(space::S2)
        .child(
            text(title)
                .key("heading")
                .font(type_::SECTION)
                .color(p.t.text_secondary)
                .ml(space::S1),
        )
        .child(card)
}

fn toggle_switch(p: Palette, on: bool) -> El {
    let (w, h, k) = (38.0, 22.0, 18.0);
    let inset = (h - k) / 2.0;
    el().key("switch")
        .size(w, h)
        .radius(h / 2.0)
        .fill(if on { p.accent } else { p.t.control_off })
        .motion(motion::SNAPPY)
        .child(
            el().key("knob")
                .size(k, k)
                .absolute(if on { w - k - inset } else { inset }, inset)
                .radius(k / 2.0)
                .fill(p.t.knob)
                .shadow(1.0, 3.0, p.t.knob_shadow)
                .shadow(0.0, 0.5, p.t.edge),
        )
}

/// Whole-row switch: clicking anywhere on the row flips it.
fn toggle_row(
    p: Palette,
    key: &'static str,
    label: &'static str,
    on: bool,
    flip: fn(&mut State),
) -> El {
    row()
        .key(key)
        .role("switch")
        .label(label)
        .checked(on)
        .focusable(true)
        .h(44.0)
        .px(space::S3)
        .center_y()
        .justify_between()
        .radius(radius::MD)
        .hover(p.t.hover)
        .press(p.t.press)
        .on_press(flip)
        .child(
            text(label)
                .key("label")
                .font(type_::BODY)
                .color(p.t.text)
                .a11y_hidden(),
        )
        .child(toggle_switch(p, on).a11y_hidden())
}

fn schedule_section(s: &State, p: Palette) -> El {
    let rows = vec![
        toggle_row(
            p,
            "schedule-toggle",
            "Enable schedule",
            s.edit_schedule,
            |st: &mut State| st.toggle_schedule_draft(),
        ),
        time_row(
            p,
            "light",
            "Light theme at",
            s.edit_light,
            |st: &mut State| st.step_light_hour(-1),
            |st: &mut State| st.step_light_hour(1),
            |st: &mut State| st.step_light_minute(-1),
            |st: &mut State| st.step_light_minute(1),
        ),
        time_row(
            p,
            "dark",
            "Dark theme at",
            s.edit_dark,
            |st: &mut State| st.step_dark_hour(-1),
            |st: &mut State| st.step_dark_hour(1),
            |st: &mut State| st.step_dark_minute(-1),
            |st: &mut State| st.step_dark_minute(1),
        ),
    ];
    section(
        p,
        "schedule-section",
        "SCHEDULE",
        card(p, rows).child(schedule_hint(s, p)),
    )
}

fn schedule_hint(s: &State, p: Palette) -> El {
    let (message, color) = if s.edit_light == s.edit_dark {
        (
            format!(
                "Light and dark times must differ (both are {}).",
                s.edit_light
            ),
            p.error,
        )
    } else if s.edit_schedule {
        (
            format!(
                "Light at {} · Dark at {}. A manual switch from the tray holds until the next scheduled time.",
                s.edit_light, s.edit_dark
            ),
            p.t.text_secondary,
        )
    } else {
        (
            "Schedule is off. Turn it on and save to switch automatically.".to_owned(),
            p.t.text_secondary,
        )
    };
    text(message)
        .key("schedule-hint")
        .w_full()
        .wrap()
        .px(space::S3)
        .pb(space::S2)
        .font(type_::LABEL)
        .color(color)
}

#[allow(clippy::too_many_arguments)]
fn time_row(
    p: Palette,
    prefix: &'static str,
    label: &'static str,
    value: TimeOfDay,
    hour_down: fn(&mut State),
    hour_up: fn(&mut State),
    minute_down: fn(&mut State),
    minute_up: fn(&mut State),
) -> El {
    row()
        .key(format!("{prefix}-row"))
        .h(44.0)
        .px(space::S3)
        .center_y()
        .justify_between()
        .radius(radius::MD)
        .child(text(label).key("label").font(type_::BODY).color(p.t.text))
        .child(
            row()
                .key(format!("{prefix}-stepper"))
                .role("group")
                .label(format!("{label} {value}"))
                .gap(2.0)
                .center_y()
                .child(step_button(
                    p,
                    format!("{prefix}-hour-dec"),
                    "−",
                    format!("{label}: one hour earlier"),
                    hour_down,
                ))
                .child(step_value(
                    p,
                    format!("{prefix}-hour-value"),
                    format!("{:02}", value.hour()),
                ))
                .child(step_button(
                    p,
                    format!("{prefix}-hour-inc"),
                    "+",
                    format!("{label}: one hour later"),
                    hour_up,
                ))
                .child(
                    text(":")
                        .key("colon")
                        .font(type_::MONO_CAPTION)
                        .color(p.t.text_secondary)
                        .px(2.0)
                        .a11y_hidden(),
                )
                .child(step_button(
                    p,
                    format!("{prefix}-minute-dec"),
                    "−",
                    format!("{label}: 5 minutes earlier"),
                    minute_down,
                ))
                .child(step_value(
                    p,
                    format!("{prefix}-minute-value"),
                    format!("{:02}", value.minute()),
                ))
                .child(step_button(
                    p,
                    format!("{prefix}-minute-inc"),
                    "+",
                    format!("{label}: 5 minutes later"),
                    minute_up,
                )),
        )
}

fn step_button(
    p: Palette,
    key: String,
    glyph: &'static str,
    label: String,
    action: fn(&mut State),
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(26.0, 26.0)
        .center()
        .radius(radius::SM)
        .fill(p.t.control_track)
        .hover(p.t.hover)
        .press(p.t.press)
        .on_press(action)
        .child(
            text(glyph)
                .key("glyph")
                .font(type_::BODY)
                .color(p.t.text)
                .a11y_hidden(),
        )
}

fn step_value(p: Palette, key: String, value: String) -> El {
    el().key(key).w(24.0).center().child(
        text(value)
            .key("value")
            .font(type_::MONO_CAPTION)
            .color(p.t.text)
            .a11y_hidden(),
    )
}

fn startup_section(s: &State, p: Palette) -> El {
    let toggle = toggle_row(
        p,
        "autostart-toggle",
        "Start with Windows",
        s.edit_autostart,
        |st: &mut State| st.toggle_autostart_draft(),
    );
    let mut startup_card = card(p, vec![toggle]);
    let note = match s.autostart {
        AutostartStatus::RequiresApproval => Some(
            "Windows Startup Apps has this entry turned off. Turn it on there to let the app start with Windows.",
        ),
        AutostartStatus::Unsupported => Some("This system does not support starting with Windows."),
        AutostartStatus::Enabled | AutostartStatus::Disabled => None,
    };
    if let Some(note) = note {
        startup_card = startup_card.child(
            text(note)
                .key("autostart-note")
                .w_full()
                .wrap()
                .px(space::S3)
                .pb(space::S2)
                .font(type_::LABEL)
                .color(p.t.text_secondary),
        );
    }
    section(p, "startup-section", "STARTUP", startup_card)
}

/// Bottom of the settings page: feedback for the last action (when there is any) above a row with
/// About + "Made by" on the left and Quit + Save on the right.
fn settings_footer(s: &State, p: Palette) -> El {
    let mut footer = col().key("footer").w_full().gap(space::S2);
    if let Some(status) = &s.status {
        let color = match status.kind {
            StatusKind::Info => p.t.text_secondary,
            StatusKind::Success => p.success,
            StatusKind::Error => p.error,
        };
        footer = footer.child(
            text(&status.text)
                .key("status")
                .w_full()
                .wrap()
                .font(type_::LABEL)
                .color(color),
        );
    }
    footer.child(
        row()
            .key("footer-actions")
            .w_full()
            .center_y()
            .justify_between()
            .child(row().key("footer-left").center_y().child(action_button(
                p,
                "about",
                "About",
                false,
                |st: &mut State, _: &mut Tx| st.open_about(),
            )))
            .child(
                row()
                    .key("footer-right")
                    .gap(space::S2)
                    .center_y()
                    .child(action_button(
                        p,
                        "quit",
                        "Quit",
                        false,
                        |_: &mut State, tx: &mut Tx| tx.quit(),
                    ))
                    .child(action_button(
                        p,
                        "save",
                        "Save",
                        true,
                        |st: &mut State, _: &mut Tx| st.save(),
                    )),
            ),
    )
}

// --- About page --------------------------------------------------------------------------------

fn about_page(p: Palette) -> El {
    let description = col()
        .key("about-description")
        .w_full()
        .px(space::S3)
        .py(space::S3)
        .child(
            text("Switches Windows between Light and Dark mode, from the tray or on a daily schedule.")
                .key("text")
                .w_full()
                .wrap()
                .font(type_::LABEL)
                .color(p.t.text_secondary),
        );
    let version_row = row()
        .key("about-row-version")
        .h(44.0)
        .px(space::S3)
        .center_y()
        .justify_between()
        .child(
            text("Version")
                .key("label")
                .font(type_::BODY)
                .color(p.t.text),
        )
        .child(
            text(VERSION)
                .key("about-version-value")
                .font(type_::MONO_CAPTION)
                .color(p.t.text_secondary),
        );
    let author_row = link_row(
        p,
        "about-row-author",
        "Made by",
        "about-link-author",
        AUTHOR_NAME,
        "Made by Joshua Sianga - opens GitHub profile",
        "github.com/jshsinaga",
        open_author,
    );
    let github_row = link_row(
        p,
        "about-row-github",
        "GitHub",
        "about-link-github",
        AUTHOR_NAME,
        "GitHub: Joshua Sianga - opens the win-theme-switcher repository",
        "github.com/jshsinaga/win-theme-switcher",
        open_repo,
    );
    let about_card = card(p, vec![description, version_row, author_row, github_row]);
    col()
        .key("window")
        .w_full()
        .h_full()
        .fill(p.t.bg)
        .px(space::S6)
        .py(space::S6)
        .gap(space::S3)
        .child(
            col()
                .key("about-heading")
                .gap(2.0)
                .child(
                    text(APP_NAME)
                        .key("title")
                        .font(TextStyle::new(20.0, 600.0))
                        .color(p.t.text),
                )
                .child(
                    text(format!("Version {VERSION}"))
                        .key("about-version")
                        .font(type_::LABEL)
                        .color(p.t.text_secondary),
                ),
        )
        .child(section(p, "about-section", "ABOUT", about_card))
        .child(el().key("spacer").grow(1.0))
        // Back sits on the left, under the card, like a "previous page" action.
        .child(
            row()
                .key("about-footer")
                .w_full()
                .center_y()
                .child(action_button(
                    p,
                    "about-back",
                    "Back",
                    true,
                    |st: &mut State, _: &mut Tx| st.close_about(),
                )),
        )
}

#[allow(clippy::too_many_arguments)]
fn link_row(
    p: Palette,
    key: &'static str,
    label: &'static str,
    link_key: &'static str,
    link_text: &'static str,
    link_label: &'static str,
    url_text: &'static str,
    action: fn(&mut State, &mut Tx),
) -> El {
    col()
        .key(key)
        .w_full()
        .px(space::S3)
        .py(space::S2)
        .gap(2.0)
        .child(
            row()
                .key("head")
                .w_full()
                .center_y()
                .justify_between()
                .child(text(label).key("label").font(type_::BODY).color(p.t.text))
                .child(link_button(p, link_key, link_text, link_label, action)),
        )
        .child(
            text(url_text)
                .key("url")
                .font(TextStyle::new(11.0, 400.0))
                .color(p.t.text_secondary),
        )
}

fn link_button(
    p: Palette,
    key: &'static str,
    text_value: &'static str,
    label: &'static str,
    action: fn(&mut State, &mut Tx),
) -> El {
    el().key(key)
        .role("link")
        .label(label)
        .focusable(true)
        .h(24.0)
        .px(space::S1)
        .center_y()
        .radius(radius::SM)
        .hover(p.t.hover)
        .press(p.t.press)
        .on_press(action)
        .child(
            text(text_value)
                .key("label")
                .font(type_::LABEL)
                .color(p.accent)
                .a11y_hidden(),
        )
}

fn open_author(state: &mut State, tx: &mut Tx) {
    state.open_link(AUTHOR_URL, tx);
}

fn open_repo(state: &mut State, tx: &mut Tx) {
    state.open_link(REPO_URL, tx);
}

fn action_button(
    p: Palette,
    key: &'static str,
    label: &'static str,
    primary: bool,
    action: fn(&mut State, &mut Tx),
) -> El {
    let (fill, hover, press, text_color) = if primary {
        (
            p.accent,
            p.accent.alpha(0.88),
            p.accent.alpha(0.78),
            Color::WHITE,
        )
    } else {
        (p.t.control_track, p.t.hover, p.t.press, p.t.text)
    };
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(32.0)
        .px(if primary { space::S6 } else { space::S3 })
        .center()
        .radius(radius::MD)
        .fill(fill)
        .hover(hover)
        .press(press)
        .on_press(action)
        .child(
            text(label)
                .key("label")
                .font(type_::LABEL)
                .color(text_color)
                .a11y_hidden(),
        )
}
