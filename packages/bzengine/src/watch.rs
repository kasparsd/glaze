//! Event-driven change detection. `notify` uses the kernel's own change feed —
//! ReadDirectoryChangesW on Windows, FSEvents on macOS, inotify on Linux — so an idle watch costs
//! ~0 CPU: the thread blocks until the OS reports a change. Bursts are debounced into one batch
//! of paths, which the caller feeds to [`crate::scan::scan_paths`] (one dirty-gate lookup each).

use crate::error::{Error, Result};
use notify::RecursiveMode;
use notify_debouncer_mini::new_debouncer;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

/// Watch `roots` recursively, calling `on_change` with each debounced, de-duplicated set of
/// changed paths. Returns when `on_change` returns `Ok(false)` or the watcher fails.
///
/// # Errors
/// If a root cannot be watched, the watcher fails, or `on_change` errors.
pub fn watch(
    roots: &[PathBuf],
    debounce: Duration,
    mut on_change: impl FnMut(Vec<PathBuf>) -> Result<bool>,
) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let mut debouncer = new_debouncer(debounce, tx)?;
    for r in roots {
        debouncer.watcher().watch(r, RecursiveMode::Recursive)?;
    }
    for res in rx {
        match res {
            Ok(events) => {
                let paths: BTreeSet<PathBuf> = events.into_iter().map(|e| e.path).collect();
                if !paths.is_empty() && !on_change(paths.into_iter().collect())? {
                    return Ok(());
                }
            }
            Err(e) => return Err(Error::Notify(e)),
        }
    }
    Ok(())
}
