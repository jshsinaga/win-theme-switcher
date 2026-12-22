//! Windows Light/Dark mode: the per-user Personalize registry values plus the broadcast that
//! tells Explorer, the taskbar and running apps to re-read them.
//!
//! "Theme" here means the Windows light/dark mode only (Settings > Personalization > Colors >
//! Choose your mode), not the wallpaper or accent colour.

use std::fmt;

/// Which Windows mode is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Theme {
    Light,
    Dark,
}

impl Theme {
    pub const fn other(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }

    /// `AppsUseLightTheme`-style value: `1` for light, `0` for dark.
    pub const fn from_light(value: bool) -> Self {
        if value { Self::Light } else { Self::Dark }
    }

    pub const fn is_light(self) -> bool {
        matches!(self, Self::Light)
    }

    /// Title-case name for menus and status text.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

impl fmt::Display for Theme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// What [`apply`] managed to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    /// Whether the `WM_SETTINGCHANGE` broadcast reached its timeout instead of timing out. The
    /// registry values are written either way; a `false` here means some windows may refresh
    /// later (for example when Explorer is busy or hung).
    pub broadcast_ok: bool,
}

/// Outcome of a registry call that failed, with the Win32 error code for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeError {
    pub action: &'static str,
    pub code: u32,
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} failed (Win32 error {})", self.action, self.code)
    }
}

impl std::error::Error for ThemeError {}

/// Registry path under `HKEY_CURRENT_USER`.
pub const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
/// DWORD: `1` = light apps, `0` = dark apps. Read by [`current`].
pub const APPS_USE_LIGHT: &str = "AppsUseLightTheme";
/// DWORD: `1` = light taskbar/system, `0` = dark.
pub const SYSTEM_USES_LIGHT: &str = "SystemUsesLightTheme";
/// Payload advertised with `WM_SETTINGCHANGE` for colour/theme changes.
pub const SETTING_CHANGE_PAYLOAD: &str = "ImmersiveColorSet";

/// Longest [`apply`] waits for each broadcast target before giving up, in milliseconds.
const BROADCAST_TIMEOUT_MS: u32 = 5_000;

#[allow(unsafe_code)]
mod win {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, LPARAM};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, RRF_RT_REG_DWORD, RegCloseKey,
        RegGetValueW, RegOpenKeyExW, RegSetValueExW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };

    use super::{
        APPS_USE_LIGHT, Applied, BROADCAST_TIMEOUT_MS, PERSONALIZE_KEY, SETTING_CHANGE_PAYLOAD,
        SYSTEM_USES_LIGHT, Theme, ThemeError,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Closes a registry key even if an earlier step returned early.
    struct Key(HKEY);

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: `self.0` was opened by `RegOpenKeyExW` and is closed exactly once here.
            let status = unsafe { RegCloseKey(self.0) };
            if status != ERROR_SUCCESS {
                // Nothing useful can be done from a Drop; the caller still sees the primary error.
                crate::diag::log(&format!(
                    "warning: RegCloseKey failed (Win32 error {status})"
                ));
            }
        }
    }

    /// Reads `AppsUseLightTheme`; a missing value is treated as light, which is Windows' own
    /// default for a fresh profile.
    pub fn current() -> Result<Theme, ThemeError> {
        let subkey = wide(PERSONALIZE_KEY);
        let name = wide(APPS_USE_LIGHT);
        let mut value: u32 = 1;
        let mut size = std::mem::size_of::<u32>() as u32;
        // SAFETY: all pointers are valid for the call: NUL-terminated wide strings, a `u32`
        // buffer matching `size`, and a flag restricting the value type to REG_DWORD.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&mut value as *mut u32).cast::<c_void>(),
                &mut size,
            )
        };
        if status == ERROR_FILE_NOT_FOUND || status == ERROR_SUCCESS {
            return Ok(Theme::from_light(status == ERROR_SUCCESS && value != 0));
        }
        Err(ThemeError {
            action: "reading the current theme",
            code: status,
        })
    }

    /// Writes both Personalize values and broadcasts the change.
    pub fn apply(theme: Theme) -> Result<Applied, ThemeError> {
        let light: u32 = if theme.is_light() { 1 } else { 0 };
        let subkey = wide(PERSONALIZE_KEY);
        let mut raw: HKEY = null_mut();
        // SAFETY: `raw` is a valid out-pointer; the key is closed by `Key`'s Drop.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut raw,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(ThemeError {
                action: "opening the Personalize registry key",
                code: status,
            });
        }
        let key = Key(raw);

        for (value_name, value) in [(APPS_USE_LIGHT, light), (SYSTEM_USES_LIGHT, light)] {
            let name = wide(value_name);
            let bytes = value.to_ne_bytes();
            // SAFETY: `key.0` is open for writing; `name` is NUL-terminated; `bytes` lives for
            // the call and has the REG_DWORD size passed alongside it.
            let status = unsafe {
                RegSetValueExW(
                    key.0,
                    name.as_ptr(),
                    0,
                    REG_DWORD,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                )
            };
            if status != ERROR_SUCCESS {
                return Err(ThemeError {
                    action: "writing the Personalize registry value",
                    code: status,
                });
            }
        }

        let payload = wide(SETTING_CHANGE_PAYLOAD);
        let mut result: usize = 0;
        // SAFETY: HWND_BROADCAST with a NUL-terminated wide payload that outlives the call; the
        // timeout keeps a hung window from blocking the caller forever.
        let delivered = unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                payload.as_ptr() as LPARAM,
                SMTO_ABORTIFHUNG,
                BROADCAST_TIMEOUT_MS,
                &mut result,
            )
        };
        Ok(Applied {
            broadcast_ok: delivered != 0,
        })
    }
}

pub use win::{apply, current};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_toggles_and_maps_registry_values() {
        assert_eq!(Theme::Light.other(), Theme::Dark);
        assert_eq!(Theme::Dark.other(), Theme::Light);
        assert_eq!(Theme::from_light(true), Theme::Light);
        assert_eq!(Theme::from_light(false), Theme::Dark);
        assert!(Theme::Light.is_light());
        assert!(!Theme::Dark.is_light());
        assert_eq!(Theme::Light.to_string(), "Light");
        assert_eq!(Theme::Dark.to_string(), "Dark");
    }
}
