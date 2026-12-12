//! macOS Full Disk Access probe. Without it a backup silently skips Mail, Messages, Safari and
//! other protected data, so health reports it as its own condition rather than burying it
//! among per-file read errors.
//!
//! The probe tries to read each TCC-protected place directly: `EPERM` means access is denied,
//! success means it is granted, and anything else (notably `ENOENT`: the user never used that
//! app) is inconclusive. Each place is reported on its own, because macOS 27.3 lets a person allow
//! chosen folders instead of everything, and the app says exactly what still can't be read.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// A protected place the probe tries: what the person calls it, where it is, and whether a
/// file read (`false`) or a directory listing (`true`) is the test.
struct Probe {
    id: &'static str,
    name: &'static str,
    rel: &'static str,
    dir: bool,
    /// Opening it without Full Disk Access makes macOS ask a question of its own (the Photos
    /// library asks for Photos permission). Such a place is opened only once every other place is
    /// readable; until then it is reported as refused if it is there.
    asks: bool,
}

/// Places under the home directory that TCC protects. Full Disk Access opens all of them. Since
/// macOS 27.3 a person can instead allow chosen folders only, so each place is reported on its own.
const PROBES: &[Probe] = &[
    Probe { id: "mail", name: "Mail", rel: "Library/Mail", dir: true, asks: false },
    Probe { id: "messages", name: "Messages", rel: "Library/Messages", dir: true, asks: false },
    Probe { id: "safari", name: "Safari", rel: "Library/Safari/Bookmarks.plist", dir: false, asks: false },
    Probe { id: "photos", name: "Photos library", rel: "Pictures/Photos Library.photoslibrary", dir: true, asks: true },
];

/// One protected place and whether this process can read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Place {
    pub id: &'static str,
    pub name: &'static str,
    pub path: PathBuf,
    /// `Some(true)` readable, `Some(false)` refused (EPERM), `None` inconclusive (not there).
    pub readable: Option<bool>,
}

/// `bzclient access --json`: this process's access to each protected place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AccessReport {
    pub v: u32,
    /// `false` if any place is refused, `true` if every place that exists is readable, `null`
    /// when no place could be tried.
    pub full_disk_access: Option<bool>,
    pub places: Vec<Place>,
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

fn try_read(path: &Path, dir: bool) -> std::io::Result<()> {
    if dir {
        std::fs::read_dir(path).map(|_| ())
    } else {
        std::fs::File::open(path).and_then(|mut f| {
            use std::io::Read;
            f.read(&mut [0u8; 1]).map(|_| ())
        })
    }
}

/// Every protected place under `home`, each tried on its own. A place that would make macOS ask
/// (the Photos library) is opened only when every other place is readable: the status poll runs
/// all the time and must never put up a permission alert.
#[must_use]
pub fn places(home: &Path) -> Vec<Place> {
    places_with(home, try_read)
}

fn places_with(home: &Path, read: impl Fn(&Path, bool) -> std::io::Result<()>) -> Vec<Place> {
    let quiet: Vec<Place> = PROBES
        .iter()
        .filter(|p| !p.asks)
        .map(|p| {
            let path = home.join(p.rel);
            let readable = classify(&read(&path, p.dir));
            Place { id: p.id, name: p.name, path, readable }
        })
        .collect();
    let safe_to_open = quiet.iter().all(|p| p.readable != Some(false)) && quiet.iter().any(|p| p.readable == Some(true));
    PROBES
        .iter()
        .map(|p| {
            if let Some(q) = quiet.iter().find(|q| q.id == p.id) {
                return q.clone();
            }
            let path = home.join(p.rel);
            let readable = if safe_to_open {
                classify(&read(&path, p.dir))
            } else if path.symlink_metadata().is_ok() {
                // There, and not openable without the alert: refused for our purposes.
                Some(false)
            } else {
                None
            };
            Place { id: p.id, name: p.name, path, readable }
        })
        .collect()
}

/// The overall answer from the places: any refusal means no (a partial grant is still a gap).
#[must_use]
pub fn summarize(places: &[Place]) -> Option<bool> {
    if places.iter().any(|p| p.readable == Some(false)) {
        Some(false)
    } else if places.iter().any(|p| p.readable == Some(true)) {
        Some(true)
    } else {
        None
    }
}

/// Probe `home`: `false` if any protected place is refused.
#[must_use]
pub fn probe_home(home: &Path) -> Option<bool> {
    summarize(&places(home))
}

/// The report for `home`, with the env override applied to the summary.
#[must_use]
pub fn report(home: &Path) -> AccessReport {
    let places = if cfg!(target_os = "macos") {
        places(home)
    } else {
        Vec::new()
    };
    let full_disk_access = overridden().unwrap_or_else(|| summarize(&places));
    AccessReport { v: 1, full_disk_access, places }
}

fn overridden() -> Option<Option<bool>> {
    match std::env::var(OVERRIDE_ENV).ok().as_deref() {
        Some("granted") => Some(Some(true)),
        Some("denied") => Some(Some(false)),
        Some("unknown") => Some(None),
        _ => None,
    }
}

/// Env override for the probe: `granted`, `denied` or `unknown`.
pub const OVERRIDE_ENV: &str = "BZCLIENT_FULL_DISK_ACCESS";

/// Whether this process has Full Disk Access. Always `None` off macOS (there is nothing to
/// grant) or when no protected path exists to try.
#[must_use]
pub fn full_disk_access() -> Option<bool> {
    // Test and support hook: `granted`, `denied` or `unknown` replaces the probe, so end-to-end
    // runs don't depend on which terminal launched them.
    if let Some(v) = overridden() {
        return v;
    }
    if cfg!(target_os = "macos") {
        probe_home(&dirs_home()?)
    } else {
        None
    }
}

/// Whether backing up `sources` reaches data only Full Disk Access opens: a source that holds a
/// protected place (the home folder, `/`, ...) or lies inside one (`~/Library`, the Photos
/// library). Documents or an external drive don't need it, so Glaze doesn't ask.
#[must_use]
pub fn sources_need_full_disk_access(sources: &[String], home: &Path) -> bool {
    let protected = [home.join("Library"), home.join("Pictures/Photos Library.photoslibrary")];
    sources.iter().any(|s| {
        let path = match s.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None if s == "~" => home.to_path_buf(),
            None => PathBuf::from(s),
        };
        protected.iter().any(|p| p.starts_with(&path) || path.starts_with(p))
    })
}

pub(crate) fn dirs_home() -> Option<PathBuf> {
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

    #[test]
    fn every_place_is_reported_and_absent_ones_are_inconclusive() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("Library/Messages")).unwrap();
        let p = places(home.path());
        let ids: Vec<_> = p.iter().map(|x| x.id).collect();
        assert_eq!(ids, ["mail", "messages", "safari", "photos"]);
        assert_eq!(p[1].readable, Some(true));
        assert!(p.iter().filter(|x| x.id != "messages").all(|x| x.readable.is_none()));
    }

    #[cfg(unix)]
    #[test]
    fn only_sources_that_reach_protected_data_need_full_disk_access() {
        let home = Path::new("/Users/me");
        let needs = |s: &[&str]| {
            let v: Vec<String> = s.iter().map(|x| (*x).to_string()).collect();
            sources_need_full_disk_access(&v, home)
        };
        assert!(!needs(&["/Users/me/Documents/bruno", "~/Desktop", "/Volumes/Photos SSD"]));
        assert!(!needs(&[]));
        assert!(!needs(&["/Users/me/Pictures/Holiday"]), "Pictures itself isn't protected");
        assert!(needs(&["/Users/me"]), "the home folder holds Mail and Messages");
        assert!(needs(&["~"]));
        assert!(needs(&["/"]));
        assert!(needs(&["/Users/me/Library/Mail"]));
        assert!(needs(&["~/Pictures/Photos Library.photoslibrary"]));
        assert!(needs(&["/Users/me/Pictures"]), "holds the Photos library");
        assert!(!needs(&["/Users/me/Librarything"]), "whole components only");
    }

    #[test]
    fn the_photos_library_is_never_opened_while_anything_is_refused() {
        // Opening it without Full Disk Access puts up macOS's Photos permission alert.
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("Pictures/Photos Library.photoslibrary")).unwrap();
        let opened = std::cell::RefCell::new(Vec::new());
        let refuse_mail = |path: &Path, _dir: bool| {
            opened.borrow_mut().push(path.to_path_buf());
            if path.ends_with("Library/Mail") { os(libc::EPERM) } else { os(libc::ENOENT) }
        };
        let p = places_with(home.path(), refuse_mail);
        assert!(!opened.borrow().iter().any(|x| x.ends_with("Photos Library.photoslibrary")));
        assert_eq!(p.iter().find(|x| x.id == "photos").unwrap().readable, Some(false), "there, so refused");

        opened.borrow_mut().clear();
        let grant_all = |path: &Path, _dir: bool| {
            opened.borrow_mut().push(path.to_path_buf());
            if path.ends_with("Library/Mail") { Ok(()) } else { os(libc::ENOENT) }
        };
        let p = places_with(home.path(), grant_all);
        assert!(opened.borrow().iter().any(|x| x.ends_with("Photos Library.photoslibrary")), "opened once access is in");
        assert_eq!(p.iter().find(|x| x.id == "photos").unwrap().readable, None);
    }

    fn place(id: &'static str, readable: Option<bool>) -> Place {
        Place { id, name: id, path: PathBuf::from(id), readable }
    }

    #[test]
    fn one_refused_place_means_no_access() {
        // A folders-only grant (macOS 27.3): some places open, some refused.
        assert_eq!(summarize(&[place("mail", Some(false)), place("photos", Some(true))]), Some(false));
        assert_eq!(summarize(&[place("mail", Some(true)), place("photos", None)]), Some(true));
        assert_eq!(summarize(&[place("mail", None)]), None);
        assert_eq!(summarize(&[]), None);
    }

    #[test]
    fn the_report_is_versioned_json() {
        let home = tempfile::tempdir().unwrap();
        let json = serde_json::to_value(report(home.path())).unwrap();
        assert_eq!(json["v"], 1);
        assert!(json["places"].is_array());
    }
}
