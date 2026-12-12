//! Up to four batches in flight, as the official client has (CONFIRMED, docs/protocol/spec.md,
//! "Upload targets, retries and speed tests"): one batch per upload slot, each with its own
//! timestamp, its own primary and fallback target, and its own two tries.
//!
//! **Order is kept where it matters.**
//! * *Stamps* are issued when a batch is prepared, on the one reading thread, in batch order
//!   ([`crate::upload::StampClock`]); a resend to the fallback keeps its body and its time.
//! * *Slots* are taken in a fixed order ([`TargetPool::assign`]): the next free slot after the
//!   last one taken.
//! * *The index* records a batch only when every earlier batch is resolved (accepted or
//!   refused): finished batches wait in a small buffer ([`Resolved`], without their payload) and
//!   are committed in batch order, one transaction each. So the `bz_done` log lines, the large-file
//!   part bookkeeping and the `failed` set see batches in the order a sequential pass would.
//!   Whether production cares about the order of lines in a day's log is UNKNOWN; the official
//!   client appends in finish order, so this is the safe choice (batch order cannot be wrong
//!   where finish order might be). A crash loses only batches accepted but not yet committed, at
//!   most the ones in flight: they are uploaded again by the next pass under new stamps, as after
//!   a crash between an accept and its record today.
//! * *Memory* is bounded: the reading thread takes a [`Budget`] of planned bytes before it reads a
//!   batch, and the batch returns it when it is resolved. At most [`INFLIGHT_BYTES`] of batches
//!   (one batch minimum, so a 100 MiB file still goes) are read, sealed or on the wire together,
//!   and at most two are sealed (compressed and encrypted) at once.
//! * *A refusal* of both tries stops new batches (with the default `--max-failures 1`), fetches
//!   targets once more, and lets the batches already in flight finish and be recorded. Batches in
//!   flight finish on the targets they were given; the slots of the old set are dropped.
//!
//! The network is behind [`Wire`], so the whole loop runs against a fake in tests.

use crate::app::PassEvent;
use crate::backup::{BackupEvent, PassReport};
use crate::index::Index;
use crate::targets::{Assignment, TargetPolicy, TargetPool};
use crate::upload::{self, PreparedBatch, SealedBatch, PLACEHOLDER_CVT};
use crate::{Error, Result};
use bzkit::live_client::UploadTarget;
use bzkit::livewire;
use futures_util::stream::{FuturesUnordered, StreamExt};
use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Batches in flight at most: the official client's upload threads.
pub const MAX_IN_FLIGHT: usize = 4;

/// Planned bytes of batches that may be read, sealed or in flight together (a batch's planned size
/// is its worst-case wire size). Four ordinary batches (up to 15 MB each) fit with room to spare;
/// a 100 MiB file then runs with fewer others beside it. One batch always goes, however big.
pub const INFLIGHT_BYTES: usize = 192 << 20;

/// Batches sealed (compressed, encrypted) at the same time. Sealing is CPU work on the shared
/// rayon pool and holds about two extra copies of its batch.
const SEALING_AT_ONCE: usize = 2;

/// How far past the oldest unrecorded batch a new one may start, in multiples of the batches in
/// flight: a batch that hangs cannot let the rest of the pass run away from it.
const WINDOW_FACTOR: usize = 4;

/// Bytes the reading thread may have out at once (see the module notes).
#[derive(Debug)]
pub struct Budget {
    used: Mutex<usize>,
    freed: Condvar,
    max: usize,
}

/// Bytes taken from a [`Budget`]; they go back when it is dropped.
#[derive(Debug)]
pub struct Permit {
    budget: Arc<Budget>,
    bytes: usize,
}

impl Budget {
    #[must_use]
    pub fn new(max: usize) -> Arc<Self> {
        Arc::new(Self {
            used: Mutex::new(0),
            freed: Condvar::new(),
            max,
        })
    }

    /// Wait until `bytes` fit (or nothing is out, so one batch always goes), then take them.
    /// `None` when `give_up` says so while waiting (the pass ended).
    pub fn acquire(self: &Arc<Self>, bytes: usize, give_up: impl Fn() -> bool) -> Option<Permit> {
        let mut used = self.used.lock().ok()?;
        while *used != 0 && *used + bytes > self.max {
            if give_up() {
                return None;
            }
            used = self
                .freed
                .wait_timeout(used, Duration::from_millis(50))
                .ok()?
                .0;
        }
        *used += bytes;
        Some(Permit {
            budget: Arc::clone(self),
            bytes,
        })
    }

    /// Bytes out now.
    #[must_use]
    pub fn used(&self) -> usize {
        self.used.lock().map(|u| *u).unwrap_or(0)
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        if let Ok(mut used) = self.budget.used.lock() {
            *used = used.saturating_sub(self.bytes);
        }
        self.budget.freed.notify_all();
    }
}

/// The network side of a pass.
pub(crate) trait Wire {
    /// `get_b1_upload_urls`.
    async fn fetch_targets(&self, count: u32) -> std::result::Result<Vec<UploadTarget>, String>;
    /// One try: send `sealed` to `target` (the one it was sealed for). `Ok` carries the target
    /// that accepted it; `Err` is the reason it did not.
    async fn send(
        &self,
        sealed: &SealedBatch,
        target: &UploadTarget,
    ) -> std::result::Result<UploadTarget, String>;
}

/// Per-attempt diagnostics for finding why production refuses batches: with
/// `BZCLIENT_UPLOAD_TRACE=1`, one line on stderr per attempt (batch, slot, attempt, the target's
/// host, files, bytes, seconds since the fetch, sealing time, send time, result). Hosts only: no
/// URL path or query, no token.
pub(crate) struct Trace(pub bool);

impl Trace {
    pub(crate) fn from_env() -> Self {
        Self(std::env::var_os("BZCLIENT_UPLOAD_TRACE").is_some_and(|v| !v.is_empty() && v != "0"))
    }

    /// Whatever the caller formatted, nothing secret leaves in a trace.
    fn clean(text: &str) -> String {
        bzkit::redact::line(text)
    }

    pub(crate) fn line(&self, text: &str) {
        if self.0 {
            eprintln!("upload-trace: {}", Self::clean(text));
        }
    }
}

pub(crate) struct FlightArgs<'a> {
    pub ix: &'a Index,
    pub hguid: &'a str,
    pub policy: TargetPolicy,
    /// Batches in flight at most (1 to [`MAX_IN_FLIGHT`]).
    pub in_flight: usize,
    pub max_failures: usize,
    /// Sources of refused batches, shared with the reading thread (it skips their later chunks).
    pub failed: &'a Arc<Mutex<HashSet<usize>>>,
    pub stop: Option<&'a dyn Fn() -> bool>,
    pub trace: &'a Trace,
}

struct Accepted {
    target: UploadTarget,
    fguid: String,
    bytes: u64,
}

/// A batch's outcome, waiting for its turn to be recorded. Its payload is gone.
enum Resolved {
    /// Nothing to upload or record.
    Nothing,
    /// Every file was deduplicated: only recorded.
    DedupOnly(SealedBatch),
    Accepted(SealedBatch, Accepted),
    Refused(SealedBatch, String),
}

struct FlightDone {
    batch: usize,
    slot: usize,
    epoch: u64,
    swapped: bool,
    /// Why the first try failed, when the batch went to the fallback.
    retry: Option<String>,
    sealed: SealedBatch,
    outcome: std::result::Result<Accepted, String>,
}

enum FetchKind {
    /// The pool had no set and a batch wanted a slot: failing it ends the pass.
    Needed,
    /// After a double failure: the official client fetches once more.
    Refresh { after: usize },
}

enum Done {
    Flight(Result<Box<FlightDone>>),
    Fetched(FetchKind, std::result::Result<Vec<UploadTarget>, String>),
}

type Fut<'a> = Pin<Box<dyn Future<Output = Done> + 'a>>;

/// Seal for `target` on the blocking pool. Returns the batch and the milliseconds it took.
async fn seal(
    prepared: &Arc<PreparedBatch>,
    slot: usize,
    target: &UploadTarget,
    gate: &tokio::sync::Semaphore,
) -> Result<(SealedBatch, u128)> {
    let _turn = gate
        .acquire()
        .await
        .map_err(|_| Error::Other("sealing gate closed".into()))?;
    let started = Instant::now();
    let (p, cvt) = (Arc::clone(prepared), target.cvt.clone());
    let sealed = tokio::task::spawn_blocking(move || p.encode(slot, &cvt))
        .await
        .map_err(|e| Error::Other(format!("sealing failed: {e}")))??;
    Ok((sealed, started.elapsed().as_millis()))
}

/// The date and time a batch's chunks and records carry.
fn batch_time(sealed: &SealedBatch) -> chrono::DateTime<chrono::Utc> {
    livewire::stamp_time(&sealed.stamp).unwrap_or_else(chrono::Utc::now)
}

/// The fguid the pod stored the batch under: a part of a large file (or a medium file) sent alone
/// by `upload_to_vault` carries its chunk's fileId, a `bz_many_files_2` batch carries 0.
fn accepted_fguid(hguid: &str, sealed: &SealedBatch, cvt: &str) -> Result<String> {
    let at = batch_time(sealed);
    let id = if sealed.vault && sealed.entries.len() == 1 {
        sealed.entries[0].file_id
    } else {
        0
    };
    Ok(livewire::fguid(hguid, id, cvt, at)?)
}

/// One batch's life: seal for the slot's primary, send; on a refusal one more try at once on the
/// slot's fallback (the same batch with that target's cvt, the same stamp).
#[allow(clippy::too_many_arguments)]
async fn fly<W: Wire>(
    wire: &W,
    hguid: &str,
    prepared: Arc<PreparedBatch>,
    a: Assignment,
    gate: &tokio::sync::Semaphore,
    trace: &Trace,
    since_fetch: Option<f64>,
) -> Result<Box<FlightDone>> {
    let batch = prepared.batch;
    let attempt = |sealed: &SealedBatch,
                   target: &UploadTarget,
                   n: usize,
                   seal_ms: u128,
                   started: Instant,
                   ok: bool| {
        if trace.0 {
            trace.line(&format!(
                "batch={batch} slot={} attempt={n} host={} files={} bytes={} since_fetch={:.1}s seal={seal_ms}ms send={}ms result={}",
                a.slot,
                crate::targets::host_of(&target.url),
                sealed.entries.len(),
                sealed.wire_len(),
                since_fetch.unwrap_or(0.0),
                started.elapsed().as_millis(),
                if ok { "accepted" } else { "refused" },
            ));
        }
    };
    let (sealed, seal_ms) = seal(&prepared, a.slot, &a.primary, gate).await?;
    let started = Instant::now();
    let first = wire.send(&sealed, &a.primary).await;
    attempt(&sealed, &a.primary, 1, seal_ms, started, first.is_ok());
    let mut done = FlightDone {
        batch,
        slot: a.slot,
        epoch: a.epoch,
        swapped: false,
        retry: None,
        sealed,
        outcome: Err(String::new()),
    };
    let finish = |done: &mut FlightDone, t: UploadTarget| -> Result<()> {
        let bytes = done.sealed.wire_len() as u64;
        let fguid = accepted_fguid(hguid, &done.sealed, &t.cvt)?;
        done.outcome = Ok(Accepted {
            target: t,
            fguid,
            bytes,
        });
        // The payload is no longer needed, and a batch waiting its turn must not hold it.
        done.sealed.entries.clear();
        Ok(())
    };
    match first {
        Ok(t) => finish(&mut done, t)?,
        Err(reason) => {
            if a.fallback.cvt == a.primary.cvt {
                done.outcome = Err(reason);
            } else {
                done.retry = Some(reason);
                let (second, seal_ms) = seal(&prepared, a.slot, &a.fallback, gate).await?;
                done.sealed = second;
                let started = Instant::now();
                match wire.send(&done.sealed, &a.fallback).await {
                    Ok(t) => {
                        attempt(&done.sealed, &a.fallback, 2, seal_ms, started, true);
                        done.swapped = true;
                        finish(&mut done, t)?;
                    }
                    Err(e) => {
                        attempt(&done.sealed, &a.fallback, 2, seal_ms, started, false);
                        done.outcome = Err(e);
                    }
                }
            }
        }
    }
    if done.outcome.is_err() {
        done.sealed.entries.clear();
    }
    Ok(Box::new(done))
}

/// Run the pass's batches: receive them from the reading thread, keep up to `in_flight` of them on
/// the wire, and record each in batch order. See the module notes.
///
/// # Errors
/// On an index error, a sealing failure, or an error from the reading thread. Batches already
/// accepted when it happens are recorded first, as far as order allows.
#[allow(clippy::too_many_lines)]
pub(crate) async fn run_flights<W: Wire>(
    wire: &W,
    args: FlightArgs<'_>,
    rx: &mut tokio::sync::mpsc::Receiver<PassEvent>,
    report: &mut PassReport,
    event: &mut impl FnMut(BackupEvent),
    sync_log: &mut impl FnMut(&mut PassReport),
) -> Result<()> {
    let FlightArgs {
        ix,
        hguid,
        policy,
        in_flight,
        max_failures,
        failed,
        stop,
        trace,
    } = args;
    let policy = policy.sane();
    let limit = in_flight.clamp(1, MAX_IN_FLIGHT).min(policy.slots);
    let window = limit * WINDOW_FACTOR;
    let gate = tokio::sync::Semaphore::new(SEALING_AT_ONCE);
    let mut pool = TargetPool::new(policy);
    let mut flights: FuturesUnordered<Fut<'_>> = FuturesUnordered::new();
    let mut running = 0usize;
    let mut fetching = false;
    let mut resolved: BTreeMap<usize, Resolved> = BTreeMap::new();
    let (mut received, mut next_commit) = (0usize, 0usize);
    let mut consecutive = 0usize;
    let mut halt = false;
    let mut reading = true;
    let mut fatal: Option<Error> = None;

    loop {
        if !halt && stop.is_some_and(|f| f()) {
            report.interrupted = true;
            halt = true;
        }
        let may_start = !halt && reading && fatal.is_none() && running < limit && !fetching;
        if may_start && pool.needs_fetch() {
            let count = pool.policy().count;
            flights.push(Box::pin(async move {
                Done::Fetched(FetchKind::Needed, wire.fetch_targets(count).await)
            }));
            fetching = true;
            continue;
        }
        let can_receive = may_start && pool.has_free_slot() && received - next_commit < window;
        if !can_receive && flights.is_empty() {
            break;
        }
        tokio::select! {
            biased;
            done = flights.next(), if !flights.is_empty() => {
                match done {
                    None => {}
                    Some(Done::Fetched(kind, result)) => {
                        fetching = false;
                        match (result, kind) {
                            (Ok(set), kind) if !set.is_empty() => {
                                if let FetchKind::Refresh { after } = kind {
                                    trace.line(&format!("refresh after giving up on batch {after}: ok"));
                                }
                                pool.install(set);
                            }
                            (other, FetchKind::Needed) => {
                                // No target to try says nothing about the files: they stay pending
                                // (not rejected) and the next pass asks again.
                                report.last_error = Some(match other {
                                    Err(reason) => reason,
                                    Ok(_) => "get_b1_upload_urls returned no targets".into(),
                                });
                                report.stopped_early = true;
                                halt = true;
                            }
                            (_, FetchKind::Refresh { after }) => {
                                trace.line(&format!("refresh after giving up on batch {after}: failed"));
                            }
                        }
                    }
                    Some(Done::Flight(Err(e))) => {
                        // Sealing failed: a bug, not a network condition.
                        running -= 1;
                        fatal.get_or_insert(e);
                        halt = true;
                    }
                    Some(Done::Flight(Ok(d))) => {
                        running -= 1;
                        let FlightDone { batch, slot, epoch, swapped, retry, sealed, outcome } = *d;
                        pool.release(slot, epoch, swapped);
                        if let Some(reason) = retry {
                            report.batch_retries += 1;
                            event(BackupEvent::BatchRetry { batch, attempt: 1, reason });
                        }
                        match outcome {
                            Ok(a) => {
                                consecutive = 0;
                                resolved.insert(batch, Resolved::Accepted(sealed, a));
                            }
                            Err(reason) => {
                                let reason: String = bzkit::redact::text(&reason).chars().take(300).collect();
                                if let Ok(mut f) = failed.lock() {
                                    f.extend(sealed.sources.iter().copied());
                                }
                                consecutive += 1;
                                // Both tries failed. The official client now fetches targets once
                                // more (no `sync_host_info`) and ends the pass; the batch waits for
                                // the next one. With a larger `max_failures` the new set is used to
                                // go on. Batches in flight finish on the targets they have, and when
                                // several of them fail on one set (all four, say) it is dropped and
                                // refetched once, not once for each.
                                if pool.is_current(epoch) {
                                    pool.invalidate();
                                    if !fetching {
                                        let count = pool.policy().count;
                                        flights.push(Box::pin(async move {
                                            Done::Fetched(
                                                FetchKind::Refresh { after: batch },
                                                wire.fetch_targets(count).await,
                                            )
                                        }));
                                        fetching = true;
                                    }
                                }
                                if consecutive >= max_failures {
                                    report.stopped_early = true;
                                    halt = true;
                                }
                                resolved.insert(batch, Resolved::Refused(sealed, reason));
                            }
                        }
                    }
                }
            }
            got = rx.recv(), if can_receive => {
                match got {
                    None => reading = false,
                    Some(Err(e)) => {
                        fatal.get_or_insert(e);
                        halt = true;
                    }
                    Some(Ok(p)) => {
                        received += 1;
                        let p = Arc::new(p);
                        report.changed += p.changed().len();
                        // Can't be read at all: not "changed". Health names the file and the
                        // reason, and the file stays queued, so a fixed permission is picked up by
                        // the next pass.
                        for (path, reason) in p.unreadable() {
                            ix.mark_unreadable(path, reason)?;
                            report.unreadable += 1;
                            report
                                .last_unreadable
                                .get_or_insert_with(|| (path.clone(), reason.clone()));
                        }
                        // Saved parts that no longer match their file: start that file over next pass.
                        for path in p.torn() {
                            ix.abandon_partial(path, chrono::Utc::now().timestamp())?;
                        }
                        if !p.changed().is_empty() {
                            event(BackupEvent::FilesChanged { count: p.changed().len() });
                        }
                        if !p.has_work() {
                            resolved.insert(p.batch, Resolved::Nothing);
                        } else if !p.has_upload() {
                            resolved.insert(p.batch, Resolved::DedupOnly(p.encode(0, PLACEHOLDER_CVT)?));
                        } else {
                            let a = pool.assign().ok_or_else(|| {
                                Error::Other("no free upload slot for a batch".into())
                            })?;
                            // The pod will see this stamp whether or not we live to record
                            // the batch: a later pass must start past it (a pod refuses an
                            // fguid it already accepted).
                            ix.note_upload_stamp(p.stamp())?;
                            let since = pool.age_secs();
                            running += 1;
                            report.peak_in_flight = report.peak_in_flight.max(running);
                            let (gate, hg) = (&gate, hguid);
                            flights.push(Box::pin(async move {
                                Done::Flight(fly(wire, hg, p, a, gate, trace, since).await)
                            }));
                        }
                    }
                }
            }
        }

        // Record what is ready, in batch order.
        while let Some(r) = resolved.remove(&next_commit) {
            next_commit += 1;
            match r {
                Resolved::Nothing => {}
                Resolved::DedupOnly(sealed) => {
                    let failed_now = failed.lock().map(|s| s.clone()).unwrap_or_default();
                    upload::commit_batch(ix, &sealed, "", "", &failed_now)?;
                    sync_log(report);
                }
                Resolved::Accepted(sealed, a) => {
                    let failed_now = failed.lock().map(|s| s.clone()).unwrap_or_default();
                    // The pod has the batch; the index does not yet (test point).
                    crate::failpoint::hit("batch.accepted");
                    upload::commit_batch(ix, &sealed, &a.fguid, &a.target.cvt, &failed_now)?;
                    crate::failpoint::hit("batch.committed");
                    sync_log(report);
                    report.batches_ok += 1;
                    report.bytes += a.bytes;
                    event(BackupEvent::BatchAccepted {
                        batch: sealed.batch,
                        bytes: a.bytes,
                    });
                }
                Resolved::Refused(sealed, reason) => {
                    let sources = upload::reject_batch(ix, &sealed, &reason)?;
                    if let Ok(mut f) = failed.lock() {
                        f.extend(sources);
                    }
                    report.batches_refused += 1;
                    event(BackupEvent::BatchRefused {
                        batch: sealed.batch,
                        reason: reason.clone(),
                    });
                    report.last_error = Some(reason);
                }
            }
            // The batch is committed or rejected: a safe point to wind down.
            if !halt && stop.is_some_and(|f| f()) {
                report.interrupted = true;
                halt = true;
            }
        }
    }
    report.target_fetches = pool.fetches();
    match fatal {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn trace_lines_never_carry_secrets() {
        const M: &str = "SYNTH-SECRET-MARKER";
        let t = Trace::clean(&format!(
            "batch=1 host=pod.example refused: POST https://u:{M}@pod.example/x?sig={M} failed, bz_auth_token={M}"
        ));
        assert!(!t.contains("SYNTH"), "{t}");
        assert!(t.contains("batch=1 host=pod.example"), "{t}");
    }

    use super::*;
    use crate::app::seal_pipeline;
    use crate::excludes::Excludes;
    use crate::scan::scan_paths;
    use crate::upload::{UploadJob, UploadOptions};
    use bzkit::crypto::{self, KeyPair};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::OnceLock;

    const HGUID: &str = "0123456789abcdef01234567";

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
        let dir = tempfile::tempdir().unwrap();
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

    #[derive(Clone, Debug)]
    struct Sent {
        batch: usize,
        stamp: String,
        cvt: String,
        ok: bool,
    }

    #[derive(Default)]
    struct Inner {
        now: usize,
        peak: usize,
        sent: Vec<Sent>,
        finished: Vec<usize>,
        fetches: usize,
        attempts: std::collections::HashMap<usize, usize>,
    }

    type Hold = Box<dyn Fn(usize, &Inner) -> bool + Send + Sync>;

    /// A pod stand-in: a delay and a verdict per (batch, attempt), and a count of what overlapped.
    struct Fake {
        inner: Mutex<Inner>,
        delay_ms: Box<dyn Fn(usize, usize) -> u64 + Send + Sync>,
        refuse: Box<dyn Fn(usize, usize) -> bool + Send + Sync>,
        /// A send of this batch does not start its delay until this says so: it makes the tests
        /// depend on what happened, not on how long sealing took.
        wait_for: Hold,
    }

    impl Fake {
        fn new(
            delay_ms: impl Fn(usize, usize) -> u64 + Send + Sync + 'static,
            refuse: impl Fn(usize, usize) -> bool + Send + Sync + 'static,
        ) -> Self {
            Self {
                inner: Mutex::default(),
                delay_ms: Box::new(delay_ms),
                refuse: Box::new(refuse),
                wait_for: Box::new(|_, _| true),
            }
        }
        fn holding(
            mut self,
            wait_for: impl Fn(usize, &Inner) -> bool + Send + Sync + 'static,
        ) -> Self {
            self.wait_for = Box::new(wait_for);
            self
        }
        fn plain() -> Self {
            Self::new(|_, _| 5, |_, _| false)
        }
        fn sent(&self) -> Vec<Sent> {
            self.inner.lock().unwrap().sent.clone()
        }
        fn accepted(&self) -> Vec<Sent> {
            self.sent().into_iter().filter(|s| s.ok).collect()
        }
    }

    impl Wire for Fake {
        async fn fetch_targets(
            &self,
            count: u32,
        ) -> std::result::Result<Vec<UploadTarget>, String> {
            let set = {
                let mut i = self.inner.lock().unwrap();
                i.fetches += 1;
                i.fetches
            };
            Ok((0..count)
                .map(|t| UploadTarget {
                    cvt: format!("c003_v{:07}_t{t:04}", 1000 + set * 10 + t as usize),
                    url: format!("https://pod-{set}-{t}.example/x?token=secret"),
                })
                .collect())
        }

        async fn send(
            &self,
            sealed: &SealedBatch,
            target: &UploadTarget,
        ) -> std::result::Result<UploadTarget, String> {
            let batch = sealed.batch;
            let attempt = {
                let mut i = self.inner.lock().unwrap();
                i.now += 1;
                i.peak = i.peak.max(i.now);
                let a = i.attempts.entry(batch).or_default();
                *a += 1;
                *a
            };
            while !(self.wait_for)(batch, &self.inner.lock().unwrap()) {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            tokio::time::sleep(Duration::from_millis((self.delay_ms)(batch, attempt))).await;
            let ok = !(self.refuse)(batch, attempt);
            let mut i = self.inner.lock().unwrap();
            i.now -= 1;
            i.finished.push(batch);
            i.sent.push(Sent {
                batch,
                stamp: sealed.stamp.clone(),
                cvt: target.cvt.clone(),
                ok,
            });
            if ok {
                Ok(target.clone())
            } else {
                Err("interrupted, version: 10.0.4.1081".into())
            }
        }
    }

    struct Run {
        report: PassReport,
        accepted_order: Vec<usize>,
        result: Result<()>,
    }

    fn pass(
        ix: &Index,
        wire: &Fake,
        in_flight: usize,
        max_failures: usize,
        budget: usize,
        stop: Option<&dyn Fn() -> bool>,
    ) -> Run {
        let job = UploadJob::plan_backblaze(ix, HGUID, &keys().public_key, &opts())
            .unwrap()
            .unwrap();
        let failed: Arc<Mutex<HashSet<usize>>> = Arc::default();
        let (mut rx, producer) = seal_pipeline(job, Arc::clone(&failed), Budget::new(budget));
        let mut report = PassReport::default();
        let mut accepted_order = Vec::new();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let trace = Trace(false);
        let result = rt.block_on(run_flights(
            wire,
            FlightArgs {
                ix,
                hguid: HGUID,
                policy: TargetPolicy::default(),
                in_flight,
                max_failures,
                failed: &failed,
                stop,
                trace: &trace,
            },
            &mut rx,
            &mut report,
            &mut |e| {
                if let BackupEvent::BatchAccepted { batch, .. } = e {
                    accepted_order.push(batch);
                }
            },
            &mut |_| {},
        ));
        drop(rx);
        producer.join().unwrap();
        Run {
            report,
            accepted_order,
            result,
        }
    }

    /// The `d<date>_m<time>` of each logged line's fguid, in log order.
    fn log_times(ix: &Index) -> Vec<String> {
        ix.done_lines()
            .unwrap()
            .into_iter()
            .map(|(_, line)| {
                let at = line.find("_d").expect("a line names its fguid");
                line[at + 2..at + 2 + 8 + 2 + 6].to_string()
            })
            .collect()
    }

    const BIG: usize = INFLIGHT_BYTES;

    #[test]
    fn four_batches_overlap_finish_out_of_order_and_are_recorded_in_batch_order() {
        let (_dir, ix) = indexed(36); // twelve batches
                                      // The earlier the batch, the longer it takes: they finish in nearly reverse order.
        let wire = Fake::new(|b, _| (12 - b as u64) * 10, |_, _| false)
            .holding(|_, i| i.attempts.len() >= 4); // all four on the wire before any answers
        let paths: Vec<String> = ix.pending().unwrap().into_iter().map(|(p, _)| p).collect();
        let r = pass(&ix, &wire, 4, 1, BIG, None);
        r.result.unwrap();
        assert_eq!(r.report.batches_ok, 12);
        assert_eq!(r.report.peak_in_flight, 4);
        assert_eq!(wire.inner.lock().unwrap().peak, 4, "four really overlapped");
        let finished = wire.inner.lock().unwrap().finished.clone();
        assert_ne!(
            finished,
            (0..12).collect::<Vec<_>>(),
            "the fake finished them out of order"
        );
        // Recorded in batch order whatever order they finished in.
        assert_eq!(r.accepted_order, (0..12).collect::<Vec<_>>());
        let times = log_times(&ix);
        assert_eq!(times.len(), 36);
        assert!(
            times.windows(2).all(|w| w[0] <= w[1]),
            "the bz_done log is in batch (stamp) order: {times:?}"
        );
        // Every batch has its own stamp, and no (stamp, cvt) pair repeats.
        let sent = wire.accepted();
        let stamps: HashSet<_> = sent.iter().map(|s| s.stamp.clone()).collect();
        assert_eq!(stamps.len(), 12);
        let pairs: HashSet<_> = sent
            .iter()
            .map(|s| (s.stamp.clone(), s.cvt.clone()))
            .collect();
        assert_eq!(pairs.len(), 12);
        let mut by_batch = sent.clone();
        by_batch.sort_by_key(|s| s.batch);
        assert!(by_batch.windows(2).all(|w| w[0].stamp < w[1].stamp));
        // Four different targets at once; fileIds are one per path.
        let c = ix.counts().unwrap();
        assert_eq!((c.uploaded, c.pending, c.rejected), (36, 0, 0));
        let ids: HashSet<u64> = paths
            .iter()
            .map(|p| ix.latest_version(p).unwrap()[0].file_id)
            .collect();
        assert_eq!(ids.len(), 36, "one fileId per path, none shared");
    }

    #[test]
    fn one_in_flight_is_the_sequential_pass() {
        let (_dir, ix) = indexed(15);
        let wire = Fake::new(|_, _| 3, |_, _| false);
        let r = pass(&ix, &wire, 1, 1, BIG, None);
        r.result.unwrap();
        assert_eq!(r.report.peak_in_flight, 1);
        assert_eq!(wire.inner.lock().unwrap().peak, 1);
        assert_eq!(wire.inner.lock().unwrap().finished, vec![0, 1, 2, 3, 4]);
        assert_eq!(ix.counts().unwrap().uploaded, 15);
    }

    #[test]
    fn one_slow_slot_does_not_hold_the_others_back() {
        let (_dir, ix) = indexed(36);
        // Batch 0 does not answer until all eleven others have.
        let wire =
            Fake::new(|_, _| 3, |_, _| false).holding(|b, i| b != 0 || i.finished.len() >= 11);
        let r = pass(&ix, &wire, 4, 1, BIG, None);
        r.result.unwrap();
        let finished = wire.inner.lock().unwrap().finished.clone();
        assert_eq!(
            finished.last(),
            Some(&0),
            "the slow one finished last: {finished:?}"
        );
        assert_eq!(r.report.batches_ok, 12);
        assert_eq!(r.accepted_order, (0..12).collect::<Vec<_>>());
        assert_eq!(ix.counts().unwrap().uploaded, 36);
    }

    #[test]
    fn a_refused_first_try_goes_to_the_fallback_with_the_same_stamp_while_others_fly() {
        let (_dir, ix) = indexed(36);
        let wire = Fake::new(|b, _| 20 + b as u64, |b, attempt| b == 2 && attempt == 1)
            .holding(|_, i| i.attempts.len() >= 4);
        let r = pass(&ix, &wire, 4, 1, BIG, None);
        r.result.unwrap();
        assert_eq!(r.report.batch_retries, 1);
        assert_eq!(r.report.batches_ok, 12);
        assert_eq!(r.report.batches_refused, 0);
        assert_eq!(r.report.peak_in_flight, 4);
        let two: Vec<_> = wire.sent().into_iter().filter(|s| s.batch == 2).collect();
        assert_eq!(two.len(), 2);
        assert_eq!(two[0].stamp, two[1].stamp, "a resend keeps its stamp");
        assert_ne!(
            two[0].cvt, two[1].cvt,
            "and goes to the slot's other target"
        );
        assert!(!two[0].ok && two[1].ok);
        assert_eq!(
            wire.inner.lock().unwrap().fetches,
            1,
            "a fallback needs no fetch"
        );
        assert_eq!(ix.counts().unwrap().uploaded, 36);
    }

    #[test]
    fn a_double_failure_lets_the_batches_in_flight_finish_and_ends_the_pass() {
        let (_dir, ix) = indexed(36);
        // Batch 1 is refused twice; 0, 2 and 3 are on the wire, and answer only after it has been.
        let wire = Fake::new(|_, _| 5, |b, _| b == 1).holding(|b, i| {
            b == 1 || (i.attempts.len() >= 4 && i.finished.iter().filter(|&&f| f == 1).count() >= 2)
        });
        let r = pass(&ix, &wire, 4, 1, BIG, None);
        r.result.unwrap();
        assert!(r.report.stopped_early);
        assert_eq!(r.report.batches_refused, 1);
        assert_eq!(r.report.batches_ok, 3, "the three in flight were kept");
        assert_eq!(r.accepted_order, vec![0, 2, 3]);
        assert_eq!(
            r.report.target_fetches, 2,
            "one more fetch after the double failure"
        );
        assert!(
            wire.sent().iter().all(|s| s.batch < 4),
            "no new batch started after the pass gave up"
        );
        let c = ix.counts().unwrap();
        assert_eq!((c.uploaded, c.rejected, c.pending), (9, 3, 24));
        assert_eq!(log_times(&ix).len(), 9);
    }

    #[test]
    fn four_batches_failing_together_fetch_targets_once_more_not_four_times() {
        let (_dir, ix) = indexed(36);
        // Every send is refused: the four in flight each try twice, then the pass ends.
        let wire = Fake::new(|_, _| 20, |_, _| true);
        let r = pass(&ix, &wire, 4, 1, BIG, None);
        r.result.unwrap();
        assert_eq!(r.report.batches_refused, 4);
        assert_eq!(wire.sent().len(), 8, "two tries each, nothing after");
        assert_eq!(
            r.report.target_fetches, 2,
            "one fetch more, not one per batch"
        );
        let c = ix.counts().unwrap();
        assert_eq!((c.uploaded, c.rejected, c.pending), (0, 12, 24));
    }

    #[test]
    fn with_more_failures_allowed_the_pass_goes_on_with_the_new_set() {
        let (_dir, ix) = indexed(36);
        // Batch 1 is refused twice; the others answer only once the new set has been fetched.
        let wire = Fake::new(|_, _| 5, |b, _| b == 1)
            .holding(|b, i| b == 1 || (i.attempts.len() >= 4 && i.fetches >= 2));
        let r = pass(&ix, &wire, 4, 2, BIG, None);
        r.result.unwrap();
        assert!(!r.report.stopped_early);
        assert_eq!(r.report.batches_refused, 1);
        assert_eq!(r.report.batches_ok, 11);
        assert_eq!(r.report.target_fetches, 2);
        let c = ix.counts().unwrap();
        assert_eq!((c.uploaded, c.rejected), (33, 3));
        // Batches after the failure used the new set's targets.
        let first_set = |cvt: &str| cvt.contains("_v000101");
        assert!(wire
            .accepted()
            .iter()
            .filter(|s| s.batch >= 4)
            .all(|s| !first_set(&s.cvt)));
    }

    #[test]
    fn a_crash_between_accept_and_record_loses_and_duplicates_nothing() {
        let (_dir, ix) = indexed(36);
        // Batch 0 never answers; 1, 2 and 3 are accepted at once. Nothing is recorded for them:
        // an earlier batch is unresolved. Then the process dies (the pass is dropped).
        let wire = Fake::new(|b, _| if b == 0 { 3_600_000 } else { 5 }, |_, _| false);
        {
            let job = UploadJob::plan_backblaze(&ix, HGUID, &keys().public_key, &opts())
                .unwrap()
                .unwrap();
            let failed: Arc<Mutex<HashSet<usize>>> = Arc::default();
            let (mut rx, producer) = seal_pipeline(job, Arc::clone(&failed), Budget::new(BIG));
            let mut report = PassReport::default();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .unwrap();
            let trace = Trace(false);
            let mut on_event = |_: BackupEvent| {};
            let mut on_log = |_: &mut PassReport| {};
            // The process dies as soon as the pod has accepted the three batches that answer.
            let died = rt.block_on(async {
                tokio::select! {
                    _ = run_flights(
                        &wire,
                        FlightArgs {
                            ix: &ix,
                            hguid: HGUID,
                            policy: TargetPolicy::default(),
                            in_flight: 4,
                            max_failures: 1,
                            failed: &failed,
                            stop: None,
                            trace: &trace,
                        },
                        &mut rx,
                        &mut report,
                        &mut on_event,
                        &mut on_log,
                    ) => false,
                    () = async {
                        while wire.accepted().len() < 3 {
                            tokio::time::sleep(Duration::from_millis(2)).await;
                        }
                    } => true,
                }
            });
            assert!(died, "the pass was still running when it died");
            drop(rx);
            producer.join().unwrap();
        }
        let first = wire.accepted();
        assert!(
            first.len() >= 3,
            "the pod accepted the batches that answered"
        );
        let c = ix.counts().unwrap();
        assert_eq!(
            (c.uploaded, c.pending, c.chunks),
            (0, 36, 0),
            "nothing half recorded"
        );
        assert!(ix.done_lines().unwrap().is_empty());

        // The next pass uploads everything, under stamps no earlier pass used.
        let again = Fake::plain();
        let r = pass(&ix, &again, 4, 1, BIG, None);
        r.result.unwrap();
        assert_eq!(r.report.batches_ok, 12);
        let c = ix.counts().unwrap();
        assert_eq!((c.uploaded, c.pending), (36, 0));
        assert_eq!(ix.done_lines().unwrap().len(), 36, "each file logged once");
        let used: HashSet<String> = first.iter().map(|s| s.stamp.clone()).collect();
        let new: Vec<String> = again.accepted().into_iter().map(|s| s.stamp).collect();
        assert!(
            new.iter().all(|s| !used.contains(s)),
            "a stamp the pod accepted before the crash is never used again"
        );
        let highest_old = used.iter().max().unwrap();
        assert!(new.iter().all(|s| s > highest_old));
    }

    #[test]
    fn stopping_lets_the_batches_in_flight_finish_and_records_them() {
        let (_dir, ix) = indexed(36);
        let wire = Fake::new(|_, _| 40, |_, _| false);
        let gone = AtomicBool::new(false);
        let stop = || {
            // After the first accept the user pauses.
            if !wire.inner.lock().unwrap().finished.is_empty() {
                gone.store(true, Ordering::SeqCst);
            }
            gone.load(Ordering::SeqCst)
        };
        let r = pass(&ix, &wire, 4, 1, BIG, Some(&stop));
        r.result.unwrap();
        assert!(r.report.interrupted);
        let ok = wire.accepted().len();
        assert_eq!(
            r.report.batches_ok, ok,
            "everything the pod accepted is recorded"
        );
        assert!((1..12).contains(&ok));
        let c = ix.counts().unwrap();
        assert_eq!(c.uploaded as usize, ok * 3);
        assert_eq!(c.pending as usize, 36 - ok * 3);
    }

    #[test]
    fn a_small_budget_bounds_how_many_batches_are_out_at_once() {
        let (_dir, ix) = indexed(36);
        let job = UploadJob::plan_backblaze(&ix, HGUID, &keys().public_key, &opts())
            .unwrap()
            .unwrap();
        let one = job.planned_len(0);
        drop(job);
        let wire = Fake::new(|_, _| 15, |_, _| false).holding(|_, i| i.attempts.len() >= 2);
        // Room for two batches: never more than two on the wire, though four slots exist.
        let r = pass(&ix, &wire, 4, 1, one * 2 + one / 2, None);
        r.result.unwrap();
        assert_eq!(wire.inner.lock().unwrap().peak, 2);
        assert_eq!(ix.counts().unwrap().uploaded, 36);
        // Room for less than one: a batch still goes, alone.
        let (_d2, ix2) = indexed(9);
        let wire = Fake::new(|_, _| 5, |_, _| false);
        let r = pass(&ix2, &wire, 4, 1, 1, None);
        r.result.unwrap();
        assert_eq!(wire.inner.lock().unwrap().peak, 1);
        assert_eq!(ix2.counts().unwrap().uploaded, 9);
    }

    #[test]
    fn the_budget_hands_bytes_back_when_a_permit_is_dropped() {
        let b = Budget::new(100);
        let a = b.acquire(60, || false).unwrap();
        assert_eq!(b.used(), 60);
        // 60 more do not fit: the wait gives up when told to.
        assert!(b.acquire(60, || true).is_none());
        // A batch larger than the whole budget goes only when nothing else is out.
        drop(a);
        let big = b.acquire(500, || false).unwrap();
        assert_eq!(b.used(), 500);
        assert!(b.acquire(1, || true).is_none());
        drop(big);
        assert_eq!(b.used(), 0);
    }
}
