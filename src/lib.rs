//! Theme Switcher: a Windows 11 tray app for Light/Dark mode.
//!
//! Left-click the tray icon to toggle between Light and Dark. The right-click menu sets either
//! theme directly, toggles the daily schedule, opens the settings window, or quits. The settings
//! window configures the schedule times and start-with-Windows.
//!
//! Module map:
//! - [`theme`]: Windows registry values and the settings-change broadcast (real OS calls).
//! - [`autostart`]: start-with-Windows via Rune's login-item support.
//! - [`platform`]: the [`platform::Platform`] trait wrapping both, plus the test fake.
//! - [`schedule`]: pure time and boundary logic, no clock or OS access.
//! - [`config`]: JSON config load/save under `%APPDATA%\win-theme-switcher`.
//! - [`shared`]: state shared by the tray, the scheduler thread and the window.
//! - [`runner`]: the scheduler thread.
//! - [`tray`]: tray icon, menu, tooltip and event handling.
//! - [`app`] / [`view`]: settings-window state and Rune view.
//! - [`icons`]: sun and moon tray icons drawn in code.
//! - [`diag`]: append-only log file.

#![deny(unsafe_code)]

pub mod app;
pub mod autostart;
pub mod config;
pub mod diag;
pub mod icons;
pub mod platform;
pub mod runner;
pub mod schedule;
pub mod shared;
pub mod theme;
pub mod tray;
pub mod view;

#[cfg(test)]
mod test_support;

/// Reverse-DNS application id: names the Rune app, the single-instance pipe and the Windows
/// `Run` value used for start-with-Windows.
pub const APP_ID: &str = "com.wintheme.switcher";
/// Display name used for the window title and the tray tooltip.
pub const APP_NAME: &str = "Theme Switcher";
/// App version, taken from `Cargo.toml`; shown in the About page.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Author shown in the About page and footer.
pub const AUTHOR_NAME: &str = "Joshua Sianga";
/// Author's GitHub profile, opened by the "Made by" links.
pub const AUTHOR_URL: &str = "https://github.com/jshsinaga/";
/// Public source repository, opened by the About page's GitHub link.
pub const REPO_URL: &str = "https://github.com/jshsinaga/win-theme-switcher";

/// Launch argument that starts the app tray-only. The start-with-Windows entry passes it so
/// signing in never pops the settings window open.
pub const HIDDEN_ARG: &str = "--hidden";
/// Launch argument that forces the settings window open, even alongside [`HIDDEN_ARG`].
pub const OPEN_ARG: &str = "--open";

/// Whether a launch with process arguments `args` (without the program name) should start
/// tray-only. A normal launch opens the settings window; `--hidden` hides it; `--open` wins over
/// `--hidden`.
pub fn starts_hidden(args: &[String]) -> bool {
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    has(HIDDEN_ARG) && !has(OPEN_ARG)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn normal_launch_shows_the_window() {
        assert!(!starts_hidden(&[]));
        assert!(!starts_hidden(&args(&[OPEN_ARG])));
        assert!(!starts_hidden(&args(&["--scene", "dark"])));
    }

    #[test]
    fn hidden_launch_starts_tray_only_unless_open_is_passed() {
        assert!(starts_hidden(&args(&[HIDDEN_ARG])));
        assert!(starts_hidden(&args(&["--hidden", "--snap", "out.png"])));
        assert!(!starts_hidden(&args(&[HIDDEN_ARG, OPEN_ARG])));
        assert!(!starts_hidden(&args(&[OPEN_ARG, HIDDEN_ARG])));
    }
}
