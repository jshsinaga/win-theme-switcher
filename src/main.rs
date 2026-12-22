//! Entry point: wires the library modules into the tray app and runs the Rune event loop.
//!
//! A normal launch (for example double-clicking the exe) opens the settings window; closing it
//! leaves the app running in the tray. `--hidden` starts tray-only and is passed by the
//! start-with-Windows entry, so signing in never pops a window open. `--open` forces the window
//! open even alongside `--hidden`. Rune's agent-tooling flags (`--snap`, `--scene`, `--tree`, ...)
//! run headlessly and never touch the tray, the scheduler or the config file.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;
use std::sync::mpsc;

use rune::{App, AppSpec};
use win_theme_switcher::app::{self, State};
use win_theme_switcher::platform::{Platform, WindowsPlatform};
use win_theme_switcher::runner::{SchedMsg, SchedulerThread};
use win_theme_switcher::shared::Shared;
use win_theme_switcher::tray::{self, TraySlot};
use win_theme_switcher::{APP_ID, APP_NAME, diag, starts_hidden, view};

#[cfg(not(target_os = "windows"))]
compile_error!("win-theme-switcher only supports Windows");

fn main() {
    rune::set_app_id(APP_ID);
    if let Err(err) = rune::set_app_icon(include_bytes!("../assets/app.png").to_vec()) {
        diag::log(&format!("warning: window icon unavailable: {err}"));
    }
    let headless = rune::is_headless();
    // A normal launch (double-click) shows the settings window. `--hidden` starts tray-only and
    // is what the start-with-Windows entry passes; `--open` overrides it.
    let start_hidden = starts_hidden(&std::env::args().skip(1).collect::<Vec<_>>());

    if !headless && !rune::single_instance(APP_ID) {
        // Another instance is already running; Rune handed this launch to it (showing its
        // window) and this process should exit without doing anything else.
        return;
    }

    let platform: Arc<dyn Platform> = Arc::new(WindowsPlatform);
    let shared = Arc::new(Shared::load(platform));

    let (wake_tx, wake_rx) = mpsc::channel::<SchedMsg>();
    let tray_slot = TraySlot::new();

    let spec = AppSpec::<State> {
        min_size: Some(app::WINDOW_SIZE),
        scenes: app::SCENES,
        on_key: Some(app::on_key),
        ..AppSpec::without_init(APP_NAME, app::WINDOW_SIZE, view::view)
    };
    let init_shared = shared.clone();
    // Headless tooling runs (snapshots, tests) must not install a tray or start the scheduler,
    // so the window gets no hooks to the tray or the scheduler channel there.
    let hooks = (!headless).then(|| app::Hooks {
        tray: tray_slot.clone(),
        wake: wake_tx.clone(),
    });
    let mut app = App::new(spec)
        .init(move || State::new(init_shared, hooks))
        .keep_running();
    if start_hidden {
        app = app.windowless();
    }
    let handle = app.handle();

    if !headless {
        tray::install(
            tray_slot.clone(),
            handle.clone(),
            shared.clone(),
            wake_tx.clone(),
        );
    }

    let scheduler = if headless {
        None
    } else {
        match SchedulerThread::spawn(
            shared.clone(),
            tray_slot.clone(),
            handle.clone(),
            wake_tx.clone(),
            wake_rx,
        ) {
            Ok(thread) => Some(thread),
            Err(err) => {
                // Scheduling is unavailable, but the app can still toggle themes from the tray.
                shared.record_error(format!("scheduler could not start: {err}"));
                None
            }
        }
    };

    if !headless {
        // Surface any startup error (tray unavailable, scheduler failed) in the tray and window.
        // Headless snapshots skip this so `--scene` values are not overwritten by host state.
        tray_slot.refresh(&shared.snapshot());
        handle.update_if(|state, _| state.pull_from_shared());
    }

    app.run();

    if let Some(scheduler) = scheduler {
        scheduler.stop();
    }
    // Dropping the tray removes the icon from the notification area.
    drop(tray_slot.take());
    if !headless {
        rune::release_instance();
    }
}
