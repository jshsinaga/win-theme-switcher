# AGENTS.md - Theme Switcher

Windows 10/11 x64 tray app (Rust + Rune). Left-click toggles Light/Dark; tray menu sets themes,
toggles the schedule, opens settings, quits. Settings window (Rune) edits schedule times and
start-with-Windows. Distributed as a per-user Inno Setup installer with an uninstaller.

## Commands

| Goal | Command |
|---|---|
| Verify (required before finishing) | `pwsh -NoProfile -File scripts/check.ps1` (fmt check, clippy `-D warnings`, tests; uses `--features dev`) |
| Verify + live Windows tests | `pwsh -NoProfile -File scripts/check.ps1 -Live` |
| Run with window | `cargo run --features dev` |
| Run tray-only (no window) | `cargo run --features dev -- --hidden` |
| Headless snapshot / tree | `cargo run --features dev -- --snap target\x.png --scene dark --settle` / `--tree target\t.json --scene warning` |
| Package release + installer (only when asked) | `pwsh -NoProfile -File scripts\package.ps1` → `target\dist\ThemeSwitcher-Setup-<version>.exe` + `SHA256SUMS.txt` |
| Bump version | `pwsh -NoProfile -File scripts\bump-version.ps1 -Bump patch\|minor\|major\|none` (updates `Cargo.toml` + `Cargo.lock`, prints the new version) |
| Rebuild icon assets | `python scripts/make_icon.py` |

`-Live` / `#[ignore]`d tests briefly change the signed-in user's theme and the app's `HKCU` Run
entry, then restore them. Never add other tests or code paths that modify the host outside these
gated round-trips.

## Layout

| File | Role |
|---|---|
| `src/main.rs` | Thin entry: single instance, app wiring, tray, scheduler thread, shutdown |
| `src/app.rs`, `src/view.rs` | Settings-window state/actions and the Rune view |
| `src/shared.rs` | Shared state + all mutations (toggle, apply, save, schedule tick) |
| `src/tray.rs` | `TraySlot`, menu/tooltip builders, tray event routing |
| `src/runner.rs` | Scheduler thread loop and wake/stop messages |
| `src/schedule.rs` | Pure time, `expected`, `latest_boundary`, `Scheduler`, `next_sleep` |
| `src/config.rs` | JSON config, validation, atomic save, `%APPDATA%` paths |
| `src/theme.rs` | Windows registry + `WM_SETTINGCHANGE` (only module allowed `unsafe`) |
| `src/autostart.rs` | Start-with-Windows via Rune login items |
| `src/platform.rs` | `Platform` trait, `WindowsPlatform`, test `FakePlatform` |
| `src/icons.rs`, `src/diag.rs` | Sun/moon tray icons; append-only log |
| `installer/ThemeSwitcher.iss` | Inno Setup 6 script: per-user install, shortcuts, pre-checked autostart task, uninstaller |
| `scripts/package.ps1` | `check.ps1` → lean x64 release build → Inno Setup → optional signing → `SHA256SUMS.txt` |
| `scripts/bump-version.ps1` | `-Bump patch\|minor\|major\|none`: edits the version in `Cargo.toml` + `Cargo.lock`, prints it |
| `.github/workflows/release.yml` | On `main` push / manual: bump version, commit (`[skip ci]`), package, tag `v<version>`, publish GitHub Release |
| `LICENSE` | MITNC-1.0 license text (also installed as `LICENSE.txt`) |

## Rules

- **No unrequested release rebuilds.** Do not run `cargo build --release`, `scripts\package.ps1`
  (or replace, rename or stop a running `target\release\win-theme-switcher.exe`) unless the user
  explicitly asks for it. Debug builds, headless snapshots and tests are fine. Pushing to `main`
  triggers the GitHub release workflow (auto version bump, tag, GitHub Release); put
  `[skip release]` in the commit message for a push that should not release.
- **Windows 10/11 x64 only.** Crate denies `unsafe_code`; `src/theme.rs` is the single
  `#[allow(unsafe_code)]` module. Keep Win32 calls there. There is no x86 build: the pinned Rune
  revision does not compile for `i686-pc-windows-msvc` (32-bit mismatches around
  `SetWindowLongPtrW`); the installer is `x64compatible`. Windows 10 is accepted by the installer
  but only Windows 11 has been tested on real hardware.
- **Rune is pinned** to an exact `dev` rev in `Cargo.toml`. Do not bump it casually; the API is
  pre-release. Debug builds support headless tooling; the release build has no console
  (`windows_subsystem = "windows"`).
- **Lean Rune features.** `rune` uses `default-features = false` with only `full-runtime`,
  `desktop-shell`, `accessibility`, `png`, `embedded-sans`. Rune's defaults add media codecs, web
  browser/video, spellcheck, embedded mono font, devtools and more (~46 MB exe). Headless tooling
  is behind this crate's `dev` feature (`rune/devtools`, `rune/headless`, `rune/json`); tests,
  clippy and snapshots pass `--features dev`, release packaging never does. Keep `+crt-static` in
  `.cargo/config.toml` so the exe has no `VCRUNTIME140.dll` dependency.
- **Installer/uninstaller (`installer/ThemeSwitcher.iss`).** Per-user, `PrivilegesRequired=lowest`,
  installs to `{localappdata}\Programs\Theme Switcher`; never require admin. Never change the
  `AppId` GUID (upgrades/uninstall depend on it). The "Start Theme Switcher when I sign in" task is
  checked by default and writes the same `HKCU\...\Run\com.wintheme.switcher` = `"<exe>" --hidden`
  value `autostart.rs` uses (the real Windows state wins over `config.json`). Stop the tray app
  with `taskkill` before install (`PrepareToInstall`) and uninstall (`[UninstallRun]`); Inno's
  Restart Manager cannot close a tray app. Uninstall removes files, shortcuts, the Run value and
  asks before deleting `%APPDATA%\win-theme-switcher`; silent uninstalls (including upgrades) keep
  the user's data. Version comes from `Cargo.toml` via `scripts\package.ps1`; installer output goes
  to `target\dist\`.
- **License:** MITNC-1.0 (`LICENSE`, `Copyright (c) 2026 The Shop`). Do not relicense or drop the
  license from installer copies (`LICENSE.txt`) or the Inno license page. Signing is optional and
  only enabled through `CODESIGN_PFX` / `CODESIGN_PFX_PASSWORD` (CI: `CODESIGN_PFX_BASE64` /
  `CODESIGN_PFX_PASSWORD` secrets); never commit certificates or passwords.
- **All OS side effects go through `Platform`** (`apply_theme`, `current_theme`, `autostart_*`).
  App logic and tests use `Shared` with `FakePlatform`; unit tests must never touch the real
  registry, Run key, or `%APPDATA%` (tests use `test_support::Scratch`). Live OS checks live only in
  `tests/windows_integration.rs` and are `#[ignore]`d.
- **Errors are explicit.** No silent catches. Platform/shared failures go into `Shared` error state
  (shown in the settings window, appended to the tooltip, written via `diag::log`). UI validation
  errors stay in `Status`. Cleanup failures are reported, not dropped.
- **Config contract:** missing file → defaults silently; corrupt/invalid file → defaults + warning
  banner; never overwrite a broken file until the user presses Save; writes are atomic
  (temp file + rename); equal light/dark times are rejected before any side effect.
  Schedule and auto-start default to off. Saving with auto-start on always rewrites the Run entry
  so it tracks the exe's current path; with auto-start off the registry is only touched if an
  entry exists.
- **Scheduling:** `schedule.rs` stays pure (no clock, OS, or config I/O). Only the scheduler thread
  applies scheduled themes, via `Shared::schedule_tick`. Manual toggles do not move the scheduler's
  last handled boundary. Wake the scheduler (`SchedMsg::Wake`) after any saved schedule change.
- **Launch flags:** a normal launch opens the settings window; `--hidden` starts tray-only and is
  what the start-with-Windows entry passes (`autostart.rs`); `--open` forces the window open even
  with `--hidden`. Parse them only through `starts_hidden` in `src/lib.rs` and use `HIDDEN_ARG` /
  `OPEN_ARG`, never loose strings.
- **Headless safety:** anything that touches the tray, scheduler, config or log in `main.rs` must be
  gated on `!headless`; snapshot scenes must stay deterministic (no clock/OS reads in `view`).
- **View:** Rune primitives + `tok` colours only (`cx.system_dark()` for theme). Every interactive
  control needs a stable `.key(..)`, `role`, accessible `label`/`checked`, and explicit hit targets
  for tests. Update scenes and check snapshots when changing layout; the footer must fit the
  longest warning + error inside `WINDOW_SIZE`. The window has two pages switched by
  `State::about_open`: settings and About. The header `Dark mode` switch calls `State::toggle_theme`
  (manual toggle, never touches the draft); `Quit` uses `Tx::quit`; About page links go through
  `State::open_link` (`Tx::open_url_then`, recording URLs in headless tests) and the
  `AUTHOR_NAME` / `AUTHOR_URL` / `REPO_URL` / `VERSION` constants in `src/lib.rs`. `Esc` leaves
  About before it hides the window, and `Ctrl+S` only saves on the settings page.
- **Dependencies:** keep them minimal (Rune, chrono, serde/serde_json, windows-sys, winresource).
  Use `windows-sys` 0.61 so it unifies with Rune's copy. No new UI or async runtimes without need.
- **Tests:** add unit tests next to the module for new logic and `Runtime` click/key tests in
  `src/app.rs` for UI flows. Keep `cargo fmt` clean and clippy warning-free.
- **Docs:** update `README.md` (user-visible behaviour, config keys, commands) when changing them.
  Keep this file short; put automation in `scripts/check.ps1`, not in prose.
