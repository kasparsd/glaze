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

/// What a watcher reports to its caller.
#[derive(Debug)]
pub enum WatchEvent {
    /// A debounced, de-duplicated set of changed paths.
    Changed(Vec<PathBuf>),
    /// No change arrived for a whole tick: the caller's chance to do periodic work.
    Tick,
}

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
    watch_with_tick(
        roots,
        debounce,
        Duration::from_secs(3600),
        |event| match event {
            WatchEvent::Changed(paths) => on_change(paths),
            WatchEvent::Tick => Ok(true),
        },
    )
}

/// Like [`watch`], and additionally reports [`WatchEvent::Tick`] whenever `tick` passes with
/// no change. A daemon uses it to poll for pause/stop and run periodic rescans. Returns when
/// `on_event` returns `Ok(false)`.
///
/// # Errors
/// If a root cannot be watched, the watcher fails, or `on_event` errors.
pub fn watch_with_tick(
    roots: &[PathBuf],
    debounce: Duration,
    tick: Duration,
    mut on_event: impl FnMut(WatchEvent) -> Result<bool>,
) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let mut debouncer = new_debouncer(debounce, tx)?;
    for r in roots {
        debouncer.watcher().watch(r, RecursiveMode::Recursive)?;
    }
    loop {
        let event = match rx.recv_timeout(tick) {
            Ok(Ok(events)) => {
                let paths: BTreeSet<PathBuf> = events.into_iter().map(|e| e.path).collect();
                if paths.is_empty() {
                    continue;
                }
                WatchEvent::Changed(paths.into_iter().collect())
            }
            Ok(Err(e)) => return Err(Error::Notify(e)),
            Err(mpsc::RecvTimeoutError::Timeout) => WatchEvent::Tick,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        };
        if !on_event(event)? {
            return Ok(());
        }
    }
}
