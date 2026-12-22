//! Settings-window state and the actions its controls trigger.
//!
//! The window edits a draft of the saved settings. Tray actions change the saved settings
//! directly; [`State::pull_from_shared`] copies those changes into the window without discarding
//! edits the user has not saved yet.

use std::sync::Arc;
use std::sync::mpsc::Sender;

use rune::{Key, KeyEvent, Tx};

use crate::config::Config;
use crate::diag;
use crate::platform::AutostartStatus;
use crate::runner::SchedMsg;
use crate::schedule::{MINUTE_STEP, TimeOfDay};
use crate::shared::Shared;
use crate::theme::Theme;
use crate::tray::TraySlot;

/// Initial size of the settings window in points. Tall enough for the longest warning and error
/// messages; also used as the minimum size so text never clips.
pub const WINDOW_SIZE: (f32, f32) = (460.0, 560.0);

/// Handles the settings window needs to keep the tray and the scheduler in sync.
#[derive(Clone)]
pub struct Hooks {
    pub tray: TraySlot,
    pub wake: Sender<SchedMsg>,
}

/// Tone of the one-line feedback under the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Error,
}

/// One-line feedback for the last action in the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    pub kind: StatusKind,
}

impl Status {
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: StatusKind::Info,
        }
    }

    pub fn success(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: StatusKind::Success,
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: StatusKind::Error,
        }
    }
}

/// Everything the settings view renders. Fields are public for the view and tests; the window
/// mutates them only through the methods below.
pub struct State {
    shared: Arc<Shared>,
    hooks: Option<Hooks>,
    /// Last known Windows theme.
    pub theme: Option<Theme>,
    /// Start-with-Windows state as Windows reports it.
    pub autostart: AutostartStatus,
    /// Startup warning about an unreadable config file, cleared by a successful save.
    pub warning: Option<String>,
    /// Feedback for the last action.
    pub status: Option<Status>,
    /// Draft: follow the daily schedule.
    pub edit_schedule: bool,
    /// Draft: start with Windows.
    pub edit_autostart: bool,
    /// Draft: time the schedule switches to Light.
    pub edit_light: TimeOfDay,
    /// Draft: time the schedule switches to Dark.
    pub edit_dark: TimeOfDay,
    /// Whether the About page is shown instead of the settings.
    pub about_open: bool,
    saved: Config,
    shared_error: Option<String>,
}

impl State {
    pub fn new(shared: Arc<Shared>, hooks: Option<Hooks>) -> Self {
        let snap = shared.snapshot();
        Self {
            theme: snap.theme,
            autostart: snap.autostart,
            warning: snap.config_warning.clone(),
            status: snap.error.as_deref().map(Status::error),
            edit_schedule: snap.config.schedule_enabled,
            edit_autostart: snap.config.autostart,
            edit_light: snap.config.light_at,
            edit_dark: snap.config.dark_at,
            about_open: false,
            saved: snap.config,
            shared_error: snap.error,
            shared,
            hooks,
        }
    }

    fn visible_key(
        &self,
    ) -> (
        Option<Theme>,
        Config,
        AutostartStatus,
        Option<String>,
        Option<Status>,
    ) {
        (
            self.theme,
            self.saved.clone(),
            self.autostart,
            self.warning.clone(),
            self.status.clone(),
        )
    }

    /// Copies changes made outside the window (tray menu, scheduler thread) into the state.
    ///
    /// Saved values that changed elsewhere are also copied into the draft controls they
    /// represent; draft edits whose saved value did not change are kept. Returns whether
    /// anything visible changed, so `AppHandle::update_if` can skip a redraw.
    pub fn pull_from_shared(&mut self) -> bool {
        let snap = self.shared.snapshot();
        let before = self.visible_key();
        if snap.config.light_at != self.saved.light_at {
            self.edit_light = snap.config.light_at;
        }
        if snap.config.dark_at != self.saved.dark_at {
            self.edit_dark = snap.config.dark_at;
        }
        if snap.config.schedule_enabled != self.saved.schedule_enabled {
            self.edit_schedule = snap.config.schedule_enabled;
        }
        if snap.config.autostart != self.saved.autostart {
            self.edit_autostart = snap.config.autostart;
        }
        self.saved = snap.config;
        self.theme = snap.theme;
        self.autostart = snap.autostart;
        self.warning = snap.config_warning;
        if snap.error != self.shared_error {
            let previous_error = self.shared_error.take();
            match &snap.error {
                Some(err) => self.status = Some(Status::error(err.clone())),
                None => {
                    let status_shows_shared_error = matches!(
                        &self.status,
                        Some(status) if status.kind == StatusKind::Error
                            && Some(status.text.as_str()) == previous_error.as_deref()
                    );
                    if status_shows_shared_error {
                        self.status = None;
                    }
                }
            }
            self.shared_error = snap.error;
        }
        self.visible_key() != before
    }

    /// Draft edits make an old success/info message stale, so it is cleared.
    fn edited(&mut self) {
        if matches!(&self.status, Some(status) if status.kind != StatusKind::Error) {
            self.status = None;
        }
    }

    pub fn step_light_hour(&mut self, delta: i32) {
        self.edit_light = self.edit_light.step_hours(delta);
        self.edited();
    }

    pub fn step_light_minute(&mut self, delta: i32) {
        self.edit_light = self.edit_light.step_minutes(delta * MINUTE_STEP);
        self.edited();
    }

    pub fn step_dark_hour(&mut self, delta: i32) {
        self.edit_dark = self.edit_dark.step_hours(delta);
        self.edited();
    }

    pub fn step_dark_minute(&mut self, delta: i32) {
        self.edit_dark = self.edit_dark.step_minutes(delta * MINUTE_STEP);
        self.edited();
    }

    pub fn toggle_schedule_draft(&mut self) {
        self.edit_schedule = !self.edit_schedule;
        self.edited();
    }

    pub fn toggle_autostart_draft(&mut self) {
        self.edit_autostart = !self.edit_autostart;
        self.edited();
    }

    /// The draft as a config, without saving it.
    pub fn draft(&self) -> Config {
        Config {
            schedule_enabled: self.edit_schedule,
            light_at: self.edit_light,
            dark_at: self.edit_dark,
            autostart: self.edit_autostart,
        }
    }

    /// Header "Dark mode" switch: flips the real Windows Light/Dark theme immediately, exactly
    /// like a tray click. It is a manual switch, so an enabled schedule leaves it alone until the
    /// next scheduled boundary. The draft settings are not touched.
    pub fn toggle_theme(&mut self) {
        // `Shared::toggle_theme` records and logs any failure itself; `pull_from_shared` below
        // turns a new shared error into the visible status message and updates the header.
        let _ = self.shared.toggle_theme();
        let _ = self.pull_from_shared();
        self.notify_changed();
    }

    /// Reveals the About page (version, author and repository links).
    pub fn open_about(&mut self) {
        self.about_open = true;
    }

    /// Returns from the About page to the settings.
    pub fn close_about(&mut self) {
        self.about_open = false;
    }

    /// Opens `url` in the user's browser. A link that cannot even be queued is shown as an
    /// error status at once; a failure to launch the browser arrives later and updates status.
    pub fn open_link(&mut self, url: &'static str, tx: &mut Tx) {
        let queued = tx.open_url_then::<State>(url, move |state, result, _| {
            if let Err(err) = result {
                state.status = Some(Status::error(format!("Could not open {url}: {err}")));
            }
        });
        if let Err(err) = queued {
            self.status = Some(Status::error(format!("Could not open {url}: {err}")));
        }
    }

    /// "Save" button / Ctrl+S: validates, writes the config and applies an auto-start change.
    /// On failure the draft stays so the user can fix it and retry.
    pub fn save(&mut self) {
        let desired = self.draft();
        if let Err(problem) = desired.validate() {
            self.status = Some(Status::error(format!("Cannot save: {problem}.")));
            return;
        }
        match self.shared.save(&desired) {
            Ok(outcome) => {
                let _ = self.pull_from_shared();
                // A save is authoritative: the draft now matches what was stored (for example,
                // start-with-Windows stays off when Windows Startup Apps blocks it).
                self.edit_schedule = outcome.config.schedule_enabled;
                self.edit_light = outcome.config.light_at;
                self.edit_dark = outcome.config.dark_at;
                self.edit_autostart = outcome.config.autostart;
                self.status = Some(match outcome.notice {
                    Some(notice) => Status::info(format!("Settings saved. {notice}")),
                    None => Status::success("Settings saved."),
                });
                self.notify_changed();
            }
            Err(err) => {
                let _ = self.pull_from_shared();
                self.status = Some(Status::error(err));
                self.notify_changed();
            }
        }
    }

    /// Refreshes the tray from the latest snapshot and wakes the scheduler so a schedule change
    /// takes effect immediately.
    fn notify_changed(&self) {
        let snap = self.shared.snapshot();
        if let Some(hooks) = &self.hooks {
            hooks.tray.refresh(&snap);
            if let Err(err) = hooks.wake.send(SchedMsg::Wake) {
                diag::log(&format!("warning: scheduler wake-up failed: {err}"));
            }
        }
    }
}

/// Window keys: Escape leaves the About page, or hides the window from the settings (the app
/// keeps running in the tray). Ctrl+W hides the window; Ctrl+S saves while on the settings page.
pub fn on_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    match event.key {
        Key::Escape => {
            if state.about_open {
                state.close_about();
            } else {
                tx.close_window();
            }
        }
        Key::Command('w') => tx.close_window(),
        Key::Command('s') => {
            if !state.about_open {
                state.save();
            }
        }
        _ => return false,
    }
    true
}

/// A named snapshot scene: its name and a function that sets the starting state.
pub type Scene = (&'static str, fn(&mut State));

/// Named starting states for headless snapshots (`--snap`, `--scene`, `--list-scenes`).
pub const SCENES: &[Scene] = &[
    ("scheduled", scene_scheduled),
    ("dark", scene_dark),
    ("warning", scene_warning),
    ("about", scene_about),
];

fn scene_scheduled(s: &mut State) {
    s.theme = Some(Theme::Light);
    s.edit_schedule = true;
    s.edit_autostart = false;
    s.edit_light = TimeOfDay::new(7, 0);
    s.edit_dark = TimeOfDay::new(19, 0);
    s.warning = None;
    s.status = None;
    s.about_open = false;
}

fn scene_dark(s: &mut State) {
    s.theme = Some(Theme::Dark);
    s.edit_schedule = true;
    s.edit_autostart = true;
    s.edit_light = TimeOfDay::new(22, 30);
    s.edit_dark = TimeOfDay::new(6, 45);
    s.warning = None;
    s.status = Some(Status::success("Settings saved."));
    s.about_open = false;
}

fn scene_warning(s: &mut State) {
    s.theme = Some(Theme::Light);
    s.edit_schedule = false;
    s.edit_autostart = false;
    s.edit_light = TimeOfDay::new(7, 0);
    s.edit_dark = TimeOfDay::new(19, 0);
    s.warning = Some(
        r"C:\Users\you\AppData\Roaming\win-theme-switcher\config.json is not valid config JSON (expected value at line 1 column 1); using defaults"
            .to_owned(),
    );
    s.status = Some(Status::error(
        "switching to Dark theme: writing the Personalize registry value failed (Win32 error 5)",
    ));
    s.about_open = false;
}

fn scene_about(s: &mut State) {
    s.theme = Some(Theme::Dark);
    s.warning = None;
    s.status = None;
    s.about_open = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime, Shell};

    use crate::config::{self, LoadOutcome};
    use crate::platform::{AutostartStatus, FakePlatform};
    use crate::shared::Shared;
    use crate::test_support::Scratch;
    use crate::theme::Theme;
    use crate::{AUTHOR_URL, REPO_URL};

    /// A headless settings window wired to a [`FakePlatform`] and a scratch config file.
    struct Harness {
        rt: Runtime<State>,
        shared: Arc<Shared>,
        platform: Arc<FakePlatform>,
        scratch: Scratch,
    }

    impl Harness {
        fn new(platform: FakePlatform) -> Self {
            Self::with_platform(platform, Scratch::new())
        }

        fn with_platform(platform: FakePlatform, scratch: Scratch) -> Self {
            let platform = Arc::new(platform);
            let shared = Arc::new(Shared::for_test(
                platform.clone(),
                Some(scratch.config_path()),
            ));
            // Build the runtime the same way `main` builds the app, so the spec's key handler
            // and the AppHandle update queue are wired exactly as in production.
            let init_shared = shared.clone();
            let spec = AppSpec::<State> {
                min_size: Some(WINDOW_SIZE),
                on_key: Some(on_key),
                ..AppSpec::without_init("Theme Switcher", WINDOW_SIZE, crate::view::view)
            };
            let app = App::new(spec).init(move || State::new(init_shared, None));
            let mut rt = app.headless_runtime(WINDOW_SIZE, Env::new(false, 1.0));
            rt.frame(0.0);
            Self {
                rt,
                shared,
                platform,
                scratch,
            }
        }

        fn click(&mut self, key: &str) {
            let (x, y) = self
                .rt
                .find(key)
                .unwrap_or_else(|| panic!("no element with key {key:?}"));
            self.rt.pointer_down(x, y);
            self.rt.pointer_up(x, y);
            self.rt.frame(1.0 / 60.0);
        }

        fn key(&mut self, key: Key) {
            self.rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            self.rt.frame(1.0 / 60.0);
        }

        fn pull(&mut self) {
            self.rt.update(|state, _| {
                let _ = state.pull_from_shared();
            });
            self.rt.frame(1.0 / 60.0);
        }
    }

    #[test]
    fn default_window_renders_all_controls_with_default_settings() {
        let h = Harness::new(FakePlatform::new(Theme::Dark));
        assert_eq!(h.rt.state.theme, Some(Theme::Dark));
        assert!(!h.rt.state.edit_schedule);
        assert!(!h.rt.state.edit_autostart);
        assert_eq!(h.rt.state.edit_light, TimeOfDay::new(7, 0));
        assert_eq!(h.rt.state.edit_dark, TimeOfDay::new(19, 0));
        assert!(h.rt.state.status.is_none());
        for key in [
            "title",
            "current-theme",
            "theme-toggle",
            "schedule-toggle",
            "light-stepper",
            "dark-stepper",
            "light-hour-dec",
            "light-hour-inc",
            "light-minute-dec",
            "light-minute-inc",
            "dark-hour-dec",
            "dark-hour-inc",
            "dark-minute-dec",
            "dark-minute-inc",
            "schedule-hint",
            "autostart-toggle",
            "about",
            "quit",
            "save",
        ] {
            assert!(h.rt.find(key).is_some(), "missing control {key:?}");
        }
        assert!(
            h.rt.find("footer-author").is_none(),
            "the footer carries no attribution text, only the About button"
        );
        assert!(
            h.rt.find("config-warning").is_none(),
            "no warning by default"
        );
        assert!(
            h.rt.find("about-back").is_none(),
            "About page is not shown yet"
        );
    }

    #[test]
    fn dark_system_theme_renders_the_same_controls() {
        let scratch = Scratch::new();
        let platform = Arc::new(FakePlatform::new(Theme::Dark));
        let shared = Arc::new(Shared::for_test(platform, Some(scratch.config_path())));
        let mut rt = Runtime::new(
            State::new(shared, None),
            crate::view::view,
            WINDOW_SIZE,
            Env::new(true, 1.5),
        );
        rt.frame(0.0);
        assert!(rt.find("save").is_some());
        assert!(rt.find("schedule-toggle").is_some());
    }

    #[test]
    fn stepper_buttons_adjust_hours_and_five_minute_steps() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        h.click("light-hour-inc");
        assert_eq!(h.rt.state.edit_light, TimeOfDay::new(8, 0));
        h.click("light-minute-dec");
        assert_eq!(
            h.rt.state.edit_light,
            TimeOfDay::new(8, 55),
            "minutes wrap inside the hour"
        );
        h.click("light-minute-inc");
        assert_eq!(h.rt.state.edit_light, TimeOfDay::new(8, 0));
        h.click("light-hour-dec");
        h.click("light-hour-dec");
        assert_eq!(
            h.rt.state.edit_light,
            TimeOfDay::new(6, 0),
            "hours wrap around midnight"
        );

        h.click("dark-hour-inc");
        assert_eq!(h.rt.state.edit_dark, TimeOfDay::new(20, 0));
        h.click("dark-hour-inc");
        h.click("dark-hour-inc");
        h.click("dark-hour-inc");
        h.click("dark-hour-inc");
        assert_eq!(h.rt.state.edit_dark, TimeOfDay::new(0, 0));
        h.click("dark-minute-inc");
        h.click("dark-minute-inc");
        assert_eq!(h.rt.state.edit_dark, TimeOfDay::new(0, 10));
        h.click("dark-minute-dec");
        assert_eq!(h.rt.state.edit_dark, TimeOfDay::new(0, 5));
    }

    #[test]
    fn switch_rows_toggle_the_draft_and_clear_stale_success_text() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        h.rt.update(|s, _| s.status = Some(Status::success("Settings saved.")));
        h.rt.frame(0.0);
        h.click("autostart-toggle");
        assert!(h.rt.state.edit_autostart);
        assert!(
            h.rt.state.status.is_none(),
            "editing clears stale success feedback"
        );
        h.click("schedule-toggle");
        assert!(h.rt.state.edit_schedule);
        h.click("autostart-toggle");
        assert!(!h.rt.state.edit_autostart);
    }

    #[test]
    fn save_persists_the_draft_and_enables_autostart() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        h.click("schedule-toggle");
        h.click("autostart-toggle");
        h.click("light-hour-dec");
        h.click("save");

        let expected = Config {
            schedule_enabled: true,
            light_at: TimeOfDay::new(6, 0),
            dark_at: TimeOfDay::new(19, 0),
            autostart: true,
        };
        assert_eq!(
            config::load_from(&h.scratch.config_path()),
            LoadOutcome::Loaded(expected.clone())
        );
        assert_eq!(h.platform.autostart_calls(), vec![true]);
        assert_eq!(h.rt.state.status, Some(Status::success("Settings saved.")));
        assert_eq!(h.rt.state.autostart, AutostartStatus::Enabled);
        assert_eq!(h.shared.snapshot().config, expected);
        assert_eq!(h.rt.state.draft(), expected);
    }

    #[test]
    fn ctrl_s_saves_the_draft() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        h.click("schedule-toggle");
        h.key(Key::Command('s'));
        match config::load_from(&h.scratch.config_path()) {
            LoadOutcome::Loaded(config) => assert!(config.schedule_enabled),
            other => panic!("expected saved config, got {other:?}"),
        }
        assert_eq!(h.rt.state.status, Some(Status::success("Settings saved.")));
    }

    #[test]
    fn save_rejects_equal_times_without_touching_disk_or_autostart() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        h.rt.update(|s, _| {
            s.edit_light = TimeOfDay::new(19, 0);
            s.edit_autostart = true;
        });
        h.rt.frame(0.0);
        h.click("save");
        let status = h.rt.state.status.clone().expect("error status");
        assert_eq!(status.kind, StatusKind::Error);
        assert!(status.text.contains("Cannot save"), "{}", status.text);
        assert!(status.text.contains("must differ"), "{}", status.text);
        assert!(!h.scratch.config_path().exists(), "no file is written");
        assert!(
            h.platform.autostart_calls().is_empty(),
            "autostart is not touched"
        );
        assert!(
            h.rt.state.edit_autostart,
            "the draft stays so the user can retry"
        );
    }

    #[test]
    fn failed_save_shows_the_error_and_keeps_the_draft() {
        let mut h = Harness::new(
            FakePlatform::new(Theme::Light).with_autostart_error("fake: access denied"),
        );
        h.click("schedule-toggle");
        h.click("autostart-toggle");
        h.click("save");
        assert_eq!(
            h.rt.state.status,
            Some(Status::error("fake: access denied"))
        );
        assert!(!h.scratch.config_path().exists());
        assert!(
            h.rt.state.edit_autostart,
            "the user's choice stays in the form"
        );
        assert!(h.rt.state.edit_schedule);
        assert_eq!(h.rt.state.autostart, AutostartStatus::Disabled);
        assert_eq!(h.platform.autostart_calls(), vec![true]);
    }

    #[test]
    fn blocked_startup_apps_keeps_autostart_off_and_explains_after_save() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light).with_approval_required());
        h.click("schedule-toggle");
        h.click("autostart-toggle");
        h.click("save");
        let status = h.rt.state.status.clone().expect("status");
        assert_eq!(
            status.kind,
            StatusKind::Info,
            "the save succeeded with a notice"
        );
        assert!(
            status.text.starts_with("Settings saved."),
            "{}",
            status.text
        );
        assert!(status.text.contains("Startup Apps"), "{}", status.text);
        assert!(
            !h.rt.state.edit_autostart,
            "the form follows what Windows actually stored"
        );
        assert_eq!(h.rt.state.autostart, AutostartStatus::RequiresApproval);
        match config::load_from(&h.scratch.config_path()) {
            LoadOutcome::Loaded(config) => {
                assert!(config.schedule_enabled);
                assert!(!config.autostart);
            }
            other => panic!("expected saved config, got {other:?}"),
        }
    }

    #[test]
    fn escape_does_not_change_settings_or_panic() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        h.click("schedule-toggle");
        h.key(Key::Escape);
        assert!(h.rt.state.edit_schedule, "unsaved draft is untouched");
        assert!(!h.scratch.config_path().exists());
    }

    #[test]
    fn pull_from_shared_copies_tray_changes_and_keeps_unsaved_draft_edits() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        h.rt.update(|s, _| s.edit_light = TimeOfDay::new(6, 0));
        h.rt.frame(0.0);

        // Tray turns the schedule on and the scheduler applies Dark.
        h.shared.set_schedule_enabled(true).unwrap();
        h.shared.apply_theme(Theme::Dark).unwrap();
        h.pull();

        assert!(
            h.rt.state.edit_schedule,
            "saved flag changed, so the draft checkbox follows"
        );
        assert_eq!(
            h.rt.state.edit_light,
            TimeOfDay::new(6, 0),
            "unsaved time edit survives"
        );
        assert_eq!(h.rt.state.theme, Some(Theme::Dark));
        assert_eq!(h.rt.state.status, None);
    }

    #[test]
    fn shared_errors_are_shown_and_cleared_when_resolved() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        h.shared.record_error("tray unavailable".to_owned());
        h.pull();
        assert_eq!(h.rt.state.status, Some(Status::error("tray unavailable")));

        h.shared.set_schedule_enabled(true).unwrap();
        h.pull();
        assert_eq!(
            h.rt.state.status, None,
            "the old error text disappears once the error clears"
        );
        assert!(h.rt.state.edit_schedule);
    }

    #[test]
    fn corrupt_config_warning_is_visible_until_the_first_save() {
        let scratch = Scratch::new();
        fs::write(scratch.config_path(), "not json at all").unwrap();
        let mut h = Harness::with_platform(FakePlatform::new(Theme::Light), scratch);
        assert!(h.rt.state.warning.is_some());
        assert!(
            h.rt.find("config-warning").is_some(),
            "warning banner is shown"
        );
        assert!(h.rt.state.status.is_none());

        h.click("schedule-toggle");
        h.click("save");
        assert!(h.rt.state.warning.is_none());
        assert!(
            h.rt.find("config-warning").is_none(),
            "banner disappears after saving"
        );
        assert_eq!(h.rt.state.status, Some(Status::success("Settings saved.")));
        assert!(matches!(
            config::load_from(&h.scratch.config_path()),
            LoadOutcome::Loaded(_)
        ));
    }

    #[test]
    fn every_snapshot_scene_renders() {
        let scratch = Scratch::new();
        let platform = Arc::new(FakePlatform::new(Theme::Light));
        let shared = Arc::new(Shared::for_test(platform, Some(scratch.config_path())));
        for (name, scene) in SCENES {
            let mut state = State::new(shared.clone(), None);
            scene(&mut state);
            let mut rt = Runtime::new(state, crate::view::view, WINDOW_SIZE, Env::new(false, 1.0));
            rt.frame(0.0);
            let expected = if name == &"about" {
                "about-back"
            } else {
                "save"
            };
            assert!(
                rt.find(expected).is_some(),
                "scene {name:?} did not render {expected:?}"
            );
        }
    }

    #[test]
    fn on_key_ignores_unrelated_keys() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        h.key(Key::Left);
        assert!(h.rt.state.status.is_none());
    }

    #[test]
    fn header_switch_toggles_the_real_theme_without_touching_the_draft() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        h.click("schedule-toggle");
        h.click("theme-toggle");
        assert_eq!(h.platform.applied(), vec![Theme::Dark]);
        assert_eq!(h.rt.state.theme, Some(Theme::Dark));
        assert_eq!(h.platform.theme(), Some(Theme::Dark));
        assert!(h.rt.state.edit_schedule, "draft edits are untouched");
        assert!(h.rt.state.status.is_none(), "no error text on success");
        assert!(!h.scratch.config_path().exists(), "nothing is saved");
        assert!(h.rt.find("theme-toggle").is_some(), "switch still rendered");

        h.click("theme-toggle");
        assert_eq!(h.platform.applied(), vec![Theme::Dark, Theme::Light]);
        assert_eq!(h.rt.state.theme, Some(Theme::Light));
        assert_eq!(h.platform.theme(), Some(Theme::Light));
    }

    #[test]
    fn header_switch_failure_shows_an_error_and_keeps_the_theme() {
        let mut h = Harness::new(
            FakePlatform::new(Theme::Light).with_apply_error("fake: registry access denied"),
        );
        h.click("theme-toggle");
        assert_eq!(
            h.rt.state.status,
            Some(Status::error("fake: registry access denied"))
        );
        assert_eq!(h.rt.state.theme, Some(Theme::Light));
        assert_eq!(h.platform.theme(), Some(Theme::Light));
    }

    #[test]
    fn about_button_reveals_the_about_page_and_back_returns() {
        let mut h = Harness::new(FakePlatform::new(Theme::Dark));
        h.click("about");
        assert!(h.rt.state.about_open);
        for key in [
            "about-version",
            "about-version-value",
            "about-link-author",
            "about-link-github",
            "about-back",
        ] {
            assert!(h.rt.find(key).is_some(), "about page is missing {key:?}");
        }
        assert!(
            h.rt.find("about-footer-author").is_none(),
            "the About footer has no attribution text"
        );
        let (back_x, _) = h.rt.find("about-back").expect("Back button");
        assert!(
            back_x < WINDOW_SIZE.0 / 2.0,
            "Back sits on the left side of the About page, center x = {back_x}"
        );
        assert!(h.rt.find("save").is_none(), "settings controls are hidden");
        assert!(h.rt.find("theme-toggle").is_none());

        h.click("about-back");
        assert!(!h.rt.state.about_open);
        assert!(h.rt.find("save").is_some());
        assert!(h.rt.find("about-back").is_none());
    }

    #[test]
    fn escape_leaves_the_about_page_before_closing_the_window() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        h.click("about");
        assert!(h.rt.state.about_open);
        h.key(Key::Escape);
        assert!(!h.rt.state.about_open, "Escape goes back to the settings");
        assert!(h.rt.find("save").is_some());
    }

    #[test]
    fn ctrl_s_is_ignored_on_the_about_page() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        h.click("schedule-toggle");
        h.click("about");
        h.key(Key::Command('s'));
        assert!(
            !h.scratch.config_path().exists(),
            "Ctrl+S must not save while the About page is open"
        );
        h.key(Key::Escape);
        h.key(Key::Command('s'));
        assert!(
            h.scratch.config_path().exists(),
            "Ctrl+S saves again on the settings page"
        );
    }

    #[test]
    fn about_links_open_the_author_profile_and_repository() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        h.click("about");

        h.click("about-link-author");
        assert_eq!(h.rt.take_url_requests(), vec![AUTHOR_URL.to_owned()]);

        h.click("about-link-github");
        assert_eq!(h.rt.take_url_requests(), vec![REPO_URL.to_owned()]);
    }

    #[test]
    fn quit_button_quits_the_app() {
        let mut h = Harness::new(FakePlatform::new(Theme::Light));
        assert_eq!(h.rt.shell_request, None);
        h.click("quit");
        assert_eq!(h.rt.shell_request, Some(Shell::Quit));
    }
}
