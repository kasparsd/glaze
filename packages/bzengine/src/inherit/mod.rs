//! Inheriting a backup from the official client, stage 1: a read-only look at its local state.
//!
//! Backblaze calls the feature "Inherit Backup State"; Glaze uses the same word. Later (stage 2,
//! blocked on the `bz_comb` capture) Glaze will adopt the official client's hguid, take over its
//! `bz_done` log and carry on from it. This module is stage 1: it reads
//! `bzdata/bzbackup/bzdatacenter/bz_done_YYYYMMDD_<n>.dat`, folds the lines into per-path state,
//! compares that with the disk and with Glaze's own index, and reports what the log's columns
//! really look like against the values Glaze ASSUMES (docs/protocol/spec.md §4).
//!
//! **Read-only.** Files are opened with `File::open` (read-only), directories are only listed,
//! nothing is created, locked, renamed or written. `bzfileids.dat` is never opened: its format
//! is not documented (the client binary has `bzfileids_from_all_bzdone` strings, which suggests
//! it can be rebuilt from `bz_done`), so only its presence and size are reported. The Glaze
//! index is opened with `Index::open_read_only` and no fileId is allocated. Reading may update a
//! file's access time, as any read does.

mod apply;
mod census;
mod compare;
mod fold;
mod report;
mod state;

pub use apply::{
    inherit_apply, official_in, running_official_processes, ApplyError, ApplyReport, ApplyRequest,
    DayImported, FilesImported, IdsImported, APPLY_REPORT_KIND, APPLY_REPORT_VERSION,
    OFFICIAL_PROCESSES,
};

pub use report::{
    ActionCensus, Anomalies, BzFileIds, Census, ChunkNumbers, ConflictList, Conflicts, Counted,
    DayFileReport, Days, Disk, DiskSample, GlazeCompare, IdDiff, IdElsewhere, IdPaths,
    InheritReport, Lines, PathCounts, PathIds, Sha1Check, Source, Unparsed, UnparsedSample,
    Verdict, NOTHING_CHANGED, REPORT_KIND, REPORT_VERSION,
};

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// Samples kept per list unless `--samples` says otherwise.
pub const DEFAULT_SAMPLES: usize = 20;

#[derive(Debug, thiserror::Error)]
pub enum InheritError {
    #[error("{}: no such directory", .0.display())]
    NotFound(PathBuf),
    #[error("{}: permission denied", .0.display())]
    PermissionDenied(PathBuf),
    #[error("{}: not a Backblaze bzdata folder (no bzbackup/bzdatacenter inside)", .0.display())]
    NotBzdata(PathBuf),
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

fn io_err(path: &Path, e: std::io::Error) -> InheritError {
    match e.kind() {
        std::io::ErrorKind::NotFound => InheritError::NotFound(path.to_path_buf()),
        std::io::ErrorKind::PermissionDenied => InheritError::PermissionDenied(path.to_path_buf()),
        _ => InheritError::Io {
            path: path.to_path_buf(),
            source: e,
        },
    }
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Stored samples per list (`--samples`).
    pub samples: usize,
    /// Hash files whose size and time match and compare with the logged SHA-1 (`--verify-sha1`).
    pub verify_sha1: bool,
    /// The Glaze index to compare fileIds with (`<profile>/index.sqlite`), if any.
    pub glaze_index: Option<PathBuf>,
}

/// The official client's `bzdata` folder on this OS, where it keeps its state. `None` on a
/// platform the official client doesn't run on.
#[must_use]
pub fn default_bzdata() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        Some(PathBuf::from("/Library/Backblaze.bzpkg/bzdata"))
    } else if cfg!(windows) {
        Some(PathBuf::from(r"C:\ProgramData\Backblaze\bzdata"))
    } else {
        None
    }
}

/// One `bz_done_YYYYMMDD_<n>.dat` found.
#[derive(Clone, Debug)]
pub struct DayFile {
    pub name: String,
    pub day: String,
    pub split: u32,
    pub path: PathBuf,
    pub bytes: u64,
}

/// What [`locate`] found.
#[derive(Clone, Debug)]
pub struct Located {
    pub bzdata: PathBuf,
    pub datacenter: PathBuf,
    /// Oldest day first, then by split number.
    pub files: Vec<DayFile>,
    pub skipped: Vec<String>,
    pub bzfileids: BzFileIds,
}

fn parse_day_name(name: &str) -> Option<(String, u32)> {
    let rest = name.strip_prefix("bz_done_")?.strip_suffix(".dat")?;
    let (day, split) = rest.split_once('_')?;
    if day.len() != 8
        || !day.bytes().all(|b| b.is_ascii_digit())
        || split.is_empty()
        || !split.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some((day.to_string(), split.parse().ok()?))
}

/// Find the state inside a `bzdata` folder. Only lists directories and reads metadata.
///
/// # Errors
/// If the folder is missing, unreadable, or has no `bzbackup/bzdatacenter` in it.
pub fn locate(bzdata: &Path) -> Result<Located, InheritError> {
    let md = std::fs::metadata(bzdata).map_err(|e| io_err(bzdata, e))?;
    if !md.is_dir() {
        return Err(InheritError::NotBzdata(bzdata.to_path_buf()));
    }
    let bzbackup = bzdata.join("bzbackup");
    let datacenter = bzbackup.join("bzdatacenter");
    let rd = match std::fs::read_dir(&datacenter) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // Say "permission denied" if the folder above can't be listed at all.
            if let Err(e2) = std::fs::read_dir(bzdata) {
                return Err(io_err(bzdata, e2));
            }
            return Err(InheritError::NotBzdata(bzdata.to_path_buf()));
        }
        Err(e) => return Err(io_err(&datacenter, e)),
    };
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    for entry in rd {
        let entry = entry.map_err(|e| io_err(&datacenter, e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("bz_done") {
            continue;
        }
        let meta = entry.metadata().map_err(|e| io_err(&entry.path(), e))?;
        match parse_day_name(&name) {
            Some((day, split)) if meta.is_file() => files.push(DayFile {
                name,
                day,
                split,
                path: entry.path(),
                bytes: meta.len(),
            }),
            _ => skipped.push(name),
        }
    }
    files.sort_by(|a, b| (&a.day, a.split, &a.name).cmp(&(&b.day, b.split, &b.name)));
    skipped.sort();
    let ids = bzbackup.join("bzfileids.dat");
    let (state, bytes) = match std::fs::metadata(&ids) {
        Ok(m) => ("present", Some(m.len())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => ("absent", None),
        Err(_) => ("unreadable", None),
    };
    Ok(Located {
        bzdata: bzdata.to_path_buf(),
        datacenter,
        files,
        skipped,
        bzfileids: BzFileIds {
            path: ids.display().to_string(),
            state,
            bytes,
            opened: false,
        },
    })
}

/// Read one line, keeping at most [`fold::MAX_LINE`] bytes. Returns `(had_newline, too_long)`,
/// or `None` at the end of the file.
fn read_line<R: BufRead>(r: &mut R, buf: &mut Vec<u8>) -> std::io::Result<Option<(bool, bool)>> {
    buf.clear();
    let mut too_long = false;
    let mut any = false;
    loop {
        let (used, found) = {
            let avail = r.fill_buf()?;
            if avail.is_empty() {
                return Ok(any.then_some((false, too_long)));
            }
            any = true;
            let pos = avail.iter().position(|&b| b == b'\n');
            let chunk = &avail[..pos.unwrap_or(avail.len())];
            if !too_long {
                let room = fold::MAX_LINE - buf.len();
                if chunk.len() > room {
                    buf.extend_from_slice(&chunk[..room]);
                    too_long = true;
                } else {
                    buf.extend_from_slice(chunk);
                }
            }
            (pos.map_or(avail.len(), |p| p + 1), pos.is_some())
        };
        r.consume(used);
        if found {
            return Ok(Some((true, too_long)));
        }
    }
}

/// Read, fold and compare. See the module docs: nothing is written.
///
/// # Errors
/// If the folder can't be read ([`InheritError`]). Bad lines are not errors.
pub fn inherit_dry_run(bzdata: &Path, opts: &Options) -> Result<InheritReport, InheritError> {
    let loc = locate(bzdata)?;
    let samples = opts.samples;
    let mut ing = fold::Ingest::new(samples);
    let mut files = Vec::new();
    for f in &loc.files {
        let idx = ing.add_file(&f.name);
        let file = std::fs::File::open(&f.path).map_err(|e| io_err(&f.path, e))?;
        let mut r = BufReader::with_capacity(1 << 20, file);
        let mut buf = Vec::new();
        let (mut n, mut error) = (0u64, None);
        loop {
            match read_line(&mut r, &mut buf) {
                Ok(Some((nl, long))) => {
                    n += 1;
                    ing.feed(idx, n, &buf, !nl, long);
                }
                Ok(None) => break,
                Err(e) => {
                    error = Some(e.to_string());
                    break;
                }
            }
        }
        files.push(DayFileReport {
            name: f.name.clone(),
            day: f.day.clone(),
            split: f.split,
            bytes: f.bytes,
            lines: n,
            error,
        });
    }
    let folded = ing.finish(samples);
    let disk = compare::disk(&folded.paths, opts.verify_sha1, samples);
    let glaze = compare::glaze(&folded.paths, opts.glaze_index.as_deref(), samples);
    let mut days: Vec<&str> = loc.files.iter().map(|f| f.day.as_str()).collect();
    days.dedup();
    Ok(InheritReport {
        v: REPORT_VERSION,
        kind: REPORT_KIND,
        read_only: true,
        note: NOTHING_CHANGED,
        source: Source {
            bzdata: loc.bzdata.display().to_string(),
            datacenter: loc.datacenter.display().to_string(),
            os: std::env::consts::OS,
            skipped_names: loc.skipped,
        },
        bzfileids: loc.bzfileids,
        days: Days {
            count: days.len(),
            first: days.first().map(|d| (*d).to_string()),
            last: days.last().map(|d| (*d).to_string()),
        },
        files,
        lines: folded.lines,
        unparsed: folded.unparsed,
        paths: folded.counts,
        max_file_id: folded.max_file_id.map(|i| format!("{i:016x}")),
        conflicts: folded.conflicts,
        anomalies: folded.anomalies,
        disk,
        glaze,
        census: folded.census,
    })
}

/// Fold log text already in memory (tests and tools); no files are involved.
#[must_use]
pub fn inherit_from_text(text: &str, samples: usize) -> InheritReport {
    let mut ing = fold::Ingest::new(samples);
    let idx = ing.add_file("(text)");
    let mut n = 0;
    let mut rest = text;
    while !rest.is_empty() {
        let (line, tail, nl) = match rest.split_once('\n') {
            Some((l, t)) => (l, t, true),
            None => (rest, "", false),
        };
        n += 1;
        ing.feed(idx, n, line.as_bytes(), !nl, false);
        rest = tail;
    }
    let folded = ing.finish(samples);
    InheritReport {
        v: REPORT_VERSION,
        kind: REPORT_KIND,
        read_only: true,
        note: NOTHING_CHANGED,
        source: Source {
            bzdata: String::new(),
            datacenter: String::new(),
            os: std::env::consts::OS,
            skipped_names: Vec::new(),
        },
        bzfileids: BzFileIds {
            path: String::new(),
            state: "absent",
            bytes: None,
            opened: false,
        },
        days: Days {
            count: 0,
            first: None,
            last: None,
        },
        files: Vec::new(),
        lines: folded.lines,
        unparsed: folded.unparsed,
        paths: folded.counts,
        max_file_id: folded.max_file_id.map(|i| format!("{i:016x}")),
        conflicts: folded.conflicts,
        anomalies: folded.anomalies,
        disk: Disk {
            os: std::env::consts::OS,
            ..Disk::default()
        },
        glaze: compare::glaze(&folded.paths, None, samples),
        census: folded.census,
    }
}
