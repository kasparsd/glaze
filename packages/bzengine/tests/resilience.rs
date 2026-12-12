//! Local faults while a pass reads files: unreadable, vanishing, shrinking and growing files, odd
//! names. The index must say what happened and never record bytes that were not uploaded.

use bzengine::excludes::Excludes;
use bzengine::index::{FileState, Index};
use bzengine::scan::scan_paths;
use bzengine::upload::{UploadJob, UploadOptions};
use bzkit::crypto::{self, KeyPair};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::OnceLock;

const HGUID: &str = "0123456789abcdef01234567";
const WHEN: i64 = 1_796_684_316;

fn keys() -> &'static KeyPair {
    static K: OnceLock<KeyPair> = OnceLock::new();
    K.get_or_init(|| crypto::generate_rsa_keypair(2048).unwrap())
}

fn opts() -> UploadOptions {
    UploadOptions::default()
}

struct Tree {
    _dir: tempfile::TempDir,
    root: PathBuf,
    ix: Index,
}

fn tree(files: &[(&str, &[u8])]) -> Tree {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = dir.path().join("data");
    std::fs::create_dir_all(&root).unwrap();
    for (name, body) in files {
        let p = root.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }
    let ix = Index::open_in_memory().unwrap();
    let globs: Vec<String> = Vec::new();
    scan_paths(
        &ix,
        std::slice::from_ref(&root),
        &Excludes::with_defaults(&globs, &[]).unwrap(),
    )
    .unwrap();
    Tree {
        _dir: dir,
        root,
        ix,
    }
}

fn job(t: &Tree) -> UploadJob {
    UploadJob::plan_at(&t.ix, HGUID, &keys().public_key, &opts(), WHEN)
        .unwrap()
        .unwrap()
}

/// Running as root, a file with mode 000 still opens.
#[cfg(unix)]
fn can_deny() -> bool {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let p = dir.path().join("probe");
    std::fs::write(&p, b"x").unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o0)).unwrap();
    std::fs::File::open(&p).is_err()
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_opened_is_unreadable_not_changed_and_the_others_still_go() {
    use std::os::unix::fs::PermissionsExt;
    if !can_deny() {
        return;
    }
    let t = tree(&[
        ("a.txt", b"aaa"),
        ("locked.txt", b"secret"),
        ("z.txt", b"zzz"),
    ]);
    let locked = t.root.join("locked.txt");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o0)).unwrap();
    // The mode change moves the file's ctime: scan again so the index holds the stat it has now.
    let globs: Vec<String> = Vec::new();
    scan_paths(
        &t.ix,
        std::slice::from_ref(&t.root),
        &Excludes::with_defaults(&globs, &[]).unwrap(),
    )
    .unwrap();
    let mut job = job(&t);
    let prepared = job.prepare(0, &HashSet::new()).unwrap();
    assert!(
        prepared.changed().is_empty(),
        "not a change: {:?}",
        prepared.changed()
    );
    let un = prepared.unreadable();
    assert_eq!(un.len(), 1, "{un:?}");
    assert!(un[0].0.ends_with("locked.txt"), "{un:?}");
    assert!(
        un[0].1.to_lowercase().contains("permission denied"),
        "{un:?}"
    );
    assert!(
        prepared.has_upload(),
        "the readable files are still uploaded"
    );

    // The batch carries the two others; the locked one stays pending for the next pass.
    let sealed = prepared.encode(0, "c003_v0312051_t0015").unwrap();
    assert_eq!(sealed.unreadable.len(), 1);
    assert_eq!(sealed.entries.len(), 2);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
    let pending = t.ix.pending().unwrap();
    assert!(pending.iter().any(|(p, _)| p.ends_with("locked.txt")));
}

#[test]
fn a_file_that_vanishes_or_changes_between_planning_and_reading_is_changed_not_unreadable() {
    let t = tree(&[
        ("gone.txt", b"gone soon"),
        ("grown.txt", b"short"),
        ("shrunk.txt", b"a longer body than later"),
        ("steady.txt", b"steady"),
    ]);
    let mut job = job(&t);
    std::fs::remove_file(t.root.join("gone.txt")).unwrap();
    std::fs::write(t.root.join("grown.txt"), b"short, and now much longer").unwrap();
    std::fs::write(t.root.join("shrunk.txt"), b"tiny").unwrap();
    let prepared = job.prepare(0, &HashSet::new()).unwrap();
    let mut changed: Vec<String> = prepared
        .changed()
        .iter()
        .map(|p| p.rsplit('/').next().unwrap().to_string())
        .collect();
    changed.sort();
    assert_eq!(changed, ["gone.txt", "grown.txt", "shrunk.txt"]);
    assert!(
        prepared.unreadable().is_empty(),
        "{:?}",
        prepared.unreadable()
    );
    let sealed = prepared.encode(0, "c003_v0312051_t0015").unwrap();
    assert_eq!(sealed.entries.len(), 1, "only the steady file goes");
}

#[test]
fn paths_with_odd_characters_are_planned_and_sealed_like_any_other() {
    // Newlines, tabs, emoji, combining marks, right-to-left text and a long name: the index keeps
    // the exact path; only the bz_done record writes a tab or newline as a space.
    let names = [
        "new\nline.txt",
        "tab\there.txt",
        "emoji-\u{1F600}.txt",
        "e\u{301}-combining.txt",
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd}.txt",
        " lead and trail ",
    ];
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, b"body".as_slice())).collect();
    let t = tree(&files);
    assert_eq!(t.ix.pending().unwrap().len(), names.len());
    let mut job = job(&t);
    let prepared = job.prepare(0, &HashSet::new()).unwrap();
    assert!(prepared.changed().is_empty() && prepared.unreadable().is_empty());
    let sealed = prepared.encode(0, "c003_v0312051_t0015").unwrap();
    assert_eq!(sealed.entries.len(), names.len());
    for (p, _) in t.ix.pending().unwrap() {
        let name = p.rsplit('/').next().unwrap();
        assert!(
            names.contains(&name) || p.contains('\n'),
            "the index holds the exact name: {p:?}"
        );
    }
    let _ = FileState::Pending;
}
