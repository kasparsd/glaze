//! Reconcile the index with the filesystem, cheaply.
//!
//! 1. Walk the roots (no symlink following; excluded directories are pruned, not descended).
//! 2. For each regular file, one indexed lookup of its stat decides "dirty?" — no content read.
//! 3. Dirty files that were previously uploaded are hashed in parallel; if the content is
//!    unchanged (a touch, a `git checkout`, a restore) only the stat is refreshed and nothing is
//!    re-uploaded. New files are *not* read here at all — they are hashed while being uploaded.
//! 4. All index writes for a scan happen in one transaction.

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
                    report.errors.push(err.to_string());
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            report.seen += 1;
            examine(index, entry.path(), &mut report, &mut candidates)?;
        }
        drop(it);
        report.excluded += pruned.get();
    }
    settle(index, candidates, &mut report)?;
    Ok(report)
}

/// Examine specific paths (from file-watch events). Directories are walked; vanished paths are
/// ignored.
///
/// # Errors
/// On an index error.
pub fn scan_paths(index: &Index, paths: &[PathBuf], excludes: &Excludes) -> Result<ScanReport> {
    let mut report = ScanReport::default();
    let mut candidates = Vec::new();
    for p in paths {
        let Ok(meta) = std::fs::symlink_metadata(p) else {
            continue;
        };
        if excludes.is_excluded(p, meta.is_dir()) {
            report.excluded += 1;
            continue;
        }
        if meta.is_dir() {
            let sub = scan(index, std::slice::from_ref(p), excludes)?;
            merge(&mut report, sub);
        } else if meta.is_file() {
            report.seen += 1;
            examine(index, p, &mut report, &mut candidates)?;
        }
    }
    settle(index, candidates, &mut report)?;
    Ok(report)
}

fn merge(into: &mut ScanReport, other: ScanReport) {
    into.seen += other.seen;
    into.clean += other.clean;
    into.queued += other.queued;
    into.still_pending += other.still_pending;
    into.touched += other.touched;
    into.excluded += other.excluded;
    into.non_utf8 += other.non_utf8;
    into.errors.extend(other.errors);
}

fn examine(
    index: &Index,
    path: &Path,
    report: &mut ScanReport,
    out: &mut Vec<Candidate>,
) -> Result<()> {
    let Some(key) = path.to_str() else {
        report.non_utf8 += 1;
        return Ok(());
    };
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) => {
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

fn settle(index: &Index, candidates: Vec<Candidate>, report: &mut ScanReport) -> Result<()> {
    // Hash only the previously-uploaded candidates, in parallel, to spot content-unchanged touches.
    let touched: Vec<bool> = candidates
        .par_iter()
        .map(|c| match &c.uploaded_sha1 {
            Some(prev) => hash_file(&c.path).is_ok_and(|h| h[..] == prev[..]),
            None => false,
        })
        .collect();

    let tx = index.begin()?;
    for (c, unchanged) in candidates.iter().zip(touched) {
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
