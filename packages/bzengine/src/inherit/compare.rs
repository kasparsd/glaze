//! Comparing the official log with this machine (disk, Glaze's index), read-only.
//!
//! Files are only `stat`ed, and read only when `--verify-sha1` asks and size and time already
//! match. The Glaze index is opened with `Index::open_read_only`; no id is allocated.

use super::fold::{PathKind, PathState};
use super::report::{
    ConflictList, Counted, Disk, DiskSample, GlazeCompare, IdDiff, IdElsewhere, Sha1Check,
};
use crate::index::Index;
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::time::UNIX_EPOCH;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PathStyle {
    /// An absolute path on this OS.
    Native,
    /// An absolute path in the other OS's style (`C:\x` on macOS, `/x` on Windows).
    Foreign,
    Other,
}

fn windows_style(p: &str) -> bool {
    let b = p.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || p.starts_with("\\\\")
}

#[must_use]
pub(crate) fn path_style(p: &str) -> PathStyle {
    let win = windows_style(p);
    let posix = p.starts_with('/');
    match (cfg!(windows), win, posix) {
        (true, true, _) | (false, _, true) => PathStyle::Native,
        (true, _, true) | (false, true, _) => PathStyle::Foreign,
        _ => PathStyle::Other,
    }
}

fn ms_of(m: &std::fs::Metadata) -> Option<u64> {
    let d = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(d.as_millis()).ok()
}

fn sha1_of(path: &Path) -> std::io::Result<[u8; 20]> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().into())
}

fn add(c: &mut Counted, bytes: u64) {
    c.count += 1;
    c.bytes += bytes;
}

pub(crate) fn disk(paths: &BTreeMap<String, PathState>, verify_sha1: bool, samples: usize) -> Disk {
    let mut d = Disk {
        os: std::env::consts::OS,
        sha1: verify_sha1.then(Sha1Check::default),
        ..Disk::default()
    };
    for (path, st) in paths {
        if st.kind() != PathKind::Live {
            continue;
        }
        let Some(v) = &st.current else { continue };
        d.live_paths += 1;
        match path_style(path) {
            PathStyle::Foreign => {
                d.foreign += 1;
                continue;
            }
            PathStyle::Other => {
                d.not_absolute += 1;
                continue;
            }
            PathStyle::Native => {}
        }
        let sample = |d: &mut Disk, outcome, disk_size, disk_mod| {
            if d.samples.len() < samples {
                d.samples.push(DiskSample {
                    path: path.clone(),
                    outcome,
                    logged_size: v.size,
                    logged_mod_ms: v.mod_ms,
                    disk_size,
                    disk_mod_ms: disk_mod,
                });
            }
        };
        let md = match std::fs::metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                add(&mut d.missing, v.size);
                sample(&mut d, "missing", None, None);
                continue;
            }
            Err(_) => {
                d.unreadable += 1;
                sample(&mut d, "unreadable", None, None);
                continue;
            }
        };
        if !md.is_file() {
            d.not_a_file += 1;
            sample(&mut d, "not_a_file", Some(md.len()), ms_of(&md));
            continue;
        }
        let disk_mod = ms_of(&md);
        if md.len() != v.size || disk_mod != v.mod_ms {
            add(&mut d.differing, md.len());
            add(&mut d.would_upload, md.len());
            if md.len() == v.size {
                d.size_same_mtime_differs += 1;
            }
            sample(&mut d, "differs", Some(md.len()), disk_mod);
            continue;
        }
        add(&mut d.matching, md.len());
        if let Some(check) = d.sha1.as_mut() {
            match (&v.sha1, &v.parts) {
                (Some(logged), _) => match sha1_of(Path::new(path)) {
                    Ok(h) if &h == logged => check.same += 1,
                    Ok(_) => {
                        check.content_differs += 1;
                        // Counted as matching above; undo, it will be uploaded.
                        d.matching.count -= 1;
                        d.matching.bytes -= md.len();
                        add(&mut d.would_upload, md.len());
                        sample(&mut d, "content_differs", Some(md.len()), disk_mod);
                        continue;
                    }
                    Err(_) => check.read_errors += 1,
                },
                _ => check.unverifiable_large += 1,
            }
        }
        add(&mut d.would_import, md.len());
    }
    d.compared = d.live_paths > 0;
    d
}

pub(crate) fn glaze(
    paths: &BTreeMap<String, PathState>,
    index: Option<&Path>,
    samples: usize,
) -> GlazeCompare {
    let mut g = GlazeCompare {
        state: "not_requested",
        ..GlazeCompare::default()
    };
    let Some(index) = index else { return g };
    g.index = Some(index.display().to_string());
    if !index.is_file() {
        g.state = "no_profile";
        return g;
    }
    let ix = match Index::open_for_report(index) {
        Ok(ix) => ix,
        Err(e) => {
            g.state = "unreadable";
            g.error = Some(e.to_string());
            return g;
        }
    };
    let mut diff: ConflictList<IdDiff> = ConflictList::default();
    let mut elsewhere: ConflictList<IdElsewhere> = ConflictList::default();
    for (path, st) in paths {
        let Some(&official) = st.file_ids.first() else {
            continue;
        };
        g.compared += 1;
        let mine = match ix.file_id_of(path) {
            Ok(m) => m,
            Err(e) => {
                g.state = "unreadable";
                g.error = Some(e.to_string());
                return g;
            }
        };
        match mine {
            Some(m) if m == official => g.same_id += 1,
            Some(m) => {
                diff.count += 1;
                if diff.samples.len() < samples {
                    diff.samples.push(IdDiff {
                        path: path.clone(),
                        official: format!("{official:016x}"),
                        glaze: format!("{m:016x}"),
                    });
                }
            }
            None => g.unknown_to_glaze += 1,
        }
        match ix.path_of_file_id(official) {
            Ok(Some(other)) if &other != path => {
                elsewhere.count += 1;
                if elsewhere.samples.len() < samples {
                    elsewhere.samples.push(IdElsewhere {
                        path: path.clone(),
                        file_id: format!("{official:016x}"),
                        glaze_path: other,
                    });
                }
            }
            Ok(_) => {}
            Err(e) => {
                g.state = "unreadable";
                g.error = Some(e.to_string());
                return g;
            }
        }
    }
    g.state = "compared";
    g.different_id = diff;
    g.id_on_other_path = elsewhere;
    g
}
