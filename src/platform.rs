//! The boundary between the app's logic and Windows itself.
//!
//! [`Platform`] collects every side effect that touches the operating system: reading and
//! writing the light/dark theme and reading and writing the start-with-Windows entry. The app
//! and its tests run against the trait, so tests use [`FakePlatform`] and never touch the real
//! registry or the real startup entry.

use crate::autostart;
use crate::diag;
use crate::theme::{self, Theme};

#[cfg(test)]
pub use fake::FakePlatform;

/// Registration state of the start-with-Windows entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutostartStatus {
    /// Registered and allowed to start at sign-in.
    Enabled,
    /// Not registered.
    Disabled,
    /// Registered, but switched off in Task Manager / Settings > Startup Apps.
    RequiresApproval,
    /// The platform has no start-with-Windows support.
    Unsupported,
}

impl AutostartStatus {
    pub fn is_enabled(self) -> bool {
        matches!(self, Self::Enabled)
    }

    /// Short description for status text in the settings window.
    pub const fn description(self) -> &'static str {
        match self {
            Self::Enabled => "On",
            Self::Disabled => "Off",
            Self::RequiresApproval => "Turned off in Windows Startup Apps",
            Self::Unsupported => "Not supported on this system",
        }
    }
}

/// OS side effects used by [`crate::shared::Shared`].
pub trait Platform: Send + Sync {
    /// Reads the currently active Windows light/dark mode.
    fn current_theme(&self) -> Result<Theme, String>;
    /// Switches Windows to `theme`. `Ok(())` means the registry values were written.
    fn apply_theme(&self, theme: Theme) -> Result<(), String>;
    /// Reads the start-with-Windows registration state.
    fn autostart_status(&self) -> AutostartStatus;
    /// Enables or disables start-with-Windows and returns the resulting state.
    fn set_autostart(&self, enabled: bool) -> Result<AutostartStatus, String>;
}

/// The real Windows implementation.
pub struct WindowsPlatform;

impl Platform for WindowsPlatform {
    fn current_theme(&self) -> Result<Theme, String> {
        theme::current().map_err(|err| format!("reading the current theme: {err}"))
    }

    fn apply_theme(&self, theme: Theme) -> Result<(), String> {
        let applied =
            theme::apply(theme).map_err(|err| format!("switching to {theme} theme: {err}"))?;
        if !applied.broadcast_ok {
            diag::log(
                "warning: theme written to the registry, but the settings-change broadcast timed out; some windows may refresh late",
            );
        }
        Ok(())
    }

    fn autostart_status(&self) -> AutostartStatus {
        autostart::status()
    }

    fn set_autostart(&self, enabled: bool) -> Result<AutostartStatus, String> {
        autostart::set_enabled(enabled)
    }
}

#[cfg(test)]
mod fake {
    use std::sync::Mutex;

    use super::{AutostartStatus, Platform, Theme};

    #[derive(Debug, Default)]
    struct Inner {
        theme: Option<Theme>,
        apply_error: Option<String>,
        autostart: Option<AutostartStatus>,
        autostart_error: Option<String>,
        approval_required: bool,
        autostart_calls: Vec<bool>,
        applied: Vec<Theme>,
    }

    /// In-memory [`Platform`] for tests: records every call and can be told to fail.
    #[derive(Debug)]
    pub struct FakePlatform {
        inner: Mutex<Inner>,
    }

    impl FakePlatform {
        /// A fake whose current Windows theme is `theme` and whose auto-start is off.
        pub fn new(theme: Theme) -> Self {
            Self {
                inner: Mutex::new(Inner {
                    theme: Some(theme),
                    autostart: Some(AutostartStatus::Disabled),
                    ..Inner::default()
                }),
            }
        }

        fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
            self.inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        }

        pub fn with_autostart(self, status: AutostartStatus) -> Self {
            self.lock().autostart = Some(status);
            self
        }

        /// Simulates an entry that Windows Startup Apps keeps turned off: enabling it reports
        /// `RequiresApproval` and leaves auto-start off.
        pub fn with_approval_required(self) -> Self {
            self.lock().approval_required = true;
            self
        }

        pub fn with_autostart_error(self, message: &str) -> Self {
            self.lock().autostart_error = Some(message.to_owned());
            self
        }

        pub fn with_apply_error(self, message: &str) -> Self {
            self.lock().apply_error = Some(message.to_owned());
            self
        }

        /// Makes reading the current theme fail.
        pub fn without_current_theme(self) -> Self {
            self.lock().theme = None;
            self
        }

        pub fn theme(&self) -> Option<Theme> {
            self.lock().theme
        }

        pub fn applied(&self) -> Vec<Theme> {
            self.lock().applied.clone()
        }

        pub fn autostart_calls(&self) -> Vec<bool> {
            self.lock().autostart_calls.clone()
        }
    }

    impl Platform for FakePlatform {
        fn current_theme(&self) -> Result<Theme, String> {
            self.lock()
                .theme
                .ok_or_else(|| "fake: theme unreadable".to_owned())
        }

        fn apply_theme(&self, theme: Theme) -> Result<(), String> {
            let mut inner = self.lock();
            inner.applied.push(theme);
            if let Some(message) = inner.apply_error.clone() {
                return Err(message);
            }
            inner.theme = Some(theme);
            Ok(())
        }

        fn autostart_status(&self) -> AutostartStatus {
            self.lock()
                .autostart
                .unwrap_or(AutostartStatus::Unsupported)
        }

        fn set_autostart(&self, enabled: bool) -> Result<AutostartStatus, String> {
            let mut inner = self.lock();
            inner.autostart_calls.push(enabled);
            if let Some(message) = inner.autostart_error.clone() {
                return Err(message);
            }
            let status = if enabled {
                if inner.approval_required {
                    AutostartStatus::RequiresApproval
                } else {
                    AutostartStatus::Enabled
                }
            } else {
                AutostartStatus::Disabled
            };
            inner.autostart = Some(status);
            Ok(status)
        }
    }
}
