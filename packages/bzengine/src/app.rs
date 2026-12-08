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
    /// The publication throttle; a pending catalog is a problem only after twice this long.
    pub catalog_interval_secs: u64,
    pub now: i64,
}

pub struct HealthReport {
    pub conditions: Vec<HealthCondition>,
    pub counts: Counts,
    pub drives: Vec<StoredDrive>,
    pub last_backup_at: Option<i64>,
    /// Completed versions the published catalog lacks (normal between throttled publications).
    pub catalog_pending: bool,
    pub catalog_pending_since: Option<i64>,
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
            catalog_interval_secs: crate::catalog::publish_interval().as_secs(),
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
    let watching_catalog = inputs.registered && !inputs.backblaze && !inputs.missing_recovery;
    let catalog_pending = watching_catalog && index.catalog_pending()?;
    let mut catalog_pending_since = if catalog_pending {
        index.catalog_pending_since()?
    } else {
        None
    };
    if catalog_pending {
        // Throttled publication leaves the catalog pending for up to one interval by design.
        // Emit the condition only once it is overdue (pending longer than twice the interval).
        // A pending state with no recorded age (from before it was tracked) starts its clock now.
        let known = catalog_pending_since.is_some();
        let since = if let Some(t) = catalog_pending_since {
            t
        } else {
            // Best effort: a read-only index just starts the clock again on the next check.
            let _ = index.note_catalog_pending_since(inputs.now);
            catalog_pending_since = Some(inputs.now);
            inputs.now
        };
        let patience =
            i64::try_from(inputs.catalog_interval_secs.saturating_mul(2)).unwrap_or(i64::MAX);
        let waited = inputs.now.saturating_sub(since).max(0);
        let overdue = if inputs.catalog_interval_secs == 0 {
            true
        } else {
            waited > patience
        };
        if overdue && known {
            conditions.push((
                "catalog",
                format!(
                    "recovery catalog not published for {}",
                    human_duration(waited)
                ),
            ));
        }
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
        catalog_pending,
        catalog_pending_since,
    })
}

fn human_duration(secs: i64) -> String {
    let m = secs.max(0) / 60;
    match (m / 60, m % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(now: i64, interval_secs: u64) -> HealthInputs<'static> {
        HealthInputs {
            backblaze: false,
            registered: true,
            missing_recovery: false,
            sources: &[],
            max_age_hours: 26,
            max_drive_absence_days: 7,
            catalog_interval_secs: interval_secs,
            now,
        }
    }

    fn has_catalog(r: &HealthReport) -> bool {
        r.conditions.iter().any(|(c, _)| *c == "catalog")
    }

    #[test]
    fn a_throttled_pending_catalog_is_not_a_problem_until_twice_the_interval() {
        let ix = Index::open_in_memory().unwrap();
        ix.request_catalog_publication().unwrap();
        let since = ix.catalog_pending_since().unwrap().unwrap();
        let interval = 15 * 60;

        // Still reported as pending, but not as a health condition.
        let r = evaluate_health(&ix, inputs(since + 60, interval)).unwrap();
        assert!(r.catalog_pending && r.catalog_pending_since == Some(since));
        assert!(!has_catalog(&r));
        assert!(!has_catalog(
            &evaluate_health(&ix, inputs(since + 2 * 15 * 60, interval)).unwrap()
        ));
        // Past 2x the interval it is.
        let r = evaluate_health(&ix, inputs(since + 2 * 15 * 60 + 1, interval)).unwrap();
        assert!(has_catalog(&r) && r.catalog_pending);
        // With the throttle off, any pending catalog is flagged as before.
        assert!(has_catalog(
            &evaluate_health(&ix, inputs(since + 1, 0)).unwrap()
        ));
    }

    #[test]
    fn an_unknown_pending_age_starts_its_clock_instead_of_flagging() {
        let ix = Index::open_in_memory().unwrap();
        // Pending by the old bookkeeping, with no recorded age.
        ix.conn_for_test(
            "INSERT INTO meta VALUES('catalog_revision', 2), ('catalog_published', 1)",
        );
        assert!(ix.catalog_pending().unwrap() && ix.catalog_pending_since().unwrap().is_none());
        let interval = 900;
        let r = evaluate_health(&ix, inputs(10_000, interval)).unwrap();
        assert!(r.catalog_pending && !has_catalog(&r));
        assert_eq!(ix.catalog_pending_since().unwrap(), Some(10_000));
        assert_eq!(r.catalog_pending_since, Some(10_000));
        // From then on it ages normally, and the detail is readable.
        assert!(!has_catalog(
            &evaluate_health(&ix, inputs(10_000 + 1800, interval)).unwrap()
        ));
        let r = evaluate_health(&ix, inputs(10_000 + 7800, interval)).unwrap();
        let (_, detail) = r.conditions.iter().find(|(c, _)| *c == "catalog").unwrap();
        assert_eq!(detail, "recovery catalog not published for 2h 10m");
    }

    #[test]
    fn no_catalog_condition_when_nothing_is_pending() {
        let ix = Index::open_in_memory().unwrap();
        let r = evaluate_health(&ix, inputs(1_000_000, 900)).unwrap();
        assert!(!r.catalog_pending && r.catalog_pending_since.is_none());
        assert!(!has_catalog(&r));
    }
}
