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
    pub fn acquire(
        self: &Arc<Self>,
        bytes: usize,
        give_up: impl Fn() -> bool,
    ) -> Option<Permit> {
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

    pub(crate) fn line(&self, text: &str) {
        if self.0 {
            eprintln!("upload-trace: {text}");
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
                                let reason: String = reason.chars().take(300).collect();
                                if let Ok(mut f) = failed.lock() {
                                    f.extend(sealed.sources.iter().copied());
                                }
                                consecutive += 1;
                                // Both tries failed. The official client now fetches targets once
                                // more (no `sync_host_info`) and ends the pass; the batch waits for
                                // the next one. With a larger `max_failures` the new set is used to
                                // go on. Batches in flight finish on the targets they have.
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
                    upload::commit_batch(ix, &sealed, &a.fguid, &a.target.cvt, &failed_now)?;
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
