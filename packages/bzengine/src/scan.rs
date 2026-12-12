//! Reconcile the index with the filesystem, cheaply.
//!
//! 1. Walk the roots (no symlink following; excluded directories are pruned, not descended).
//! 2. For each regular file, one indexed lookup of its stat decides "dirty?" — no content read.
//! 3. Dirty files that were previously uploaded are hashed in parallel; if the content is
//!    unchanged (a touch, a `git checkout`, a restore) only the stat is refreshed and nothing is
//!    re-uploaded. New files are *not* read here at all — they are hashed while being uploaded.
//! 4. All index writes for a scan happen in one transaction.
//! 5. A full scan that finished without errors also tombstones files that are gone (see
//!    [`tombstone_missing`] for the safety rules); [`scan_events`] does the same for the paths a
//!    watcher reports as removed.

use crate::drives::DriveCache;
use crate::error::Result;
use crate::excludes::Excludes;
use crate::index::{FileState, Index, Stat, StoredDrive};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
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
    /// Uploaded files found gone from disk and tombstoned. A file that never finished uploading
    /// and vanished just leaves the index and is not counted.
    pub deleted: u64,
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
    /// Whether the modification time differs from the uploaded version's (an attribute-only
    /// change does not: the official client writes nothing for it, CONFIRMED).
    mtime_changed: bool,
}

/// What one walk collects.
#[derive(Default)]
struct Walk {
    candidates: Vec<Candidate>,
    unreadable: Vec<(String, String)>,
    drives: DriveCache,
    /// Hashes of the regular files seen, so a deletion pass needs no list of paths in memory.
    /// A collision can only hide a deletion until the next scan, never invent one.
    seen: HashSet<u64>,
    /// Files with nothing to compare (new, changed with no upload to compare to, back after a
    /// deletion) are queued as they are met, a batch at a time, instead of being held until the
    /// walk ends: a first scan of a million files would otherwise keep a million paths.
    queue: Vec<(String, Stat)>,
    /// Files seen by the walk whose `stat` is still to do: see [`Walk::stat_batch`].
    to_stat: Vec<PathBuf>,
    /// A full scan replaces the unreadable list as a whole; a partial one clears single paths.
    full: bool,
}

/// How many queued files go into one transaction.
const QUEUE_BATCH: usize = 8192;

/// How many files are `stat`ed together.
const STAT_BATCH: usize = 2048;

/// The threads that `stat` a batch. A `stat` of a file in a deep tree is a path lookup and often a
/// wait for the disk, so a few in flight finish a scan sooner and cost the same CPU. A few, so a
/// background rescan doesn't take every core.
fn stat_pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        let n = std::thread::available_parallelism().map_or(2, std::num::NonZeroUsize::get);
        rayon::ThreadPoolBuilder::new()
            .num_threads(n.clamp(1, 4))
            .thread_name(|i| format!("scan-stat-{i}"))
            .build()
            .expect("a thread pool")
    })
}

impl Walk {
    fn new(full: bool) -> Self {
        Walk {
            full,
            ..Walk::default()
        }
    }

    /// `stat` the files held by the walk (in parallel) and examine each, in walk order.
    fn stat_batch(&mut self, index: &Index, report: &mut ScanReport) -> Result<()> {
        if self.to_stat.is_empty() {
            return Ok(());
        }
        let paths = std::mem::take(&mut self.to_stat);
        let metas: Vec<std::io::Result<std::fs::Metadata>> =
            stat_pool().install(|| paths.par_iter().map(std::fs::metadata).collect());
        for (path, meta) in paths.iter().zip(metas) {
            examine(index, path, meta, report, self)?;
        }
        Ok(())
    }

    /// Queue the held files for upload now.
    fn flush(&mut self, index: &Index, report: &mut ScanReport) -> Result<()> {
        if self.queue.is_empty() {
            return Ok(());
        }
        let tx = index.begin()?;
        for (key, stat) in self.queue.drain(..) {
            if !self.full {
                index.clear_unreadable(&key)?;
            }
            index.mark_pending(&key, &stat)?;
            report.queued += 1;
        }
        tx.commit()?;
        Ok(())
    }
}

fn path_hash(path: &str) -> u64 {
    // `DefaultHasher::new()` has fixed keys: the same within one scan, which is all that is needed.
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    h.finish()
}

/// Scan `roots` (files or directories) and update the index. `roots` are the sources that are
/// present now. A scan that finishes without errors also tombstones the indexed files under
/// them that are gone (see [`tombstone_missing`]).
///
/// # Errors
/// On an index error. Filesystem errors are collected in the report instead.
pub fn scan(index: &Index, roots: &[PathBuf], excludes: &Excludes) -> Result<ScanReport> {
    let mut report = ScanReport::default();
    let mut walk = Walk::new(true);
    scan_roots(index, roots, excludes, &mut report, &mut walk)?;
    let plan = Some(Tombstoning { roots, excludes });
    settle(index, walk, plan, &mut report)?;
    Ok(report)
}

fn scan_roots(
    index: &Index,
    roots: &[PathBuf],
    excludes: &Excludes,
    report: &mut ScanReport,
    walk: &mut Walk,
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
                    walk.unreadable.push((path, reason));
                    report.errors.push(err.to_string());
                    continue;
                }
            };
            if entry.depth() == 0 && !entry.file_type().is_symlink() {
                let _ = walk.drives.drive_of(entry.path());
            } else if entry.file_type().is_file() {
                let _ = walk.drives.drive_of_file(entry.path());
            }
            if !entry.file_type().is_file() {
                continue;
            }
            report.seen += 1;
            walk.to_stat.push(entry.into_path());
            if walk.to_stat.len() >= STAT_BATCH {
                walk.stat_batch(index, report)?;
            }
        }
        drop(it);
        walk.stat_batch(index, report)?;
        report.excluded += pruned.get();
    }
    Ok(())
}

/// Examine specific paths (from file-watch events). Directories are walked; vanished paths are
/// ignored here ([`scan_events`] handles them).
///
/// # Errors
/// On an index error.
pub fn scan_paths(index: &Index, paths: &[PathBuf], excludes: &Excludes) -> Result<ScanReport> {
    let mut report = ScanReport::default();
    let mut walk = Walk::new(false);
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
                &mut walk,
            )?;
        } else if meta.is_file() {
            let _ = walk.drives.drive_of_file(p);
            report.seen += 1;
            examine(index, p, std::fs::metadata(p), &mut report, &mut walk)?;
        }
    }
    settle(index, walk, None, &mut report)?;
    Ok(report)
}

/// [`scan_paths`] for a watcher's events, plus the removals among them: a reported path that is
/// gone is tombstoned under the same rules as a full scan (see [`tombstone_missing`]): it is
/// under a present root, its volume is mounted, it is not unreadable or excluded, and a stat says
/// not found. A removed directory covers every indexed file under it.
///
/// # Errors
/// On an index error.
pub fn scan_events(
    index: &Index,
    roots: &[PathBuf],
    paths: &[PathBuf],
    excludes: &Excludes,
) -> Result<ScanReport> {
    let mut report = scan_paths(index, paths, excludes)?;
    let gone: Vec<&PathBuf> = paths
        .iter()
        .filter(|p| is_not_found(&std::fs::symlink_metadata(p)))
        .collect();
    if gone.is_empty() {
        return Ok(report);
    }
    let stored = index.drives()?;
    let absent = absent_set(index)?;
    let present: Vec<&PathBuf> = roots.iter().filter(|r| root_usable(r, &absent)).collect();
    let mut volumes = VolumeCheck::default();
    let tx = index.begin()?;
    let now = chrono::Utc::now().timestamp();
    for p in gone {
        let Some(root) = present.iter().find(|r| p.starts_with(r)) else {
            continue;
        };
        let Some(key) = p.to_str() else { continue };
        let rows = index.live_files_under(key, |_| true)?;
        for (path, _) in rows {
            if may_tombstone(index, &path, root, excludes, &stored, &mut volumes)?
                && index.tombstone(&path, now)?
            {
                report.deleted += 1;
            }
        }
    }
    tx.commit()?;
    Ok(report)
}

fn examine(
    index: &Index,
    path: &Path,
    meta: std::io::Result<std::fs::Metadata>,
    report: &mut ScanReport,
    walk: &mut Walk,
) -> Result<()> {
    let Some(key) = path.to_str() else {
        report.non_utf8 += 1;
        return Ok(());
    };
    let meta = match meta {
        Ok(m) => m,
        Err(e) => {
            walk.unreadable.push((key.to_string(), e.to_string()));
            report.errors.push(format!("{key}: {e}"));
            return Ok(());
        }
    };
    walk.seen.insert(path_hash(key));
    let stat = Stat::of(&meta);
    let row = index.get(key)?;
    // Only a previously uploaded file whose stat changed needs its content read (to tell a touch
    // from an edit); everything else that is dirty is queued at once.
    let queue = match row {
        // Back after a deletion: queue it again whatever its stat says, as a new version (a
        // touch-only refresh would leave the log saying `-`).
        Some(r) if r.deleted_at.is_some() => true,
        Some(r) if r.state == FileState::Uploaded && r.stat == stat => {
            report.clean += 1;
            return Ok(());
        }
        Some(r) if r.stat == stat => {
            report.still_pending += 1;
            return Ok(());
        }
        Some(r) if r.state == FileState::Uploaded => {
            walk.candidates.push(Candidate {
                path: path.to_path_buf(),
                key: key.to_string(),
                stat,
                uploaded_sha1: r.sha1,
                mtime_changed: r.stat.mtime_ns != stat.mtime_ns,
            });
            return Ok(());
        }
        Some(_) | None => true,
    };
    if queue {
        walk.queue.push((key.to_string(), stat));
        if walk.queue.len() >= QUEUE_BATCH {
            walk.flush(index, report)?;
        }
    }
    Ok(())
}

/// A full scan's deletion pass: the roots it covered and the rules in force.
struct Tombstoning<'a> {
    roots: &'a [PathBuf],
    excludes: &'a Excludes,
}

fn settle(
    index: &Index,
    mut walk: Walk,
    plan: Option<Tombstoning<'_>>,
    report: &mut ScanReport,
) -> Result<()> {
    walk.flush(index, report)?;
    let Walk {
        candidates,
        unreadable,
        drives,
        seen,
        ..
    } = walk;
    let full_scan = plan.is_some();
    // Hash only the previously-uploaded candidates, in parallel, to spot content-unchanged touches.
    let touched: Vec<bool> = candidates
        .par_iter()
        .map(|c| match &c.uploaded_sha1 {
            Some(prev) => hash_file(&c.path).is_ok_and(|h| h[..] == prev[..]),
            None => false,
        })
        .collect();

    crate::failpoint::hit("scan.walked");
    let tx = index.begin()?;
    let now = chrono::Utc::now().timestamp();
    for drive in drives.into_observed() {
        index.record_drive(&drive, now)?;
    }
    if full_scan {
        index.replace_unreadable(&unreadable)?;
    } else {
        for (path, reason) in &unreadable {
            index.mark_unreadable(path, reason)?;
        }
    }
    for (c, unchanged) in candidates.iter().zip(touched) {
        if !full_scan {
            index.clear_unreadable(&c.key)?;
        }
        if unchanged {
            index.refresh_stat(&c.key, &c.stat)?;
            if c.mtime_changed {
                // The official client logs a new modification time as a `=` line (`dp-`)
                // against the path's own earlier upload, and sends nothing (CONFIRMED).
                let stamp = chrono::DateTime::from_timestamp(now, 0)
                    .unwrap_or_default()
                    .format("%Y%m%d%H%M%S")
                    .to_string();
                index.log_touched(&c.key, &c.stat, &stamp)?;
            }
            report.touched += 1;
        } else {
            index.mark_pending(&c.key, &c.stat)?;
            report.queued += 1;
        }
    }
    // Only a scan that walked everything and met no error may say a file is gone.
    if let Some(plan) = plan.filter(|_| report.errors.is_empty()) {
        tombstone_missing(index, &plan, &seen, now, report)?;
    }
    crate::failpoint::hit("scan.before_commit");
    tx.commit()?;
    Ok(())
}

fn is_not_found<T>(r: &std::io::Result<T>) -> bool {
    r.as_ref()
        .err()
        .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

fn absent_set(index: &Index) -> Result<HashSet<String>> {
    Ok(index.absent_roots()?.into_iter().map(|(p, _)| p).collect())
}

/// A root is usable for deletion only if it is present right now and not recorded as absent.
fn root_usable(root: &Path, absent: &HashSet<String>) -> bool {
    root.to_str().is_some_and(|r| !absent.contains(r)) && std::fs::symlink_metadata(root).is_ok()
}

/// Mark the indexed files under the scanned roots that were not seen and are gone from disk.
///
/// Safety rules (issue #1). A file is tombstoned only if all hold:
/// - the scan walked every root and met no error (the caller checks it: a partial or errored
///   scan never gets here);
/// - its root is present and not in `absent_roots`, so an unplugged drive is never "deleted";
/// - the volume under it is the one that was recorded there: a share that is no longer mounted
///   leaves an empty folder behind, and the files under it must not read as deleted;
/// - it is not recorded as unreadable, nor under an unreadable directory (unreadable is not
///   deleted);
/// - it is not excluded now, nor under an excluded directory: a path that became excluded by a
///   rule change is left alone (what the official client does is unknown, spec §4);
/// - a final `stat` says it is not found (not "permission denied", not "not a directory").
///
/// Each one gets its `-` line in the same transaction (`Index::tombstone`).
fn tombstone_missing(
    index: &Index,
    plan: &Tombstoning<'_>,
    seen: &HashSet<u64>,
    now: i64,
    report: &mut ScanReport,
) -> Result<()> {
    let stored = index.drives()?;
    let absent = absent_set(index)?;
    let mut volumes = VolumeCheck::default();
    for root in plan.roots.iter().filter(|r| root_usable(r, &absent)) {
        let Some(root_key) = root.to_str() else {
            continue;
        };
        let missing = index.live_files_under(root_key, |p| !seen.contains(&path_hash(p)))?;
        for (path, _) in missing {
            if may_tombstone(index, &path, root, plan.excludes, &stored, &mut volumes)?
                && index.tombstone(&path, now)?
            {
                report.deleted += 1;
            }
        }
    }
    Ok(())
}

/// The per-file part of the safety rules: everything but "the scan was complete".
fn may_tombstone(
    index: &Index,
    path: &str,
    root: &Path,
    excludes: &Excludes,
    stored: &[StoredDrive],
    volumes: &mut VolumeCheck,
) -> Result<bool> {
    let p = Path::new(path);
    if !p.starts_with(root) || !volumes.mounted(stored, p) {
        return Ok(false);
    }
    if index.is_unreadable_under(p)? {
        return Ok(false);
    }
    if excludes.is_excluded(p, false)
        || p.ancestors()
            .skip(1)
            .take_while(|a| *a != root && a.starts_with(root))
            .any(|a| excludes.is_excluded(a, true))
    {
        return Ok(false);
    }
    Ok(is_not_found(&std::fs::symlink_metadata(p)))
}

/// A recorded volume root as plain path text. Windows records roots in the verbatim form
/// (`\\?\C:\`, `\\?\UNC\server\share`), which never prefixes the plain paths the index holds,
/// so without this the volume check would find no recorded volume and skip itself.
fn plain(root: &Path) -> PathBuf {
    match root.to_str().and_then(crate::profile::simplify_verbatim) {
        Some(simple) if cfg!(windows) => PathBuf::from(simple),
        _ => root.to_path_buf(),
    }
}

/// Is the volume recorded under a path the one mounted there now? Memoised per mount point.
#[derive(Default)]
struct VolumeCheck {
    by_mount: HashMap<PathBuf, bool>,
}

impl VolumeCheck {
    fn mounted(&mut self, stored: &[StoredDrive], path: &Path) -> bool {
        // The deepest recorded mount point above the path: the volume the file lived on.
        let Some(deepest) = stored
            .iter()
            .filter(|s| path.starts_with(plain(&s.drive.root)))
            .map(|s| &s.drive.root)
            .max_by_key(|r| r.components().count())
        else {
            return true; // no recorded volume to compare with
        };
        *self.by_mount.entry(deepest.clone()).or_insert_with(|| {
            crate::drives::drive_of(deepest).is_ok_and(|now| {
                stored
                    .iter()
                    .any(|s| &s.drive.root == deepest && s.drive.id == now.id)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drives::Drive;

    fn uploaded(ix: &Index, path: &Path) {
        let stat = Stat::of(&std::fs::metadata(path).unwrap());
        let key = path.to_str().unwrap();
        ix.mark_pending(key, &stat).unwrap();
        ix.mark_uploaded(key, &stat, &[1; 20], b"tag").unwrap();
    }

    /// No exclusions at all. The official defaults skip `AppData\Local\Temp` on Windows, where
    /// the tests' temp directories live, which would hide what these tests check.
    fn ex() -> Excludes {
        Excludes::new(Vec::new(), &[], &[]).unwrap()
    }

    #[test]
    fn files_under_a_mount_point_whose_volume_is_not_mounted_are_not_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let share = dir.path().join("share");
        std::fs::create_dir_all(&share).unwrap();
        let file = share.join("f.txt");
        std::fs::write(&file, "x").unwrap();
        let ix = Index::open_in_memory().unwrap();
        uploaded(&ix, &file);
        // The index remembers a network volume mounted at `share`; what is there now is an
        // empty folder on the local disk, which has another id.
        let share_drive = Drive {
            id: "uuid-0000-share".into(),
            label: "Share".into(),
            root: share.clone(),
            stable: true,
        };
        ix.record_drive(&share_drive, 1).unwrap();
        std::fs::remove_file(&file).unwrap();

        let r = scan(&ix, std::slice::from_ref(&share), &ex()).unwrap();
        assert_eq!(r.deleted, 0);
        assert!(ix
            .get(file.to_str().unwrap())
            .unwrap()
            .unwrap()
            .deleted_at
            .is_none());

        // The same files with a record of the volume that really is there (a first scan stores
        // it): a deletion.
        let ix = Index::open_in_memory().unwrap();
        std::fs::write(&file, "x").unwrap();
        uploaded(&ix, &file);
        scan(&ix, std::slice::from_ref(&share), &ex()).unwrap();
        std::fs::remove_file(&file).unwrap();
        let r = scan(&ix, std::slice::from_ref(&share), &ex()).unwrap();
        assert_eq!(r.deleted, 1);
    }

    #[test]
    fn a_scan_bigger_than_the_stat_and_queue_batches_queues_every_file_once() {
        let dir = tempfile::tempdir().unwrap();
        let n = QUEUE_BATCH + STAT_BATCH + 17;
        for d in 0..9 {
            std::fs::create_dir_all(dir.path().join(format!("d{d}"))).unwrap();
        }
        for i in 0..n {
            std::fs::write(dir.path().join(format!("d{}/f{i}", i % 9)), [b'x'; 3]).unwrap();
        }
        let ix = Index::open_in_memory().unwrap();
        let roots = [dir.path().to_path_buf()];
        let r = scan(&ix, &roots, &ex()).unwrap();
        assert_eq!(
            (r.seen, r.queued, r.clean, r.still_pending),
            (n as u64, n as u64, 0, 0)
        );
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        let c = ix.counts().unwrap();
        assert_eq!((c.total, c.pending), (n as u64, n as u64));
        // Again: all are known and waiting, nothing is queued twice.
        let r = scan(&ix, &roots, &ex()).unwrap();
        assert_eq!((r.seen, r.queued, r.still_pending), (n as u64, 0, n as u64));
        // Uploaded files are clean, and a changed one is queued while the rest stay clean.
        let all: Vec<(String, Stat)> = ix.pending().unwrap();
        for (p, st) in &all {
            ix.mark_uploaded(p, st, &[7; 20], b"tag").unwrap();
        }
        std::fs::write(dir.path().join("d3/f3"), b"longer content").unwrap();
        let r = scan(&ix, &roots, &ex()).unwrap();
        assert_eq!((r.clean, r.queued + r.touched), (n as u64 - 1, 1));
    }

    #[test]
    fn a_file_in_a_scan_batch_that_vanished_is_a_warning_not_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), "x").unwrap();
        std::os::unix::fs::symlink(dir.path().join("gone"), dir.path().join("broken")).unwrap();
        let ix = Index::open_in_memory().unwrap();
        let r = scan(&ix, &[dir.path().to_path_buf()], &ex()).unwrap();
        // The link is not a regular file: it is not looked at, and the file is queued.
        assert_eq!((r.seen, r.queued), (1, 1));
        assert!(r.errors.is_empty());
    }

    #[test]
    fn the_range_for_files_under_a_root_does_not_catch_siblings() {
        let ix = Index::open_in_memory().unwrap();
        let sep = std::path::MAIN_SEPARATOR;
        for p in [
            format!("{sep}r{sep}a"),
            format!("{sep}r{sep}d{sep}b"),
            format!("{sep}r2{sep}c"),
            format!("{sep}r.txt"),
        ] {
            ix.mark_pending(&p, &Stat::default()).unwrap();
        }
        let under = |root: &str| -> Vec<String> {
            let mut v: Vec<String> = ix
                .live_files_under(root, |_| true)
                .unwrap()
                .into_iter()
                .map(|(p, _)| p)
                .collect();
            v.sort();
            v
        };
        assert_eq!(under(&format!("{sep}r")).len(), 2);
        assert_eq!(under(&format!("{sep}r{sep}")).len(), 2);
        assert_eq!(under(&format!("{sep}r.txt")).len(), 1);
        assert_eq!(under(&sep.to_string()).len(), 4);
    }
}
