//! Chunk-level resume of large-file uploads: an interrupted upload continues after the last
//! accepted part, never mixes versions, and leaves one `+` line per part and one `!` in the log.

use bzengine::excludes::Excludes;
use bzengine::index::{FileState, Index, Stat};
use bzengine::scan::scan_paths;
use bzengine::upload::{
    commit_batch, reject_batch, restore_file, SealedBatch, UploadJob, UploadOptions,
};
use bzkit::bzdone::{Action, ChunkInfo, Line};
use bzkit::crypto::{self, KeyPair};
use bzkit::livewire;
use chrono::TimeZone;
use std::collections::{HashMap, HashSet};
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
/// Parts of 1,024 bytes: a 4,500-byte file is five parts (the last one short).
const PART: usize = 1024;
const SIZE: usize = 4500;
const PARTS: usize = 5;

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
        part_bytes: PART,
    }
}

fn content(seed: u32) -> Vec<u8> {
    (0..SIZE as u32)
        .map(|i| ((i + seed) * 7 % 251) as u8)
        .collect()
}

/// A fake destination keyed like the self-hosted server: (fileId, header timestamp).
#[derive(Default)]
struct Pod {
    store: HashMap<(u64, String), Vec<u8>>,
}

impl Pod {
    fn accept(&mut self, sealed: &SealedBatch, fguid: &str) {
        let body = livewire::encode_bzmany2(fguid, &sealed.entries).unwrap();
        let dec = livewire::decode_bzmany2(&body).unwrap();
        for e in &dec.entries {
            let c = livewire::decode_bzff_chunk(&e.chunk).unwrap();
            let fresh = self
                .store
                .insert((e.file_id, c.timestamp), e.chunk.clone())
                .is_none();
            assert!(fresh, "a part is never stored twice under one key");
        }
    }
}

struct Env {
    _dir: tempfile::TempDir,
    root: PathBuf,
    db: PathBuf,
    ix: Index,
    pod: Pod,
}

fn env() -> Env {
    let dir = tempdir().unwrap();
    let root = dir.path().join("data");
    std::fs::create_dir_all(&root).unwrap();
    let db = dir.path().join("index.db");
    Env {
        ix: Index::open(&db).unwrap(),
        _dir: dir,
        root,
        db,
        pod: Pod::default(),
    }
}

fn key(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn scan(e: &Env) {
    let ex = Excludes::with_defaults(&[], &[]).unwrap();
    scan_paths(&e.ix, std::slice::from_ref(&e.root), &ex).unwrap();
}

fn fguid(secs: i64) -> String {
    livewire::fguid(HGUID, 0, CVT, chrono::Utc.timestamp_opt(secs, 0).unwrap()).unwrap()
}

/// What a pass did with one large file's parts.
#[derive(Default, Debug)]
struct Pass {
    /// Part numbers of the batches the destination accepted.
    parts: Vec<u32>,
    /// Batches the pass planned at all.
    planned: usize,
    /// Paths the sealer reported as changed or torn.
    changed: Vec<String>,
    torn: Vec<String>,
}

/// Run a pass at `secs`: the destination accepts at most `accept` batches, then the process
/// "dies" (the job is dropped). `refuse` makes the batch with that part number a refusal.
fn pass(e: &mut Env, secs: i64, accept: usize, refuse: Option<u32>) -> Pass {
    let mut out = Pass::default();
    let Some(mut job) =
        UploadJob::plan_at(&e.ix, HGUID, &keys().public_key, &opts(), secs).unwrap()
    else {
        return out;
    };
    out.planned = job.batch_count();
    let fg = fguid(secs);
    let mut failed = HashSet::new();
    for b in 0..job.batch_count() {
        let sealed = job.seal(b, &failed).unwrap();
        out.changed.extend(sealed.changed.clone());
        out.torn.extend(sealed.torn.clone());
        for p in &sealed.torn {
            e.ix.abandon_partial(p, secs).unwrap();
        }
        if sealed.is_empty() {
            continue;
        }
        if out.parts.len() >= accept {
            return out;
        }
        let part = sealed.records[0].chunk_index;
        if refuse == Some(part) {
            failed.extend(reject_batch(&e.ix, &sealed, "interrupted").unwrap());
            continue;
        }
        e.pod.accept(&sealed, &fg);
        commit_batch(&e.ix, &sealed, &fg, CVT, &failed).unwrap();
        out.parts.push(part);
    }
    out
}

fn restore(e: &Env, path: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    restore_file(
        &e.ix,
        key(path),
        &[keys().private_key.clone()],
        |c| Ok(e.pod.store[&(c.file_id, c.stamp.clone())].clone()),
        &mut out,
    )
    .unwrap();
    out
}

fn lines(e: &Env) -> Vec<Line> {
    e.ix.done_lines()
        .unwrap()
        .iter()
        .map(|(_, l)| Line::parse(l).unwrap())
        .collect()
}

fn part_lines(e: &Env) -> Vec<(u32, u64)> {
    lines(e)
        .iter()
        .filter(|l| l.action == Action::Added)
        .filter_map(|l| match l.chunk {
            ChunkInfo::Part(i) => Some((i, l.chunk_file_id.unwrap())),
            _ => None,
        })
        .collect()
}

fn reassembly_lines(e: &Env) -> usize {
    lines(e)
        .iter()
        .filter(|l| matches!(l.chunk, ChunkInfo::Reassembly(_)))
        .count()
}

fn write_large(e: &Env, name: &str, seed: u32) -> PathBuf {
    let p = e.root.join(name);
    std::fs::write(&p, content(seed)).unwrap();
    p
}

#[test]
fn an_interrupted_upload_resumes_after_the_last_accepted_part() {
    let mut e = env();
    let p = write_large(&e, "big.bin", 0);
    scan(&e);

    // The process dies after two parts were accepted.
    let first = pass(&mut e, WHEN, 2, None);
    assert_eq!(first.planned, PARTS);
    assert_eq!(first.parts, [0, 1]);
    assert_eq!(
        e.ix.get(key(&p)).unwrap().unwrap().state,
        FileState::Pending
    );
    assert!(
        lines(&e).is_empty(),
        "nothing is logged until the file is whole"
    );
    let partial = e.ix.partial_uploads().unwrap();
    assert_eq!((partial.len(), partial[0].parts), (1, 2));
    let ids = e.ix.path_file_ids(&[(key(&p), 1 + PARTS as u64)]).unwrap()[0].clone();

    // The next pass plans and uploads only parts 2, 3 and 4, and the file completes.
    let second = pass(&mut e, WHEN + 60, usize::MAX, None);
    assert_eq!(second.planned, PARTS - 2);
    assert_eq!(second.parts, [2, 3, 4]);
    assert!(second.changed.is_empty() && second.torn.is_empty());
    assert_eq!(
        e.ix.get(key(&p)).unwrap().unwrap().state,
        FileState::Uploaded
    );
    assert!(e.ix.partial_uploads().unwrap().is_empty());

    // One `+` per part with that part's own id, in order, and one `!`.
    let expected: Vec<(u32, u64)> = (0..PARTS as u32)
        .map(|i| (i, ids[i as usize + 1]))
        .collect();
    assert_eq!(part_lines(&e), expected);
    assert_eq!(reassembly_lines(&e), 1);
    assert!(lines(&e).iter().all(|l| l.file_id == ids[0]));
    assert!(lines(&e)
        .iter()
        .filter(|l| l.action == bzkit::bzdone::Action::Reassembled)
        .all(|l| l.size == SIZE as u64));

    // One version, one chunk per part, and a byte-exact restore.
    let versions = e.ix.versions(key(&p)).unwrap();
    assert_eq!(versions.len(), 1);
    let chunks = e.ix.latest_version(key(&p)).unwrap();
    assert_eq!(chunks.len(), PARTS);
    assert!(chunks.iter().all(|c| c.sealed_key == versions[0].key));
    assert_eq!(restore(&e, &p), content(0));

    // Nothing is left to upload.
    assert!(pass(&mut e, WHEN + 120, usize::MAX, None).parts.is_empty());
    assert_eq!(part_lines(&e).len(), PARTS);
}

#[test]
fn resume_survives_a_reopened_index() {
    let mut e = env();
    let p = write_large(&e, "big.bin", 0);
    scan(&e);
    assert_eq!(pass(&mut e, WHEN, 3, None).parts, [0, 1, 2]);

    // A new process opens the same index file.
    e.ix = Index::open(&e.db).unwrap();
    scan(&e);
    let second = pass(&mut e, WHEN + 60, usize::MAX, None);
    assert_eq!(second.parts, [3, 4]);
    assert_eq!(part_lines(&e).len(), PARTS);
    assert_eq!(reassembly_lines(&e), 1);
    assert_eq!(restore(&e, &p), content(0));
}

#[test]
fn a_refused_part_keeps_the_accepted_ones_and_a_gap_is_filled() {
    let mut e = env();
    let p = write_large(&e, "big.bin", 0);
    scan(&e);

    // Part 1 is refused. Part 2 was already sealed and in flight, and the destination took it.
    let first = pass(&mut e, WHEN, usize::MAX, Some(1));
    assert_eq!(first.parts, [0]);
    assert_eq!(
        e.ix.get(key(&p)).unwrap().unwrap().state,
        FileState::Rejected
    );
    {
        let mut job = UploadJob::plan_at(&e.ix, HGUID, &keys().public_key, &opts(), WHEN + 1)
            .unwrap()
            .unwrap();
        assert_eq!(job.batch_count(), PARTS - 1, "part 0 is skipped");
        // Simulate the in-flight part: seal part 2 (the second batch of this job) and commit
        // it as a failed source, which records its chunk but not its progress.
        let sealed = job.seal(1, &HashSet::new()).unwrap();
        assert_eq!(sealed.records[0].chunk_index, 2);
        let fg = fguid(WHEN + 1);
        e.pod.accept(&sealed, &fg);
        commit_batch(&e.ix, &sealed, &fg, CVT, &HashSet::from([0])).unwrap();
    }

    // Parts 1 to 4 go up now, part 2 included, without a clash with its earlier chunk row.
    let second = pass(&mut e, WHEN + 60, usize::MAX, None);
    assert_eq!(second.planned, PARTS - 1);
    assert_eq!(second.parts, [1, 2, 3, 4]);
    assert_eq!(part_lines(&e).len(), PARTS);
    assert_eq!(reassembly_lines(&e), 1);
    assert_eq!(restore(&e, &p), content(0));
}

#[test]
fn a_changed_file_starts_a_new_version_from_part_zero() {
    let mut e = env();
    let p = write_large(&e, "big.bin", 0);
    scan(&e);
    assert_eq!(pass(&mut e, WHEN, 2, None).parts, [0, 1]);
    let old_key = e.ix.partial_uploads().unwrap()[0].version_key.clone();

    // The file changes; the scan queues it with its new stat.
    std::fs::write(&p, content(9)).unwrap();
    let f = std::fs::File::options().write(true).open(&p).unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(30))
        .unwrap();
    drop(f);
    scan(&e);

    let second = pass(&mut e, WHEN + 60, usize::MAX, None);
    assert_eq!(second.planned, PARTS, "all parts of the new version");
    assert_eq!(second.parts, [0, 1, 2, 3, 4]);
    // The old attempt is marked, not deleted, and never reaches the log.
    let partial = e.ix.partial_uploads().unwrap();
    assert_eq!(partial.len(), 1);
    assert_eq!(partial[0].version_key, old_key);
    assert!(partial[0].abandoned_at.is_some());
    assert_eq!(partial[0].parts, 2, "its chunk rows are kept");
    assert_eq!(part_lines(&e).len(), PARTS);
    assert_eq!(reassembly_lines(&e), 1);
    // The restore is the new content only: no part of the old version is mixed in.
    assert_eq!(restore(&e, &p), content(9));
    let versions = e.ix.versions(key(&p)).unwrap();
    assert_eq!(versions.len(), 1);
    assert_ne!(versions[0].key, old_key);
}

#[test]
fn a_part_that_reads_differently_drops_the_saved_progress() {
    let mut e = env();
    let p = write_large(&e, "big.bin", 0);
    scan(&e);
    assert_eq!(pass(&mut e, WHEN, 2, None).parts, [0, 1]);

    // The content changes but the stat is made to look the same (a file system that keeps its
    // times, or an edit that restores them): rewrite the saved stat to match the new file.
    std::fs::write(&p, content(5)).unwrap();
    let stat = Stat::of(&std::fs::metadata(&p).unwrap());
    e.ix.mark_pending(key(&p), &stat).unwrap();
    let db = rusqlite::Connection::open(&e.db).unwrap();
    db.execute(
        "UPDATE partial_uploads SET size = ?1, mtime_ns = ?2, inode = ?3, ctime_ns = ?4",
        rusqlite::params![
            i64::try_from(stat.size).unwrap(),
            stat.mtime_ns,
            i64::try_from(stat.inode).unwrap(),
            stat.ctime_ns
        ],
    )
    .unwrap();
    drop(db);

    // The check of the skipped prefix catches it: nothing of this file is sent in this pass.
    let second = pass(&mut e, WHEN + 60, usize::MAX, None);
    assert!(second.parts.is_empty());
    assert_eq!(second.torn, [key(&p)]);
    assert!(lines(&e).is_empty());
    assert_eq!(
        e.ix.get(key(&p)).unwrap().unwrap().state,
        FileState::Pending
    );
    assert!(e.ix.partial_uploads().unwrap()[0].abandoned_at.is_some());

    // The next pass starts over from part 0 under a new version.
    let third = pass(&mut e, WHEN + 120, usize::MAX, None);
    assert_eq!(third.parts, [0, 1, 2, 3, 4]);
    assert_eq!(part_lines(&e).len(), PARTS);
    assert_eq!(reassembly_lines(&e), 1);
    assert_eq!(restore(&e, &p), content(5));
}

#[test]
fn a_deleted_file_abandons_its_unfinished_version() {
    let mut e = env();
    let p = write_large(&e, "big.bin", 0);
    scan(&e);
    assert_eq!(pass(&mut e, WHEN, 2, None).parts, [0, 1]);

    std::fs::remove_file(&p).unwrap();
    let tx = e.ix.begin().unwrap();
    assert!(!e.ix.tombstone(key(&p), WHEN + 30).unwrap());
    tx.commit().unwrap();

    let partial = e.ix.partial_uploads().unwrap();
    assert_eq!(partial.len(), 1);
    assert_eq!(partial[0].abandoned_at, Some(WHEN + 30));
    assert!(lines(&e).is_empty());
    // Nothing is queued for it, and nothing is held for a log line.
    assert!(
        UploadJob::plan_at(&e.ix, HGUID, &keys().public_key, &opts(), WHEN + 60)
            .unwrap()
            .is_none()
    );
}
