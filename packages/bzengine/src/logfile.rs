//! The daemon's own log file, with size-based rotation.
//!
//! launchd's `StandardOutPath` opens the file itself and keeps writing to that inode, so a
//! rotation done by renaming the file would leave launchd appending to the renamed copy
//! forever. The daemon therefore logs to its file itself: [`redirect`] points the process's
//! stdout and stderr (fds 1 and 2) at the file, and rotation renames the file and redirects
//! again. launchd's `StandardOutPath` points at a separate, tiny file that only catches output
//! from before the redirect (and crashes). On Windows the standard handles are replaced with
//! `SetStdHandle`; Rust's stdout/stderr look the handle up on every write.

use std::path::{Path, PathBuf};

/// Rotate once the log passes this size (about 5 MB).
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;
/// Test override for the size limit, in bytes.
pub const MAX_BYTES_ENV: &str = "BZCLIENT_LOG_MAX_BYTES";

/// The configured limit: [`MAX_BYTES_ENV`] or [`MAX_BYTES`].
#[must_use]
pub fn max_bytes() -> u64 {
    std::env::var(MAX_BYTES_ENV)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(MAX_BYTES)
}

/// `daemon.log` → `daemon.log.1` (the one old copy kept).
#[must_use]
pub fn old_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".1");
    PathBuf::from(s)
}

/// Rename `path` to its old copy (replacing the previous old copy) when it exceeds `max`.
/// Returns whether it rotated. A missing file is not an error.
///
/// # Errors
/// If the rename fails.
pub fn rotate_files(path: &Path, max: u64) -> std::io::Result<bool> {
    match std::fs::metadata(path) {
        Ok(m) if m.len() > max => {
            std::fs::rename(path, old_path(path))?;
            Ok(true)
        }
        Ok(_) => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Open `path` for appending and make it this process's stdout and stderr.
///
/// # Errors
/// If the file can't be opened or the descriptors can't be replaced.
pub fn redirect(path: &Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        for target in [1, 2] {
            // SAFETY: `file` is a valid open descriptor; dup2 atomically replaces fd `target`.
            if unsafe { libc::dup2(file.as_raw_fd(), target) } < 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::IntoRawHandle;
        use windows_sys::Win32::System::Console::{
            SetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
        };
        // The handle must outlive this function: it is the process's stdout and stderr now.
        // A rotation leaves the previous handle open on purpose (one handle per ~5 MB of log):
        // another thread may have looked it up for a write that is still under way, and a
        // closed handle value can be reused by Windows or make `eprintln!` panic. Unix's
        // `dup2` swaps atomically; `SetStdHandle` doesn't.
        let handle = file.into_raw_handle();
        for target in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            // SAFETY: `handle` is a valid open file handle that is never closed.
            if unsafe { SetStdHandle(target, handle.cast()) } == 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
    }
    Ok(())
}

/// Rotate `path` if it is over the limit, then (re)attach stdout/stderr to the fresh file.
/// Returns whether it rotated.
///
/// # Errors
/// If rotating or redirecting fails.
pub fn rotate_and_redirect(path: &Path, max: u64) -> std::io::Result<bool> {
    let rotated = rotate_files(path, max)?;
    if rotated {
        redirect(path)?;
    }
    Ok(rotated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_keeps_one_old_copy_and_only_past_the_limit() {
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("daemon.log");
        assert!(!rotate_files(&log, 10).unwrap(), "missing file");
        std::fs::write(&log, b"0123456789").unwrap();
        assert!(!rotate_files(&log, 10).unwrap(), "at the limit");
        std::fs::write(&log, b"first-generation").unwrap();
        assert!(rotate_files(&log, 10).unwrap());
        assert!(!log.exists());
        assert_eq!(std::fs::read(old_path(&log)).unwrap(), b"first-generation");
        std::fs::write(&log, b"second-generation").unwrap();
        assert!(rotate_files(&log, 10).unwrap());
        assert_eq!(
            std::fs::read(old_path(&log)).unwrap(),
            b"second-generation",
            "the previous old copy is replaced, never accumulated"
        );
    }
}
