//! Every batch carries its own timestamp, as the official client's do. A pod refuses (HTTP 500
//! `interrupted`) a batch whose fguid it already accepted, and the fguid is the batch's time plus
//! the target's cvt, so two batches to one target must never share a time.

use bzengine::excludes::Excludes;
use bzengine::index::Index;
use bzengine::scan::scan_paths;
use bzengine::upload::{commit_batch, reject_batch, UploadJob, UploadOptions};
use bzkit::crypto::{self, KeyPair};
use bzkit::livewire;
use std::collections::HashSet;
use std::sync::OnceLock;

const HGUID: &str = "0123456789abcdef01234567";
const CVT_A: &str = "c003_v0312051_t0015";
const CVT_B: &str = "c003_v0312034_t0013";
const WHEN: i64 = 1_796_684_316;

fn keys() -> &'static KeyPair {
    static K: OnceLock<KeyPair> = OnceLock::new();
    K.get_or_init(|| crypto::generate_rsa_keypair(2048).unwrap())
}

/// Three small files to a batch.
fn opts() -> UploadOptions {
    UploadOptions {
        small_max: 100,
        batch_max_files: 3,
        batch_max_bytes: 1_000_000,
        batch_flush_bytes: 1_000_000,
        large_min: 3000,
        part_bytes: 1024,
    }
}

fn indexed(n: usize) -> (tempfile::TempDir, Index) {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = dir.path().join("data");
    std::fs::create_dir_all(&root).unwrap();
    for i in 0..n {
        std::fs::write(root.join(format!("f{i:03}.txt")), format!("file {i}")).unwrap();
    }
    let ix = Index::open_in_memory().unwrap();
    let globs: Vec<String> = Vec::new();
    scan_paths(
        &ix,
        std::slice::from_ref(&root),
        &Excludes::with_defaults(&globs, &[]).unwrap(),
    )
    .unwrap();
    (dir, ix)
}

fn plan(ix: &Index, now: i64) -> UploadJob {
    UploadJob::plan_at(ix, HGUID, &keys().public_key, &opts(), now)
        .unwrap()
        .unwrap()
}

/// The 14 digits a chunk header carries after its type digit, hguid and fileId.
fn header_stamp(chunk: &[u8]) -> &str {
    std::str::from_utf8(&chunk[8 + 24 + 16..8 + 24 + 16 + 14]).unwrap()
}

#[test]
fn batches_to_one_target_have_distinct_increasing_fguids() {
    let (_dir, ix) = indexed(30); // ten batches
    let mut job = plan(&ix, WHEN);
    job.set_targets(vec![CVT_A.into()]); // one target takes every batch
    assert_eq!(job.batch_count(), 10);
    let mut fguids = HashSet::new();
    let mut last = String::new();
    for b in 0..job.batch_count() {
        let sealed = job.seal(b, &HashSet::new()).unwrap();
        assert!(
            sealed.stamp > last,
            "batch {b}: {} after {last}",
            sealed.stamp
        );
        last.clone_from(&sealed.stamp);
        let at = livewire::stamp_time(&sealed.stamp).unwrap();
        let fguid = livewire::fguid(HGUID, 0, &sealed.cvt, at).unwrap();
        assert!(fguids.insert(fguid), "batch {b} repeats an earlier fguid");
        // The chunk headers and the records carry the batch's own time.
        for e in &sealed.entries {
            assert_eq!(header_stamp(&e.chunk), sealed.stamp);
        }
        assert!(sealed.records.iter().all(|r| r.stamp == sealed.stamp));
    }
}

#[test]
fn a_fallback_target_gets_the_same_batch_with_the_same_time() {
    // Official behaviour (CONFIRMED, machine 3 flows): the fallback body is the first one with
    // the target's cvt rewritten; the time does not change. The fguids differ by cvt.
    let (_dir, ix) = indexed(3);
    let mut job = plan(&ix, WHEN);
    let prepared = job.prepare(0, &HashSet::new()).unwrap();
    let first = prepared.encode(0, CVT_A).unwrap();
    let second = prepared.encode(1, CVT_B).unwrap();
    assert_eq!(first.stamp, second.stamp);
    assert_ne!(first.cvt, second.cvt);
    let at = livewire::stamp_time(&first.stamp).unwrap();
    assert_ne!(
        livewire::fguid(HGUID, 0, &first.cvt, at).unwrap(),
        livewire::fguid(HGUID, 0, &second.cvt, at).unwrap()
    );
}

#[test]
fn a_later_pass_starts_past_every_stamp_the_last_one_sent() {
    // Ten batches sealed at once are stamped a second apart, so the pass's last stamp runs ahead
    // of the clock. The next pass, planned at the pass's own start time, must still begin after.
    let (_dir, ix) = indexed(30);
    let mut job = plan(&ix, WHEN);
    let mut last = String::new();
    for b in 0..job.batch_count() {
        let sealed = job.seal(b, &HashSet::new()).unwrap();
        let at = livewire::stamp_time(&sealed.stamp).unwrap();
        let fguid = livewire::fguid(HGUID, 0, CVT_A, at).unwrap();
        if b % 2 == 0 {
            commit_batch(&ix, &sealed, &fguid, CVT_A, &HashSet::new()).unwrap();
        } else {
            reject_batch(&ix, &sealed, "interrupted").unwrap();
        }
        last = sealed.stamp;
    }
    let next = ix.next_upload_stamp(WHEN).unwrap();
    assert!(next > last, "{next} must follow {last}");
}

/// Resilience: the process dies after a pod accepted a batch and before the index recorded it.
/// A pass notes each batch's stamp before sending it ([`bzengine::backup`] does), so the next pass
/// starts past it even when the clock has barely moved. Without the note, a replan one second
/// after the pass began would reuse the in-flight batch's stamp, and a pod that already holds
/// that fguid refuses the batch.
#[test]
fn a_batch_in_flight_when_the_process_died_does_not_share_its_stamp_with_the_next_pass() {
    let (_dir, ix) = indexed(9); // three batches
    let mut job = plan(&ix, WHEN);
    let first = job.seal(0, &HashSet::new()).unwrap();
    let fguid =
        livewire::fguid(HGUID, 0, CVT_A, livewire::stamp_time(&first.stamp).unwrap()).unwrap();
    commit_batch(&ix, &first, &fguid, CVT_A, &HashSet::new()).unwrap();
    // Batch 1 is sent (and accepted by the pod); the process dies before commit_batch.
    let in_flight = job.seal(1, &HashSet::new()).unwrap();
    assert_eq!(
        in_flight.stamp,
        stamp_after(&first.stamp, 1),
        "a burst: one second per batch"
    );

    // What the pass did not do before: nothing noted, a quick restart reissues the stamp.
    let unnoted = ix.next_upload_stamp(WHEN + 1).unwrap();
    assert_eq!(
        unnoted, in_flight.stamp,
        "the hazard: the replan lands on the in-flight stamp"
    );

    // What it does now: the stamp is noted before the send.
    let (_dir, ix) = indexed(9);
    let mut job = plan(&ix, WHEN);
    let first = job.seal(0, &HashSet::new()).unwrap();
    commit_batch(&ix, &first, &fguid, CVT_A, &HashSet::new()).unwrap();
    let in_flight = job.seal(1, &HashSet::new()).unwrap();
    ix.note_upload_stamp(&in_flight.stamp).unwrap();
    let next = ix.next_upload_stamp(WHEN + 1).unwrap();
    assert!(
        next > in_flight.stamp,
        "{next} must follow the in-flight {}",
        in_flight.stamp
    );
}

fn stamp_after(stamp: &str, seconds: i64) -> String {
    let at = livewire::stamp_time(stamp).unwrap() + chrono::Duration::seconds(seconds);
    at.format("%Y%m%d%H%M%S").to_string()
}

/// Resilience: the clock jumps by hours in either direction (a manual change, a time zone fix, a
/// wrong battery clock corrected by NTP). Stamps stay strictly increasing, so no fguid repeats.
#[test]
fn stamps_stay_increasing_when_the_clock_jumps_back_and_forward_by_hours() {
    let (_dir, ix) = indexed(3);
    let mut seen: Vec<String> = Vec::new();
    // forward 5 h, back 7 h (2 h behind the start), forward 30 h, back 1 s.
    for now in [
        WHEN,
        WHEN + 5 * 3600,
        WHEN - 2 * 3600,
        WHEN + 30 * 3600,
        WHEN + 30 * 3600 - 1,
    ] {
        let s = ix.next_upload_stamp(now).unwrap();
        if let Some(prev) = seen.last() {
            assert!(&s > prev, "clock {now}: {s} does not follow {prev}");
        }
        seen.push(s);
    }
    // Stamps run ahead of a clock that went back, and catch up when it passes them again.
    let after_back = ix.next_upload_stamp(WHEN - 3600).unwrap();
    assert_eq!(after_back, stamp_after(seen.last().unwrap(), 1));
}
