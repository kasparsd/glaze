//! The `bz_done` backup log: line contents per record kind, crash safety, never shrinking.

use bzengine::bzdone::{self, bz_comb_file_name, check_not_shrunk, record_published, sync_files};
use bzengine::excludes::Excludes;
use bzengine::index::Index;
use bzengine::scan::scan_paths;
use bzengine::upload::{commit_batch, reject_batch, UploadJob, UploadOptions};
use bzengine::Error;
use bzkit::bzdone::{Action, ChunkInfo, Line};
use bzkit::crypto::{self, KeyPair};
use bzkit::livewire;
use chrono::TimeZone;
use sha1::{Digest, Sha1};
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
const DAY: &str = "20261207";

fn keys() -> &'static KeyPair {
    static K: OnceLock<KeyPair> = OnceLock::new();
    K.get_or_init(|| crypto::generate_rsa_keypair(2048).unwrap())
}

/// Small below 100 bytes, medium up to 3,000, larger in 1,024-byte parts.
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
    data: PathBuf,
    log: PathBuf,
    ix: Index,
}

fn env() -> Env {
    let dir = tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let log = bzdone::log_dir(&dir.path().join("profile"));
    Env {
        data,
        log,
        ix: Index::open_in_memory().unwrap(),
        _dir: dir,
    }
}

fn excludes() -> Excludes {
    Excludes::with_defaults(&[], &[]).unwrap()
}

fn sha(bytes: &[u8]) -> [u8; 20] {
    Sha1::digest(bytes).into()
}

fn fguid(secs: i64) -> String {
    livewire::fguid(HGUID, 0, CVT, chrono::Utc.timestamp_opt(secs, 0).unwrap()).unwrap()
}

/// The fguid a `bz_done` line carries for `file_id` uploaded at `secs`: the batch's hguid and
/// cvt with the file's own fileId.
fn file_fguid(file_id: u64, secs: i64) -> String {
    livewire::fguid(
        HGUID,
        file_id,
        CVT,
        chrono::Utc.timestamp_opt(secs, 0).unwrap(),
    )
    .unwrap()
}

/// Scan `paths`, then upload everything pending; `refuse` decides per batch whether the pod
/// rejects it. Commits only; the log files are not written.
fn upload(e: &Env, paths: &[&Path], secs: i64, refuse: impl Fn(usize) -> bool) {
    let paths: Vec<PathBuf> = paths.iter().map(|p| p.to_path_buf()).collect();
    scan_paths(&e.ix, &paths, &excludes()).unwrap();
    let Some(mut job) =
        UploadJob::plan_at(&e.ix, HGUID, &keys().public_key, &opts(), secs).unwrap()
    else {
        return;
    };
    let fg = fguid(secs);
    let mut failed = HashSet::new();
    for b in 0..job.batch_count() {
        let sealed = job.seal(b, &failed).unwrap();
        if sealed.is_empty() {
            continue;
        }
        if refuse(b) {
            failed.extend(reject_batch(&e.ix, &sealed, "interrupted").unwrap());
        } else {
            commit_batch(&e.ix, &sealed, &fg, CVT, &failed).unwrap();
        }
    }
}

fn lines(e: &Env) -> Vec<Line> {
    e.ix.done_lines()
        .unwrap()
        .iter()
        .map(|(_, l)| Line::parse(l).unwrap())
        .collect()
}

fn file_text(e: &Env, day: &str) -> String {
    std::fs::read_to_string(e.log.join(format!("bz_done_{day}_0.dat"))).unwrap_or_default()
}

fn path_id(e: &Env, path: &Path) -> u64 {
    e.ix.path_file_ids(&[(path.to_str().unwrap(), 1)]).unwrap()[0][0]
}

#[test]
fn a_small_file_gets_one_whole_file_line() {
    let e = env();
    let p = e.data.join("small.txt");
    std::fs::write(&p, b"hello world").unwrap();
    upload(&e, &[&p], WHEN, |_| false);

    let all = lines(&e);
    assert_eq!(all.len(), 1);
    let l = &all[0];
    assert_eq!(l.action, Action::Added);
    assert_eq!(l.chunk, ChunkInfo::Whole);
    assert_eq!(l.file_id, path_id(&e, &p));
    assert_eq!(l.sha1, Some(sha(b"hello world")));
    assert_eq!(l.size, 11);
    assert_eq!(l.path, p.to_str().unwrap());
    assert_eq!(l.chunk_file_id, None);
    assert_eq!(
        l.fguid,
        file_fguid(l.file_id, WHEN),
        "the file's own fguid, not the batch's"
    );
    assert_eq!(l.timestamp, "20261207225836");
    // As the official client's small-file lines (CONFIRMED, capture): flags `m--`, `u<NN>`.
    assert_eq!(l.flags, bzkit::bzdone::FLAGS_WHOLE);
    assert_eq!(l.thread, bzkit::bzdone::THREAD_WHOLE);
    let mtime_ms = std::fs::metadata(&p)
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    assert_eq!(l.mod_ms, Some(mtime_ms));
    assert!(l.create_ms.is_some());

    // The text is the documented 14 columns.
    let text = e.ix.done_lines().unwrap()[0].1.clone();
    let cols: Vec<&str> = text.split('\t').collect();
    assert_eq!(cols.len(), 14);
    assert_eq!(&cols[..2], ["5", "+"]);
    assert_eq!(cols[7], "k0_n00000");
    assert_eq!(cols[11], "-");
}

#[test]
fn a_large_file_gets_a_line_per_part_then_the_reassembly_record() {
    let e = env();
    let p = e.data.join("large.bin");
    let data: Vec<u8> = (0..3500u32).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(&p, &data).unwrap();
    upload(&e, &[&p], WHEN, |_| false);

    let all = lines(&e);
    assert_eq!(all.len(), 5, "4 parts and the reassembly record");
    let own = path_id(&e, &p);
    let mut part_ids = HashSet::new();
    for (i, l) in all[..4].iter().enumerate() {
        assert_eq!(l.action, Action::Added);
        assert_eq!(l.chunk, ChunkInfo::Part(u32::try_from(i).unwrap()));
        assert_eq!(l.file_id, own, "the file's own id");
        let part = &data[i * 1024..(i * 1024 + 1024).min(data.len())];
        assert_eq!(l.sha1, Some(sha(part)), "part {i} plaintext SHA-1");
        let part_len = (3500 - i * 1024).min(1024) as u64;
        assert_eq!(
            l.size, part_len,
            "the part's size, as the official line carries"
        );
        assert_eq!((l.flags.as_str(), l.thread.as_str()), ("---", "u--"));
        assert!(part_ids.insert(l.chunk_file_id.unwrap()));
        assert_ne!(l.chunk_file_id, Some(own));
    }
    let last = &all[4];
    assert_eq!(last.action, Action::Reassembled);
    assert_eq!(last.chunk, ChunkInfo::Reassembly(4));
    assert_eq!((last.file_id, last.size, last.sha1), (own, 3500, None));
    // As in real `!` lines the client's author quotes: an `r_h` fguid that keeps only the
    // hguid and cluster, and thread `u--`.
    assert_eq!(
        last.fguid,
        format!("r_h{HGUID}_f----------------_d--------_m------_c000_v-------_t----")
    );
    assert_eq!(last.thread, "u--");
    // Every part is its own batch with its own time; the record has the time the last part
    // finished (CONFIRMED, capture).
    let times: HashSet<&str> = all[..4].iter().map(|l| l.timestamp.as_str()).collect();
    assert_eq!(times.len(), 4, "each part has its own time");
    assert_eq!(last.timestamp, all[3].timestamp);
    // The part ids are the ones the chunks were uploaded under.
    let chunks = e.ix.latest_version(p.to_str().unwrap()).unwrap();
    let uploaded: HashSet<u64> = chunks.iter().map(|c| c.file_id).collect();
    assert_eq!(uploaded, part_ids);
    let text = &e.ix.done_lines().unwrap()[0].1;
    assert!(text.contains("\tk5_n00000\t"), "{text}");
    assert!(e.ix.done_lines().unwrap()[4].1.contains("\tk1_n00004\t"));
}

#[test]
fn a_refused_large_file_logs_no_parts_until_a_later_pass_finishes_it() {
    let e = env();
    let p = e.data.join("large.bin");
    std::fs::write(&p, vec![7u8; 3500]).unwrap();
    // The first part is accepted, the second refused: the file is unfinished.
    upload(&e, &[&p], WHEN, |b| b == 1);
    assert!(lines(&e).is_empty(), "no part line without the whole file");
    // A later pass resumes after the accepted part and logs the file once, from all its parts.
    scan_paths(&e.ix, std::slice::from_ref(&p), &excludes()).unwrap();
    e.ix.mark_pending(p.to_str().unwrap(), &bzengine::index::Stat::default())
        .unwrap();
    upload(&e, &[&p], WHEN + 60, |_| false);
    let all = lines(&e);
    assert_eq!(all.len(), 5);
    // Each part line's fguid locates its own upload, under the part's id: part 0 where the
    // first attempt put it, the rest in the later pass. The `!` record has the `r_h` fguid of
    // real reassembly lines, which locates nothing.
    for l in &all {
        match (l.chunk_file_id, l.chunk) {
            (Some(id), ChunkInfo::Part(0)) => assert_eq!(l.fguid, file_fguid(id, WHEN)),
            // The later pass seals each remaining part as a batch of its own, a second apart.
            (Some(id), ChunkInfo::Part(n)) => {
                assert_eq!(l.fguid, file_fguid(id, WHEN + 60 + i64::from(n) - 1));
            }
            (Some(_), _) => unreachable!("a part line"),
            (None, _) => assert!(l.fguid.starts_with("r_h"), "{}", l.fguid),
        }
    }
}

#[test]
fn a_changed_file_adds_a_second_line_with_the_same_file_id() {
    let e = env();
    let p = e.data.join("doc.txt");
    std::fs::write(&p, b"first").unwrap();
    upload(&e, &[&p], WHEN, |_| false);
    std::fs::write(&p, b"second version").unwrap();
    filetime_bump(&p);
    upload(&e, &[&p], WHEN + 3600, |_| false);

    let all = lines(&e);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].file_id, all[1].file_id);
    assert_eq!(all[0].sha1, Some(sha(b"first")));
    assert_eq!(all[1].sha1, Some(sha(b"second version")));
    assert_eq!(all[1].timestamp, "20261207235836");
}

fn filetime_bump(p: &Path) {
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    std::fs::File::options()
        .write(true)
        .open(p)
        .unwrap()
        .set_modified(later)
        .unwrap();
}

#[test]
fn a_file_deleted_locally_gets_one_minus_line() {
    let e = env();
    let p = e.data.join("gone.txt");
    std::fs::write(&p, b"bye").unwrap();
    let key = p.to_str().unwrap();
    // Never uploaded: nothing to say.
    assert!(!e.ix.log_deleted(key, "20261208000000").unwrap());
    upload(&e, &[&p], WHEN, |_| false);
    assert!(e.ix.log_deleted(key, "20261208000000").unwrap());
    assert!(
        !e.ix.log_deleted(key, "20261208000100").unwrap(),
        "once per upload"
    );

    let all = lines(&e);
    assert_eq!(all.len(), 2);
    let d = &all[1];
    assert_eq!(d.action, Action::Deleted);
    assert_eq!(d.file_id, all[0].file_id);
    assert_eq!(d.chunk, ChunkInfo::None);
    // As the official `-` line (CONFIRMED, capture): the `!` form of fguid, `u--`, dashes for
    // both times, size 0.
    assert_eq!(
        d.fguid,
        bzkit::bzdone::reassembly_fguid(&all[0].fguid[3..27], "000")
    );
    assert_eq!(d.thread, "u--");
    assert_eq!((d.create_ms, d.mod_ms, d.sha1), (None, None, None));
    assert_eq!((d.size, d.path.as_str()), (0, key));
    // It goes in the day it happened.
    assert_eq!(e.ix.done_lines().unwrap()[1].0, "20261208");

    // Back again, then gone again: a new `-`.
    std::fs::write(&p, b"back").unwrap();
    filetime_bump(&p);
    upload(&e, &[&p], WHEN + 7200, |_| false);
    assert!(e.ix.log_deleted(key, "20261208020000").unwrap());
    assert_eq!(lines(&e).len(), 4);
}

#[test]
fn lines_are_written_to_the_daily_file_and_synced_again_without_duplicates() {
    let e = env();
    let a = e.data.join("a.txt");
    let b = e.data.join("b.txt");
    std::fs::write(&a, b"aaa").unwrap();
    std::fs::write(&b, b"bbb").unwrap();
    upload(&e, &[&a, &b], WHEN, |_| false);
    sync_files(&e.ix, &e.log, false).unwrap();
    let text = file_text(&e, DAY);
    assert_eq!(text.lines().count(), 2);
    assert!(text.ends_with('\n'));
    let rows: Vec<String> =
        e.ix.done_lines()
            .unwrap()
            .into_iter()
            .map(|(_, l)| l)
            .collect();
    assert_eq!(text, rows.join("\n") + "\n");
    // Idempotent, fast path and full.
    sync_files(&e.ix, &e.log, false).unwrap();
    sync_files(&e.ix, &e.log, true).unwrap();
    assert_eq!(file_text(&e, DAY), text);
    // A later upload appends only its own lines.
    let c = e.data.join("c.txt");
    std::fs::write(&c, b"ccc").unwrap();
    upload(&e, &[&c], WHEN + 5, |_| false);
    sync_files(&e.ix, &e.log, false).unwrap();
    let after = file_text(&e, DAY);
    assert!(after.starts_with(&text));
    assert_eq!(after.lines().count(), 3);
}

#[test]
fn a_crash_between_commit_and_append_loses_and_duplicates_nothing() {
    let e = env();
    let a = e.data.join("a.txt");
    std::fs::write(&a, b"aaa").unwrap();
    upload(&e, &[&a], WHEN, |_| false);
    // Crash: the commit is in the index; no file was written.
    assert!(!e.log.join(format!("bz_done_{DAY}_0.dat")).exists());
    sync_files(&e.ix, &e.log, true).unwrap();
    assert_eq!(file_text(&e, DAY).lines().count(), 1);

    // Crash after the append reached the file but before the sync recorded it: the same sync
    // again must not write the line twice. Forget the sync state by using a fresh run.
    let b = e.data.join("b.txt");
    std::fs::write(&b, b"bbb").unwrap();
    upload(&e, &[&b], WHEN + 1, |_| false);
    let rows = e.ix.done_lines().unwrap();
    let path = e.log.join(format!("bz_done_{DAY}_0.dat"));
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    use std::io::Write;
    writeln!(f, "{}", rows[1].1).unwrap();
    drop(f);
    sync_files(&e.ix, &e.log, true).unwrap();
    assert_eq!(file_text(&e, DAY).lines().count(), 2, "no duplicate");

    // Crash in the middle of an append: a half line is completed, not repeated.
    let c = e.data.join("c.txt");
    std::fs::write(&c, b"ccc").unwrap();
    upload(&e, &[&c], WHEN + 2, |_| false);
    let rows = e.ix.done_lines().unwrap();
    let half = &rows[2].1[..40];
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    write!(f, "{half}").unwrap();
    drop(f);
    sync_files(&e.ix, &e.log, true).unwrap();
    let text = file_text(&e, DAY);
    let want: Vec<String> = rows.iter().map(|(_, l)| l.clone()).collect();
    assert_eq!(text, want.join("\n") + "\n");
}

/// Resilience: after a power cut the day's file can end in zero bytes (the file system extended it
/// before the data reached the disk). That tail was never a line, so it is cut and the log goes on;
/// without this the log stayed behind the index for ever and no new comb could be published.
#[test]
fn a_tail_of_zero_bytes_left_by_a_power_cut_is_cut_and_the_log_goes_on() {
    let e = env();
    let a = e.data.join("a.txt");
    std::fs::write(&a, b"aaa").unwrap();
    upload(&e, &[&a], WHEN, |_| false);
    sync_files(&e.ix, &e.log, true).unwrap();
    let path = e.log.join(format!("bz_done_{DAY}_0.dat"));
    let good = std::fs::read(&path).unwrap();
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    f.write_all(&[0u8; 37]).unwrap();
    drop(f);
    let b = e.data.join("b.txt");
    std::fs::write(&b, b"bbb").unwrap();
    upload(&e, &[&b], WHEN + 1, |_| false);
    sync_files(&e.ix, &e.log, true).unwrap();
    let rows = e.ix.done_lines().unwrap();
    let want: Vec<String> = rows.iter().map(|(_, l)| l.clone()).collect();
    assert_eq!(file_text(&e, DAY), want.join("\n") + "\n");
    assert!(
        std::fs::read(&path).unwrap().starts_with(&good),
        "complete lines are untouched"
    );
    assert!(
        e.ix.done_alert().unwrap().is_none(),
        "no alert is left behind"
    );

    // A tail of anything else that is not the start of the next row is still not touched.
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    f.write_all(b"not a line of ours").unwrap();
    drop(f);
    let before = std::fs::read(&path).unwrap();
    let c = e.data.join("c.txt");
    std::fs::write(&c, b"ccc").unwrap();
    upload(&e, &[&c], WHEN + 2, |_| false);
    assert!(sync_files(&e.ix, &e.log, true).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn a_file_the_index_does_not_match_is_left_alone_and_reported() {
    let e = env();
    let a = e.data.join("a.txt");
    std::fs::write(&a, b"aaa").unwrap();
    upload(&e, &[&a], WHEN, |_| false);
    std::fs::create_dir_all(&e.log).unwrap();
    let path = e.log.join(format!("bz_done_{DAY}_0.dat"));
    std::fs::write(&path, "5\t+\tsomething else entirely\n").unwrap();
    let err = sync_files(&e.ix, &e.log, true).unwrap_err();
    assert!(matches!(err, Error::BzDone(_)), "{err}");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "5\t+\tsomething else entirely\n"
    );
    assert!(e.ix.done_alert().unwrap().unwrap().contains("differs"));
}

#[test]
fn an_older_index_snapshot_adopts_lines_the_log_already_has() {
    let e = env();
    let a = e.data.join("a.txt");
    let b = e.data.join("b.txt");
    std::fs::write(&a, b"aaa").unwrap();
    upload(&e, &[&a], WHEN, |_| false);
    sync_files(&e.ix, &e.log, true).unwrap();
    // The snapshot, taken here, is restored later.
    let snapshot_rows = e.ix.done_lines().unwrap();
    std::fs::write(&b, b"bbb").unwrap();
    upload(&e, &[&b], WHEN + 1, |_| false);
    sync_files(&e.ix, &e.log, true).unwrap();
    let full = file_text(&e, DAY);
    assert_eq!(full.lines().count(), 2);

    // A fresh index holding only the first line, as an old snapshot does.
    let old = Index::open_in_memory().unwrap();
    old.log_done(DAY, &[Line::parse(&snapshot_rows[0].1).unwrap()])
        .unwrap();
    sync_files(&old, &e.log, true).unwrap();
    assert_eq!(
        file_text(&e, DAY),
        full,
        "the log is not cut to fit the snapshot"
    );
    assert_eq!(old.done_lines().unwrap().len(), 2, "the line was adopted");
}

#[test]
fn a_shorter_log_is_refused_even_after_the_index_is_restored() {
    let e = env();
    for (i, name) in ["a", "b", "c"].iter().enumerate() {
        let p = e.data.join(format!("{name}.txt"));
        std::fs::write(&p, name.as_bytes()).unwrap();
        upload(&e, &[&p], WHEN + i as i64, |_| false);
    }
    sync_files(&e.ix, &e.log, true).unwrap();
    // Nothing published yet: nothing to protect.
    check_not_shrunk(&e.ix, &e.log).unwrap();
    let published = bzdone::read_day(&e.log, DAY).unwrap();
    record_published(&e.ix, &e.log, DAY, &published).unwrap();
    check_not_shrunk(&e.ix, &e.log).unwrap();
    assert!(e.ix.done_alert().unwrap().is_none());

    // A longer log is fine.
    let d = e.data.join("d.txt");
    std::fs::write(&d, b"d").unwrap();
    upload(&e, &[&d], WHEN + 10, |_| false);
    sync_files(&e.ix, &e.log, true).unwrap();
    check_not_shrunk(&e.ix, &e.log).unwrap();

    // The file loses its last line: refused, and flagged as a health condition.
    let path = e.log.join(format!("bz_done_{DAY}_0.dat"));
    let text = std::fs::read_to_string(&path).unwrap();
    let cut: Vec<&str> = text.lines().take(2).collect();
    std::fs::write(&path, cut.join("\n") + "\n").unwrap();
    let err = check_not_shrunk(&e.ix, &e.log).unwrap_err();
    assert!(err.to_string().contains("shorter log"), "{err}");
    assert!(e.ix.done_alert().unwrap().unwrap().contains("shorter log"));
    // The index still has the line, so a sync repairs the file (appending, never rewriting what
    // is there) and the check then passes.
    sync_files(&e.ix, &e.log, true).unwrap();
    check_not_shrunk(&e.ix, &e.log).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    assert!(e.ix.done_alert().unwrap().is_none());
    std::fs::write(&path, cut.join("\n") + "\n").unwrap();

    // A client restored from an older snapshot has no record in its index, but the sidecar
    // next to the log still remembers.
    let restored = Index::open_in_memory().unwrap();
    let err = check_not_shrunk(&restored, &e.log).unwrap_err();
    assert!(err.to_string().contains("shorter log"), "{err}");

    // Same length, different content: refused too.
    std::fs::write(&path, text.replace("a.txt", "z.txt")).unwrap();
    assert!(check_not_shrunk(&e.ix, &e.log).is_err());
}

// Windows doesn't allow a tab in a file name.
#[cfg(unix)]
#[test]
fn a_path_with_a_tab_is_counted_not_written() {
    let e = env();
    let p = e.data.join("odd\tname.txt");
    std::fs::write(&p, b"x").unwrap();
    upload(&e, &[&p], WHEN, |_| false);
    assert!(lines(&e).is_empty());
    assert!(e
        .ix
        .done_alert()
        .unwrap()
        .unwrap()
        .contains("tab or newline"));
}

#[test]
fn the_comb_file_name_and_log_folder_follow_the_official_layout() {
    assert_eq!(bz_comb_file_name("20261207"), "bz_comb_20261207_1.bzcf");
    let dir = bzdone::log_dir(Path::new("/p"));
    assert!(dir.ends_with("bzdata/bzbackup/bzdatacenter"));
}

#[test]
fn an_older_index_snapshot_takes_back_the_file_ids_its_log_names() {
    let e = env();
    let a = e.data.join("a.txt");
    std::fs::write(&a, b"aaa").unwrap();
    upload(&e, &[&a], WHEN, |_| false);
    sync_files(&e.ix, &e.log, true).unwrap();
    let id = path_id(&e, &a);

    // A fresh index that has never seen a.txt reads the log back: a.txt keeps its fileId, and
    // the counter never hands that id to another path.
    let old = Index::open_in_memory().unwrap();
    sync_files(&old, &e.log, true).unwrap();
    assert_eq!(
        old.path_file_ids(&[(a.to_str().unwrap(), 1)]).unwrap(),
        [[id]]
    );
    assert!(old.allocate_file_ids(1).unwrap() > id);
}

#[test]
fn a_whole_file_sent_alone_by_vault_has_dashes_and_each_request_has_its_own_thread() {
    let e = env();
    let a = e.data.join("a.txt");
    let b = e.data.join("b.txt");
    let m = e.data.join("m.bin");
    std::fs::write(&a, b"aaaa").unwrap();
    std::fs::write(&b, b"bbbbbb").unwrap();
    std::fs::write(&m, vec![9u8; 500]).unwrap(); // above the 100-byte batch limit, below 3,000
    upload(&e, &[&a, &b, &m], WHEN, |_| false);
    let all = lines(&e);
    assert_eq!(all.len(), 3);
    let of = |p: &Path| all.iter().find(|l| l.path == p.to_str().unwrap()).unwrap();
    // CONFIRMED (capture): `m--` inside a batch, `---` for a whole file alone by vault; the thread
    // is `u00` everywhere (the official `u<NN>` number is an accepted difference).
    assert_eq!(
        (of(&a).flags.as_str(), of(&b).flags.as_str()),
        ("m--", "m--")
    );
    assert_eq!(of(&a).thread, of(&b).thread);
    assert_eq!(of(&m).flags, "---");
    assert_eq!(of(&m).chunk, ChunkInfo::Whole);
    assert_eq!(of(&m).chunk_file_id, None);
    assert_eq!(of(&m).thread, "u00");
}

#[test]
fn a_large_file_finished_after_midnight_logs_its_parts_and_record_in_the_day_it_started() {
    let e = env();
    let p = e.data.join("large.bin");
    std::fs::write(&p, vec![7u8; 3500]).unwrap();
    upload(&e, &[&p], WHEN, |b| b == 1);
    scan_paths(&e.ix, std::slice::from_ref(&p), &excludes()).unwrap();
    e.ix.mark_pending(p.to_str().unwrap(), &bzengine::index::Stat::default())
        .unwrap();
    // The rest goes up two hours later, after midnight.
    upload(&e, &[&p], WHEN + 2 * 3600, |_| false);
    let rows = e.ix.done_lines().unwrap();
    assert_eq!(rows.len(), 5);
    assert!(rows.iter().all(|(day, _)| day == DAY), "{rows:?}");
    // The `!` keeps the time the last part finished, which is on the next day.
    let last = Line::parse(&rows[4].1).unwrap();
    assert_eq!(last.action, Action::Reassembled);
    assert_eq!(&last.timestamp[..8], "20261208");
}

#[test]
fn a_medium_file_refused_once_still_goes_alone_by_vault_when_retried() {
    let e = env();
    let m = e.data.join("m.bin");
    std::fs::write(&m, vec![9u8; 500]).unwrap(); // medium for these options
    upload(&e, &[&m], WHEN, |_| true);
    assert_eq!(e.ix.counts().unwrap().rejected, 1);
    // The next pass: whatever the index does with the refused file, it must plan as vault.
    scan_paths(&e.ix, std::slice::from_ref(&m), &excludes()).unwrap();
    let c = e.ix.counts().unwrap();
    eprintln!("pending {} rejected {}", c.pending, c.rejected);
    let mut job = UploadJob::plan_at(&e.ix, HGUID, &keys().public_key, &opts(), WHEN + 60)
        .unwrap()
        .expect("the refused file is retried");
    assert!(job.plan_of(0).vault);
    let sealed = job.seal(0, &HashSet::new()).unwrap();
    assert!(sealed.vault && sealed.entries.len() == 1);
}
