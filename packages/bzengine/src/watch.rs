//! Event-driven change detection. `notify` uses the kernel's own change feed —
//! ReadDirectoryChangesW on Windows, FSEvents on macOS, inotify on Linux — so an idle watch costs
//! ~0 CPU: the thread blocks until the OS reports a change. Bursts are debounced into one batch
//! of paths, which the caller feeds to [`crate::scan::scan_paths`] (one dirty-gate lookup each).

use crate::error::{Error, Result};
use notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{new_debouncer, DebounceEventResult, Debouncer};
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
    on_event: impl FnMut(WatchEvent) -> Result<bool>,
) -> Result<()> {
    Armed::new(roots, debounce)?.run(tick, on_event)
}

/// A watcher whose roots are already registered with the OS: every change from here on is
/// queued until [`Armed::run`] delivers it. Arm before the initial scan, so a change made while
/// it runs is not lost between the scan and the watch.
pub struct Armed {
    // Dropping the debouncer stops the OS watch, so it lives as long as the receiver.
    _debouncer: Debouncer<RecommendedWatcher>,
    rx: mpsc::Receiver<DebounceEventResult>,
}

impl std::fmt::Debug for Armed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Armed").finish_non_exhaustive()
    }
}

impl Armed {
    /// Register `roots` (recursively) with the OS change feed. When this returns, changes under
    /// them are being recorded.
    ///
    /// # Errors
    /// If the watcher can't be created or a root cannot be watched.
    pub fn new(roots: &[PathBuf], debounce: Duration) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let mut debouncer = new_debouncer(debounce, tx)?;
        for r in roots {
            debouncer.watcher().watch(r, RecursiveMode::Recursive)?;
        }
        Ok(Self {
            _debouncer: debouncer,
            rx,
        })
    }

    /// Deliver changes (those queued since [`Armed::new`] first) and a [`WatchEvent::Tick`]
    /// whenever `tick` passes with none, until `on_event` returns `Ok(false)`.
    ///
    /// # Errors
    /// If the watcher fails or `on_event` errors.
    pub fn run(
        self,
        tick: Duration,
        mut on_event: impl FnMut(WatchEvent) -> Result<bool>,
    ) -> Result<()> {
        loop {
            let event = match self.rx.recv_timeout(tick) {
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
}
