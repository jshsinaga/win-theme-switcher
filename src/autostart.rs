//! Start-with-Windows through Rune's login-item support.
//!
//! On Windows that is the per-user `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value
//! named after [`APP_ID`], so no administrator rights are needed. Rune also checks
//! `StartupApproved\Run`, so an entry disabled in Task Manager reports `RequiresApproval`.

use rune::LoginItemStatus;
use rune::login_item::{LoginItemOptions, set_enabled_with, status_with};

use crate::platform::AutostartStatus;
use crate::{APP_ID, HIDDEN_ARG};

fn options() -> LoginItemOptions {
    LoginItemOptions::new()
        .app_id(APP_ID)
        .display_name("Theme Switcher")
        // Sign-in must stay tray-only; a normal launch (double-click) opens the window.
        .arg(HIDDEN_ARG)
}

/// Current registration state, read from Windows.
pub fn status() -> AutostartStatus {
    map(status_with(&options()))
}

/// Enables or disables the startup entry and returns the resulting state.
pub fn set_enabled(enabled: bool) -> Result<AutostartStatus, String> {
    set_enabled_with(enabled, &options())
        .map(map)
        .map_err(|err| {
            let verb = if enabled { "enable" } else { "disable" };
            format!("could not {verb} start with Windows: {err}")
        })
}

fn map(status: LoginItemStatus) -> AutostartStatus {
    match status {
        LoginItemStatus::Enabled => AutostartStatus::Enabled,
        LoginItemStatus::Disabled | LoginItemStatus::NotFound => AutostartStatus::Disabled,
        LoginItemStatus::RequiresApproval => AutostartStatus::RequiresApproval,
        LoginItemStatus::Unsupported => AutostartStatus::Unsupported,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The start-with-Windows entry must launch tray-only: no window at sign-in.
    #[test]
    fn startup_entry_launches_tray_only() {
        let options = options();
        assert_eq!(options.app_id.as_deref(), Some(APP_ID));
        assert_eq!(options.args, vec![HIDDEN_ARG.to_owned()]);
    }
}
