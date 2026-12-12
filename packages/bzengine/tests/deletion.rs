//! Local deletion detection: a file gone from disk is tombstoned and logged as `-` once, and
//! never when the evidence is weak (absent root, partial or errored scan, unreadable, excluded).

use bzengine::bzdone::{self, sync_files};
use bzengine::excludes::Excludes;
use bzengine::index::Index;
use bzengine::scan::{scan, scan_events, ScanReport};
use bzengine::upload::{commit_batch, UploadJob, UploadOptions};
use bzkit::bzdone::{Action, Line};
use bzkit::crypto::{self, KeyPair};
use bzkit::livewire;
use chrono::TimeZone;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Not the system temp directory: on macOS and Windows that is a folder backups always skip.
fn tempdir() -> std::io::Result<tempfile::TempDir> {
    tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR"))
}

const HGUID: &str = "0123456789abcdef01234567";
const CVT: &str = "c000_v0001418_t0012";
/// 2026-12-07 22:58:36 UTC.
const WHEN: i64 = 1_796_684_316;

fn keys() -> &'static KeyPair {
    static K: OnceLock<KeyPair> = OnceLock::new();
    K.get_or_init(|| crypto::generate_rsa_keypair(2048).unwrap())
}

fn opts() -> UploadOptions {
    UploadOptions {
        small_max: 100,
        batch_max_files: 3,
        batch_max_bytes: 150,
        batch_flush_bytes: 150,
        large_min: 3000,
        part_bytes: 1024,
    }
}

struct Env {
    _dir: tempfile::TempDir,
    root: PathBuf,
    ix: Index,
}

fn env() -> Env {
    let dir = tempdir().unwrap();
    let root = dir.path().join("data");
    std::fs::create_dir_all(&root).unwrap();
    Env {
        root,
        ix: Index::open_in_memory().unwrap(),
        _dir: dir,
    }
}

fn excludes() -> Excludes {
    Excludes::with_defaults(&[], &[]).unwrap()
}

fn roots(e: &Env) -> Vec<PathBuf> {
    vec![e.root.clone()]
}

fn key(p: &Path) -> &str {
    p.to_str().unwrap()
}

/// Upload everything pending in `ix`, as one accepted pass at `secs`.
fn upload_pending(ix: &Index, secs: i64) {
    let Some(mut job) = UploadJob::plan_at(ix, HGUID, &keys().public_key, &opts(), secs).unwrap()
    else {
        return;
    };
    let fg = livewire::fguid(HGUID, 0, CVT, chrono::Utc.timestamp_opt(secs, 0).unwrap()).unwrap();
    let failed = HashSet::new();
    for b in 0..job.batch_count() {
        let sealed = job.seal(b, &failed).unwrap();
        if !sealed.is_empty() {
            commit_batch(ix, &sealed, &fg, CVT, &failed).unwrap();
        }
    }
}

/// Write `files` under the root, scan, upload.
fn backed_up(e: &Env, files: &[(&str, &str)]) {
    for (name, text) in files {
        let p = e.root.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    scan(&e.ix, &roots(e), &excludes()).unwrap();
    upload_pending(&e.ix, WHEN);
}

fn lines(ix: &Index) -> Vec<Line> {
    ix.done_lines()
        .unwrap()
        .iter()
        .map(|(_, l)| Line::parse(l).unwrap())
        .collect()
}

fn count(ix: &Index, action: Action) -> usize {
    lines(ix).iter().filter(|l| l.action == action).count()
}

fn rescan(e: &Env) -> ScanReport {
    let r = scan(&e.ix, &roots(e), &excludes()).unwrap();
    late(&e.ix);
    r
}

/// The moment, a day and a bit after the tombstones the tests make, at which `-` lines are due.
fn after_grace() -> i64 {
    chrono::Utc::now().timestamp() + bzdone::DELETION_GRACE_SECS
}

/// Write the `-` lines that are due once the grace has passed. The scan itself writes none (a
/// line waits until its tombstone is a day old, see `Index::log_due_deletions`).
fn late(ix: &Index) {
    ix.log_due_deletions(after_grace()).unwrap();
}

#[test]
fn a_deletion_is_logged_after_a_days_grace_not_at_the_scan() {
    let e = env();
    backed_up(&e, &[("a.txt", "alpha")]);
    let now = chrono::Utc::now().timestamp();
    assert_eq!(e.ix.log_due_deletions(now).unwrap(), 0);
    std::fs::remove_file(e.root.join("a.txt")).unwrap();
    let r = scan(&e.ix, &roots(&e), &excludes()).unwrap();
    assert_eq!(r.deleted, 1);
    assert_eq!(
        count(&e.ix, Action::Deleted),
        0,
        "no `-` line in the pass after a deletion"
    );
    // Still listed and restorable meanwhile.
    assert!(e.ix.has_restorable(key(&e.root.join("a.txt"))).unwrap());
    assert_eq!(
        e.ix.log_due_deletions(now + 3600).unwrap(),
        0,
        "an hour on: inside the grace"
    );
    assert_eq!(count(&e.ix, Action::Deleted), 0);
    late(&e.ix);
    late(&e.ix);
    assert_eq!(count(&e.ix, Action::Deleted), 1, "written once");
}

#[test]
fn each_file_waits_for_its_own_grace() {
    let e = env();
    backed_up(&e, &[("a.txt", "alpha"), ("b.txt", "beta")]);
    let tx = e.ix.begin().unwrap();
    assert!(e.ix.tombstone(key(&e.root.join("a.txt")), WHEN).unwrap());
    assert!(e
        .ix
        .tombstone(key(&e.root.join("b.txt")), WHEN + 7200)
        .unwrap());
    tx.commit().unwrap();
    let g = bzdone::DELETION_GRACE_SECS;
    assert_eq!(e.ix.log_due_deletions(WHEN + g - 1).unwrap(), 0);
    assert_eq!(e.ix.log_due_deletions(WHEN + g).unwrap(), 1, "only a.txt");
    assert_eq!(e.ix.log_due_deletions(WHEN + g + 3600).unwrap(), 0);
    assert_eq!(e.ix.log_due_deletions(WHEN + g + 7200).unwrap(), 1, "b.txt");
    assert_eq!(count(&e.ix, Action::Deleted), 2);
}

#[test]
fn a_deleted_file_is_tombstoned_with_one_minus_line_and_keeps_its_versions() {
    let e = env();
    backed_up(&e, &[("a.txt", "alpha"), ("b.txt", "beta")]);
    let a = e.root.join("a.txt");
    let id = e.ix.file_id_of(key(&a)).unwrap().unwrap();
    std::fs::remove_file(&a).unwrap();

    let r = rescan(&e);
    assert_eq!((r.deleted, r.queued), (1, 0));
    let row = e.ix.get(key(&a)).unwrap().unwrap();
    assert!(row.deleted_at.is_some());
    assert!(e
        .ix
        .get(key(&e.root.join("b.txt")))
        .unwrap()
        .unwrap()
        .deleted_at
        .is_none());

    let all = lines(&e.ix);
    let minus: Vec<_> = all.iter().filter(|l| l.action == Action::Deleted).collect();
    assert_eq!(minus.len(), 1);
    assert_eq!((minus[0].file_id, minus[0].path.as_str()), (id, key(&a)));
    // The official `-` line carries size 0 and no times (CONFIRMED, capture).
    assert_eq!((minus[0].size, minus[0].mod_ms), (0, None));

    // `ls` still lists it, tombstoned, with its version restorable.
    let listed = e.ix.restorable_files(None).unwrap();
    let entry = listed.iter().find(|f| f.path == key(&a)).unwrap();
    assert!(entry.deleted_at.is_some());
    assert_eq!(e.ix.versions(key(&a)).unwrap().len(), 1);

    // The queue and the counters see it as deleted, not pending.
    let c = e.ix.counts().unwrap();
    assert_eq!((c.total, c.uploaded, c.pending, c.deleted), (2, 2, 0, 1));
    assert!(e.ix.pending().unwrap().is_empty());

    // A second scan says nothing more.
    let r = rescan(&e);
    assert_eq!(r.deleted, 0);
    assert_eq!(count(&e.ix, Action::Deleted), 1);
}

#[test]
fn a_recreated_file_is_revived_and_uploads_a_new_plus_line_with_the_same_file_id() {
    let e = env();
    backed_up(&e, &[("a.txt", "alpha")]);
    let a = e.root.join("a.txt");
    let id = e.ix.file_id_of(key(&a)).unwrap().unwrap();
    std::fs::remove_file(&a).unwrap();
    rescan(&e);

    std::fs::write(&a, "alpha again").unwrap();
    let r = rescan(&e);
    assert_eq!(r.queued, 1);
    assert!(e.ix.get(key(&a)).unwrap().unwrap().deleted_at.is_none());
    assert_eq!(e.ix.pending().unwrap().len(), 1);
    upload_pending(&e.ix, WHEN + 60);

    let actions: Vec<_> = lines(&e.ix).iter().map(|l| (l.action, l.file_id)).collect();
    assert_eq!(
        actions,
        [
            (Action::Added, id),
            (Action::Deleted, id),
            (Action::Added, id)
        ]
    );
    assert_eq!(e.ix.versions(key(&a)).unwrap().len(), 2);

    // Gone again: a new `-`, once.
    std::fs::remove_file(&a).unwrap();
    rescan(&e);
    rescan(&e);
    assert_eq!(count(&e.ix, Action::Deleted), 2);
}

#[test]
fn a_tombstoned_file_that_reappears_unchanged_is_uploaded_again_as_a_new_version() {
    // ASSUMED (spec §4): the log says `-`, and the official client has no "undelete" record we
    // know of, so the old version is not just reinstated: a new `+` is written.
    let e = env();
    backed_up(&e, &[("a.txt", "alpha")]);
    let a = e.root.join("a.txt");
    // Tombstone it while the file is still there with the very same stat and content.
    let tx = e.ix.begin().unwrap();
    assert!(e.ix.tombstone(key(&a), WHEN + 5).unwrap());
    tx.commit().unwrap();
    late(&e.ix);
    assert_eq!(count(&e.ix, Action::Deleted), 1);

    let r = rescan(&e);
    assert_eq!((r.clean, r.touched, r.queued), (0, 0, 1));
    assert!(e.ix.get(key(&a)).unwrap().unwrap().deleted_at.is_none());
    upload_pending(&e.ix, WHEN + 60);
    assert_eq!(count(&e.ix, Action::Added), 2);
    assert_eq!(e.ix.versions(key(&a)).unwrap().len(), 2);
}

#[test]
fn nothing_is_deleted_under_a_root_listed_as_absent_or_not_scanned() {
    let e = env();
    let other = e.root.parent().unwrap().join("other");
    std::fs::create_dir_all(&other).unwrap();
    backed_up(&e, &[("a.txt", "alpha")]);
    std::fs::write(other.join("o.txt"), "omega").unwrap();
    let both = vec![e.root.clone(), other.clone()];
    scan(&e.ix, &both, &excludes()).unwrap();
    upload_pending(&e.ix, WHEN);
    std::fs::remove_file(e.root.join("a.txt")).unwrap();
    std::fs::remove_file(other.join("o.txt")).unwrap();

    // `other` was not scanned (its drive was away when the plan was made): untouched.
    let r = scan(&e.ix, &roots(&e), &excludes()).unwrap();
    assert_eq!(r.deleted, 1);
    assert!(e
        .ix
        .get(key(&other.join("o.txt")))
        .unwrap()
        .unwrap()
        .deleted_at
        .is_none());

    // Revive `a`, then record `other` as absent while a caller still passes it as a root.
    std::fs::write(e.root.join("a.txt"), "alpha two").unwrap();
    rescan(&e);
    std::fs::remove_file(e.root.join("a.txt")).unwrap();
    e.ix.note_absent_roots(&[other.to_string_lossy().into_owned()], &[], WHEN)
        .unwrap();
    let r = scan(&e.ix, &both, &excludes()).unwrap();
    assert_eq!(r.deleted, 1, "only the present root's file");
    assert!(e
        .ix
        .get(key(&other.join("o.txt")))
        .unwrap()
        .unwrap()
        .deleted_at
        .is_none());

    // Back and scanned fine: now it counts.
    e.ix.note_absent_roots(&[], &[other.to_string_lossy().into_owned()], WHEN)
        .unwrap();
    let r = scan(&e.ix, &both, &excludes()).unwrap();
    assert_eq!(r.deleted, 1);
    assert!(e
        .ix
        .get(key(&other.join("o.txt")))
        .unwrap()
        .unwrap()
        .deleted_at
        .is_some());
}

#[cfg(unix)]
#[test]
fn an_errored_scan_and_unreadable_paths_delete_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let e = env();
    backed_up(
        &e,
        &[
            ("a.txt", "alpha"),
            ("locked/x.txt", "ex"),
            ("b/c.txt", "see"),
        ],
    );
    let locked = e.root.join("locked");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(&locked).is_ok() {
        // Running as root: permissions don't bite, so there is no error to provoke.
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    std::fs::remove_file(e.root.join("a.txt")).unwrap();

    let r = rescan(&e);
    assert!(!r.errors.is_empty());
    assert_eq!(r.deleted, 0, "a scan with an error says nothing is gone");
    assert!(e
        .ix
        .get(key(&e.root.join("a.txt")))
        .unwrap()
        .unwrap()
        .deleted_at
        .is_none());
    assert_eq!(
        e.ix.get(key(&locked.join("x.txt")))
            .unwrap()
            .unwrap()
            .deleted_at,
        None,
        "unreadable is not deleted"
    );
    assert_eq!(count(&e.ix, Action::Deleted), 0);

    // Readable again: the pending deletion is found, the locked file is still there.
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    let r = rescan(&e);
    assert_eq!(r.deleted, 1);
    assert_eq!(count(&e.ix, Action::Deleted), 1);
}

#[test]
fn a_path_recorded_unreadable_is_not_deleted_by_a_watcher_event() {
    let e = env();
    backed_up(&e, &[("a.txt", "alpha")]);
    let a = e.root.join("a.txt");
    std::fs::remove_file(&a).unwrap();
    e.ix.mark_unreadable(key(&a), "permission denied").unwrap();
    let r = scan_events(&e.ix, &roots(&e), std::slice::from_ref(&a), &excludes()).unwrap();
    assert_eq!(r.deleted, 0);
    e.ix.clear_unreadable(key(&a)).unwrap();
    let r = scan_events(&e.ix, &roots(&e), &[a], &excludes()).unwrap();
    assert_eq!(r.deleted, 1);
}

#[test]
fn a_path_that_became_excluded_is_not_deleted_whether_or_not_it_still_exists() {
    let e = env();
    backed_up(&e, &[("build/out.dat", "obj"), ("keep.txt", "keep")]);
    let out = e.root.join("build").join("out.dat");
    let now_excluded = Excludes::with_defaults(&["**/build/**".into()], &[]).unwrap();

    // Still on disk, but no longer walked.
    let r = scan(&e.ix, &roots(&e), &now_excluded).unwrap();
    assert_eq!(r.deleted, 0);
    // Gone from disk too: still not ours to call, the rule change came first.
    std::fs::remove_file(&out).unwrap();
    let r = scan(&e.ix, &roots(&e), &now_excluded).unwrap();
    assert_eq!(r.deleted, 0);
    assert!(e.ix.get(key(&out)).unwrap().unwrap().deleted_at.is_none());
    assert_eq!(count(&e.ix, Action::Deleted), 0);
}

#[test]
fn a_pending_file_that_vanishes_before_its_first_upload_just_leaves_the_queue() {
    let e = env();
    std::fs::write(e.root.join("p.txt"), "pending").unwrap();
    rescan(&e);
    assert_eq!(e.ix.pending().unwrap().len(), 1);
    std::fs::remove_file(e.root.join("p.txt")).unwrap();
    let r = rescan(&e);
    assert_eq!(r.deleted, 0, "nothing was backed up, nothing to report");
    assert!(e.ix.pending().unwrap().is_empty());
    assert!(e.ix.get(key(&e.root.join("p.txt"))).unwrap().is_none());
    assert!(lines(&e.ix).is_empty());
    assert_eq!(e.ix.counts().unwrap().deleted, 0);
}

#[test]
fn a_changed_file_waiting_for_upload_that_is_deleted_still_gets_its_minus_line() {
    let e = env();
    backed_up(&e, &[("a.txt", "alpha")]);
    let a = e.root.join("a.txt");
    std::fs::write(&a, "alpha, edited").unwrap();
    rescan(&e);
    assert_eq!(e.ix.pending().unwrap().len(), 1);
    std::fs::remove_file(&a).unwrap();
    let r = rescan(&e);
    assert_eq!(r.deleted, 1);
    assert!(
        e.ix.pending().unwrap().is_empty(),
        "no upload of a missing file"
    );
    assert_eq!(count(&e.ix, Action::Deleted), 1);
    assert_eq!(e.ix.counts().unwrap().pending, 0);
}

#[test]
fn a_watcher_event_tombstones_a_removed_file_or_directory() {
    let e = env();
    backed_up(
        &e,
        &[
            ("a.txt", "alpha"),
            ("dir/x.txt", "ex"),
            ("dir/sub/y.txt", "why"),
        ],
    );
    let a = e.root.join("a.txt");
    let dir = e.root.join("dir");
    std::fs::remove_file(&a).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();

    let r = scan_events(&e.ix, &roots(&e), &[a.clone(), dir.clone()], &excludes()).unwrap();
    late(&e.ix);
    assert_eq!(r.deleted, 3);
    assert_eq!(count(&e.ix, Action::Deleted), 3);
    // The same event again changes nothing.
    let r = scan_events(&e.ix, &roots(&e), &[a, dir], &excludes()).unwrap();
    assert_eq!(r.deleted, 0);
    assert_eq!(count(&e.ix, Action::Deleted), 3);
}

#[test]
fn a_watcher_event_outside_the_present_roots_deletes_nothing() {
    let e = env();
    backed_up(&e, &[("a.txt", "alpha")]);
    let a = e.root.join("a.txt");
    std::fs::remove_file(&a).unwrap();
    // The caller's roots don't include it (the source is absent), or the root is gone itself.
    let elsewhere = vec![e.root.parent().unwrap().join("elsewhere")];
    let r = scan_events(&e.ix, &elsewhere, std::slice::from_ref(&a), &excludes()).unwrap();
    assert_eq!(r.deleted, 0);
    e.ix.note_absent_roots(&[e.root.to_string_lossy().into_owned()], &[], WHEN)
        .unwrap();
    let r = scan_events(&e.ix, &roots(&e), &[a], &excludes()).unwrap();
    assert_eq!(r.deleted, 0);
}

#[test]
fn a_crash_between_the_tombstone_and_the_log_sync_loses_and_repeats_nothing() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("data");
    std::fs::create_dir_all(&root).unwrap();
    let index_path = dir.path().join("index.sqlite");
    let log = bzdone::log_dir(&dir.path().join("profile"));
    let a = root.join("a.txt");
    std::fs::write(&a, "alpha").unwrap();
    {
        let ix = Index::open(&index_path).unwrap();
        scan(&ix, std::slice::from_ref(&root), &excludes()).unwrap();
        upload_pending(&ix, WHEN);
        sync_files(&ix, &log, true).unwrap();
        std::fs::remove_file(&a).unwrap();
        let r = scan(&ix, std::slice::from_ref(&root), &excludes()).unwrap();
        assert_eq!(r.deleted, 1);
        late(&ix);
        // The process dies here: the `-` is in the index, not yet in the file.
    }
    let day = |d: &str| {
        std::fs::read_to_string(log.join(format!("bz_done_{d}_0.dat"))).unwrap_or_default()
    };
    let today = chrono::DateTime::from_timestamp(after_grace(), 0)
        .unwrap()
        .format("%Y%m%d")
        .to_string();
    assert_eq!(day(&today).matches("\t-\t").count(), 0, "not written yet");

    let ix = Index::open(&index_path).unwrap();
    assert_eq!(count(&ix, Action::Deleted), 1, "the transaction kept it");
    sync_files(&ix, &log, true).unwrap();
    sync_files(&ix, &log, true).unwrap();
    let text = day(&today);
    assert_eq!(text.lines().filter(|l| l.starts_with("5\t-\t")).count(), 1);
    // A later scan does not log it again.
    assert_eq!(
        scan(&ix, std::slice::from_ref(&root), &excludes())
            .unwrap()
            .deleted,
        0
    );
    sync_files(&ix, &log, true).unwrap();
    assert_eq!(day(&today), text);
    bzdone::check_not_shrunk(&ix, &log).unwrap();

    // Cut the file mid-line (a crash during the append): the sync completes it from its row.
    let cut = &text.as_bytes()[..text.len() - 10];
    std::fs::write(log.join(format!("bz_done_{today}_0.dat")), cut).unwrap();
    sync_files(&ix, &log, true).unwrap();
    assert_eq!(day(&today), text);
}
