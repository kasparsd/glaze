//! Reconcile the index with the filesystem, cheaply.
//!
//! 1. Walk the roots (no symlink following; excluded directories are pruned, not descended).
//! 2. For each regular file, one indexed lookup of its stat decides "dirty?" — no content read.
//! 3. Dirty files that were previously uploaded are hashed in parallel; if the content is
//!    unchanged (a touch, a `git checkout`, a restore) only the stat is refreshed and nothing is
//!    re-uploaded. New files are *not* read here at all — they are hashed while being uploaded.
//! 4. All index writes for a scan happen in one transaction.

use crate::drives::DriveCache;
use crate::error::Result;
use crate::excludes::Excludes;
use crate::index::{FileState, Index, Stat};
use rayon::prelude::*;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanReport {
    /// Regular files examined.
    pub seen: u64,
    /// Files whose stat matched the index: skipped with zero I/O.
    pub clean: u64,
    /// Files newly queued for upload (new, or changed since last indexed).
    pub queued: u64,
    /// Files already queued (pending or previously refused) whose stat is unchanged: no write.
    pub still_pending: u64,
    /// Previously uploaded files whose stat changed but content did not.
    pub touched: u64,
    /// Entries pruned by exclude rules (directories count once).
    pub excluded: u64,
    /// Paths skipped because they are not valid UTF-8.
    pub non_utf8: u64,
    /// Per-path errors (permission denied, vanished mid-scan, …); the scan continues.
    pub errors: Vec<String>,
}

/// Streaming SHA-1 of a file's content.
///
/// # Errors
/// If the file cannot be read.
pub fn hash_file(path: &Path) -> std::io::Result<[u8; 20]> {
    use sha1::{Digest, Sha1};
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha1::new();
    thread_local! {
        static HASH_BUF: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    HASH_BUF.with(|cell| {
        let mut buf = cell.borrow_mut();
        buf.resize(1 << 20, 0);
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        Ok(h.finalize().into())
    })
}

struct Candidate {
    path: PathBuf,
    key: String,
    stat: Stat,
    /// SHA-1 of the last uploaded version, if any: such files are hashed to detect touches.
    uploaded_sha1: Option<Vec<u8>>,
}

/// Scan `roots` (files or directories) and update the index.
///
/// # Errors
/// On an index error. Filesystem errors are collected in the report instead.
pub fn scan(index: &Index, roots: &[PathBuf], excludes: &Excludes) -> Result<ScanReport> {
    let mut report = ScanReport::default();
    let mut candidates = Vec::new();
    let mut unreadable = Vec::new();
    let mut drives = DriveCache::default();
    scan_roots(
        index,
        roots,
        excludes,
        &mut report,
        &mut candidates,
        &mut unreadable,
        &mut drives,
    )?;
    settle(index, candidates, &unreadable, true, drives, &mut report)?;
    Ok(report)
}

fn scan_roots(
    index: &Index,
    roots: &[PathBuf],
    excludes: &Excludes,
    report: &mut ScanReport,
    candidates: &mut Vec<Candidate>,
    unreadable: &mut Vec<(String, String)>,
    drives: &mut DriveCache,
) -> Result<()> {
    for root in roots {
        let pruned = std::cell::Cell::new(0u64);
        let walker = walkdir::WalkDir::new(root).follow_links(false).into_iter();
        let mut it = walker.filter_entry(|e| {
            // Never prune the root itself, even if a rule would match it.
            let keep = e.depth() == 0 || !excludes.is_excluded(e.path(), e.file_type().is_dir());
            if !keep {
                pruned.set(pruned.get() + 1);
            }
            keep
        });
        loop {
            let entry = match it.next() {
                None => break,
                Some(Ok(e)) => e,
                Some(Err(err)) => {
                    let path = err
                        .path()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_else(|| root.to_string_lossy().into_owned());
                    let reason = err
                        .io_error()
                        .map(std::string::ToString::to_string)
                        .unwrap_or_else(|| err.to_string());
                    unreadable.push((path, reason));
                    report.errors.push(err.to_string());
                    continue;
                }
            };
            if (entry.depth() == 0 || entry.file_type().is_file())
                && !entry.file_type().is_symlink()
            {
                let _ = drives.drive_of(entry.path());
            }
            if !entry.file_type().is_file() {
                continue;
            }
            report.seen += 1;
            examine(index, entry.path(), report, candidates, unreadable)?;
        }
        drop(it);
        report.excluded += pruned.get();
    }
    Ok(())
}

/// Examine specific paths (from file-watch events). Directories are walked; vanished paths are
/// ignored.
///
/// # Errors
/// On an index error.
pub fn scan_paths(index: &Index, paths: &[PathBuf], excludes: &Excludes) -> Result<ScanReport> {
    let mut report = ScanReport::default();
    let mut candidates = Vec::new();
    let mut unreadable = Vec::new();
    let mut drives = DriveCache::default();
    for p in paths {
        let Ok(meta) = std::fs::symlink_metadata(p) else {
            continue;
        };
        if excludes.is_excluded(p, meta.is_dir()) {
            report.excluded += 1;
            continue;
        }
        if meta.is_dir() {
            scan_roots(
                index,
                std::slice::from_ref(p),
                excludes,
                &mut report,
                &mut candidates,
                &mut unreadable,
                &mut drives,
            )?;
        } else if meta.is_file() {
            let _ = drives.drive_of(p);
            report.seen += 1;
            examine(index, p, &mut report, &mut candidates, &mut unreadable)?;
        }
    }
    settle(index, candidates, &unreadable, false, drives, &mut report)?;
    Ok(report)
}

fn examine(
    index: &Index,
    path: &Path,
    report: &mut ScanReport,
    out: &mut Vec<Candidate>,
    unreadable: &mut Vec<(String, String)>,
) -> Result<()> {
    let Some(key) = path.to_str() else {
        report.non_utf8 += 1;
        return Ok(());
    };
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) => {
            unreadable.push((key.to_string(), e.to_string()));
            report.errors.push(format!("{key}: {e}"));
            return Ok(());
        }
    };
    let stat = Stat::of(&meta);
    let row = index.get(key)?;
    match row {
        Some(r) if r.state == FileState::Uploaded && r.stat == stat => report.clean += 1,
        Some(r) if r.stat == stat => report.still_pending += 1,
        Some(r) => out.push(Candidate {
            path: path.to_path_buf(),
            key: key.to_string(),
            stat,
            uploaded_sha1: if r.state == FileState::Uploaded {
                r.sha1
            } else {
                None
            },
        }),
        None => out.push(Candidate {
            path: path.to_path_buf(),
            key: key.to_string(),
            stat,
            uploaded_sha1: None,
        }),
    }
    Ok(())
}

fn settle(
    index: &Index,
    candidates: Vec<Candidate>,
    unreadable: &[(String, String)],
    full_scan: bool,
    drives: DriveCache,
    report: &mut ScanReport,
) -> Result<()> {
    // Hash only the previously-uploaded candidates, in parallel, to spot content-unchanged touches.
    let touched: Vec<bool> = candidates
        .par_iter()
        .map(|c| match &c.uploaded_sha1 {
            Some(prev) => hash_file(&c.path).is_ok_and(|h| h[..] == prev[..]),
            None => false,
        })
        .collect();

    let tx = index.begin()?;
    let now = chrono::Utc::now().timestamp();
    for drive in drives.into_observed() {
        index.record_drive(&drive, now)?;
    }
    if full_scan {
        index.replace_unreadable(unreadable)?;
    } else {
        for (path, reason) in unreadable {
            index.mark_unreadable(path, reason)?;
        }
    }
    for (c, unchanged) in candidates.iter().zip(touched) {
        if !full_scan {
            index.clear_unreadable(&c.key)?;
        }
        if unchanged {
            index.refresh_stat(&c.key, &c.stat)?;
            report.touched += 1;
        } else {
            index.mark_pending(&c.key, &c.stat)?;
            report.queued += 1;
        }
    }
    tx.commit()?;
    Ok(())
}
