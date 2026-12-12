//! The daemon's shared half: the state file a front end reads, the pause switch, the
//! single-instance lock, and the [`Supervisor`] that backup loops report into.
//!
//! Everything lives under the data directory `D`:
//!
//! * `D/daemon.json`: [`DaemonFile`], rewritten atomically (tmp + rename) on every change.
//! * `D/paused`: while it exists the daemon starts no new pass, and a running one ends after the
//!   batch in flight.
//! * `D/daemon.lock`: held exclusively by the running daemon; a second one refuses.
//!
//! The loops themselves (scan, pass, watch) are the caller's; this module holds no terminal I/O.

use crate::app::HealthLimits;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DaemonState {
    #[default]
    Stopped,
    Idle,
    Scanning,
    Uploading,
    Paused,
}

/// One backup's activity inside the daemon.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupActivity {
    pub name: String,
    pub state: DaemonState,
    pub last_pass_at: Option<i64>,
    pub last_error: Option<String>,
}

/// The contents of `daemon.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonFile {
    pub pid: u32,
    pub state: DaemonState,
    pub paused: bool,
    pub started_at: i64,
    pub last_error: Option<String>,
    pub updated_at: i64,
    #[serde(default)]
    pub backups: Vec<BackupActivity>,
    /// The health limits this daemon runs with. `status` prefers them over its own environment,
    /// so the daemon and `status` can't disagree about "stale" or an overdue catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<HealthLimits>,
    /// Whether the daemon process itself has Full Disk Access (macOS; probed at start and
    /// hourly). It is the daemon's access that matters, not the caller's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_disk_access: Option<bool>,
    /// The engine version this daemon runs ([`crate::version`]). Missing from older daemons.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// The daemon as `status --json` reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonStatus {
    pub running: bool,
    pub pid: Option<u32>,
    pub state: DaemonState,
    pub paused: bool,
    pub started_at: Option<i64>,
    pub last_error: Option<String>,
    #[serde(default)]
    pub backups: Vec<BackupActivity>,
    /// The running daemon's engine version; `None` when stopped or from an older daemon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[must_use]
pub fn state_path(dir: &Path) -> PathBuf {
    dir.join("daemon.json")
}

#[must_use]
pub fn paused_path(dir: &Path) -> PathBuf {
    dir.join("paused")
}

#[must_use]
pub fn lock_path(dir: &Path) -> PathBuf {
    dir.join("daemon.lock")
}

#[must_use]
pub fn is_paused(dir: &Path) -> bool {
    paused_path(dir).exists()
}

/// Create or remove the `paused` file.
///
/// # Errors
/// If the file can't be created or removed.
pub fn set_paused(dir: &Path, paused: bool) -> Result<()> {
    if paused {
        crate::perm::create_dir_all(dir)?;
        crate::perm::write(&paused_path(dir), b"")?;
    } else if let Err(e) = std::fs::remove_file(paused_path(dir)) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.into());
        }
    }
    Ok(())
}

/// Whether a process with this pid exists (unix: `kill(pid, 0)`; Windows: its handle opens
/// and it has no exit code yet). Elsewhere it is assumed alive, so a stale file there reads as
/// running until the daemon rewrites it.
#[must_use]
pub fn pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        // Pids past i32::MAX would wrap to a process-group kill: they are never real.
        let Ok(pid) = i32::try_from(pid) else {
            return false;
        };
        if pid == 0 {
            return false;
        }
        // SAFETY: signal 0 only checks that the process exists.
        let r = unsafe { libc::kill(pid, 0) };
        r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{
            CloseHandle, GetLastError, ERROR_ACCESS_DENIED, STILL_ACTIVE,
        };
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        // SAFETY: only asks for query access; a null handle is checked before use.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            // Another user's process: it exists but can't be opened.
            // SAFETY: reads the calling thread's last error.
            return unsafe { GetLastError() } == ERROR_ACCESS_DENIED;
        }
        let mut code = 0u32;
        // SAFETY: `handle` is open and `code` is a valid out pointer.
        let ok = unsafe { GetExitCodeProcess(handle, &mut code) };
        // SAFETY: `handle` came from OpenProcess and is closed once.
        unsafe { CloseHandle(handle) };
        ok != 0 && code == STILL_ACTIVE as u32
    }
    #[cfg(not(any(unix, windows)))]
    {
        pid != 0
    }
}

/// `daemon.json`, if present and readable.
#[must_use]
pub fn read_state(dir: &Path) -> Option<DaemonFile> {
    serde_json::from_slice(&std::fs::read(state_path(dir)).ok()?).ok()
}

/// The daemon's status: `running` is false when `daemon.json` is missing, says `stopped`, or
/// names a dead pid. `paused` follows the `paused` file, so a pause shows even with no daemon.
#[must_use]
pub fn status(dir: &Path) -> DaemonStatus {
    let paused = is_paused(dir);
    match read_state(dir) {
        Some(f) if f.state != DaemonState::Stopped && pid_alive(f.pid) => DaemonStatus {
            running: true,
            pid: Some(f.pid),
            state: f.state,
            paused,
            started_at: Some(f.started_at),
            last_error: f.last_error,
            backups: f.backups,
            version: f.version,
        },
        other => DaemonStatus {
            running: false,
            pid: None,
            state: DaemonState::Stopped,
            paused,
            started_at: None,
            last_error: other.and_then(|f| f.last_error),
            backups: Vec::new(),
            version: None,
        },
    }
}

/// The Full Disk Access probe of a running daemon, if there is one and it has probed. The
/// daemon's answer wins over a probe by the calling process: launchd attributes access to the
/// daemon binary, a caller may have inherited another app's.
#[must_use]
pub fn running_full_disk_access(dir: &Path) -> Option<bool> {
    read_state(dir)
        .filter(|f| f.state != DaemonState::Stopped && pid_alive(f.pid))
        .and_then(|f| f.full_disk_access)
}

/// Full Disk Access as health should see it: the running daemon's probe, else this process's.
#[must_use]
pub fn full_disk_access(dir: &Path) -> Option<bool> {
    running_full_disk_access(dir).or_else(crate::privacy::full_disk_access)
}

/// Write `contents` to `path` via a temporary file and rename, so readers never see a torn file.
///
/// # Errors
/// On an I/O error.
pub fn write_atomic(path: &Path, contents: &[u8]) -> Result<()> {
    let tmp = path.with_extension("json.tmp");
    crate::perm::write(&tmp, contents)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// The exclusive daemon lock (released when dropped, or when the process dies).
#[derive(Debug)]
pub struct DaemonLock {
    _file: File,
}

/// Take `D/daemon.lock`, creating `D` if needed.
///
/// # Errors
/// If another daemon holds the lock (naming its pid when known), or on an I/O error.
pub fn acquire_lock(dir: &Path) -> Result<DaemonLock> {
    crate::perm::create_dir_all(dir)?;
    let file = crate::perm::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path(dir))?;
    if fs2::FileExt::try_lock_exclusive(&file).is_err() {
        let pid = read_state(dir).map_or(String::new(), |f| format!(" (pid {})", f.pid));
        return Err(Error::Other(format!(
            "another daemon is already running on {}{pid}",
            dir.display()
        )));
    }
    Ok(DaemonLock { _file: file })
}

static SIGNALED: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_signal(_: libc::c_int) {
    SIGNALED.store(true, Ordering::SeqCst);
}

/// Make SIGTERM and SIGINT request a clean stop ([`Supervisor::should_stop`]) instead of
/// killing the process. A no-op off unix.
pub fn install_signal_handlers() {
    #[cfg(unix)]
    // SAFETY: the handler only stores to an atomic, which is async-signal-safe.
    unsafe {
        let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        libc::signal(libc::SIGTERM, handler);
        libc::signal(libc::SIGINT, handler);
    }
}

/// Takes turns at uploading: one backup at a time, first come first served. A long pass asks
/// [`Turns::others_waiting`] between batches and gives way, so one slow backup can't keep the
/// others from running.
#[derive(Debug, Default)]
pub struct Turns {
    /// Tickets in order of arrival; the front one has the turn.
    queue: Mutex<VecDeque<u64>>,
    next: AtomicU64,
    moved: Condvar,
}

/// A turn at uploading, given up on drop.
#[derive(Debug)]
pub struct Turn<'a> {
    turns: &'a Turns,
}

impl Turns {
    /// Wait for a turn. `None` if `give_up` said so first.
    pub fn wait(&self, give_up: impl Fn() -> bool) -> Option<Turn<'_>> {
        let ticket = self.next.fetch_add(1, Ordering::Relaxed);
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        queue.push_back(ticket);
        while queue.front() != Some(&ticket) {
            if give_up() {
                queue.retain(|t| *t != ticket);
                self.moved.notify_all();
                return None;
            }
            queue = self
                .moved
                .wait_timeout(queue, Duration::from_millis(250))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        Some(Turn { turns: self })
    }

    /// Whether anyone is queued behind the current turn.
    #[must_use]
    pub fn others_waiting(&self) -> bool {
        let queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        queue.len() > 1
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut queue = self
            .turns
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        queue.pop_front();
        self.turns.moved.notify_all();
    }
}

/// Shared by every backup loop in the daemon: records their activity into `daemon.json`, and
/// answers "paused?" and "stop?".
#[derive(Debug)]
pub struct Supervisor {
    dir: PathBuf,
    paused: AtomicBool,
    stop: AtomicBool,
    inner: Mutex<Inner>,
}

#[derive(Debug)]
struct Inner {
    file: DaemonFile,
    /// The last content written, without `updated_at`, to skip no-op rewrites.
    last: Option<DaemonFile>,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

impl Supervisor {
    /// Start supervising `backups` under `dir` and write the first state file.
    ///
    /// # Errors
    /// If the state file can't be written.
    pub fn start(dir: &Path, backups: &[String]) -> Result<Self> {
        let paused = is_paused(dir);
        let t = now();
        let sup = Supervisor {
            dir: dir.to_path_buf(),
            paused: AtomicBool::new(paused),
            stop: AtomicBool::new(false),
            inner: Mutex::new(Inner {
                file: DaemonFile {
                    pid: std::process::id(),
                    state: DaemonState::Idle,
                    paused,
                    started_at: t,
                    last_error: None,
                    updated_at: t,
                    backups: backups.iter().map(|n| fresh(n)).collect(),
                    limits: None,
                    full_disk_access: None,
                    version: Some(crate::version().to_string()),
                },
                last: None,
            }),
        };
        sup.flush(&mut sup.lock())?;
        Ok(sup)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Recompute the aggregate state and rewrite the file if anything changed.
    fn flush(&self, inner: &mut Inner) -> Result<()> {
        let paused = self.paused.load(Ordering::SeqCst);
        let f = &mut inner.file;
        f.paused = paused;
        f.state = if f.backups.iter().any(|b| b.state == DaemonState::Scanning) {
            DaemonState::Scanning
        } else if f.backups.iter().any(|b| b.state == DaemonState::Uploading) {
            DaemonState::Uploading
        } else if paused {
            DaemonState::Paused
        } else {
            DaemonState::Idle
        };
        f.last_error = f.backups.iter().find_map(|b| b.last_error.clone());
        let mut comparable = f.clone();
        comparable.updated_at = 0;
        if inner.last.as_ref() == Some(&comparable) {
            return Ok(());
        }
        f.updated_at = now();
        write_atomic(
            &state_path(&self.dir),
            &serde_json::to_vec_pretty(&inner.file)?,
        )?;
        inner.last = Some(comparable);
        Ok(())
    }

    fn update(&self, change: impl FnOnce(&mut DaemonFile)) {
        let mut inner = self.lock();
        change(&mut inner.file);
        if let Err(e) = self.flush(&mut inner) {
            eprintln!(
                "warning: cannot write {}: {e}",
                state_path(&self.dir).display()
            );
        }
    }

    /// Persist the limits this daemon judges health by (see [`DaemonFile::limits`]).
    pub fn set_limits(&self, limits: HealthLimits) {
        self.update(|f| f.limits = Some(limits));
    }

    /// Persist the daemon's own Full Disk Access probe result.
    pub fn set_full_disk_access(&self, access: Option<bool>) {
        self.update(|f| f.full_disk_access = access);
    }

    /// Begin supervising another backup (one created while the daemon runs).
    pub fn add_backup(&self, name: &str) {
        self.update(|f| {
            if !f.backups.iter().any(|b| b.name == name) {
                f.backups.push(fresh(name));
            }
        });
    }

    /// Stop reporting a backup that was removed while the daemon runs.
    pub fn remove_backup(&self, name: &str) {
        self.update(|f| f.backups.retain(|b| b.name != name));
    }

    /// Whether `D/paused` existed when last polled.
    #[must_use]
    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    /// Re-read `D/paused` and update the state file if it changed. Call about every second.
    pub fn poll_paused(&self) {
        let now_paused = is_paused(&self.dir);
        if self.paused.swap(now_paused, Ordering::SeqCst) != now_paused {
            self.update(|_| {});
        }
    }

    /// A backup moved to `phase` (`Idle`, `Scanning` or `Uploading`).
    pub fn set_phase(&self, backup: &str, phase: DaemonState) {
        self.update(|f| {
            if let Some(b) = f.backups.iter_mut().find(|b| b.name == backup) {
                b.state = phase;
            }
        });
    }

    /// A backup's pass ended: record the time (on success) or the error, and go idle.
    pub fn finish_pass(&self, backup: &str, error: Option<String>) {
        self.update(|f| {
            if let Some(b) = f.backups.iter_mut().find(|b| b.name == backup) {
                b.state = DaemonState::Idle;
                if error.is_none() {
                    b.last_pass_at = Some(now());
                }
                b.last_error = error;
            }
        });
    }

    /// Record a failure that isn't a pass (a source that can't be watched, say).
    pub fn set_error(&self, backup: &str, error: Option<String>) {
        self.update(|f| {
            if let Some(b) = f.backups.iter_mut().find(|b| b.name == backup) {
                b.state = DaemonState::Idle;
                b.last_error = error;
            }
        });
    }

    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Whether the loops should wind down: [`Self::request_stop`] or SIGTERM/SIGINT.
    #[must_use]
    pub fn should_stop(&self) -> bool {
        self.stop.load(Ordering::SeqCst) || SIGNALED.load(Ordering::SeqCst)
    }

    /// Mark the daemon stopped in the state file.
    pub fn shutdown(&self) {
        let mut inner = self.lock();
        inner.file.state = DaemonState::Stopped;
        for b in &mut inner.file.backups {
            b.state = DaemonState::Stopped;
        }
        inner.file.updated_at = now();
        if let Ok(bytes) = serde_json::to_vec_pretty(&inner.file) {
            let _ = write_atomic(&state_path(&self.dir), &bytes);
        }
    }
}

fn fresh(name: &str) -> BackupActivity {
    BackupActivity {
        name: name.to_string(),
        state: DaemonState::Idle,
        last_pass_at: None,
        last_error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_file_round_trip_and_running() {
        let d = tempfile::tempdir().unwrap();
        let sup = Supervisor::start(d.path(), &["default".into(), "photos".into()]).unwrap();
        let f = read_state(d.path()).unwrap();
        assert_eq!(f.pid, std::process::id());
        assert_eq!(f.state, DaemonState::Idle);
        assert_eq!(f.backups.len(), 2);

        sup.set_phase("photos", DaemonState::Uploading);
        assert_eq!(read_state(d.path()).unwrap().state, DaemonState::Uploading);
        sup.finish_pass("photos", None);
        let f = read_state(d.path()).unwrap();
        assert_eq!(f.state, DaemonState::Idle);
        assert!(f.backups[1].last_pass_at.is_some());
        sup.finish_pass("default", Some("boom".into()));
        let s = status(d.path());
        assert!(s.running);
        assert_eq!(s.pid, Some(std::process::id()));
        assert_eq!(s.last_error.as_deref(), Some("boom"));
        assert!(!state_path(d.path()).with_extension("json.tmp").exists());

        sup.shutdown();
        let s = status(d.path());
        assert!(!s.running && s.state == DaemonState::Stopped, "{s:?}");
    }

    #[test]
    fn dead_pid_is_not_running() {
        let d = tempfile::tempdir().unwrap();
        assert!(!status(d.path()).running, "no file");
        let mut child = std::process::Command::new(if cfg!(windows) { "cmd" } else { "true" })
            .args(if cfg!(windows) {
                vec!["/C", "exit"]
            } else {
                vec![]
            })
            .spawn()
            .unwrap();
        let dead = child.id();
        child.wait().unwrap();
        let sup = Supervisor::start(d.path(), &[]).unwrap();
        let mut f = read_state(d.path()).unwrap();
        drop(sup);
        assert!(status(d.path()).running, "own pid is alive");
        f.pid = dead;
        write_atomic(&state_path(d.path()), &serde_json::to_vec(&f).unwrap()).unwrap();
        #[cfg(unix)]
        assert!(!status(d.path()).running, "dead pid");
        assert!(!pid_alive(0));
        #[cfg(unix)]
        assert!(!pid_alive(u32::MAX));
    }

    #[test]
    fn pause_file_drives_paused_state() {
        let d = tempfile::tempdir().unwrap();
        assert!(!status(d.path()).paused);
        set_paused(d.path(), true).unwrap();
        let s = status(d.path());
        assert!(s.paused && !s.running);

        let sup = Supervisor::start(d.path(), &["default".into()]).unwrap();
        assert!(sup.paused());
        assert_eq!(read_state(d.path()).unwrap().state, DaemonState::Paused);
        // A batch in flight shows as uploading, not paused.
        sup.set_phase("default", DaemonState::Uploading);
        assert_eq!(read_state(d.path()).unwrap().state, DaemonState::Uploading);
        sup.finish_pass("default", None);
        assert_eq!(read_state(d.path()).unwrap().state, DaemonState::Paused);

        set_paused(d.path(), false).unwrap();
        set_paused(d.path(), false).unwrap(); // idempotent
        assert!(sup.paused(), "not seen until polled");
        sup.poll_paused();
        assert!(!sup.paused());
        let f = read_state(d.path()).unwrap();
        assert!(!f.paused && f.state == DaemonState::Idle);
    }

    #[test]
    fn turns_go_in_order_and_a_waiter_can_give_up() {
        let turns = std::sync::Arc::new(Turns::default());
        let first = turns.wait(|| false).unwrap();
        assert!(!turns.others_waiting());
        assert!(turns.wait(|| true).is_none());
        assert!(!turns.others_waiting(), "giving up leaves the queue");
        let second = {
            let turns = std::sync::Arc::clone(&turns);
            std::thread::spawn(move || turns.wait(|| false).map(drop).is_some())
        };
        while !turns.others_waiting() {
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(first);
        // Asking again right away queues behind the one already waiting.
        let again = turns.wait(|| false).unwrap();
        assert!(second.join().unwrap());
        drop(again);
    }

    #[test]
    fn second_daemon_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let first = acquire_lock(d.path()).unwrap();
        let e = acquire_lock(d.path()).unwrap_err().to_string();
        assert!(e.contains("already running"), "{e}");
        drop(first);
        // A child forked by a parallel test can briefly inherit the descriptor: retry.
        let retaken = (0..40).any(|_| {
            acquire_lock(d.path()).is_ok() || {
                std::thread::sleep(std::time::Duration::from_millis(50));
                false
            }
        });
        assert!(retaken, "lock must be free after the first holder drops");
    }

    #[test]
    fn backups_added_later_and_unknown_fields_tolerated() {
        let d = tempfile::tempdir().unwrap();
        let sup = Supervisor::start(d.path(), &[]).unwrap();
        sup.add_backup("late");
        sup.add_backup("late");
        assert_eq!(read_state(d.path()).unwrap().backups.len(), 1);
        let raw = std::fs::read_to_string(state_path(d.path())).unwrap();
        let with_extra = raw.replacen('{', "{\"future\": 1,", 1);
        assert!(serde_json::from_str::<DaemonFile>(&with_extra).is_ok());
    }

    #[test]
    fn running_daemon_reports_its_version_and_older_files_still_read() {
        let d = tempfile::tempdir().unwrap();
        let _sup = Supervisor::start(d.path(), &[]).unwrap();
        assert_eq!(status(d.path()).version.as_deref(), Some(crate::version()));
        // A daemon.json written before the field existed.
        let raw = std::fs::read_to_string(state_path(d.path())).unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        v.as_object_mut().unwrap().remove("version");
        std::fs::write(state_path(d.path()), v.to_string()).unwrap();
        assert!(status(d.path()).running);
        assert_eq!(status(d.path()).version, None);
    }
}
