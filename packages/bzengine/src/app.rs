//! Shared backup health evaluation and upload batch preparation.

use crate::index::{Counts, Index, StoredDrive};
use crate::profile::ProfileMeta;
use crate::upload::{SealedBatch, UploadJob};
use crate::Result;
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

pub type HealthCondition = (&'static str, String);

pub const HEALTH_CONDITIONS: &[&str] = &[
    "unregistered",
    "recovery",
    "catalog",
    "unverified",
    "stale",
    "pending",
    "rejected",
    "unreadable",
    "drives",
];

pub struct HealthInputs<'a> {
    pub backblaze: bool,
    pub registered: bool,
    pub missing_recovery: bool,
    pub sources: &'a [String],
    pub max_age_hours: u64,
    pub max_drive_absence_days: u64,
    pub now: i64,
}

pub struct HealthReport {
    pub conditions: Vec<HealthCondition>,
    pub counts: Counts,
    pub drives: Vec<StoredDrive>,
    pub last_backup_at: Option<i64>,
}

/// Evaluate health for a profile directory: reads the recovery key's presence from disk, so
/// every front end derives `missing_recovery` the same way.
///
/// # Errors
/// On an index error.
pub fn evaluate_profile_health(
    index: &Index,
    dir: &Path,
    meta: &ProfileMeta,
    flags: ProfileFlags,
    limits: HealthLimits,
) -> Result<HealthReport> {
    let recovery_ready = std::fs::read(dir.join("keys/catalog.key")).is_ok_and(|k| k.len() == 32);
    evaluate_health(
        index,
        HealthInputs {
            backblaze: flags.backblaze,
            registered: flags.registered,
            missing_recovery: flags.identity_exists && !flags.backblaze && !recovery_ready,
            sources: &meta.sources,
            max_age_hours: limits.max_age_hours,
            max_drive_absence_days: limits.max_drive_absence_days,
            now: chrono::Utc::now().timestamp(),
        },
    )
}

#[derive(Clone, Copy)]
pub struct ProfileFlags {
    pub backblaze: bool,
    pub registered: bool,
    pub identity_exists: bool,
}

#[derive(Clone, Copy)]
pub struct HealthLimits {
    pub max_age_hours: u64,
    pub max_drive_absence_days: u64,
}

pub fn evaluate_health(index: &Index, inputs: HealthInputs<'_>) -> Result<HealthReport> {
    let mut conditions = Vec::new();
    if !inputs.registered {
        conditions.push(("unregistered", "host not registered".into()));
    }
    if inputs.missing_recovery {
        conditions.push((
            "recovery",
            "recovery key not set up (data key escrowed with server)".into(),
        ));
    }
    if inputs.backblaze {
        conditions.push(("unverified", "Backblaze destination: pod acknowledgement confirms transport only; restore is unverified".into()));
    }
    if inputs.registered
        && !inputs.backblaze
        && !inputs.missing_recovery
        && index.catalog_pending()?
    {
        conditions.push(("catalog", "recovery catalog publication is pending".into()));
    }
    let counts = if inputs.backblaze {
        index.counts_backblaze()?
    } else {
        index.counts()?
    };
    let last_backup_at = index.last_backup_at()?;
    match last_backup_at.filter(|_| counts.uploaded > 0) {
        Some(ts) => {
            let age = inputs.now.saturating_sub(ts).max(0);
            let limit = inputs.max_age_hours.saturating_mul(3600);
            if age as u64 > limit {
                conditions.push((
                    "stale",
                    format!(
                        "last backup {} ago >{}h",
                        human_age(age),
                        inputs.max_age_hours
                    ),
                ));
            }
        }
        None => conditions.push(("stale", "no completed backup recorded".into())),
    }
    if counts.pending > 0 {
        conditions.push((
            "pending",
            format!("{} file(s) pending upload", counts.pending),
        ));
    }
    if counts.rejected > 0 {
        conditions.push(("rejected", format!("{} file(s) rejected", counts.rejected)));
    }
    let (unreadable, _) = index.unreadable(0)?;
    if unreadable > 0 {
        conditions.push((
            "unreadable",
            format!("{unreadable} file(s) skipped during scan"),
        ));
    }
    let drives = index.drives()?;
    let limit = inputs.max_drive_absence_days.saturating_mul(86_400);
    let mut unavailable: Vec<_> = inputs
        .sources
        .iter()
        .filter(|s| !Path::new(s).exists())
        .cloned()
        .collect();
    unavailable.extend(
        drives
            .iter()
            .filter(|stored| {
                let age = inputs.now.saturating_sub(stored.last_seen).max(0) as u64;
                age > limit || !stored.drive.root.exists()
            })
            .map(|stored| stored.drive.root.display().to_string()),
    );
    unavailable.sort_unstable();
    unavailable.dedup();
    if !unavailable.is_empty() {
        conditions.push((
            "drives",
            format!(
                "missing or overdue drive/source path(s): {}",
                unavailable.join(", ")
            ),
        ));
    }
    Ok(HealthReport {
        conditions,
        counts,
        drives,
        last_backup_at,
    })
}

pub fn human_age(secs: i64) -> String {
    let s = secs.max(0);
    let d = s / 86_400;
    let h = (s % 86_400) / 3_600;
    let m = (s % 3_600) / 60;
    if d > 0 {
        format!("{d}d{h}h")
    } else {
        format!("{h}h{m:02}")
    }
}

pub type PassEvent = Result<SealedBatch>;

/// Seal at most two batches ahead of the consumer. Dropping the receiver stops the producer.
pub fn seal_pipeline(
    mut job: UploadJob,
    failed: Arc<Mutex<HashSet<usize>>>,
) -> (
    tokio::sync::mpsc::Receiver<PassEvent>,
    std::thread::JoinHandle<()>,
) {
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    let producer = std::thread::spawn(move || {
        for batch in 0..job.batch_count() {
            if tx.is_closed() {
                break;
            }
            let skip = failed.lock().map(|set| set.clone()).unwrap_or_default();
            if tx.blocking_send(job.seal(batch, &skip)).is_err() {
                break;
            }
        }
    });
    (rx, producer)
}
