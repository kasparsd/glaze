//! A reusable upload pass for the CLI and other backup clients.

use crate::app::{seal_pipeline, PassEvent};
use crate::catalog;
use crate::drives::DriveCache;
use crate::index::Index;
use crate::targets::{TargetPolicy, TargetPool};
use crate::upload::{self, PreparedBatch, SealedBatch, UploadJob, UploadOptions, PLACEHOLDER_CVT};
use crate::{Error, Result};
use bzkit::live_client::{HostSession, LiveClient, LiveEndpoints, LiveIdentity, UploadTarget};
use bzkit::livewire;
use rsa::RsaPublicKey;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct CatalogOptions<'a> {
    pub key: &'a [u8],
    pub name: &'a str,
    /// Publish a pending catalog at most this often; zero publishes on every pass. A pass that
    /// uploads nothing and finds the catalog not yet due makes no network call at all.
    pub min_interval: Duration,
}

impl CatalogOptions<'_> {
    fn due(&self, ix: &Index) -> Result<bool> {
        ix.catalog_due(self.min_interval.as_secs(), chrono::Utc::now().timestamp())
    }
}

pub struct BackupOptions<'a> {
    pub upload: UploadOptions,
    /// End the pass after this many batches in a row that both tries failed to place. The
    /// official client ends it after the first (1).
    pub max_failures: usize,
    /// Send the update check (`clientversion.xml`, with its `bzpostinfo` part) when it is due.
    /// Off unless the user asks for it ([`crate::publish::publish_pass`]).
    pub post_client_info: bool,
    /// How upload targets are fetched and used ([`crate::targets`]).
    pub targets: TargetPolicy,
    pub public_key: &'a RsaPublicKey,
    pub catalog: Option<CatalogOptions<'a>>,
    /// Where to write the `bz_done` daily files (see [`crate::bzdone`]); `None` keeps the log in
    /// the index only.
    pub done_log: Option<&'a std::path::Path>,
    /// Polled after each batch commits; when it returns true the pass ends early (files not yet
    /// uploaded stay pending). `None` never stops early.
    pub stop: Option<&'a dyn Fn() -> bool>,
}

#[derive(Clone, Debug)]
pub enum BackupEvent {
    FilesChanged {
        count: usize,
    },
    BatchAccepted {
        batch: usize,
        bytes: u64,
    },
    /// The slot's primary target refused a batch; it goes to the slot's fallback.
    BatchRetry {
        batch: usize,
        attempt: usize,
        reason: String,
    },
    BatchRefused {
        batch: usize,
        reason: String,
    },
    CatalogPublished {
        files: usize,
    },
    CatalogDeferred {
        reason: String,
    },
}

#[derive(Debug, Default)]
pub struct PassReport {
    pub batches_ok: usize,
    /// Batches both tries of which failed. Their files are rejected until the next pass.
    pub batches_refused: usize,
    /// Batches whose first try failed and went to the fallback target.
    pub batch_retries: usize,
    /// How many times `get_b1_upload_urls` was called.
    pub target_fetches: usize,
    pub bytes: u64,
    pub changed: usize,
    /// Files that could not be opened or read (they stay queued; see [`PreparedBatch::unreadable`]).
    pub unreadable: usize,
    /// The first of them, with the system's reason.
    pub last_unreadable: Option<(String, String)>,
    pub stopped_early: bool,
    /// The caller asked the pass to stop ([`BackupOptions::stop`]); pending files remain.
    pub interrupted: bool,
    pub last_error: Option<String>,
    pub catalog_files: Option<usize>,
    pub catalog_error: Option<String>,
    /// The `bz_done` files could not be brought up to date. The index holds every line, so the
    /// next pass writes them.
    pub done_log_error: Option<String>,
    /// Combs sent to a Backblaze destination after the pass ([`crate::publish`]).
    pub combs_published: usize,
    /// The first thing the publication after the pass could not do. The next pass retries.
    pub publish_error: Option<String>,
}

/// Where catalog blobs go. The live server in production, a fake in tests.
pub(crate) trait BlobSink {
    async fn put_blob(&self, name: &str, bytes: Vec<u8>) -> Result<()>;
    async fn list_blobs(&self) -> Result<Vec<String>>;
    async fn delete_blob(&self, name: &str) -> Result<()>;
}

struct LiveSink<'a> {
    live: &'a LiveClient,
    hs: &'a HostSession,
}

impl BlobSink for LiveSink<'_> {
    async fn put_blob(&self, name: &str, bytes: Vec<u8>) -> Result<()> {
        Ok(self.live.put_blob(self.hs, name, bytes).await?)
    }
    async fn list_blobs(&self) -> Result<Vec<String>> {
        Ok(self.live.list_blobs(self.hs).await?)
    }
    async fn delete_blob(&self, name: &str) -> Result<()> {
        self.live.delete_blob(self.hs, name).await?;
        Ok(())
    }
}

/// Publish the catalog segments of the drives that changed since the last publication (all of
/// them the first time, or when a full republish was requested), then the metadata. Only record
/// success after every write. After a *full* publication, segments on the server that the new
/// `meta` doesn't list (a drive that no longer holds backed-up files, an abandoned volume) are
/// deleted, best effort, so recovery never imports them. Returns the number of files the
/// published catalog covers.
/// Callers serialize upload and catalog publication for the same backup.
pub async fn publish_catalog(
    ix: &Index,
    live: &LiveClient,
    hs: &HostSession,
    options: CatalogOptions<'_>,
) -> Result<usize> {
    let hguid = &live
        .identity
        .as_ref()
        .ok_or_else(|| Error::Other("not registered".into()))?
        .hguid;
    publish_to(ix, &LiveSink { live, hs }, hguid, options).await
}

pub(crate) async fn publish_to(
    ix: &Index,
    sink: &impl BlobSink,
    hguid: &str,
    options: CatalogOptions<'_>,
) -> Result<usize> {
    let snapshot = ix.begin()?;
    let mut cache = DriveCache::default();
    catalog::assign_drives(ix, &mut cache)?;
    let plan = ix.catalog_plan()?;
    let next_file_id = ix.next_file_id()?.unwrap_or(0);
    let mut blobs = Vec::new();
    let mut rebuilt = Vec::new();
    for id in &plan.drives {
        if ix.drive_sample_path(id)?.is_none() {
            continue; // marked dirty but holds nothing
        }
        let info = catalog::drive_info(ix, &mut cache, id)?;
        if let Some((blob, summary)) =
            catalog::seal_drive(ix, options.key, hguid, &info, next_file_id)?
        {
            blobs.push((format!("catalog/{id}"), blob));
            rebuilt.push(summary);
        }
    }
    let mut listed = if plan.all {
        Vec::new()
    } else {
        // Drives not rebuilt keep their published segment; the meta lists them as recorded.
        let mut kept = ix.catalog_drive_summaries()?;
        kept.retain(|d| !plan.drives.contains(&d.id));
        kept
    };
    listed.extend(rebuilt.iter().cloned());
    listed.sort_by(|a, b| a.id.cmp(&b.id));
    let meta = catalog::meta_json(options.name, &listed)?;
    snapshot.commit()?;
    for (name, blob) in blobs {
        sink.put_blob(&name, blob).await?;
    }
    sink.put_blob("meta", meta).await?;
    ix.record_catalog_publication(&plan, &rebuilt)?;
    if plan.all {
        prune_stale_segments(sink, &listed).await;
    }
    Ok(listed.iter().map(|d| d.files as usize).sum())
}

/// Delete `catalog/*` blobs the published `meta` doesn't list. Failures are ignored: a leftover
/// segment is untidy, and recovery ignores segments the `meta` doesn't list anyway.
async fn prune_stale_segments(sink: &impl BlobSink, listed: &[crate::index::CatalogDrive]) {
    let Ok(names) = sink.list_blobs().await else {
        return;
    };
    for name in names {
        let Some(id) = name.strip_prefix("catalog/") else {
            continue;
        };
        if !listed.iter().any(|d| d.id == id) {
            let _ = sink.delete_blob(&name).await;
        }
    }
}

/// Publish a pending catalog now, regardless of the throttle (clean daemon shutdown). Does
/// nothing, and doesn't touch the network, when nothing is pending.
///
/// # Errors
/// On a network or index failure; the catalog then stays pending.
pub async fn flush_catalog(
    ix: &Index,
    id: LiveIdentity,
    options: CatalogOptions<'_>,
) -> Result<Option<usize>> {
    if id.endpoints.cluster_hosts || !ix.catalog_pending()? {
        return Ok(None);
    }
    let live = LiveClient::new(LiveEndpoints::default(), Some(id))?;
    let hs = live.sync_host_info("1234", "none", false).await?;
    publish_catalog(ix, &live, &hs, options).await.map(Some)
}

/// Upload pending files and publish any outstanding catalog changes.
/// Callers serialize upload and catalog publication for the same backup.
///
/// On a Backblaze destination the pass ends by publishing what the official client publishes
/// after one: the changed `bz_done` days as combs, the backup-state extras, the host testimony
/// and the file check ([`crate::publish`]).
pub async fn upload_pass(
    ix: &Index,
    id: LiveIdentity,
    options: BackupOptions<'_>,
    event: impl FnMut(BackupEvent),
) -> Result<PassReport> {
    let publish = options
        .done_log
        .filter(|_| id.endpoints.cluster_hosts)
        .map(|dir| (id.clone(), options.public_key, dir));
    let post_client_info = options.post_client_info;
    let mut report = upload_pass_inner(ix, id, options, event).await?;
    if let Some((id, key, dir)) = publish.filter(|_| !report.interrupted) {
        match crate::publish::publish_pass(ix, id, key, dir, post_client_info, chrono::Utc::now())
            .await
        {
            Ok(p) => {
                report.combs_published = p.combs;
                report.publish_error = p.error;
            }
            Err(e) => report.publish_error = Some(e.to_string()),
        }
    }
    Ok(report)
}

async fn upload_pass_inner(
    ix: &Index,
    id: LiveIdentity,
    options: BackupOptions<'_>,
    mut event: impl FnMut(BackupEvent),
) -> Result<PassReport> {
    let BackupOptions {
        upload: opts,
        max_failures,
        post_client_info: _,
        targets,
        public_key,
        catalog,
        done_log,
        stop,
    } = options;
    let mut report = PassReport::default();
    // Bring the log files up to date first: this repairs a crash between a commit and its append.
    // A failure doesn't stop the backup; the index keeps the lines and health reports it.
    let sync_log = |full: bool, report: &mut PassReport| {
        if let Some(dir) = done_log {
            if full {
                if let Err(e) = ix.log_due_deletions(chrono::Utc::now().timestamp()) {
                    report.done_log_error = Some(e.to_string());
                }
            }
            if let Err(e) = crate::bzdone::sync_files(ix, dir, full) {
                report.done_log_error = Some(e.to_string());
            }
        }
    };
    sync_log(true, &mut report);
    let backblaze = id.endpoints.cluster_hosts;
    let plan = if backblaze {
        UploadJob::plan_backblaze
    } else {
        UploadJob::plan
    };
    let job = plan(ix, &id.hguid, public_key, &opts)?;
    if job.is_none()
        && (backblaze || catalog.is_none() || !catalog.as_ref().map_or(Ok(false), |c| c.due(ix))?)
    {
        record_if_complete(ix, &report)?;
        return Ok(report);
    }
    let hguid = id.hguid.clone();

    // A fresh write token per pass (cheap: hguid-authenticated, no 2FA).
    let live = LiveClient::new(LiveEndpoints::default(), Some(id))?;
    let hs = live.sync_host_info("1234", "none", false).await?;
    if let Some(mut job) = job {
        // Upload targets come from one fetch per pass, as the official client's do
        // ([`crate::targets`]), and each batch is sealed for the target it goes to (a chunk's
        // `bz_done` line names that target's cvt), so the job is given none: it only reads and
        // hashes ahead.
        // Files whose bytes are already uploaded get a `=` line instead of an upload. The seal
        // thread reads the index through its own read-only handle.
        if let Some(db) = ix.db_path() {
            if let Ok(view) = crate::index::Index::open_read_only(&db) {
                job.set_dedup(Box::new(move |sha1, size, path| {
                    view.find_dedup(sha1, size, path).ok().flatten()
                }));
            }
        }

        // Producer: read and hash batches on a worker thread, ahead of the uploader by a
        // bounded queue.
        let failed: Arc<Mutex<HashSet<usize>>> = Arc::default();
        let (mut rx, producer) = seal_pipeline(job, Arc::clone(&failed));
        let mut pool = TargetPool::new(targets);
        let trace = Trace::from_env();

        let upload_result: Result<()> = async {
            let mut consecutive = 0;
            // What was received (and perhaps armed) while the previous batch was in flight.
            let mut next = Next::NotLooked;
            loop {
                let Ahead {
                    prepared,
                    mut armed,
                } = match std::mem::replace(&mut next, Next::NotLooked) {
                    Next::Batch(a) => *a,
                    Next::End => break,
                    Next::NotLooked => match rx.recv().await {
                        Some(p) => Ahead {
                            prepared: p.map(Arc::new),
                            armed: None,
                        },
                        None => break,
                    },
                };
                let prepared = prepared?;
                report.changed += prepared.changed().len();
                // Can't be read at all: not "changed". Health names the file and the reason, and
                // the file stays queued, so a fixed permission is picked up by the next pass.
                for (path, reason) in prepared.unreadable() {
                    ix.mark_unreadable(path, reason)?;
                    report.unreadable += 1;
                    report
                        .last_unreadable
                        .get_or_insert_with(|| (path.clone(), reason.clone()));
                }
                // Saved parts that no longer match their file: start that file over next pass.
                for path in prepared.torn() {
                    ix.abandon_partial(path, chrono::Utc::now().timestamp())?;
                }
                if !prepared.changed().is_empty() {
                    event(BackupEvent::FilesChanged {
                        count: prepared.changed().len(),
                    });
                }
                if !prepared.has_work() {
                    continue;
                }
                if !prepared.has_upload() {
                    // Every file in the batch was deduplicated: nothing to upload, only to record.
                    let sealed = prepared.encode(0, PLACEHOLDER_CVT)?;
                    let failed_now = failed.lock().map(|s| s.clone()).unwrap_or_default();
                    upload::commit_batch(ix, &sealed, "", "", &failed_now)?;
                    sync_log(false, &mut report);
                    if stop.is_some_and(|f| f()) {
                        report.interrupted = true;
                        break;
                    }
                    continue;
                }

                // The pod may accept this batch and this process die before the commit records it.
                // The next pass must then start past the batch's stamp: a pod refuses an fguid it
                // already holds (time plus the target's cvt), and a burst of small batches is
                // stamped one second apart, ahead of the clock.
                ix.note_upload_stamp(prepared.stamp())?;

                // The first try: the slot's primary target (sealed ahead during the previous
                // batch when the targets were already known).
                let current = match armed.take() {
                    Some(a) => a,
                    None => match arm(&live, &hs, &mut pool, &prepared).await {
                        Ok(a) => a,
                        Err(Unarmed::Fatal(e)) => return Err(e),
                        Err(Unarmed::Fetch(reason)) => {
                            // No target to try says nothing about the files: they stay pending
                            // (not rejected) and the next pass asks again.
                            report.last_error = Some(reason);
                            report.stopped_early = true;
                            break;
                        }
                    },
                };
                // While it is in flight, receive the next batch and seal it for its target.
                let first = if matches!(next, Next::NotLooked) {
                    let (first, ahead) = tokio::join!(
                        send_batch(&live, &hs, &hguid, &current, 1, pool.age_secs(), &trace),
                        look_ahead(&mut rx, &live, &hs, &mut pool)
                    );
                    next = ahead.map_or(Next::End, |a| Next::Batch(Box::new(a)));
                    first
                } else {
                    send_batch(&live, &hs, &hguid, &current, 1, pool.age_secs(), &trace).await
                };
                let slot = current.slot;
                let outcome = match first {
                    Ok(t) => Outcome::Accepted(t, current.sealed),
                    Err(first_error) => {
                        // One more try, at once, on the slot's fallback (when it is another
                        // target): the same batch with that target's cvt. If it accepts, the slot
                        // keeps it as its primary.
                        let reason = first_error;
                        if current.fallback.cvt == current.target.cvt {
                            Outcome::Refused(reason, current.sealed)
                        } else {
                            // Armed for the next batch with this slot's old target: re-armed later.
                            if let Next::Batch(a) = &mut next {
                                if a.armed.as_ref().is_some_and(|x| x.slot == slot) {
                                    a.armed = None;
                                }
                            }
                            report.batch_retries += 1;
                            event(BackupEvent::BatchRetry {
                                batch: prepared.batch,
                                attempt: 1,
                                reason,
                            });
                            let fallback = current.fallback.clone();
                            match seal_for(&prepared, current.slot, fallback).await {
                                Err(e) => return Err(e),
                                Ok(second) => match send_batch(
                                    &live,
                                    &hs,
                                    &hguid,
                                    &second,
                                    2,
                                    pool.age_secs(),
                                    &trace,
                                )
                                .await
                                {
                                    Ok(t) => {
                                        pool.swap(slot);
                                        Outcome::Accepted(t, second.sealed)
                                    }
                                    Err(e) => Outcome::Refused(e, second.sealed),
                                },
                            }
                        }
                    }
                };
                match outcome {
                    Outcome::Accepted(t, sealed) => {
                        let vault = sealed.vault && sealed.entries.len() == 1;
                        let at = batch_time(&sealed)?;
                        let fguid = if vault {
                            livewire::fguid(&hguid, sealed.entries[0].file_id, &t.cvt, at)?
                        } else {
                            livewire::fguid(&hguid, 0, &t.cvt, at)?
                        };
                        let failed_now = failed.lock().map(|s| s.clone()).unwrap_or_default();
                        // The pod has the batch; the index does not yet (test point).
                        crate::failpoint::hit("batch.accepted");
                        upload::commit_batch(ix, &sealed, &fguid, &t.cvt, &failed_now)?;
                        crate::failpoint::hit("batch.committed");
                        sync_log(false, &mut report);
                        report.batches_ok += 1;
                        let bytes = sealed.wire_len() as u64;
                        report.bytes += bytes;
                        event(BackupEvent::BatchAccepted {
                            batch: sealed.batch,
                            bytes,
                        });
                        consecutive = 0;
                    }
                    Outcome::Refused(reason, sealed) => {
                        let reason: String = reason.chars().take(300).collect();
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
                        consecutive += 1;
                        // Both tries failed. The official client now fetches targets once more
                        // (no `sync_host_info`) and ends the pass; the batch waits for the next
                        // one. With a larger `max_failures` the new set is used to go on.
                        pool.invalidate();
                        next = match next {
                            Next::Batch(a) => Next::Batch(Box::new(Ahead { armed: None, ..*a })),
                            other => other,
                        };
                        let refreshed = live.get_upload_targets(&hs, pool.policy().count).await;
                        trace.line(&format!(
                            "refresh after giving up on batch {}: {}",
                            sealed.batch,
                            if refreshed.is_ok() { "ok" } else { "failed" }
                        ));
                        if let Ok(set) = refreshed {
                            pool.install(set);
                        }
                        if consecutive >= max_failures {
                            report.stopped_early = true;
                            break;
                        }
                    }
                }
                // The batch is committed or rejected: a safe point to wind down.
                if stop.is_some_and(|f| f()) {
                    report.interrupted = true;
                    break;
                }
            }
            Ok(())
        }
        .await;
        report.target_fetches = pool.fetches();
        drop(rx);
        producer
            .join()
            .map_err(|_| Error::Other("sealer thread panicked".into()))?;
        upload_result?;
    }
    if let Some(catalog) = catalog.filter(|_| !backblaze && !report.interrupted) {
        if catalog.due(ix)? {
            match publish_catalog(ix, &live, &hs, catalog).await {
                Ok(files) => {
                    event(BackupEvent::CatalogPublished { files });
                    report.catalog_files = Some(files);
                }
                Err(error) => {
                    let reason = error.to_string();
                    event(BackupEvent::CatalogDeferred {
                        reason: reason.clone(),
                    });
                    report.catalog_error = Some(reason);
                }
            }
        }
    }
    record_if_complete(ix, &report)?;
    Ok(report)
}

/// A batch sealed for the target it will be sent to, in the slot it belongs to.
struct Armed {
    slot: usize,
    /// The target this sealing names.
    target: UploadTarget,
    /// The slot's other target, for the second try.
    fallback: UploadTarget,
    sealed: SealedBatch,
    seal_ms: u128,
}

/// A batch received from the reading thread, with its target when one was ready.
struct Ahead {
    prepared: Result<Arc<PreparedBatch>>,
    armed: Option<Armed>,
}

enum Next {
    /// Nothing received ahead yet.
    NotLooked,
    /// The reading thread has no more batches.
    End,
    Batch(Box<Ahead>),
}

enum Outcome {
    Accepted(UploadTarget, SealedBatch),
    /// Both tries failed: the last reason and the batch as last sealed.
    Refused(String, SealedBatch),
}

enum Unarmed {
    /// `get_b1_upload_urls` failed or returned nothing.
    Fetch(String),
    /// Sealing failed: a bug, not a network condition.
    Fatal(Error),
}

/// Seal the batch for `target` (compress, encrypt, frame: CPU-bound, off the async threads).
async fn seal_for(
    prepared: &Arc<PreparedBatch>,
    slot: usize,
    target: UploadTarget,
) -> Result<Armed> {
    let started = Instant::now();
    let (p, cvt) = (Arc::clone(prepared), target.cvt.clone());
    let sealed = tokio::task::spawn_blocking(move || p.encode(slot, &cvt))
        .await
        .map_err(|e| Error::Other(format!("sealing failed: {e}")))??;
    Ok(Armed {
        slot,
        fallback: target.clone(),
        target,
        sealed,
        seal_ms: started.elapsed().as_millis(),
    })
}

/// Take the next slot from the pool (fetching the pass's set first when it has none) and seal the
/// batch for the slot's primary target.
async fn arm(
    live: &LiveClient,
    hs: &HostSession,
    pool: &mut TargetPool,
    prepared: &Arc<PreparedBatch>,
) -> std::result::Result<Armed, Unarmed> {
    if pool.needs_fetch() {
        let set = live
            .get_upload_targets(hs, pool.policy().count)
            .await
            .map_err(|e| Unarmed::Fetch(e.to_string().chars().take(300).collect()))?;
        if set.is_empty() {
            return Err(Unarmed::Fetch(
                "get_b1_upload_urls returned no targets".into(),
            ));
        }
        pool.install(set);
    }
    let a = pool
        .assign()
        .ok_or_else(|| Unarmed::Fetch("no upload target".into()))?;
    let mut armed = seal_for(prepared, a.slot, a.primary)
        .await
        .map_err(Unarmed::Fatal)?;
    armed.fallback = a.fallback;
    Ok(armed)
}

/// Receive the next batch from the reading thread and, when it has anything to upload and the
/// pass already has its targets, seal it for its slot. `None` when no more batches are coming.
async fn look_ahead(
    rx: &mut tokio::sync::mpsc::Receiver<PassEvent>,
    live: &LiveClient,
    hs: &HostSession,
    pool: &mut TargetPool,
) -> Option<Ahead> {
    let prepared = match rx.recv().await? {
        Ok(p) => Arc::new(p),
        Err(e) => {
            return Some(Ahead {
                prepared: Err(e),
                armed: None,
            })
        }
    };
    // Never fetches here: the pass's one fetch happens on its first batch.
    let armed = if prepared.has_upload() && !pool.needs_fetch() {
        arm(live, hs, pool, &prepared).await.ok()
    } else {
        None
    };
    Some(Ahead {
        prepared: Ok(prepared),
        armed,
    })
}

/// The date and time a batch's chunks and records carry.
fn batch_time(sealed: &SealedBatch) -> Result<chrono::DateTime<chrono::Utc>> {
    Ok(livewire::stamp_time(&sealed.stamp).unwrap_or_else(chrono::Utc::now))
}

/// Per-attempt diagnostics for finding why production refuses batches: with
/// `BZCLIENT_UPLOAD_TRACE=1`, one line on stderr per attempt (batch, slot, attempt, the target's
/// host, files, bytes, seconds since the fetch, sealing time, send time, result), and the pod's
/// status and answer from the kit. Hosts only: no URL path or query, no token.
struct Trace(bool);

impl Trace {
    fn from_env() -> Self {
        Self(std::env::var_os("BZCLIENT_UPLOAD_TRACE").is_some_and(|v| !v.is_empty() && v != "0"))
    }

    fn line(&self, text: &str) {
        if self.0 {
            eprintln!("upload-trace: {text}");
        }
    }
}

/// Send one sealed batch to the one target it was sealed for. `attempt` is 1 for the slot's
/// primary and 2 for its fallback.
///
/// A part of a large file goes to upload_to_vault as one bare chunk, the way the official client
/// sends it (CONFIRMED, 10.0.4.1081 capture): its fguid carries the chunk's own fileId and the
/// chunk header's date and time. Everything else is a bz_many_files_2 batch (fileId 0). The plan
/// decides: a large-file part or a whole file above the batch limit goes alone by vault
/// (`sealed.vault`); a 25 MiB file sent as a batch is refused by production (HTTP 400
/// content_length_greater_than_maximum).
async fn send_batch(
    live: &LiveClient,
    hs: &HostSession,
    hguid: &str,
    armed: &Armed,
    attempt: usize,
    since_fetch: Option<f64>,
    trace: &Trace,
) -> std::result::Result<UploadTarget, String> {
    let (sealed, target) = (&armed.sealed, std::slice::from_ref(&armed.target));
    let at = batch_time(sealed).map_err(|e| e.to_string())?;
    let started = Instant::now();
    let result = if sealed.vault && sealed.entries.len() == 1 {
        let entry = &sealed.entries[0];
        live.upload_to_vault(hs, target, |t| {
            Ok((
                livewire::fguid(hguid, entry.file_id, &t.cvt, at)?,
                entry.chunk.clone(),
            ))
        })
        .await
    } else {
        live.upload_batch_of_files(hs, target, |t| {
            livewire::encode_bzmany2(&livewire::fguid(hguid, 0, &t.cvt, at)?, &sealed.entries)
        })
        .await
    };
    if trace.0 {
        trace.line(&format!(
            "batch={} slot={} attempt={} host={} files={} bytes={} since_fetch={:.1}s seal={}ms send={}ms result={}",
            sealed.batch,
            armed.slot,
            attempt,
            crate::targets::host_of(&armed.target.url),
            sealed.entries.len(),
            sealed.wire_len(),
            since_fetch.unwrap_or(0.0),
            armed.seal_ms,
            started.elapsed().as_millis(),
            if result.is_ok() { "accepted" } else { "refused" },
        ));
    }
    result.map_err(|e| e.to_string())
}

/// Record `last_complete_pass_at` when a pass ended with nothing left to upload: nothing
/// pending or rejected, no refused batch, no early stop. That is the mark health's `stale`
/// is measured from, so an unchanged Mac (nothing to upload for days) stays healthy.
fn record_if_complete(ix: &Index, report: &PassReport) -> Result<()> {
    if report.batches_refused > 0
        || report.stopped_early
        || report.interrupted
        || report.changed > 0
        || report.unreadable > 0
    {
        return Ok(());
    }
    let counts = ix.counts()?;
    if counts.pending == 0 && counts.rejected == 0 {
        ix.record_complete_pass(chrono::Utc::now().timestamp())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drives::Drive;
    use crate::index::{interval_elapsed, ChunkRecord, Stat};
    use bzkit::crypto;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    const HGUID: &str = "0123456789abcdef01234567";

    /// A server stand-in: blobs by name, a log of writes, and an optional failing blob name.
    #[derive(Default)]
    struct FakeSink {
        blobs: RefCell<BTreeMap<String, Vec<u8>>>,
        puts: RefCell<Vec<String>>,
        fail_on: RefCell<Option<String>>,
    }

    impl BlobSink for FakeSink {
        async fn put_blob(&self, name: &str, bytes: Vec<u8>) -> Result<()> {
            if self.fail_on.borrow().as_deref() == Some(name) {
                return Err(Error::Other(format!("put {name}: boom")));
            }
            self.puts.borrow_mut().push(name.to_string());
            self.blobs.borrow_mut().insert(name.to_string(), bytes);
            Ok(())
        }
        async fn list_blobs(&self) -> Result<Vec<String>> {
            Ok(self.blobs.borrow().keys().cloned().collect())
        }
        async fn delete_blob(&self, name: &str) -> Result<()> {
            self.blobs.borrow_mut().remove(name);
            Ok(())
        }
    }

    impl FakeSink {
        fn take_puts(&self) -> Vec<String> {
            std::mem::take(&mut *self.puts.borrow_mut())
        }
    }

    fn run<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    struct Fixture {
        ix: Index,
        key: Vec<u8>,
        next_id: u64,
    }

    const DRIVE_A: &str = "mnt-aaaaaaaaaaaaaaaa";
    const DRIVE_B: &str = "mnt-bbbbbbbbbbbbbbbb";

    impl Fixture {
        /// Two synthetic drives whose files don't exist on disk: their identity is the stored
        /// drive column and the `drives` table, as after uploads from real volumes.
        fn new() -> Self {
            let ix = Index::open_in_memory().unwrap();
            for (id, root) in [(DRIVE_A, "/fake/a"), (DRIVE_B, "/fake/b")] {
                ix.record_drive(
                    &Drive {
                        id: id.into(),
                        label: format!("Volume {id}"),
                        root: PathBuf::from(root),
                        stable: false,
                    },
                    1,
                )
                .unwrap();
            }
            Self {
                ix,
                key: crypto::random_bytes(32),
                next_id: ix_seed(),
            }
        }

        /// Complete an upload of `path` on `drive`, as `commit_batch` does.
        fn upload(&mut self, drive: &str, path: &str, content: &[u8]) {
            let st = Stat {
                size: content.len() as u64,
                mtime_ns: 5,
                inode: 1,
                ctime_ns: 1,
            };
            let key = format!("key-{}", self.next_id).into_bytes();
            self.ix.mark_uploaded(path, &st, &[7; 20], &key).unwrap();
            self.ix
                .record_chunk(&ChunkRecord {
                    file_id: self.next_id,
                    path: path.into(),
                    chunk_index: 0,
                    offset: 0,
                    len: content.len(),
                    sealed_key: key,
                    content_sha1: vec![9; 20],
                    batch_fguid: "fg".into(),
                    cvt: "cvt".into(),
                    uploaded_at: 100,
                    stamp: String::new(),
                })
                .unwrap();
            self.next_id += 1;
            self.ix.set_file_drive(path, drive).unwrap();
            self.ix.mark_catalog_dirty(&[drive]).unwrap();
        }

        fn publish(&self, sink: &FakeSink) -> Result<usize> {
            run(publish_to(
                &self.ix,
                sink,
                HGUID,
                CatalogOptions {
                    key: &self.key,
                    name: "work",
                    min_interval: Duration::ZERO,
                },
            ))
        }
    }

    fn ix_seed() -> u64 {
        1_000
    }

    fn meta_of(sink: &FakeSink) -> serde_json::Value {
        serde_json::from_slice(&sink.blobs.borrow()["meta"]).unwrap()
    }

    #[test]
    fn only_dirty_drives_are_rebuilt() {
        let mut fx = Fixture::new();
        let sink = FakeSink::default();
        fx.upload(DRIVE_A, "/fake/a/one.txt", b"one");
        fx.upload(DRIVE_A, "/fake/a/two.txt", b"two");
        fx.upload(DRIVE_B, "/fake/b/three.txt", b"three");

        // First publication writes every drive.
        assert_eq!(fx.publish(&sink).unwrap(), 3);
        assert_eq!(
            sink.take_puts(),
            [
                format!("catalog/{DRIVE_A}"),
                format!("catalog/{DRIVE_B}"),
                "meta".into()
            ]
        );
        assert!(!fx.ix.catalog_pending().unwrap());

        // A change on A rewrites A and the meta only; the meta still counts B from the record.
        fx.upload(DRIVE_A, "/fake/a/four.txt", b"four!");
        assert!(fx.ix.catalog_pending().unwrap());
        assert_eq!(fx.publish(&sink).unwrap(), 4);
        assert_eq!(
            sink.take_puts(),
            [format!("catalog/{DRIVE_A}"), "meta".into()]
        );
        let meta = meta_of(&sink);
        let drives = meta["drives"].as_array().unwrap();
        assert_eq!(drives.len(), 2);
        assert_eq!(drives[0]["id"], DRIVE_A);
        assert_eq!(drives[0]["files"], 3);
        assert_eq!(drives[0]["bytes"], 11);
        assert_eq!(drives[1]["id"], DRIVE_B);
        assert_eq!(drives[1]["files"], 1);
        assert!(!fx.ix.catalog_pending().unwrap());

        // A change on B rewrites B only.
        fx.upload(DRIVE_B, "/fake/b/three.txt", b"three v2");
        fx.publish(&sink).unwrap();
        assert_eq!(
            sink.take_puts(),
            [format!("catalog/{DRIVE_B}"), "meta".into()]
        );

        // A requested full republish rewrites everything.
        fx.ix.request_catalog_publication().unwrap();
        fx.publish(&sink).unwrap();
        assert_eq!(sink.take_puts().len(), 3);
    }

    #[test]
    fn failed_publish_stays_pending_and_retries() {
        let mut fx = Fixture::new();
        let sink = FakeSink::default();
        fx.upload(DRIVE_A, "/fake/a/one.txt", b"one");
        fx.publish(&sink).unwrap();
        sink.take_puts();

        fx.upload(DRIVE_A, "/fake/a/two.txt", b"two");
        let since = fx.ix.catalog_pending_since().unwrap();
        assert!(since.is_some());

        // The segment lands but the meta write fails: nothing is recorded as published.
        *sink.fail_on.borrow_mut() = Some("meta".into());
        assert!(fx.publish(&sink).is_err());
        assert!(fx.ix.catalog_pending().unwrap());
        assert_eq!(fx.ix.catalog_pending_since().unwrap(), since);
        // Failing on the segment itself behaves the same.
        *sink.fail_on.borrow_mut() = Some(format!("catalog/{DRIVE_A}"));
        assert!(fx.publish(&sink).is_err());
        assert!(fx.ix.catalog_pending().unwrap());

        // The retry rebuilds the same dirty drive and completes.
        *sink.fail_on.borrow_mut() = None;
        sink.take_puts();
        assert_eq!(fx.publish(&sink).unwrap(), 2);
        assert_eq!(
            sink.take_puts(),
            [format!("catalog/{DRIVE_A}"), "meta".into()]
        );
        assert!(!fx.ix.catalog_pending().unwrap());
        assert_eq!(fx.ix.catalog_pending_since().unwrap(), None);
    }

    #[test]
    fn a_change_during_publication_stays_dirty() {
        let mut fx = Fixture::new();
        let sink = FakeSink::default();
        fx.upload(DRIVE_A, "/fake/a/one.txt", b"one");
        fx.upload(DRIVE_B, "/fake/b/two.txt", b"two");
        fx.publish(&sink).unwrap();
        fx.upload(DRIVE_A, "/fake/a/three.txt", b"three");
        let plan = fx.ix.catalog_plan().unwrap();
        // B changes after the plan was fixed (revision moves on): it must not be marked clean.
        fx.upload(DRIVE_B, "/fake/b/four.txt", b"four");
        fx.ix.record_catalog_publication(&plan, &[]).unwrap();
        assert!(fx.ix.catalog_pending().unwrap());
        let next = fx.ix.catalog_plan().unwrap();
        assert!(!next.all);
        assert_eq!(next.drives, [DRIVE_B]);
    }

    #[test]
    fn throttle_respects_the_interval_and_a_forced_publish() {
        let mut fx = Fixture::new();
        let sink = FakeSink::default();
        // Nothing pending: never due, whatever the interval.
        assert!(!fx.ix.catalog_due(0, 0).unwrap());

        fx.upload(DRIVE_A, "/fake/a/one.txt", b"one");
        let t0 = chrono::Utc::now().timestamp();
        // Never published: due at once, even with a long interval.
        assert!(fx.ix.catalog_due(900, t0).unwrap());
        fx.publish(&sink).unwrap();
        let published = fx.ix.catalog_published_at().unwrap().unwrap();

        fx.upload(DRIVE_A, "/fake/a/two.txt", b"two");
        let interval = 15 * 60;
        // Pending, but the last publication is recent: held back.
        assert!(!fx.ix.catalog_due(interval, published + 1).unwrap());
        assert!(!fx.ix.catalog_due(interval, published + 899).unwrap());
        // Due once the interval has passed.
        assert!(fx.ix.catalog_due(interval, published + 900).unwrap());
        // Interval 0 (one-off commands, a forced publish on shutdown) is always due.
        assert!(fx.ix.catalog_due(0, published).unwrap());
        assert!(interval_elapsed(None, interval, 0));
        assert!(!interval_elapsed(Some(100), interval, 101));
    }

    #[test]
    fn incremental_catalog_recovers_like_a_full_rebuild() {
        let mut fx = Fixture::new();
        let sink = FakeSink::default();
        let mut paths = Vec::new();
        for i in 0..6 {
            let (drive, root) = if i % 2 == 0 {
                (DRIVE_A, "/fake/a")
            } else {
                (DRIVE_B, "/fake/b")
            };
            // Joined natively: recovery rebuilds paths with this OS's separator.
            let p = std::path::Path::new(root)
                .join(format!("dir {i}"))
                .join(format!("file-{i}.txt"))
                .to_string_lossy()
                .into_owned();
            fx.upload(drive, &p, format!("content {i}").as_bytes());
            paths.push(p);
        }
        fx.publish(&sink).unwrap();
        // Several incremental rounds: re-uploads of old files and new files on either drive.
        fx.upload(DRIVE_A, &paths[0], b"zero, rewritten");
        let new = std::path::Path::new("/fake/a")
            .join("new.txt")
            .to_string_lossy()
            .into_owned();
        fx.upload(DRIVE_A, &new, b"new on a");
        paths.push(new);
        fx.publish(&sink).unwrap();
        fx.upload(DRIVE_B, &paths[3], b"three, rewritten twice");
        fx.upload(DRIVE_B, &paths[3], b"three, rewritten twice, again");
        fx.publish(&sink).unwrap();
        // A newer, still-incomplete upload must not displace the recoverable version.
        fx.ix
            .mark_pending(
                &paths[1],
                &Stat {
                    size: 99,
                    ..Stat::default()
                },
            )
            .unwrap();
        fx.ix
            .record_chunk(&ChunkRecord {
                file_id: 9_999,
                path: paths[1].clone(),
                chunk_index: 0,
                offset: 0,
                len: 99,
                sealed_key: b"incomplete".to_vec(),
                content_sha1: vec![1; 20],
                batch_fguid: "fg".into(),
                cvt: "cvt".into(),
                uploaded_at: 200,
                stamp: String::new(),
            })
            .unwrap();
        fx.ix.mark_catalog_dirty(&[DRIVE_B]).unwrap();
        fx.publish(&sink).unwrap();

        let recover = |blobs: &BTreeMap<String, Vec<u8>>| {
            let dst = Index::open_in_memory().unwrap();
            for (name, blob) in blobs {
                if let Some(id) = name.strip_prefix("catalog/") {
                    let seg = catalog::open(&fx.key, HGUID, id, blob).unwrap();
                    catalog::import(&dst, &seg).unwrap();
                }
            }
            dst
        };
        let incremental = recover(&sink.blobs.borrow());

        // A full rebuild from the same index, sealed the old way.
        let full_blobs: BTreeMap<String, Vec<u8>> =
            catalog::build(&fx.ix, &mut DriveCache::default())
                .unwrap()
                .iter()
                .map(|s| (s.blob_name(), catalog::seal(&fx.key, HGUID, s).unwrap()))
                .collect();
        let full = recover(&full_blobs);

        for p in &paths {
            let want = fx.ix.latest_version(p).unwrap();
            let want = if p == &paths[1] {
                // Its version is complete in the catalog even though the file row is pending.
                let w = incremental.latest_version(p).unwrap();
                assert_eq!(w.len(), 1);
                assert_ne!(w[0].sealed_key, b"incomplete");
                w
            } else {
                want
            };
            assert!(!want.is_empty(), "{p}");
            assert_eq!(incremental.latest_version(p).unwrap(), want, "{p}");
            assert_eq!(full.latest_version(p).unwrap(), want, "{p}");
        }
        assert_eq!(
            incremental.next_file_id().unwrap(),
            full.next_file_id().unwrap()
        );
    }

    #[test]
    fn streamed_seal_opens_as_the_built_segment() {
        let mut fx = Fixture::new();
        fx.upload(DRIVE_A, "/fake/a/x/one.txt", b"one");
        fx.upload(DRIVE_A, "/fake/a/two.txt", b"two");
        let info = catalog::drive_info(&fx.ix, &mut DriveCache::default(), DRIVE_A).unwrap();
        let built = catalog::build_drive(&fx.ix, &info, 77).unwrap();
        assert_eq!(built.files.len(), 2);
        let (blob, summary) = catalog::seal_drive(&fx.ix, &fx.key, HGUID, &info, 77)
            .unwrap()
            .unwrap();
        assert_eq!(
            catalog::open(&fx.key, HGUID, DRIVE_A, &blob).unwrap(),
            built
        );
        assert_eq!(summary, built.summary());
        // A drive with nothing catalogued yields no blob.
        assert!(
            catalog::seal_drive(&fx.ix, &fx.key, HGUID, &info_for(DRIVE_B), 77)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_full_publication_deletes_segments_the_meta_no_longer_lists() {
        let mut fx = Fixture::new();
        let sink = FakeSink::default();
        fx.upload(DRIVE_A, "/fake/a/one.txt", b"one");
        // A segment from an abandoned drive id, and an unrelated blob, already on the server.
        sink.blobs
            .borrow_mut()
            .insert("catalog/mnt-abandoned0000".into(), b"stale".to_vec());
        sink.blobs
            .borrow_mut()
            .insert("envelope".into(), b"env".to_vec());

        // The first publication is a full one: the stale segment goes, the envelope stays.
        fx.publish(&sink).unwrap();
        let names: Vec<String> = sink.blobs.borrow().keys().cloned().collect();
        assert_eq!(
            names,
            ["catalog/mnt-aaaaaaaaaaaaaaaa", "envelope", "meta"],
            "{names:?}"
        );

        // An incremental publication never deletes anything.
        sink.blobs
            .borrow_mut()
            .insert("catalog/mnt-other".into(), b"x".to_vec());
        fx.upload(DRIVE_A, "/fake/a/two.txt", b"two");
        fx.publish(&sink).unwrap();
        assert!(sink.blobs.borrow().contains_key("catalog/mnt-other"));

        // A requested full republish prunes again.
        fx.ix.request_catalog_publication().unwrap();
        fx.publish(&sink).unwrap();
        assert!(!sink.blobs.borrow().contains_key("catalog/mnt-other"));
    }

    #[test]
    fn a_pass_records_completion_only_when_nothing_is_left() {
        let ix = Index::open_in_memory().unwrap();
        let clean = PassReport::default();
        // Nothing indexed at all: nothing is left, so the pass is complete.
        record_if_complete(&ix, &clean).unwrap();
        let first = ix.last_complete_pass_at().unwrap().unwrap();
        assert!(first > 0);

        let past = 1_000;
        ix.record_complete_pass(past).unwrap();
        let st = Stat::default();
        // A file still waiting: not complete.
        ix.mark_pending("/p", &st).unwrap();
        record_if_complete(&ix, &clean).unwrap();
        assert_eq!(ix.last_complete_pass_at().unwrap(), Some(past));
        // Uploaded, but a batch was refused (or the pass stopped early): not complete.
        ix.mark_uploaded("/p", &st, &[1; 20], b"k").unwrap();
        for report in [
            PassReport {
                batches_refused: 1,
                ..PassReport::default()
            },
            PassReport {
                stopped_early: true,
                ..PassReport::default()
            },
            PassReport {
                changed: 1,
                ..PassReport::default()
            },
        ] {
            record_if_complete(&ix, &report).unwrap();
            assert_eq!(ix.last_complete_pass_at().unwrap(), Some(past));
        }
        // A rejected file is retried every pass; it keeps the pass incomplete.
        ix.mark_rejected("/p", "refused").unwrap();
        record_if_complete(&ix, &clean).unwrap();
        assert_eq!(ix.last_complete_pass_at().unwrap(), Some(past));
        ix.mark_uploaded("/p", &st, &[1; 20], b"k").unwrap();
        record_if_complete(&ix, &clean).unwrap();
        assert!(ix.last_complete_pass_at().unwrap().unwrap() > past);
    }

    fn info_for(id: &str) -> catalog::DriveInfo {
        catalog::DriveInfo {
            id: id.into(),
            label: "x".into(),
            root: "/fake/b".into(),
        }
    }
}
