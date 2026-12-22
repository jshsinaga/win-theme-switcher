//! Real-Windows checks.
//!
//! The read-only smoke test runs with `cargo test`. The round-trip tests briefly change the
//! signed-in user's own settings and are ignored by default; run them with:
//!
//! ```text
//! cargo test --test windows_integration -- --ignored --test-threads=1
//! ```
//!
//! Both round-trips restore the original state before returning.

#![cfg(windows)]

use std::process::Command;

use win_theme_switcher::platform::AutostartStatus;
use win_theme_switcher::theme::{self, Theme};
use win_theme_switcher::{APP_ID, autostart};

const PERSONALIZE_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

fn reg_query(key: &str, value: &str) -> Option<String> {
    let output = Command::new("reg")
        .args(["query", key, "/v", value])
        .output()
        .expect("run reg.exe");
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .find(|line| line.trim_start().starts_with(value))
        .map(str::to_owned)
}

fn reg_dword(key: &str, value: &str) -> Option<u32> {
    let line = reg_query(key, value)?;
    let token = line.split_whitespace().last()?;
    let hex = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))?;
    u32::from_str_radix(hex, 16).ok()
}

#[test]
fn windows_theme_and_autostart_can_be_read() {
    let current = theme::current().expect("read the Windows light/dark mode");
    assert!(matches!(current, Theme::Light | Theme::Dark));

    let status = autostart::status();
    assert_ne!(
        status,
        AutostartStatus::Unsupported,
        "Windows supports login items"
    );
    assert!(matches!(
        status,
        AutostartStatus::Enabled | AutostartStatus::Disabled | AutostartStatus::RequiresApproval
    ));
}

/// Restores the original theme even if an assertion fails.
struct RestoreTheme(Option<Theme>);

impl Drop for RestoreTheme {
    fn drop(&mut self) {
        let Some(original) = self.0.take() else {
            return;
        };
        if let Err(err) = theme::apply(original) {
            eprintln!("could not restore the original theme {original}: {err}");
        }
    }
}

#[test]
#[ignore = "temporarily switches the signed-in user's Windows theme; run with --ignored"]
fn theme_round_trip_switches_and_restores() {
    let original = theme::current().expect("read the original theme");
    let mut restore = RestoreTheme(Some(original));
    let other = original.other();
    let original_light = u32::from(original.is_light());
    let other_light = u32::from(other.is_light());

    let report = theme::apply(other).expect("apply the other theme");
    assert!(
        report.broadcast_ok,
        "the settings-change broadcast timed out"
    );
    assert_eq!(
        theme::current().expect("read back"),
        other,
        "AppsUseLightTheme did not change"
    );
    assert_eq!(
        reg_dword(PERSONALIZE_KEY, "AppsUseLightTheme"),
        Some(other_light),
        "AppsUseLightTheme registry value"
    );
    assert_eq!(
        reg_dword(PERSONALIZE_KEY, "SystemUsesLightTheme"),
        Some(other_light),
        "SystemUsesLightTheme registry value"
    );

    theme::apply(original).expect("restore the original theme");
    assert_eq!(theme::current().expect("read back"), original);
    assert_eq!(
        reg_dword(PERSONALIZE_KEY, "AppsUseLightTheme"),
        Some(original_light)
    );
    assert_eq!(
        reg_dword(PERSONALIZE_KEY, "SystemUsesLightTheme"),
        Some(original_light)
    );
    restore.0 = None;
}

/// Removes the test's startup entry if anything panics before cleanup.
struct RemoveStartupEntry;

impl Drop for RemoveStartupEntry {
    fn drop(&mut self) {
        if let Err(err) = autostart::set_enabled(false) {
            eprintln!("could not clean up the startup entry: {err}");
        }
    }
}

#[test]
#[ignore = "temporarily adds and removes the app's HKCU Run entry; run with --ignored"]
fn autostart_round_trip_registers_and_removes_run_entry() {
    let original = autostart::status();
    if original != AutostartStatus::Disabled {
        // An existing registration belongs to the user (or to a real installed copy). Rewriting
        // it from a test binary would repoint it at the test, so leave it alone.
        eprintln!("skipping: startup registration is already {original:?}; leaving it untouched");
        return;
    }
    let _cleanup = RemoveStartupEntry;

    let enabled = autostart::set_enabled(true).expect("enable start with Windows");
    assert_eq!(enabled, AutostartStatus::Enabled);
    assert_eq!(autostart::status(), AutostartStatus::Enabled);
    let command = reg_query(RUN_KEY, APP_ID).expect("HKCU Run value should exist after enabling");
    assert!(
        command.contains("windows_integration"),
        "Run command should point at this test binary: {command}"
    );
    assert!(
        command.contains("--hidden"),
        "Run command should start tray-only at sign-in: {command}"
    );

    let disabled = autostart::set_enabled(false).expect("disable start with Windows");
    assert_eq!(disabled, AutostartStatus::Disabled);
    assert_eq!(autostart::status(), AutostartStatus::Disabled);
    assert!(
        reg_query(RUN_KEY, APP_ID).is_none(),
        "HKCU Run value should be removed after disabling"
    );
}
