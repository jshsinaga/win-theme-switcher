//! Background scheduler thread: the only place scheduled theme switches are applied.
//!
//! Each pass asks [`Shared::schedule_tick`] whether the schedule wants a change at the current
//! local wall-clock time. It wakes at least once a minute, at the next boundary when that is
//! closer, and immediately when settings or the tray send [`SchedMsg::Wake`]. Because every pass
//! compares the wall clock with the last handled boundary, a laptop that slept through a switch
//! catches up on the first pass after it wakes.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};

use chrono::Local;
use rune::AppHandle;

use crate::app::State;
use crate::diag;
use crate::schedule::{Scheduler, next_sleep};
use crate::shared::Shared;
use crate::tray::TraySlot;

/// Messages that wake the scheduler thread early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchedMsg {
    /// Settings or the tray changed; re-check now.
    Wake,
    /// The app is quitting; leave the loop.
    Stop,
}

/// Owns the scheduler thread and stops it cleanly on drop.
pub struct SchedulerThread {
    wake: Sender<SchedMsg>,
    handle: Option<JoinHandle<()>>,
}

impl SchedulerThread {
    /// Starts the thread. Its first pass runs immediately, so an enabled schedule applies the
    /// expected theme right at startup. Returns an error when the OS refuses to spawn a thread.
    pub fn spawn(
        shared: Arc<Shared>,
        tray: TraySlot,
        app: AppHandle<State>,
        wake: Sender<SchedMsg>,
        wake_rx: Receiver<SchedMsg>,
    ) -> Result<Self, String> {
        let handle = thread::Builder::new()
            .name("theme-scheduler".to_owned())
            .spawn(move || run(shared, tray, app, wake_rx))
            .map_err(|err| format!("could not spawn the scheduler thread: {err}"))?;
        Ok(Self {
            wake,
            handle: Some(handle),
        })
    }

    /// Asks the thread to stop and waits for it. Called automatically on drop.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        if let Err(err) = self.wake.send(SchedMsg::Stop) {
            diag::log(&format!(
                "warning: could not signal the scheduler to stop: {err}"
            ));
        }
        if let Some(handle) = self.handle.take()
            && handle.join().is_err()
        {
            diag::log("error: the scheduler thread panicked");
        }
    }
}

impl Drop for SchedulerThread {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run(shared: Arc<Shared>, tray: TraySlot, app: AppHandle<State>, wake_rx: Receiver<SchedMsg>) {
    let mut scheduler = Scheduler::new();
    loop {
        let before = shared.snapshot();
        let now = Local::now().naive_local();
        // A failed apply is recorded as the shared error, so the snapshot comparison below
        // still notices it and updates the tray and window.
        let _ = shared.schedule_tick(&mut scheduler, now);
        let after = shared.snapshot();
        if after != before {
            tray.refresh(&after);
            app.update_if(|state, _| state.pull_from_shared());
        }

        let wait = next_sleep(
            Local::now().naive_local(),
            after.config.schedule_enabled,
            after.config.times(),
        );
        match wake_rx.recv_timeout(wait) {
            Ok(SchedMsg::Wake) | Err(RecvTimeoutError::Timeout) => {}
            Ok(SchedMsg::Stop) | Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}
