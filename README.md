# Theme Switcher

A small Windows 10/11 (64-bit) tray app that switches Windows between Light and Dark mode, follows
a daily schedule, and can start with Windows. The settings window is built with
[Rune](https://github.com/anomalyco/rune), a native GPU-rendered Rust UI framework.

## Features

- **Toggle from the tray** - left-click the tray icon to flip Light/Dark. The icon shows a sun in
  Light mode and a crescent moon in Dark mode, and follows changes made in Windows Settings.
- **Tray menu** - `Light`, `Dark`, `Schedule` (on/off), `Settings…`, `Quit`. Check marks show the
  current theme and whether the schedule is on.
- **Daily schedule** - switch to Light at one time and to Dark at another (24-hour `HH:MM`). Both
  orders work, including a light window that wraps past midnight. The schedule is applied at
  startup and catches up after sleep. A manual switch from the tray holds until the next scheduled
  time.
- **Start with Windows** - per-user `HKCU\...\Run` entry, no administrator rights needed. Sign-in
  starts the app quietly in the tray (`--hidden`), without a window.
- **Small settings window** - a `Dark mode` switch in the header flips the real Windows theme at
  once (like a tray click), without touching unsaved edits. Below it: enable the schedule, adjust
  times (hours ±1, minutes in 5-minute steps), opt into start-with-Windows, and Save (`Ctrl+S`).
  The footer has **About** on the left and **Quit** (exits the app) and **Save** on the right.
  `Esc` / `Ctrl+W` / the close button hide the window; the app keeps running in the tray.
- **About page** - the footer's **About** button shows the version, a "Made by Joshua Sianga" link
  to `https://github.com/jshsinaga/`, a GitHub link to
  `https://github.com/jshsinaga/win-theme-switcher`, and a **Back** button at the bottom left.
  Links open in the default browser; **Back** or `Esc` returns to the settings.
- **Single instance** - launching the exe again brings the running instance's window forward.

## Install

Download `ThemeSwitcher-Setup-<version>.exe` from
[Releases](https://github.com/jshsinaga/win-theme-switcher/releases) and run it.

- **Per-user, no administrator rights.** Files go to `%LOCALAPPDATA%\Programs\Theme Switcher\`;
  the app is registered in **Settings → Apps** (and Control Panel → Programs) as Theme Switcher.
- **Start Menu shortcut** is created; a **desktop shortcut** is optional (unchecked).
- **Start Theme Switcher when I sign in** is checked by default. It adds the per-user
  `HKCU\...\Run` entry (`com.wintheme.switcher` = `"<exe>" --hidden`, so sign-in starts tray-only);
  untick it to install without a startup entry. After installation, change it with the window's
  **Start with Windows** switch (or Windows Settings → Apps → Startup).
- **Launch Theme Switcher** after setup is checked by default; the settings window opens.
- Upgrading: run the newer setup over the installed copy. It stops the running app, replaces the
  files and keeps your settings, log and task choices.
- The installer and exe are currently **unsigned**, so Windows SmartScreen may show "Windows
  protected your PC" on first download; choose **More info → Run anyway**.

### Uninstall

**Settings → Apps → Theme Switcher → Uninstall** (or the classic *Programs and Features*). The
uninstaller stops the running app, removes the program files, the Start Menu/desktop shortcuts and
the start-with-Windows entry, then asks whether to also remove your settings and log
(`%APPDATA%\win-theme-switcher`). Silent uninstalls (used during upgrades) always keep them.

## Run from source

```powershell
cargo run --features dev          # opens the settings window; closing it keeps the app in the tray
cargo run --features dev -- --hidden   # tray only, no window (what start-with-Windows uses)
```

The exe also works as a standalone portable file: double-click `win-theme-switcher.exe` wherever
you put it. The first launch shows the settings window (and puts the sun or moon icon in the tray);
closing the window leaves the app running in the tray. Double-clicking the exe again brings the
window back. The exe carries the app icon and description.

`--hidden` starts the app without showing the window; `--open` forces the window open even if
`--hidden` is also passed. When start-with-Windows is enabled, each Save rewrites the startup entry
with the exe's current path - so if you move the exe, start it from the new location and press Save
once.

## Build the installer

```powershell
pwsh -NoProfile -File scripts\package.ps1              # check + release build + installer
pwsh -NoProfile -File scripts\package.ps1 -SkipCheck   # skip scripts\check.ps1
```

- Requires **Inno Setup 6** (`winget install JRSoftware.InnoSetup`), or set `INNO_SETUP_ISCC` to
  `ISCC.exe`. The script also looks in the default install folders.
- Output: `target\dist\ThemeSwitcher-Setup-<version>.exe` and `target\dist\SHA256SUMS.txt`
  (plus the lean release exe at `target\x86_64-pc-windows-msvc\release\win-theme-switcher.exe`).
- **Signing (optional):** set `CODESIGN_PFX` (path to a `.pfx`), `CODESIGN_PFX_PASSWORD`, and
  optionally `CODESIGN_TIMESTAMP_URL`; `signtool.exe` (Windows SDK) must be available. Without
  `CODESIGN_PFX` the exe and setup stay unsigned.
- **Version bump:** `pwsh -NoProfile -File scripts\bump-version.ps1 -Bump patch|minor|major|none`
  updates `Cargo.toml` and `Cargo.lock` and prints the new version (`major`: `x.y.z -> (x+1).0.0`,
  `minor`: `x.y.z -> x.(y+1).0`, `patch`: `x.y.z -> x.y.(z+1)`; `none` only prints it).
- **GitHub Releases (automatic on `main`):** every push to `main` runs
  `.github/workflows/release.yml`, which bumps the version, commits `Bump version to x.y.z [skip ci]`
  to `main`, runs `scripts\check.ps1` + `scripts\package.ps1`, tags `vx.y.z` and publishes a GitHub
  Release with `ThemeSwitcher-Setup-x.y.z.exe` and `SHA256SUMS.txt`.
  - Default bump is **patch** (`1.0.0 -> 1.0.1`). Put a marker in the commit message (the squash-merge
    PR title) to choose another bump for that push:
    `[release major]` (`1.0.0 -> 2.0.0`), `[release minor]` (`1.0.0 -> 1.1.0`), `[release patch]`,
    or `[skip release]` to push without releasing.
  - Manual control: **Actions → Release → Run workflow** and pick `patch`, `minor`, `major` or
    `none` (rebuild the current version and re-upload its release assets).
  - Add the repository secrets `CODESIGN_PFX_BASE64` and `CODESIGN_PFX_PASSWORD` to sign in CI.

## Files

| What | Where |
|---|---|
| Installed program (installer) | `%LOCALAPPDATA%\Programs\Theme Switcher\win-theme-switcher.exe`, `LICENSE.txt`, uninstaller files |
| Apps & Features registration | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{768C7B74-B8B5-4569-83E6-DDA3E3A74F48}_is1` |
| Start Menu shortcut | `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Theme Switcher.lnk` |
| Settings | `%APPDATA%\win-theme-switcher\config.json` |
| Log (theme switches, settings saves, warnings/errors) | `%APPDATA%\win-theme-switcher\app.log` (rotates to `app.log.old` at 256 KiB) |
| Launch behavior | No arguments → tray icon + settings window. `--hidden` → tray only (used by the start-with-Windows entry). Closing the window keeps the app running in the tray; launching again shows the window. |
| Start-with-Windows entry | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `com.wintheme.switcher`, command `<exe path> --hidden` |
| Theme registry values | `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` (`AppsUseLightTheme`, `SystemUsesLightTheme`) |

Default config (used when no file exists yet):

```json
{
  "schedule_enabled": false,
  "light_at": "07:00",
  "dark_at": "19:00",
  "autostart": false
}
```

- Schedule and auto-start are **off by default** so a fresh install never changes the theme or
  startup items until you ask it to. The app itself never writes a startup entry on first launch;
  only the installer's pre-checked "Start Theme Switcher when I sign in" task (or the window's
  switch) creates one.
- Missing fields fall back to these defaults. A corrupt file, an invalid time, or equal light/dark
  times fall back to defaults with a red warning in the settings window; **the broken file is not
  overwritten until you press Save**, which replaces it with valid settings.
- The real start-with-Windows registration is the source of truth over `"autostart"` in the file.
  If Windows Startup Apps keeps the entry turned off, the window says so and the stored value
  stays off.

## Behaviour notes

- **Launching:** double-clicking the exe opens the settings window. Closing that window (or `Esc` /
  `Ctrl+W`) hides it and keeps the app in the tray. The start-with-Windows entry runs the exe with
  `--hidden`, so signing in only adds the tray icon. Launching the exe while it is already running
  forwards to the running copy and shows its window instead of starting a second app.
- "Theme" means the Windows light/dark mode only (Settings → Personalization → Colors → Choose
  your mode), not wallpaper or accent colour. Switching writes both `AppsUseLightTheme` and
  `SystemUsesLightTheme` and broadcasts `WM_SETTINGCHANGE` (`ImmersiveColorSet`).
- A manual switch (tray click, or the window's `Dark mode` switch) is not undone by the schedule;
  the next scheduled time (or re-enabling the schedule, or changing its times) applies the
  scheduled theme again. **Quit** in the window or the tray menu exits the app and removes the tray
  icon; closing the window only hides it.
- The About page reads the version from `Cargo.toml` (`VERSION` in `src/lib.rs`); the author and
  repository URLs live beside it in `src/lib.rs`.
- Turning the schedule on, or changing its times, applies the theme expected right now.
- Some older apps only pick up a theme change after they restart. That is a Windows limitation.
- A timed-out `WM_SETTINGCHANGE` broadcast is logged as a warning; the registry values are still
  written.

## Development

Requirements: 64-bit Windows 10 or 11, Rust (stable, `x86_64-pc-windows-msvc`), Visual Studio C++
build tools with the Windows SDK (`rc.exe` embeds the icon via `build.rs`). The first build
compiles Rune from the pinned `dev` revision and takes several minutes. Inno Setup 6 is only needed
for `scripts\package.ps1`.

- **Lean release builds:** `rune` is used with `default-features = false` and only the features the
  app needs (`full-runtime`, `desktop-shell`, `accessibility`, `png`, `embedded-sans`). Rune's own
  defaults pull in media codecs, a web browser, spellcheck, devtools and more. Size progress for
  the x64 release exe: **46.3 MB** (Rune defaults, thin LTO) → **31.9 MB** (lean features) →
  **16.5 MB** (fat LTO, `codegen-units = 1`, `opt-level = "s"`, `panic = "abort"`, static CRT).
  The installer with LZMA2 compression is **8.1 MB**. The `dev` Cargo feature adds Rune's headless
  tooling for snapshots, the accessibility tree and `Runtime` tests; release builds never enable
  it.
- **Self-contained exe:** `.cargo/config.toml` builds with the static C runtime (`+crt-static`),
  so the exe does not import `VCRUNTIME140.dll`.
- **Windows 10:** the installer accepts Windows 10 or later. It has been developed and tested on
  Windows 11 x64; Windows 10 uses the same APIs (D3D12, DirectComposition, DirectWrite, HKCU
  registry) but has not been verified on a Windows 10 machine yet.
- **No 32-bit (x86) build yet:** the pinned Rune revision does not compile for
  `i686-pc-windows-msvc` (32-bit pointer mismatches around `SetWindowLongPtrW` in `rune-transfer`
  and `rune-host`), so the installer is x64 only.

```powershell
cargo run --features dev                                        # run the app with the window open
cargo run --features dev -- --hidden                            # run tray-only (no window)
cargo run --features dev -- --snap target\settings.png --scene dark --settle   # headless render (debug build)
cargo run --features dev -- --tree target\tree.json --scene warning --settle   # layout + accessibility tree
pwsh -NoProfile -File scripts/check.ps1                         # rustfmt + clippy -D warnings + tests
pwsh -NoProfile -File scripts/check.ps1 -Live                   # also the real-Windows round-trips
```

- Snapshot scenes: `scheduled`, `dark`, `warning`, `about` (see `src/app.rs`). Headless runs never
  install a tray, start the scheduler or write config/log files. Headless tooling is compiled out
  of release builds.
- `cargo test --features dev --test windows_integration -- --ignored --test-threads=1` runs the
  live round-trips directly: they briefly flip the Windows theme and add/remove the app's `HKCU`
  Run entry, then restore both.
- `python scripts/make_icon.py` regenerates `assets/app.ico` and `assets/app.png`.

See [AGENTS.md](AGENTS.md) for the rules contributors and coding agents should follow.

## License

[MIT + NO CLAUDE License (MITNC-1.0)](LICENSE) - `SPDX-License-Identifier: LicenseRef-MITNC-1.0`.
Copyright (c) 2026 The Shop. This is a source-available license with an excluded-party clause, not
an OSI-approved open source license; read `LICENSE` before using the work. The installer shows the
license and copies it to the install folder as `LICENSE.txt`.
