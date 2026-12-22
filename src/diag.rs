//! Small append-only log at `%APPDATA%\win-theme-switcher\app.log`.
//!
//! The release build has no console, so warnings and failures are written here as well as to
//! stderr (which shows up in a debug build or when launched from a terminal).

use std::fs::{self, OpenOptions};
use std::io::Write;

use crate::config;

const LOG_FILE: &str = "app.log";
const MAX_LOG_BYTES: u64 = 256 * 1024;

/// Appends one timestamped line. Never panics and never propagates errors: logging must not be
/// able to take the app down, so a failure to write is reported on stderr in debug builds.
pub fn log(message: &str) {
    let line = format!(
        "{} {message}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    );
    #[cfg(debug_assertions)]
    eprint!("win-theme-switcher: {line}");
    if let Err(err) = append(&line) {
        #[cfg(debug_assertions)]
        eprintln!("win-theme-switcher: could not write log: {err}");
        #[cfg(not(debug_assertions))]
        let _ = err;
    }
}

fn append(line: &str) -> Result<(), String> {
    let dir = config::data_dir()?;
    fs::create_dir_all(&dir).map_err(|err| format!("create {}: {err}", dir.display()))?;
    let path = dir.join(LOG_FILE);
    rotate_if_large(&dir, &path)?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|err| format!("open {}: {err}", path.display()))?;
    file.write_all(line.as_bytes())
        .map_err(|err| format!("write {}: {err}", path.display()))
}

/// Keeps the log bounded: once it passes [`MAX_LOG_BYTES`], the old file becomes `app.log.old`.
fn rotate_if_large(dir: &std::path::Path, path: &std::path::Path) -> Result<(), String> {
    let size = match fs::metadata(path) {
        Ok(meta) => meta.len(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(format!("stat {}: {err}", path.display())),
    };
    if size < MAX_LOG_BYTES {
        return Ok(());
    }
    let old = dir.join("app.log.old");
    if old.exists() {
        fs::remove_file(&old).map_err(|err| format!("remove {}: {err}", old.display()))?;
    }
    fs::rename(path, &old).map_err(|err| format!("rotate {}: {err}", path.display()))
}
