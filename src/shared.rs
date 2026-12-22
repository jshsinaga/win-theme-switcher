//! State shared between the tray callbacks, the scheduler thread and the settings window.
//!
//! [`Shared`] owns the saved [`Config`], the last known Windows theme and the registration state
//! of start-with-Windows. Every mutation goes through a [`Platform`] call, so tests substitute a
//! [`FakePlatform`] and never touch the real registry or the real startup entry.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::NaiveDateTime;

use crate::config::{self, Config, LoadOutcome};
use crate::diag;
use crate::platform::{AutostartStatus, Platform};
use crate::schedule::{Scheduler, Tick};
use crate::theme::Theme;

/// A consistent copy of everything the tray and the settings window display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// Saved settings (the last successfully written config).
    pub config: Config,
    /// Last known Windows theme; `None` when it could not be read yet.
    pub theme: Option<Theme>,
    /// Last known start-with-Windows registration state (from Windows, not from the config).
    pub autostart: AutostartStatus,
    /// Most recent failure; cleared by the next successful action.
    pub error: Option<String>,
    /// Set when the config file on disk could not be read at startup; cleared by a successful
    /// save (which replaces the broken file). The broken file is never overwritten before that.
    pub config_warning: Option<String>,
}

/// Result of a successful settings save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveOutcome {
    /// What was actually stored (auto-start reflects Windows' real state).
    pub config: Config,
    /// Registration state after the save.
    pub autostart: AutostartStatus,
    /// Non-fatal remark, for example when Windows keeps start-with-Windows turned off.
    pub notice: Option<String>,
}

struct Inner {
    config: Config,
    theme: Option<Theme>,
    autostart: AutostartStatus,
    error: Option<String>,
    config_warning: Option<String>,
}

pub struct Shared {
    inner: Mutex<Inner>,
    platform: Arc<dyn Platform>,
    config_path: Option<PathBuf>,
    write_log: bool,
}

impl Shared {
    /// Production constructor: reads `%APPDATA%\win-theme-switcher\config.json`, the current
    /// Windows theme and the start-with-Windows state. Never writes anything.
    pub fn load(platform: Arc<dyn Platform>) -> Self {
        match config::config_path() {
            Ok(path) => {
                let loaded = config::load_from(&path);
                Self::from_loaded(platform, Some(path), loaded, true)
            }
            Err(err) => Self::from_loaded(
                platform,
                None,
                LoadOutcome::Invalid {
                    config: Config::default(),
                    message: format!("cannot locate the config folder: {err}"),
                },
                true,
            ),
        }
    }

    /// Test constructor: `path = Some(..)` reads and writes that file, `None` keeps settings in
    /// memory only (saving then fails with an explicit error). Never writes the log file.
    #[cfg(test)]
    pub fn for_test(platform: Arc<dyn Platform>, path: Option<PathBuf>) -> Self {
        let loaded = match &path {
            Some(path) => config::load_from(path),
            None => LoadOutcome::Missing,
        };
        Self::from_loaded(platform, path, loaded, false)
    }

    fn from_loaded(
        platform: Arc<dyn Platform>,
        config_path: Option<PathBuf>,
        loaded: LoadOutcome,
        write_log: bool,
    ) -> Self {
        let mut config_warning = None;
        let mut config = match loaded {
            LoadOutcome::Loaded(config) => config,
            LoadOutcome::Missing => Config::default(),
            LoadOutcome::Invalid { config, message } => {
                config_warning = Some(message);
                config
            }
        };
        // Windows' real registration state wins over the flag remembered in the file.
        let autostart = platform.autostart_status();
        config.autostart = autostart.is_enabled();
        let shared = Self {
            inner: Mutex::new(Inner {
                config,
                theme: None,
                autostart,
                error: None,
                config_warning,
            }),
            platform,
            config_path,
            write_log,
        };
        if let Some(warning) = shared.snapshot().config_warning {
            shared.log(&format!("warning: {warning}"));
        }
        shared.sync_theme_from_system(None);
        shared
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn log(&self, message: &str) {
        if self.write_log {
            diag::log(message);
        }
    }

    /// Records `message` as the current error, logs it and returns it for `Err(..)`.
    fn fail(&self, inner: &mut Inner, message: String) -> String {
        inner.error = Some(message.clone());
        self.log(&format!("error: {message}"));
        message
    }

    /// Records an error raised outside a platform call (for example the tray icon failing to
    /// be created), logs it and stores it as the current error.
    pub fn record_error(&self, message: String) {
        let mut inner = self.lock();
        self.fail(&mut inner, message);
    }

    pub fn snapshot(&self) -> Snapshot {
        let inner = self.lock();
        Snapshot {
            config: inner.config.clone(),
            theme: inner.theme,
            autostart: inner.autostart,
            error: inner.error.clone(),
            config_warning: inner.config_warning.clone(),
        }
    }

    /// Switches Windows to `theme` and remembers it as the current theme.
    pub fn apply_theme(&self, theme: Theme) -> Result<(), String> {
        let outcome = self.platform.apply_theme(theme);
        let mut inner = self.lock();
        match outcome {
            Ok(()) => {
                inner.theme = Some(theme);
                inner.error = None;
                drop(inner);
                self.log(&format!("theme switched to {theme}"));
                Ok(())
            }
            Err(err) => Err(self.fail(&mut inner, err)),
        }
    }

    /// Manual toggle (tray click): flips the theme Windows is actually showing and applies the
    /// opposite. The registry is read first so a stale cache (for example after changing the
    /// app mode in Windows Settings without a tray theme event) can never make a click a no-op;
    /// the cached theme is only a fallback when the registry cannot be read.
    pub fn toggle_theme(&self) -> Result<Theme, String> {
        let current = match self.platform.current_theme() {
            Ok(theme) => Some(theme),
            Err(err) => {
                let cached = self.lock().theme;
                let guess = match cached {
                    Some(theme) => format!("using the last known theme {theme}"),
                    None => "assuming the current theme is Light".to_owned(),
                };
                self.log(&format!("warning: {err}; {guess}"));
                cached
            }
        };
        let target = current.map_or(Theme::Dark, Theme::other);
        self.apply_theme(target)?;
        Ok(target)
    }

    /// Re-reads the Windows theme (for example when Windows reports a theme change made in
    /// Settings). `fallback` is used, with a log warning, when the registry cannot be read.
    /// Returns whether the remembered theme changed.
    pub fn sync_theme_from_system(&self, fallback: Option<Theme>) -> bool {
        let read = self.platform.current_theme();
        let mut inner = self.lock();
        match read {
            Ok(theme) => {
                let changed = inner.theme != Some(theme);
                inner.theme = Some(theme);
                changed
            }
            Err(err) => {
                self.log(&format!("warning: {err}"));
                match fallback {
                    Some(theme) => {
                        let changed = inner.theme != Some(theme);
                        inner.theme = Some(theme);
                        changed
                    }
                    None => {
                        let message =
                            format!("{err}; the current theme is unknown until the next change");
                        self.fail(&mut inner, message);
                        false
                    }
                }
            }
        }
    }

    /// Tray menu "Schedule" toggle: flips the saved schedule flag without touching anything else.
    pub fn set_schedule_enabled(&self, enabled: bool) -> Result<Config, String> {
        let mut config = self.lock().config.clone();
        if config.schedule_enabled == enabled {
            return Ok(config);
        }
        config.schedule_enabled = enabled;
        if let Err(err) = self.persist(&config) {
            let mut inner = self.lock();
            return Err(self.fail(&mut inner, err));
        }
        let mut inner = self.lock();
        inner.config = config.clone();
        inner.error = None;
        inner.config_warning = None;
        drop(inner);
        self.log(&format!(
            "schedule turned {}",
            if enabled { "on" } else { "off" }
        ));
        Ok(config)
    }

    /// Settings window "Save": validates, applies an auto-start change when needed, then writes
    /// the config file. Nothing is written when validation or the auto-start change fails.
    ///
    /// If the config file cannot be written after Windows already accepted the auto-start
    /// change, the registration state is kept in sync with reality and the error is returned.
    pub fn save(&self, desired: &Config) -> Result<SaveOutcome, String> {
        if let Err(problem) = desired.validate() {
            let message = format!("cannot save settings: {problem}");
            let mut inner = self.lock();
            return Err(self.fail(&mut inner, message));
        }
        let (current_status, mut config) = {
            let inner = self.lock();
            (inner.autostart, desired.clone())
        };
        let want = config.autostart;
        let mut status = current_status;
        // An enabled entry is rewritten on every save so the Run command always points at the
        // executable's current path (the exe may have been moved since the entry was created).
        // Disabling only writes to the registry when an entry currently exists.
        if want || current_status.is_enabled() {
            match self.platform.set_autostart(want) {
                Ok(next) => status = next,
                Err(err) => {
                    let actual = self.platform.autostart_status();
                    let mut inner = self.lock();
                    inner.autostart = actual;
                    return Err(self.fail(&mut inner, err));
                }
            }
        }
        config.autostart = status.is_enabled();
        let notice = if want && !config.autostart {
            Some(match status {
                AutostartStatus::RequiresApproval => "Start with Windows is registered, but Windows has it turned off in Startup Apps. Turn it on there to use it.".to_owned(),
                other => format!("Start with Windows is not active ({})", other.description()),
            })
        } else {
            None
        };
        if let Err(err) = self.persist(&config) {
            let mut inner = self.lock();
            inner.autostart = status;
            return Err(self.fail(&mut inner, err));
        }
        {
            let mut inner = self.lock();
            inner.config = config.clone();
            inner.autostart = status;
            inner.error = None;
            inner.config_warning = None;
        }
        self.log(&format!(
            "settings saved: schedule {}, light {}, dark {}, autostart {}",
            if config.schedule_enabled { "on" } else { "off" },
            config.light_at,
            config.dark_at,
            config.autostart
        ));
        Ok(SaveOutcome {
            config,
            autostart: status,
            notice,
        })
    }

    fn persist(&self, config: &Config) -> Result<(), String> {
        let Some(path) = &self.config_path else {
            return Err("cannot save settings: the config file location is unavailable".to_owned());
        };
        config::save_to(path, config)
    }

    /// One scheduler check at local wall-clock time `now`. Applies the theme when the schedule
    /// says so and returns it; `None` when nothing was due or the apply failed (the failure is
    /// recorded as the current error).
    pub fn schedule_tick(&self, scheduler: &mut Scheduler, now: NaiveDateTime) -> Option<Theme> {
        let (enabled, times) = {
            let inner = self.lock();
            (inner.config.schedule_enabled, inner.config.times())
        };
        match scheduler.tick(now, enabled, times) {
            Tick::Apply(theme) => match self.apply_theme(theme) {
                Ok(()) => Some(theme),
                Err(_) => None,
            },
            Tick::Idle => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use chrono::NaiveDate;

    use crate::platform::FakePlatform;
    use crate::schedule::{Scheduler, TimeOfDay};
    use crate::test_support::Scratch;

    fn hm(hour: u8, minute: u8) -> TimeOfDay {
        TimeOfDay::new(hour, minute)
    }

    fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    fn shared_with(platform: FakePlatform, scratch: &Scratch) -> (Shared, Arc<FakePlatform>) {
        let platform = Arc::new(platform);
        let shared = Shared::for_test(platform.clone(), Some(scratch.config_path()));
        (shared, platform)
    }

    fn scheduled() -> Config {
        Config {
            schedule_enabled: true,
            light_at: hm(7, 0),
            dark_at: hm(19, 0),
            autostart: false,
        }
    }

    #[test]
    fn load_reads_defaults_and_windows_state_without_writing() {
        let scratch = Scratch::new();
        let (shared, _) = shared_with(
            FakePlatform::new(Theme::Dark).with_autostart(AutostartStatus::Enabled),
            &scratch,
        );
        let snap = shared.snapshot();
        assert_eq!(snap.theme, Some(Theme::Dark));
        assert_eq!(snap.autostart, AutostartStatus::Enabled);
        assert_eq!(
            snap.config,
            Config {
                autostart: true,
                ..Config::default()
            }
        );
        assert!(snap.error.is_none(), "{:?}", snap.error);
        assert!(snap.config_warning.is_none());
        assert!(
            !scratch.config_path().exists(),
            "loading must not create the config file"
        );
    }

    #[test]
    fn load_reads_a_valid_config() {
        let scratch = Scratch::new();
        let saved = scheduled();
        config::save_to(&scratch.config_path(), &saved).unwrap();
        let (shared, _) = shared_with(FakePlatform::new(Theme::Light), &scratch);
        let snap = shared.snapshot();
        assert_eq!(snap.config, saved);
        assert!(snap.config_warning.is_none());
    }

    #[test]
    fn windows_autostart_state_wins_over_the_flag_in_the_file() {
        let scratch = Scratch::new();
        let saved = Config {
            autostart: true,
            ..scheduled()
        };
        config::save_to(&scratch.config_path(), &saved).unwrap();
        let (shared, _) = shared_with(FakePlatform::new(Theme::Light), &scratch);
        let snap = shared.snapshot();
        assert_eq!(snap.autostart, AutostartStatus::Disabled);
        assert!(
            !snap.config.autostart,
            "the real Windows state wins over the stale file flag"
        );
        assert_eq!(
            config::load_from(&scratch.config_path()),
            LoadOutcome::Loaded(saved),
            "loading must not rewrite the file"
        );
    }

    #[test]
    fn corrupt_config_warns_stays_untouched_and_a_save_replaces_it() {
        let scratch = Scratch::new();
        let path = scratch.config_path();
        fs::write(&path, "{ not json").unwrap();
        let (shared, _) = shared_with(FakePlatform::new(Theme::Light), &scratch);
        let snap = shared.snapshot();
        let warning = snap.config_warning.expect("warning expected");
        assert!(warning.contains("not valid config JSON"), "{warning}");
        assert_eq!(snap.config, Config::default());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ not json");

        let wanted = Config {
            schedule_enabled: true,
            light_at: hm(6, 30),
            dark_at: hm(20, 15),
            autostart: false,
        };
        let outcome = shared.save(&wanted).expect("save");
        assert_eq!(outcome.config, wanted);
        let snap = shared.snapshot();
        assert!(
            snap.config_warning.is_none(),
            "a successful save resolves the warning"
        );
        assert_eq!(config::load_from(&path), LoadOutcome::Loaded(wanted));
    }

    #[test]
    fn unreadable_theme_is_reported_and_cleared_by_a_successful_apply() {
        let scratch = Scratch::new();
        let (shared, _) = shared_with(
            FakePlatform::new(Theme::Light).without_current_theme(),
            &scratch,
        );
        let snap = shared.snapshot();
        assert_eq!(snap.theme, None);
        let error = snap.error.expect("startup error expected");
        assert!(error.contains("fake: theme unreadable"), "{error}");

        assert_eq!(shared.apply_theme(Theme::Dark), Ok(()));
        let snap = shared.snapshot();
        assert_eq!(snap.theme, Some(Theme::Dark));
        assert!(
            snap.error.is_none(),
            "successful action clears the old error"
        );
    }

    #[test]
    fn toggle_flips_the_current_theme() {
        let scratch = Scratch::new();
        let (shared, platform) = shared_with(FakePlatform::new(Theme::Light), &scratch);
        assert_eq!(shared.toggle_theme(), Ok(Theme::Dark));
        assert_eq!(shared.toggle_theme(), Ok(Theme::Light));
        assert_eq!(platform.applied(), vec![Theme::Dark, Theme::Light]);
        assert_eq!(platform.theme(), Some(Theme::Light));
        assert_eq!(shared.snapshot().theme, Some(Theme::Light));
        assert!(shared.snapshot().error.is_none());
    }

    #[test]
    fn toggle_reads_windows_first_so_a_stale_cache_still_flips() {
        let scratch = Scratch::new();
        let (shared, platform) = shared_with(FakePlatform::new(Theme::Dark), &scratch);
        // Windows changes behind the app's back, without a tray theme event reaching us.
        platform.apply_theme(Theme::Light).unwrap();
        assert_eq!(shared.snapshot().theme, Some(Theme::Dark), "cache is stale");

        assert_eq!(
            shared.toggle_theme(),
            Ok(Theme::Dark),
            "flips what Windows really shows"
        );
        assert_eq!(platform.theme(), Some(Theme::Dark));
        assert_eq!(platform.applied(), vec![Theme::Light, Theme::Dark]);
    }

    #[test]
    fn toggle_with_unknown_theme_reads_windows_then_falls_back_to_dark() {
        let scratch = Scratch::new();
        let (shared, platform) = shared_with(
            FakePlatform::new(Theme::Dark).without_current_theme(),
            &scratch,
        );
        assert_eq!(shared.toggle_theme(), Ok(Theme::Dark));
        assert_eq!(platform.applied(), vec![Theme::Dark]);

        // Still unreadable: Windows is assumed to be light, so the toggle would be Dark.
        let (shared, platform) = shared_with(
            FakePlatform::new(Theme::Light).without_current_theme(),
            &scratch,
        );
        assert_eq!(shared.toggle_theme(), Ok(Theme::Dark));
        assert_eq!(platform.applied(), vec![Theme::Dark]);
    }

    #[test]
    fn failed_apply_records_the_error_and_keeps_the_previous_theme() {
        let scratch = Scratch::new();
        let (shared, _) = shared_with(
            FakePlatform::new(Theme::Light).with_apply_error("fake: registry access denied"),
            &scratch,
        );
        let err = shared.apply_theme(Theme::Dark).unwrap_err();
        assert_eq!(err, "fake: registry access denied");
        let snap = shared.snapshot();
        assert_eq!(snap.theme, Some(Theme::Light));
        assert_eq!(snap.error.as_deref(), Some("fake: registry access denied"));
    }

    #[test]
    fn sync_theme_from_system_follows_the_registry_and_uses_the_fallback_when_unreadable() {
        let scratch = Scratch::new();
        let (shared, platform) = shared_with(FakePlatform::new(Theme::Light), &scratch);
        assert!(!shared.sync_theme_from_system(None), "nothing changed yet");

        // Someone switched Windows to Dark from Settings.
        platform.apply_theme(Theme::Dark).unwrap();
        assert!(shared.sync_theme_from_system(Some(Theme::Light)));
        assert_eq!(shared.snapshot().theme, Some(Theme::Dark));
        assert_eq!(
            platform.applied(),
            vec![Theme::Dark],
            "sync only reads, never applies"
        );

        // Registry unreadable: the tray event's hint is used instead.
        let (shared, _) = shared_with(
            FakePlatform::new(Theme::Dark).without_current_theme(),
            &scratch,
        );
        assert!(shared.sync_theme_from_system(Some(Theme::Light)));
        assert_eq!(shared.snapshot().theme, Some(Theme::Light));
    }

    #[test]
    fn scheduler_applies_at_startup_and_on_boundaries_only_when_enabled() {
        let scratch = Scratch::new();
        config::save_to(&scratch.config_path(), &scheduled()).unwrap();
        let (shared, platform) = shared_with(FakePlatform::new(Theme::Dark), &scratch);
        let mut scheduler = Scheduler::new();

        assert_eq!(
            shared.schedule_tick(&mut scheduler, at(21, 12, 0)),
            Some(Theme::Light)
        );
        assert_eq!(shared.schedule_tick(&mut scheduler, at(21, 12, 5)), None);
        assert_eq!(
            shared.schedule_tick(&mut scheduler, at(21, 19, 0)),
            Some(Theme::Dark)
        );
        assert_eq!(platform.applied(), vec![Theme::Light, Theme::Dark]);

        // Schedule off: the tick never applies anything.
        let scratch = Scratch::new();
        let (shared, platform) = shared_with(FakePlatform::new(Theme::Light), &scratch);
        let mut scheduler = Scheduler::new();
        assert_eq!(shared.schedule_tick(&mut scheduler, at(21, 19, 0)), None);
        assert!(platform.applied().is_empty());
    }

    #[test]
    fn manual_toggle_holds_until_the_next_scheduled_boundary() {
        let scratch = Scratch::new();
        config::save_to(&scratch.config_path(), &scheduled()).unwrap();
        let (shared, platform) = shared_with(FakePlatform::new(Theme::Dark), &scratch);
        let mut scheduler = Scheduler::new();

        assert_eq!(
            shared.schedule_tick(&mut scheduler, at(21, 12, 0)),
            Some(Theme::Light)
        );
        assert_eq!(shared.toggle_theme(), Ok(Theme::Dark));
        assert_eq!(
            shared.schedule_tick(&mut scheduler, at(21, 12, 1)),
            None,
            "override is not undone"
        );
        assert_eq!(shared.snapshot().theme, Some(Theme::Dark));

        assert_eq!(
            shared.schedule_tick(&mut scheduler, at(21, 19, 0)),
            Some(Theme::Dark)
        );
        assert_eq!(
            shared.schedule_tick(&mut scheduler, at(22, 7, 0)),
            Some(Theme::Light)
        );
        assert_eq!(
            platform.applied(),
            vec![Theme::Light, Theme::Dark, Theme::Dark, Theme::Light]
        );
    }

    #[test]
    fn enabling_the_schedule_later_applies_the_expected_theme() {
        let scratch = Scratch::new();
        let (shared, platform) = shared_with(FakePlatform::new(Theme::Dark), &scratch);
        let mut scheduler = Scheduler::new();
        assert_eq!(
            shared.schedule_tick(&mut scheduler, at(21, 20, 0)),
            None,
            "off: nothing happens"
        );
        assert!(platform.applied().is_empty());

        shared.set_schedule_enabled(true).expect("enable schedule");
        assert_eq!(
            shared.schedule_tick(&mut scheduler, at(21, 20, 0)),
            Some(Theme::Dark),
            "fresh baseline applies expected theme"
        );
        assert_eq!(shared.schedule_tick(&mut scheduler, at(21, 20, 1)), None);
    }

    #[test]
    fn save_writes_the_file_and_enables_autostart() {
        let scratch = Scratch::new();
        let (shared, platform) = shared_with(FakePlatform::new(Theme::Light), &scratch);
        let desired = Config {
            autostart: true,
            ..scheduled()
        };
        let outcome = shared.save(&desired).expect("save");
        assert_eq!(outcome.config, desired);
        assert_eq!(outcome.autostart, AutostartStatus::Enabled);
        assert!(outcome.notice.is_none());
        assert_eq!(platform.autostart_calls(), vec![true]);
        assert_eq!(
            config::load_from(&scratch.config_path()),
            LoadOutcome::Loaded(desired.clone())
        );

        let snap = shared.snapshot();
        assert_eq!(snap.config, desired);
        assert_eq!(snap.autostart, AutostartStatus::Enabled);
        assert!(snap.error.is_none());
    }

    #[test]
    fn save_keeps_autostart_aligned_with_windows() {
        // Off and still not wanted: no registry write.
        let scratch = Scratch::new();
        let (shared, platform) = shared_with(FakePlatform::new(Theme::Light), &scratch);
        let desired = Config {
            autostart: false,
            ..scheduled()
        };
        shared.save(&desired).expect("save");
        assert!(platform.autostart_calls().is_empty());

        // Enabled and still wanted: rewritten so the Run command tracks the exe's current path.
        let scratch = Scratch::new();
        let (shared, platform) = shared_with(
            FakePlatform::new(Theme::Light).with_autostart(AutostartStatus::Enabled),
            &scratch,
        );
        let desired = Config {
            autostart: true,
            ..scheduled()
        };
        let outcome = shared.save(&desired).expect("save");
        assert_eq!(outcome.autostart, AutostartStatus::Enabled);
        assert_eq!(platform.autostart_calls(), vec![true]);
    }

    #[test]
    fn save_disables_autostart_when_unticked() {
        let scratch = Scratch::new();
        let (shared, platform) = shared_with(
            FakePlatform::new(Theme::Light).with_autostart(AutostartStatus::Enabled),
            &scratch,
        );
        let outcome = shared.save(&Config::default()).expect("save");
        assert_eq!(outcome.autostart, AutostartStatus::Disabled);
        assert_eq!(platform.autostart_calls(), vec![false]);
        assert!(!outcome.config.autostart);
    }

    #[test]
    fn blocked_startup_apps_stores_autostart_off_with_a_notice() {
        let scratch = Scratch::new();
        let (shared, platform) = shared_with(
            FakePlatform::new(Theme::Light).with_approval_required(),
            &scratch,
        );
        let desired = Config {
            autostart: true,
            ..scheduled()
        };
        let outcome = shared.save(&desired).expect("save");
        assert_eq!(outcome.autostart, AutostartStatus::RequiresApproval);
        assert!(
            !outcome.config.autostart,
            "Windows kept it off, so the stored setting is off"
        );
        let notice = outcome.notice.expect("notice expected");
        assert!(notice.contains("Startup Apps"), "{notice}");
        assert_eq!(platform.autostart_calls(), vec![true]);
        let snap = shared.snapshot();
        assert_eq!(snap.autostart, AutostartStatus::RequiresApproval);
        assert!(!snap.config.autostart);
        assert!(
            snap.config.schedule_enabled,
            "the rest of the settings are still saved"
        );
        assert!(snap.error.is_none());
        assert_eq!(
            config::load_from(&scratch.config_path()),
            LoadOutcome::Loaded(outcome.config)
        );
    }

    #[test]
    fn autostart_failure_aborts_the_save_and_leaves_the_file_untouched() {
        let scratch = Scratch::new();
        let (shared, platform) = shared_with(
            FakePlatform::new(Theme::Light).with_autostart_error("fake: access denied"),
            &scratch,
        );
        let desired = Config {
            autostart: true,
            ..scheduled()
        };
        let err = shared.save(&desired).unwrap_err();
        assert_eq!(err, "fake: access denied");
        assert_eq!(platform.autostart_calls(), vec![true]);
        assert!(
            !scratch.config_path().exists(),
            "nothing may be written when autostart fails"
        );
        let snap = shared.snapshot();
        assert_eq!(
            snap.config,
            Config::default(),
            "saved settings stay unchanged"
        );
        assert_eq!(snap.autostart, AutostartStatus::Disabled);
        assert_eq!(snap.error.as_deref(), Some("fake: access denied"));
    }

    #[test]
    fn invalid_times_fail_before_any_side_effect() {
        let scratch = Scratch::new();
        let (shared, platform) = shared_with(FakePlatform::new(Theme::Light), &scratch);
        let desired = Config {
            schedule_enabled: true,
            light_at: hm(8, 0),
            dark_at: hm(8, 0),
            autostart: true,
        };
        let err = shared.save(&desired).unwrap_err();
        assert!(err.contains("must differ"), "{err}");
        assert!(
            platform.autostart_calls().is_empty(),
            "autostart must not be touched"
        );
        assert!(!scratch.config_path().exists());
        assert_eq!(shared.snapshot().config, Config::default());
        assert!(shared.snapshot().error.unwrap().contains("must differ"));
    }

    #[test]
    fn save_without_a_config_path_reports_an_error() {
        let platform = Arc::new(FakePlatform::new(Theme::Light));
        let shared = Shared::for_test(platform, None);
        let err = shared.save(&scheduled()).unwrap_err();
        assert!(err.contains("location is unavailable"), "{err}");
        assert_eq!(shared.snapshot().config, Config::default());
        assert_eq!(shared.snapshot().error.as_deref(), Some(err.as_str()));
    }

    #[test]
    fn tray_schedule_toggle_persists_and_reports_failures() {
        let scratch = Scratch::new();
        let (shared, _) = shared_with(FakePlatform::new(Theme::Light), &scratch);
        let config = shared.set_schedule_enabled(true).expect("enable");
        assert!(config.schedule_enabled);
        assert_eq!(
            config::load_from(&scratch.config_path()),
            LoadOutcome::Loaded(config.clone())
        );
        assert_eq!(
            shared.set_schedule_enabled(true),
            Ok(config),
            "already on: no-op"
        );

        let platform = Arc::new(FakePlatform::new(Theme::Light));
        let memory = Shared::for_test(platform, None);
        let err = memory.set_schedule_enabled(true).unwrap_err();
        assert!(err.contains("location is unavailable"), "{err}");
        assert!(
            !memory.snapshot().config.schedule_enabled,
            "failed save leaves settings unchanged"
        );
        assert!(memory.snapshot().error.is_some());
    }
}
