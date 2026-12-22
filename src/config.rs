//! Saved settings in `%APPDATA%\win-theme-switcher\config.json`.
//!
//! Loading never overwrites a broken file: a corrupt config falls back to defaults with a
//! warning, and the file is only replaced when the user saves from the settings window.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::schedule::TimeOfDay;

pub const APP_DIR: &str = "win-theme-switcher";
pub const CONFIG_FILE: &str = "config.json";

pub const DEFAULT_LIGHT_AT: TimeOfDay = TimeOfDay::new(7, 0);
pub const DEFAULT_DARK_AT: TimeOfDay = TimeOfDay::new(19, 0);

/// Everything the app persists. Field names are the JSON keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Follow the daily schedule. Off by default so a fresh install never changes the theme
    /// before the user asks it to.
    pub schedule_enabled: bool,
    pub light_at: TimeOfDay,
    pub dark_at: TimeOfDay,
    /// Start with Windows. Off until the user opts in from the settings window.
    pub autostart: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schedule_enabled: false,
            light_at: DEFAULT_LIGHT_AT,
            dark_at: DEFAULT_DARK_AT,
            autostart: false,
        }
    }
}

impl Config {
    pub fn times(&self) -> crate::schedule::ScheduleTimes {
        crate::schedule::ScheduleTimes::new(self.light_at, self.dark_at)
    }

    /// Rejects settings the schedule cannot honour: equal switch times would never switch.
    pub fn validate(&self) -> Result<(), String> {
        if self.light_at == self.dark_at {
            return Err(format!(
                "light and dark times are both {}, they must differ",
                self.light_at
            ));
        }
        Ok(())
    }
}

/// Result of reading the config file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    /// A valid config was read.
    Loaded(Config),
    /// No config file yet: first run, use defaults silently.
    Missing,
    /// The file exists but could not be used. `config` holds defaults; `message` explains why.
    Invalid { config: Config, message: String },
}

/// `%APPDATA%\win-theme-switcher`; an error when `APPDATA` is not set.
pub fn data_dir() -> Result<PathBuf, String> {
    let appdata = std::env::var_os("APPDATA").ok_or_else(|| "APPDATA is not set".to_owned())?;
    if appdata.is_empty() {
        return Err("APPDATA is empty".to_owned());
    }
    Ok(PathBuf::from(appdata).join(APP_DIR))
}

/// `%APPDATA%\win-theme-switcher\config.json`.
pub fn config_path() -> Result<PathBuf, String> {
    Ok(data_dir()?.join(CONFIG_FILE))
}

/// Reads `path`. Never writes or repairs the file.
pub fn load_from(path: &Path) -> LoadOutcome {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return LoadOutcome::Missing,
        Err(err) => {
            return LoadOutcome::Invalid {
                config: Config::default(),
                message: format!("cannot read {}: {err}", path.display()),
            };
        }
    };
    match serde_json::from_str::<Config>(&text) {
        Ok(config) => match config.validate() {
            Ok(()) => LoadOutcome::Loaded(config),
            Err(problem) => LoadOutcome::Invalid {
                config: Config::default(),
                message: format!("{} is invalid ({problem}); using defaults", path.display()),
            },
        },
        Err(err) => LoadOutcome::Invalid {
            config: Config::default(),
            message: format!(
                "{} is not valid config JSON ({err}); using defaults",
                path.display()
            ),
        },
    }
}

/// Writes `config` to `path` atomically (temp file in the same folder, then rename), creating
/// parent folders as needed.
pub fn save_to(path: &Path, config: &Config) -> Result<(), String> {
    config.validate()?;
    let dir = path
        .parent()
        .ok_or_else(|| format!("config path {} has no parent folder", path.display()))?;
    fs::create_dir_all(dir).map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
    let mut json = serde_json::to_string_pretty(config)
        .map_err(|err| format!("cannot serialize settings: {err}"))?;
    json.push('\n');
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|err| format!("cannot write {}: {err}", tmp.display()))?;
    if let Err(err) = fs::rename(&tmp, path) {
        return Err(match fs::remove_file(&tmp) {
            Ok(()) => format!("cannot replace {}: {err}", path.display()),
            Err(cleanup) => format!(
                "cannot replace {}: {err}; temporary file {} could not be removed: {cleanup}",
                path.display(),
                tmp.display()
            ),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Scratch;

    fn nested(scratch: &Scratch) -> PathBuf {
        scratch.nested_config_path()
    }

    #[test]
    fn defaults_are_safe_for_a_fresh_install() {
        let config = Config::default();
        assert!(!config.schedule_enabled);
        assert!(!config.autostart);
        assert_eq!(config.light_at, TimeOfDay::new(7, 0));
        assert_eq!(config.dark_at, TimeOfDay::new(19, 0));
        assert!(config.validate().is_ok());
    }

    #[test]
    fn missing_file_reports_missing() {
        let scratch = Scratch::new();
        assert_eq!(load_from(&nested(&scratch)), LoadOutcome::Missing);
    }

    #[test]
    fn save_then_load_round_trips_and_creates_folders() {
        let scratch = Scratch::new();
        let path = nested(&scratch);
        let config = Config {
            schedule_enabled: true,
            light_at: TimeOfDay::new(6, 30),
            dark_at: TimeOfDay::new(21, 45),
            autostart: true,
        };
        save_to(&path, &config).expect("save");
        assert_eq!(load_from(&path), LoadOutcome::Loaded(config));
        assert!(
            !path.with_extension("json.tmp").exists(),
            "temp file must be renamed away"
        );
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("\"light_at\": \"06:30\""),
            "times are stored as HH:MM: {text}"
        );
        assert!(text.ends_with('\n'));
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let scratch = Scratch::new();
        let path = nested(&scratch);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"schedule_enabled": true, "dark_at": "20:15"}"#).unwrap();
        assert_eq!(
            load_from(&path),
            LoadOutcome::Loaded(Config {
                schedule_enabled: true,
                light_at: DEFAULT_LIGHT_AT,
                dark_at: TimeOfDay::new(20, 15),
                autostart: false,
            })
        );
    }

    #[test]
    fn corrupt_json_falls_back_to_defaults_and_does_not_touch_the_file() {
        let scratch = Scratch::new();
        let path = nested(&scratch);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = "{ not json";
        fs::write(&path, original).unwrap();
        match load_from(&path) {
            LoadOutcome::Invalid { config, message } => {
                assert_eq!(config, Config::default());
                assert!(message.contains("not valid config JSON"), "{message}");
            }
            other => panic!("expected Invalid, got {other:?}"),
        }
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original,
            "broken file stays untouched"
        );
    }

    #[test]
    fn invalid_time_string_is_reported_as_invalid() {
        let scratch = Scratch::new();
        let path = nested(&scratch);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"light_at": "25:00"}"#).unwrap();
        match load_from(&path) {
            LoadOutcome::Invalid { config, message } => {
                assert_eq!(config, Config::default());
                assert!(message.contains("not valid config JSON"), "{message}");
            }
            other => panic!("expected Invalid, got {other:?}"),
        }
    }

    #[test]
    fn equal_switch_times_are_invalid_for_load_and_save() {
        let scratch = Scratch::new();
        let path = nested(&scratch);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"light_at": "08:00", "dark_at": "08:00"}"#).unwrap();
        match load_from(&path) {
            LoadOutcome::Invalid { config, message } => {
                assert_eq!(config, Config::default());
                assert!(message.contains("must differ"), "{message}");
            }
            other => panic!("expected Invalid, got {other:?}"),
        }
        let bad = Config {
            light_at: TimeOfDay::new(8, 0),
            dark_at: TimeOfDay::new(8, 0),
            ..Config::default()
        };
        let err = save_to(&path, &bad).unwrap_err();
        assert!(err.contains("must differ"), "{err}");
        match load_from(&path) {
            LoadOutcome::Invalid { message, .. } => {
                assert!(message.contains("must differ"), "{message}")
            }
            other => panic!("rejected save must leave the existing file untouched, got {other:?}"),
        }
    }
}
