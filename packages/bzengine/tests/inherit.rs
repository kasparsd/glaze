//! `inherit --dry-run`, stage 1: reading the official client's state, read-only.
//!
//! Fixtures follow the documented layout (docs/protocol/spec.md §4, capture-log §7):
//! `bzdata/bzbackup/bzdatacenter/bz_done_YYYYMMDD_0.dat` and `bzdata/bzbackup/bzfileids.dat`.
//! Values no source shows are ASSUMED and marked so: flags `---` and thread `u--` on every line
//! (the 2019 line in docs/plan/brianwski/archive/2023.md shows these on a `+` and a `!` line, but
//! one line is not the whole picture), and the fguid's date and time.

use bzengine::bzdone as writer;
use bzengine::index::Index;
use bzengine::inherit::{inherit_dry_run, inherit_from_text, locate, InheritError, Options};
use bzkit::bzdone::{Action, ChunkInfo, Line};
#[cfg(not(windows))]
use std::collections::BTreeMap;
use std::path::Path;
#[cfg(not(windows))]
use std::path::PathBuf;
#[cfg(not(windows))]
use std::time::UNIX_EPOCH;

/// Not the system temp directory: on macOS and Windows that is a folder backups always skip.
fn tempdir() -> std::io::Result<tempfile::TempDir> {
    tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR"))
}

fn hguid() -> String {
    "a".repeat(24)
}

fn fguid(id: u64) -> String {
    // ASSUMED: date and time are the line's timestamp.
    format!(
        "4_h{}_f{id:016x}_d20260101_m000000_c001_v0001234_t0021",
        hguid()
    )
}

/// A line with the ASSUMED filler: flags `---`, thread `u--`, timestamp `20260101000000`.
fn base(action: Action, path: &str, id: u64) -> Line {
    Line {
        action,
        flags: "---".into(),
        timestamp: "20260101000000".into(),
        fguid: fguid(id),
        thread: "u--".into(),
        file_id: id,
        chunk: ChunkInfo::None,
        sha1: None,
        create_ms: Some(1),
        mod_ms: Some(2),
        chunk_file_id: None,
        size: 5,
        path: path.into(),
    }
}

fn whole(path: &str, id: u64) -> Line {
    Line {
        chunk: ChunkInfo::Whole,
        sha1: Some([0xab; 20]),
        ..base(Action::Added, path, id)
    }
}

fn part(path: &str, id: u64, n: u32, cf: u64) -> Line {
    Line {
        chunk: ChunkInfo::Part(n),
        sha1: Some([0xcd; 20]),
        chunk_file_id: Some(cf),
        fguid: fguid(cf),
        size: 25_000_000,
        ..base(Action::Added, path, id)
    }
}

fn reassembled(path: &str, id: u64, parts: u32) -> Line {
    Line {
        chunk: ChunkInfo::Reassembly(parts),
        size: 25_000_000,
        ..base(Action::Reassembled, path, id)
    }
}

fn text(lines: &[Line]) -> String {
    lines
        .iter()
        .map(|l| l.encode().unwrap() + "\n")
        .collect::<String>()
}

fn report(lines: &[Line]) -> bzengine::inherit::InheritReport {
    inherit_from_text(&text(lines), 10)
}

fn fixture(days: &[(&str, String)]) -> tempfile::TempDir {
    let d = tempdir().unwrap();
    let dc = d.path().join("bzbackup").join("bzdatacenter");
    std::fs::create_dir_all(&dc).unwrap();
    std::fs::write(
        d.path().join("bzbackup").join("bzfileids.dat"),
        b"opaque ids",
    )
    .unwrap();
    for (name, body) in days {
        std::fs::write(dc.join(name), body).unwrap();
    }
    d
}

fn run(dir: &Path) -> bzengine::inherit::InheritReport {
    inherit_dry_run(
        dir,
        &Options {
            samples: 10,
            ..Options::default()
        },
    )
    .unwrap()
}

#[cfg(not(windows))]
fn ms(p: &Path) -> u64 {
    std::fs::metadata(p)
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

// ---------------------------------------------------------------------------------------------
// Folding
// ---------------------------------------------------------------------------------------------

#[test]
fn a_whole_file_is_live_with_its_file_id() {
    let r = report(&[whole("/a", 0x10)]);
    assert_eq!(r.paths.total, 1);
    assert_eq!(r.paths.live, 1);
    assert_eq!(r.paths.versions, 1);
    assert_eq!(r.max_file_id.as_deref(), Some("0000000000000010"));
    assert_eq!(r.lines.by_version["5"], 1);
    assert_eq!(r.lines.by_action["+"], 1);
    assert_eq!(r.lines.parsed, 1);
}

#[test]
fn a_large_file_is_live_once_its_reassembly_line_arrives() {
    let r = report(&[
        part("/big", 0x20, 0, 0x100),
        part("/big", 0x20, 1, 0x101),
        part("/big", 0x20, 2, 0x102),
        reassembled("/big", 0x20, 3),
    ]);
    assert_eq!(
        (r.paths.live, r.paths.large_live, r.paths.incomplete),
        (1, 1, 0)
    );
    assert_eq!(r.anomalies.part_count_mismatch, 0);
    assert_eq!(r.census.chunk_numbers.large_files_completed, 1);
    assert_eq!(r.census.chunk_numbers.parts_start_at_zero, 1);
    assert_eq!(r.census.chunk_numbers.reassembly_count_equals_parts, 1);
}

#[test]
fn a_large_file_without_its_reassembly_line_is_incomplete_and_not_a_version() {
    let r = report(&[part("/big", 0x20, 0, 0x100), part("/big", 0x20, 1, 0x101)]);
    assert_eq!(r.paths.incomplete, 1);
    assert_eq!(r.paths.live, 0);
    assert_eq!(r.paths.versions, 0);
}

#[test]
fn an_unfinished_newer_upload_leaves_the_older_version_standing() {
    let r = report(&[whole("/f", 5), part("/f", 5, 0, 0x100)]);
    assert_eq!(r.paths.live, 1);
    assert_eq!(r.paths.live_with_unfinished_upload, 1);
    assert_eq!(r.paths.incomplete, 0);
}

#[test]
fn a_changed_file_is_a_second_plus_with_the_same_file_id() {
    let mut second = whole("/a", 7);
    second.mod_ms = Some(99);
    let r = report(&[whole("/a", 7), second]);
    assert_eq!(
        (r.paths.total, r.paths.versions, r.paths.multi_version),
        (1, 2, 1)
    );
    assert_eq!(r.conflicts.path_with_several_ids.count, 0);
}

#[test]
fn deleted_then_recreated_is_live_again() {
    let del = Line {
        chunk: ChunkInfo::None,
        fguid: "-".repeat(83),
        create_ms: None,
        ..base(Action::Deleted, "/a", 7)
    };
    let r = report(&[whole("/a", 7), del.clone()]);
    assert_eq!((r.paths.deleted, r.paths.live), (1, 0));
    let r = report(&[whole("/a", 7), del, whole("/a", 7)]);
    assert_eq!((r.paths.deleted, r.paths.live), (0, 1));
}

#[test]
fn expired_marks_the_path_expired() {
    let x = Line {
        fguid: "-".repeat(83),
        ..base(Action::Expired, "/a", 7)
    };
    let r = report(&[whole("/a", 7), x]);
    assert_eq!((r.paths.expired, r.paths.live), (1, 0));
}

#[test]
fn dedup_references_are_kept_and_counted_without_changing_state() {
    let eq = Line {
        chunk: ChunkInfo::Whole,
        sha1: Some([0xab; 20]),
        ..base(Action::Deduplicated, "/a", 7)
    };
    let r = report(&[whole("/a", 7), eq.clone()]);
    assert_eq!((r.paths.live, r.paths.with_dedup_refs), (1, 1));
    assert_eq!(r.lines.by_action["="], 1);
    // On its own it is neither live nor deleted: its meaning is not documented.
    let r = report(&[Line {
        path: "/b".into(),
        ..eq
    }]);
    assert_eq!((r.paths.reference_only, r.paths.live), (1, 0));
}

#[test]
fn a_reassembly_without_parts_is_kept_and_flagged() {
    let r = report(&[reassembled("/big", 9, 3)]);
    assert_eq!(r.paths.live, 1);
    assert_eq!(r.anomalies.reassembly_without_parts, 1);
}

#[test]
fn file_id_conflicts_are_detected_both_ways() {
    let r = report(&[
        whole("/a", 1),
        whole("/a", 2),
        whole("/b", 3),
        whole("/c", 3),
    ]);
    assert_eq!(r.conflicts.path_with_several_ids.count, 1);
    assert_eq!(r.conflicts.path_with_several_ids.samples[0].path, "/a");
    assert_eq!(
        r.conflicts.path_with_several_ids.samples[0].file_ids,
        ["0000000000000001", "0000000000000002"]
    );
    assert_eq!(r.conflicts.id_on_several_paths.count, 1);
    assert_eq!(
        r.conflicts.id_on_several_paths.samples[0].paths,
        ["/b", "/c"]
    );
}

// ---------------------------------------------------------------------------------------------
// Lenient parsing
// ---------------------------------------------------------------------------------------------

#[test]
fn version_4_and_garbage_lines_are_counted_not_fatal() {
    let mut t = text(&[whole("/a", 1)]);
    t.push_str("4\t+\t---\t20190101000000\tsome\tv4\tgrammar\n");
    t.push_str("complete garbage\n");
    t.push_str("5\t+\tonly\tthree\n");
    t.push('\n');
    t.push_str(&text(&[whole("/b", 2)]));
    let r = inherit_from_text(&t, 2);
    assert_eq!(r.lines.total, 6);
    assert_eq!(r.lines.parsed, 2);
    assert_eq!(r.lines.unparsed, 3);
    assert_eq!(r.lines.blank, 1);
    assert_eq!(r.lines.by_version["4"], 1);
    assert_eq!(r.lines.by_version["5"], 3);
    assert_eq!(r.lines.columns_by_version["4"]["7"], 1);
    assert_eq!(r.unparsed.count, 3);
    assert_eq!(
        r.unparsed.samples.len(),
        2,
        "samples are capped, counts are not"
    );
    assert_eq!(r.unparsed.samples[0].line, 2);
    assert_eq!(r.paths.live, 2);
}

#[test]
fn a_tab_in_a_path_is_reported_not_guessed() {
    let mut l = whole("/a", 1).encode().unwrap();
    l.push_str("\tafter tab");
    let r = inherit_from_text(&(l + "\n"), 5);
    assert_eq!(r.lines.unparsed, 1);
    assert!(
        r.unparsed.samples[0]
            .reason
            .contains("more than 14 columns"),
        "{}",
        r.unparsed.samples[0].reason
    );
    assert_eq!(r.paths.total, 0);
}

#[test]
fn crlf_endings_and_utf8_paths_parse() {
    let t = text(&[whole("/ünï/日本語 ✓", 1)]).replace('\n', "\r\n");
    let r = inherit_from_text(&t, 5);
    assert_eq!((r.lines.parsed, r.lines.crlf), (1, 1));
}

#[test]
fn invalid_utf8_and_a_missing_final_newline_are_reported() {
    let d = fixture(&[]);
    let dc = d.path().join("bzbackup/bzdatacenter");
    let mut bytes = whole("/a", 1).encode().unwrap().into_bytes();
    bytes.push(b'\n');
    bytes.extend_from_slice(b"5\t+\t\xff\xfe\n");
    bytes.extend_from_slice(&whole("/b", 2).encode().unwrap().as_bytes()[..30]); // half a line
    std::fs::write(dc.join("bz_done_20260101_0.dat"), bytes).unwrap();
    let r = run(d.path());
    assert_eq!(r.lines.parsed, 1);
    assert_eq!(r.lines.unparsed, 2);
    assert!(r.unparsed.by_reason.keys().any(|k| k == "not valid UTF-8"));
    assert!(r
        .unparsed
        .samples
        .iter()
        .any(|s| s.reason.starts_with("last line has no newline")));
}

#[test]
fn an_uppercase_hex_line_is_unparsed_but_still_in_the_census() {
    let l = whole("/a", 0xabc)
        .encode()
        .unwrap()
        .replace("abababab", "ABABABAB");
    let r = inherit_from_text(&(l + "\n"), 5);
    assert_eq!(r.lines.unparsed, 1);
    let hex = r
        .census
        .verdicts
        .iter()
        .find(|v| v.id == "hex-case")
        .unwrap();
    assert_eq!(hex.status, "differs", "{hex:?}");
}

// ---------------------------------------------------------------------------------------------
// Files on disk
// ---------------------------------------------------------------------------------------------

#[test]
fn day_files_are_read_oldest_first_with_splits_and_odd_names_skipped() {
    let a = Line {
        mod_ms: Some(1),
        ..whole("/a", 1)
    };
    let b = Line {
        mod_ms: Some(2),
        ..whole("/a", 1)
    };
    // The later day lists the path with a newer mtime; reading in the wrong order would leave
    // the older one as the current version.
    let d = fixture(&[
        ("bz_done_20260102_0.dat", text(&[b])),
        ("bz_done_20260101_1.dat", String::new()),
        ("bz_done_20260101_0.dat", text(&[a])),
        ("bz_done_20260101_0.dat.tmp", "x".into()),
        ("notes.txt", "x".into()),
    ]);
    let loc = locate(d.path()).unwrap();
    let names: Vec<&str> = loc.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "bz_done_20260101_0.dat",
            "bz_done_20260101_1.dat",
            "bz_done_20260102_0.dat"
        ]
    );
    assert_eq!(loc.skipped, ["bz_done_20260101_0.dat.tmp"]);
    let r = run(d.path());
    assert_eq!(r.days.count, 2);
    assert_eq!(r.days.first.as_deref(), Some("20260101"));
    assert_eq!(r.days.last.as_deref(), Some("20260102"));
    assert_eq!(r.paths.versions, 2);
    assert_eq!(r.bzfileids.state, "present");
    assert_eq!(r.bzfileids.bytes, Some(10));
    assert!(!r.bzfileids.opened);
}

#[test]
fn a_missing_or_wrong_folder_is_an_error() {
    let d = tempdir().unwrap();
    assert!(matches!(
        locate(&d.path().join("nope")),
        Err(InheritError::NotFound(_))
    ));
    assert!(matches!(locate(d.path()), Err(InheritError::NotBzdata(_))));
}

#[test]
fn a_folder_with_no_logs_is_a_successful_empty_read() {
    let d = fixture(&[]);
    let r = run(d.path());
    assert_eq!((r.files.len(), r.paths.total, r.days.count), (0, 0, 0));
}

// ---------------------------------------------------------------------------------------------
// Disk comparison
// ---------------------------------------------------------------------------------------------

#[cfg(not(windows))]
#[test]
fn disk_comparison_finds_match_differ_missing_and_foreign() {
    let tree = tempdir().unwrap();
    let same = tree.path().join("same.txt");
    let changed = tree.path().join("changed.txt");
    let gone = tree.path().join("gone.txt");
    std::fs::write(&same, b"hello").unwrap();
    std::fs::write(&changed, b"hello world").unwrap();
    let at = |p: &Path, size: u64, mod_ms: u64, id: u64| Line {
        size,
        mod_ms: Some(mod_ms),
        ..whole(p.to_str().unwrap(), id)
    };
    let d = fixture(&[(
        "bz_done_20260101_0.dat",
        text(&[
            at(&same, 5, ms(&same), 1),
            at(&changed, 5, ms(&changed), 2), // size differs now
            at(&gone, 7, 1, 3),
            whole(r"C:\Users\x\win.txt", 4), // Windows style on a Unix host
            whole("relative/path.txt", 5),
        ]),
    )]);
    let r = run(d.path());
    let disk = &r.disk;
    assert!(disk.compared);
    assert_eq!(disk.live_paths, 5);
    assert_eq!((disk.matching.count, disk.matching.bytes), (1, 5));
    assert_eq!((disk.differing.count, disk.differing.bytes), (1, 11));
    assert_eq!((disk.missing.count, disk.missing.bytes), (1, 7));
    assert_eq!(disk.foreign, 1);
    assert_eq!(disk.not_absolute, 1);
    assert_eq!((disk.would_import.count, disk.would_import.bytes), (1, 5));
    assert_eq!((disk.would_upload.count, disk.would_upload.bytes), (1, 11));
    let outcomes: Vec<&str> = disk.samples.iter().map(|s| s.outcome).collect();
    assert!(outcomes.contains(&"missing") && outcomes.contains(&"differs"));
    assert!(disk.sha1.is_none());
}

#[cfg(not(windows))]
#[test]
fn same_size_with_a_different_mtime_is_counted_apart() {
    let tree = tempdir().unwrap();
    let f = tree.path().join("f");
    std::fs::write(&f, b"abc").unwrap();
    let l = Line {
        size: 3,
        mod_ms: Some(ms(&f) + 5000),
        ..whole(f.to_str().unwrap(), 1)
    };
    let d = fixture(&[("bz_done_20260101_0.dat", text(&[l]))]);
    let r = run(d.path());
    assert_eq!(
        (r.disk.differing.count, r.disk.size_same_mtime_differs),
        (1, 1)
    );
}

#[cfg(not(windows))]
#[test]
fn verify_sha1_hashes_matching_files_only() {
    use sha1::{Digest, Sha1};
    let tree = tempdir().unwrap();
    let ok = tree.path().join("ok");
    let bad = tree.path().join("bad");
    let moved = tree.path().join("moved");
    std::fs::write(&ok, b"hello").unwrap();
    std::fs::write(&bad, b"hello").unwrap();
    std::fs::write(&moved, b"hello").unwrap();
    let sha: [u8; 20] = Sha1::digest(b"hello").into();
    let line = |p: &Path, id, sha1, mod_ms| Line {
        size: 5,
        mod_ms: Some(mod_ms),
        sha1: Some(sha1),
        ..whole(p.to_str().unwrap(), id)
    };
    let d = fixture(&[(
        "bz_done_20260101_0.dat",
        text(&[
            line(&ok, 1, sha, ms(&ok)),
            line(&bad, 2, [9; 20], ms(&bad)), // same size and time, other content
            line(&moved, 3, [9; 20], 1),      // time differs: never hashed
        ]),
    )]);
    let r = inherit_dry_run(
        d.path(),
        &Options {
            samples: 10,
            verify_sha1: true,
            ..Options::default()
        },
    )
    .unwrap();
    let s = r.disk.sha1.as_ref().unwrap();
    assert_eq!((s.same, s.content_differs), (1, 1));
    assert_eq!(
        (r.disk.would_import.count, r.disk.would_upload.count),
        (1, 2)
    );
    assert_eq!(r.disk.matching.count, 1);
    assert!(r
        .disk
        .samples
        .iter()
        .any(|s| s.outcome == "content_differs"));
}

// ---------------------------------------------------------------------------------------------
// Glaze's index
// ---------------------------------------------------------------------------------------------

#[test]
fn glaze_ids_are_compared_without_allocating() {
    let home = tempdir().unwrap();
    let index = home.path().join("index.sqlite");
    let (a_id, b_id);
    {
        let ix = Index::open(&index).unwrap();
        a_id = ix.path_file_ids(&[("/a", 1)]).unwrap()[0][0];
        b_id = ix.path_file_ids(&[("/b", 1)]).unwrap()[0][0];
    }
    let next_before = Index::open_read_only(&index)
        .unwrap()
        .next_file_id()
        .unwrap();
    let before = std::fs::read(&index).unwrap();
    let d = fixture(&[(
        "bz_done_20260101_0.dat",
        text(&[
            whole("/a", a_id),          // same id
            whole("/b", 0x7777_0001),   // different id from Glaze's
            whole("/c", b_id),          // official id that Glaze gave to /b
            whole("/new", 0x7777_0002), // unknown to Glaze
        ]),
    )]);
    let r = inherit_dry_run(
        d.path(),
        &Options {
            samples: 10,
            glaze_index: Some(index.clone()),
            ..Options::default()
        },
    )
    .unwrap();
    let g = &r.glaze;
    assert_eq!(g.state, "compared");
    assert_eq!(g.compared, 4);
    assert_eq!(g.same_id, 1);
    assert_eq!(g.different_id.count, 1);
    assert_eq!(g.different_id.samples[0].path, "/b");
    assert_eq!(g.unknown_to_glaze, 2); // /c and /new
    assert_eq!(g.id_on_other_path.count, 1);
    assert_eq!(g.id_on_other_path.samples[0].glaze_path, "/b");
    assert_eq!(g.id_on_other_path.samples[0].path, "/c");
    // Nothing allocated, nothing written.
    assert_eq!(std::fs::read(&index).unwrap(), before);
    assert_eq!(
        Index::open_read_only(&index)
            .unwrap()
            .next_file_id()
            .unwrap(),
        next_before
    );
    assert_eq!(
        Index::open_read_only(&index)
            .unwrap()
            .file_id_of("/c")
            .unwrap(),
        None
    );
}

#[test]
fn a_missing_glaze_profile_is_reported_not_created() {
    let home = tempdir().unwrap();
    let index = home.path().join("profiles/default/index.sqlite");
    let d = fixture(&[("bz_done_20260101_0.dat", text(&[whole("/a", 1)]))]);
    let r = inherit_dry_run(
        d.path(),
        &Options {
            samples: 3,
            glaze_index: Some(index.clone()),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(r.glaze.state, "no_profile");
    assert!(!home.path().join("profiles").exists());
}

// ---------------------------------------------------------------------------------------------
// Read-only guarantee
// ---------------------------------------------------------------------------------------------

#[cfg(not(windows))]
type Snapshot = BTreeMap<PathBuf, (bool, u64, Option<std::time::SystemTime>, Vec<u8>)>;

#[cfg(not(windows))]
fn snapshot(root: &Path) -> Snapshot {
    fn walk(dir: &Path, root: &Path, out: &mut Snapshot) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            let m = std::fs::symlink_metadata(&p).unwrap();
            let rel = p.strip_prefix(root).unwrap().to_path_buf();
            if m.is_dir() {
                out.insert(rel, (true, 0, m.modified().ok(), Vec::new()));
                walk(&p, root, out);
            } else {
                out.insert(
                    rel,
                    (
                        false,
                        m.len(),
                        m.modified().ok(),
                        std::fs::read(&p).unwrap(),
                    ),
                );
            }
        }
    }
    let mut out = Snapshot::new();
    walk(root, root, &mut out);
    out
}

/// Names of the entries that differ (a whole snapshot is too long to print).
#[cfg(not(windows))]
fn diff(a: &Snapshot, b: &Snapshot) -> Vec<PathBuf> {
    a.keys()
        .chain(b.keys())
        .filter(|k| a.get(*k) != b.get(*k))
        .cloned()
        .collect()
}

#[cfg(not(windows))]
#[test]
fn reading_changes_nothing_in_the_official_folder_or_the_glaze_index() {
    let tree = tempdir().unwrap();
    let f = tree.path().join("f");
    std::fs::write(&f, b"hello").unwrap();
    let home = tempdir().unwrap();
    let index = home.path().join("index.sqlite");
    {
        let ix = Index::open(&index).unwrap();
        ix.path_file_ids(&[(f.to_str().unwrap(), 1)]).unwrap();
    }
    let d = fixture(&[
        (
            "bz_done_20260101_0.dat",
            text(&[
                Line {
                    size: 5,
                    mod_ms: Some(ms(&f)),
                    ..whole(f.to_str().unwrap(), 1)
                },
                part("/big", 2, 0, 0x100),
                reassembled("/big", 2, 1),
            ]) + "garbage\n",
        ),
        ("bz_done_20260102_0.dat", String::new()),
    ]);
    let (official, glaze, tree_before) = (
        snapshot(d.path()),
        snapshot(home.path()),
        snapshot(tree.path()),
    );
    let r = inherit_dry_run(
        d.path(),
        &Options {
            samples: 5,
            verify_sha1: true,
            glaze_index: Some(index),
        },
    )
    .unwrap();
    assert!(r.read_only);
    assert_eq!(
        diff(&snapshot(d.path()), &official),
        Vec::<PathBuf>::new(),
        "official folder changed"
    );
    assert_eq!(
        diff(&snapshot(home.path()), &glaze),
        Vec::<PathBuf>::new(),
        "glaze index changed"
    );
    assert_eq!(
        diff(&snapshot(tree.path()), &tree_before),
        Vec::<PathBuf>::new(),
        "a backed-up file changed"
    );
}

#[cfg(unix)]
#[test]
fn a_read_only_copy_can_be_read() {
    use std::os::unix::fs::PermissionsExt;
    let d = fixture(&[("bz_done_20260101_0.dat", text(&[whole("/a", 1)]))]);
    let dc = d.path().join("bzbackup/bzdatacenter");
    std::fs::set_permissions(
        dc.join("bz_done_20260101_0.dat"),
        std::fs::Permissions::from_mode(0o444),
    )
    .unwrap();
    std::fs::set_permissions(&dc, std::fs::Permissions::from_mode(0o555)).unwrap();
    let r = run(d.path());
    assert_eq!(r.paths.live, 1);
    std::fs::set_permissions(&dc, std::fs::Permissions::from_mode(0o755)).unwrap();
}

// ---------------------------------------------------------------------------------------------
// Census against Glaze's ASSUMED values
// ---------------------------------------------------------------------------------------------

fn verdict<'a>(
    r: &'a bzengine::inherit::InheritReport,
    id: &str,
    item_has: &str,
) -> &'a bzengine::inherit::Verdict {
    r.census
        .verdicts
        .iter()
        .find(|v| v.id == id && v.item.contains(item_has))
        .unwrap_or_else(|| panic!("no verdict {id} {item_has}"))
}

#[test]
fn lines_written_by_glaze_match_every_assumed_value() {
    // Built with Glaze's own writer, so every checked column must match.
    use writer::FileFacts;
    let batch = fguid(0);
    let f = |path, id| FileFacts {
        path,
        file_id: id,
        size: 5,
        create_ms: Some(1),
        mod_ms: 2,
    };
    let stamp = "20261207225836";
    let fg = |id| writer::file_fguid(&batch, id, stamp);
    let mut lines = vec![
        writer::added_whole(&f("/a", 1), [0xab; 20], &fg(1), "u08", false),
        writer::added_part(&f("/big", 2), 0, 0x100, [0xab; 20], &fg(0x100)),
        writer::added_part(&f("/big", 2), 1, 0x101, [0xab; 20], &fg(0x101)),
        writer::reassembled(&f("/big", 2), 2, &fg(2)),
    ];
    lines.push(writer::deleted(
        "/a",
        1,
        "20261208000000",
        "0123456789abcdef01234567",
        "003",
    ));
    let r = report(&lines);
    for v in &r.census.verdicts {
        assert!(
            matches!(v.status, "matches" | "not_seen" | "unchecked"),
            "{v:?}"
        );
    }
    assert_eq!(verdict(&r, "flags", "`+`").status, "matches");
    assert_eq!(verdict(&r, "thread", "`-`").status, "matches");
    assert_eq!(verdict(&r, "fguid-whole", "whole").status, "matches");
    assert_eq!(verdict(&r, "fguid-part", "part").status, "matches");
    assert_eq!(verdict(&r, "fguid-deleted", "`-`").status, "matches");
    assert_eq!(verdict(&r, "parts-from-zero", "").status, "matches");
    assert_eq!(verdict(&r, "deleted-size-time", "").status, "matches");
}

#[test]
fn lines_shaped_like_the_authors_quoted_official_lines_match_what_glaze_writes() {
    // Taken from docs/plan/brianwski/archive/2023.md (a purge log quoting a 2019 line): a `+`
    // part line with thread `u--`, and a `!` line whose fguid is filled with dashes and an `r`
    // prefix. The path is replaced and the lines are the author's text, not captured by us.
    let t = "\
5\t+\t---\t20190104084613\t4_h268c9ff0943995c46a740a19_f00000000000bb301_d20190104_m084613_c002_v0001110_t0015\tu--\t000000000008ac9b\tk5_n00002\t6aecef300601c335eae34df9ce4f2d70fdb0cd0f\t00000150d02a2fb7\t00000150d2fa8139\tcf00000000000bb301\t10485760\t/x/big\n\
5\t!\t---\t20230704003254\tr_h41547442c1dadeba70d20114_f----------------_d--------_m------_c001_v-------_t----\tu--\t00000000000e0ad1\tk1_n00024\t----------------------------------------\t0000017f0b405b0c\t00000143df7f9120\t-\t367132381\t/x/movie\n";
    let r = inherit_from_text(t, 5);
    assert_eq!(r.lines.parsed, 2);
    // Glaze's writer follows these lines: thread `u--` and the `r_h` reassembly fguid.
    let thread = verdict(&r, "thread", "`+`");
    assert_eq!(thread.status, "matches");
    assert!(thread.observed.contains("u--"), "{}", thread.observed);
    assert_eq!(verdict(&r, "fguid-reassembly", "").status, "matches");
    assert_eq!(verdict(&r, "fguid-part", "part").status, "matches");
    assert_eq!(verdict(&r, "flags", "`+`").status, "matches");
    // The first part is k5_n00002 (no parts 0 and 1 in this excerpt), and `!` has no parts.
    assert_eq!(r.census.hguids.len(), 2);
    assert_eq!(r.anomalies.reassembly_without_parts, 1);
}

#[test]
fn census_records_column_shapes_per_action() {
    let del = Line {
        fguid: "-".repeat(83),
        create_ms: None,
        thread: "u--".into(),
        ..base(Action::Deleted, "/a", 1)
    };
    let r = report(&[whole("/a", 1), del]);
    let a = &r.census.actions["-"].columns;
    assert_eq!(a["fguid"]["dashes(83)"], 1);
    assert_eq!(a["createTime"]["dashes(16)"], 1);
    assert_eq!(a["chunkInfo"]["k-_n[dashes(5)]"], 1);
    assert_eq!(a["sha1"]["dashes(40)"], 1);
    assert_eq!(
        r.census.deleted_vs_last_version["size and mtime same as last version"],
        1
    );
    assert_eq!(r.census.fguid_file_id["+ k0"]["equals fileId"], 1);
}

#[test]
fn the_json_report_has_the_documented_top_level_shape() {
    let r = report(&[whole("/a", 1)]);
    let v = serde_json::to_value(&r).unwrap();
    assert_eq!(v["v"], 1);
    assert_eq!(v["kind"], "inherit-dry-run");
    assert_eq!(v["read_only"], true);
    for k in [
        "note",
        "source",
        "bzfileids",
        "days",
        "files",
        "lines",
        "unparsed",
        "paths",
        "max_file_id",
        "conflicts",
        "anomalies",
        "disk",
        "glaze",
        "census",
    ] {
        assert!(v.get(k).is_some(), "missing {k}");
    }
}

#[test]
fn an_index_path_with_odd_characters_opens_for_a_report() {
    let home = tempdir().unwrap();
    // `?` isn't allowed in a Windows file name.
    let name = if cfg!(windows) {
        "my backup 100%#é"
    } else {
        "my backup 100%?#é"
    };
    let dir = home.path().join(name);
    std::fs::create_dir(&dir).unwrap();
    let index = dir.join("index.sqlite");
    let id = {
        let ix = Index::open(&index).unwrap();
        ix.path_file_ids(&[("/a", 1)]).unwrap()[0][0]
    };
    let ix = Index::open_for_report(&index).unwrap();
    assert_eq!(ix.file_id_of("/a").unwrap(), Some(id));
    assert_eq!(ix.path_of_file_id(id).unwrap().as_deref(), Some("/a"));
}
