//! A reusable upload pass for the CLI and other backup clients.

use crate::app::seal_pipeline;
use crate::catalog;
use crate::drives::DriveCache;
use crate::index::Index;
use crate::upload::{self, UploadJob, UploadOptions};
use crate::{Error, Result};
use bzkit::live_client::{HostSession, LiveClient, LiveEndpoints, LiveIdentity};
use bzkit::livewire;
use rsa::RsaPublicKey;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy)]
pub struct CatalogOptions<'a> {
    pub key: &'a [u8],
    pub name: &'a str,
}

pub struct BackupOptions<'a> {
    pub upload: UploadOptions,
    pub max_failures: usize,
    pub public_key: &'a RsaPublicKey,
    pub catalog: Option<CatalogOptions<'a>>,
}

#[derive(Clone, Debug)]
pub enum BackupEvent {
    FilesChanged { count: usize },
    BatchAccepted { batch: usize, bytes: u64 },
    BatchRefused { batch: usize, reason: String },
    CatalogPublished { files: usize },
    CatalogDeferred { reason: String },
}

#[derive(Debug, Default)]
pub struct PassReport {
    pub batches_ok: usize,
    pub batches_refused: usize,
    pub bytes: u64,
    pub changed: usize,
    pub stopped_early: bool,
    pub last_error: Option<String>,
    pub catalog_files: Option<usize>,
    pub catalog_error: Option<String>,
}

/// Publish all catalog segments, then the metadata. Only record success after every write.
/// Callers serialize upload and catalog publication for the same backup.
pub async fn publish_catalog(
    ix: &Index,
    live: &LiveClient,
    hs: &HostSession,
    options: CatalogOptions<'_>,
) -> Result<usize> {
    let snapshot = ix.begin()?;
    let revision = ix.catalog_revision()?;
    let hguid = &live
        .identity
        .as_ref()
        .ok_or_else(|| Error::Other("not registered".into()))?
        .hguid;
    let segments = catalog::build(ix, &mut DriveCache::default())?;
    snapshot.commit()?;
    let mut files = 0;
    for seg in &segments {
        live.put_blob(
            hs,
            &seg.blob_name(),
            catalog::seal(options.key, hguid, seg)?,
        )
        .await?;
        files += seg.files.len();
    }
    live.put_blob(hs, "meta", catalog::meta_json(options.name, &segments)?)
        .await?;
    ix.record_catalog_publication(revision)?;
    Ok(files)
}

/// Upload pending files and publish any outstanding catalog changes.
/// Callers serialize upload and catalog publication for the same backup.
pub async fn upload_pass(
    ix: &Index,
    id: LiveIdentity,
    options: BackupOptions<'_>,
    mut event: impl FnMut(BackupEvent),
) -> Result<PassReport> {
    let BackupOptions {
        upload: opts,
        max_failures,
        public_key,
        catalog,
    } = options;
    let mut report = PassReport::default();
    let backblaze = id.endpoints.cluster_hosts;
    let plan = if backblaze {
        UploadJob::plan_backblaze
    } else {
        UploadJob::plan
    };
    let job = plan(ix, &id.hguid, public_key, &opts)?;
    if job.is_none() && (backblaze || catalog.is_none() || !ix.catalog_pending()?) {
        return Ok(report);
    }
    let hguid = id.hguid.clone();

    // A fresh write token per pass (cheap: hguid-authenticated, no 2FA).
    let live = LiveClient::new(LiveEndpoints::default(), Some(id))?;
    let hs = live.sync_host_info("1234", "none", false).await?;
    if let Some(job) = job {
        let targets = live.get_upload_targets(&hs, 4).await?;
        if targets.is_empty() {
            return Err(Error::Other(
                "get_b1_upload_urls returned no targets".into(),
            ));
        }

        // Producer: seal batches on a worker thread, at most 2 ahead of the uploader.
        let failed: Arc<Mutex<HashSet<usize>>> = Arc::default();
        let (mut rx, producer) = seal_pipeline(job, Arc::clone(&failed));

        let upload_result: Result<()> = async {
            let mut consecutive = 0;
            while let Some(sealed) = rx.recv().await {
                let sealed = sealed?;
                report.changed += sealed.changed.len();
                if !sealed.changed.is_empty() {
                    event(BackupEvent::FilesChanged {
                        count: sealed.changed.len(),
                    });
                }
                if sealed.is_empty() {
                    continue;
                }
                let when = chrono::Utc::now();
                let result = live
                    .upload_batch_of_files(&hs, &targets, |t| {
                        livewire::encode_bzmany2(
                            &livewire::fguid(&hguid, 0, &t.cvt, when)?,
                            &sealed.entries,
                        )
                    })
                    .await;
                match result {
                    Ok(t) => {
                        let fguid = livewire::fguid(&hguid, 0, &t.cvt, when)?;
                        let failed_now = failed.lock().map(|s| s.clone()).unwrap_or_default();
                        upload::commit_batch(ix, &sealed, &fguid, &t.cvt, &failed_now)?;
                        report.batches_ok += 1;
                        let bytes = sealed.wire_len() as u64;
                        report.bytes += bytes;
                        event(BackupEvent::BatchAccepted {
                            batch: sealed.batch,
                            bytes,
                        });
                        consecutive = 0;
                    }
                    Err(e) => {
                        let reason: String = e.to_string().chars().take(300).collect();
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
                        if consecutive >= max_failures {
                            report.stopped_early = true;
                            break;
                        }
                    }
                }
            }
            Ok(())
        }
        .await;
        drop(rx);
        producer
            .join()
            .map_err(|_| Error::Other("sealer thread panicked".into()))?;
        upload_result?;
    }
    if let Some(catalog) = catalog.filter(|_| !backblaze) {
        if ix.catalog_pending()? {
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
    Ok(report)
}
