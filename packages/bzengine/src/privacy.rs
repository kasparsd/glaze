//! macOS Full Disk Access probe. Without it a backup silently skips Mail, Messages, Safari and
//! other protected data, so health reports it as its own condition rather than burying it
//! among per-file read errors.
//!
//! The probe tries to read a TCC-protected path directly: `EPERM` means access is denied,
//! success means it is granted, and anything else (notably `ENOENT`: the user never used that
//! app) is inconclusive.

use std::path::{Path, PathBuf};

/// Paths under the home directory that TCC protects, best probe first. A file read and a
/// directory listing are both gated by Full Disk Access.
fn probes(home: &Path) -> Vec<(PathBuf, bool)> {
    vec![
        (home.join("Library/Safari/Bookmarks.plist"), false),
        (home.join("Library/Mail"), true),
        (home.join("Library/Messages"), true),
    ]
}

/// Turn one probe result into "has access": `Some(true)` granted, `Some(false)` denied, `None`
/// inconclusive.
#[must_use]
pub fn classify(r: &std::io::Result<()>) -> Option<bool> {
    match r {
        Ok(()) => Some(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) if is_eperm(e) => Some(false),
        Err(_) => None,
    }
}

fn is_eperm(e: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        e.raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(not(unix))]
    {
        let _ = e;
        false
    }
}

/// Probe `home`: the first conclusive probe decides.
#[must_use]
pub fn probe_home(home: &Path) -> Option<bool> {
    probes(home).into_iter().find_map(|(path, dir)| {
        let r = if dir {
            std::fs::read_dir(&path).map(|_| ())
        } else {
            std::fs::File::open(&path).and_then(|mut f| {
                use std::io::Read;
                f.read(&mut [0u8; 1]).map(|_| ())
            })
        };
        classify(&r)
    })
}

/// Env override for the probe: `granted`, `denied` or `unknown`.
pub const OVERRIDE_ENV: &str = "BZCLIENT_FULL_DISK_ACCESS";

/// Whether this process has Full Disk Access. Always `None` off macOS (there is nothing to
/// grant) or when no protected path exists to try.
#[must_use]
pub fn full_disk_access() -> Option<bool> {
    // Test and support hook: `granted`, `denied` or `unknown` replaces the probe, so end-to-end
    // runs don't depend on which terminal launched them.
    match std::env::var(OVERRIDE_ENV).ok().as_deref() {
        Some("granted") => return Some(true),
        Some("denied") => return Some(false),
        Some("unknown") => return None,
        _ => {}
    }
    if cfg!(target_os = "macos") {
        probe_home(&dirs_home()?)
    } else {
        None
    }
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn os(code: i32) -> std::io::Result<()> {
        Err(std::io::Error::from_raw_os_error(code))
    }

    #[cfg(unix)]
    #[test]
    fn classifies_probe_results() {
        assert_eq!(classify(&Ok(())), Some(true));
        assert_eq!(classify(&os(libc::EPERM)), Some(false));
        assert_eq!(classify(&os(libc::ENOENT)), None);
        assert_eq!(classify(&os(libc::EIO)), None);
    }

    #[test]
    fn an_empty_home_is_inconclusive_and_a_readable_probe_grants() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(probe_home(home.path()), None);
        std::fs::create_dir_all(home.path().join("Library/Mail")).unwrap();
        assert_eq!(probe_home(home.path()), Some(true));
    }
}
