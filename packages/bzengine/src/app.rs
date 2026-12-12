//! Shared backup health evaluation and upload batch preparation.

use crate::flight::Budget;
use crate::index::{Counts, Index, StoredDrive};
use crate::profile::ProfileMeta;
use crate::upload::{PreparedBatch, UploadJob};
use crate::Result;
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

pub type HealthCondition = (&'static str, String);

/// Every health condition name, in report order.
pub const HEALTH_CONDITIONS: &[&str] = &[
    "unregistered",
    "moved",
    "recovery",
    "catalog",
    "stale",
    "pending",
    "rejected",
    "unreadable",
    "bzdone",
    "full_disk_access",
    "drives",
    "drive_absent",
];

/// How a front end should treat a condition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConditionKind {
    /// Needs the user (or an admin) to act; `status --check` exits 1 and notifications fire.
    Problem,
    /// Work in flight that will clear on its own (`pending`).
    Progress,
    /// Worth showing, never alarming; `status --check` ignores it.
    Info,
}

impl ConditionKind {
    /// The lowercase name used in `status --json` (`problem`, `progress`, `info`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ConditionKind::Problem => "problem",
            ConditionKind::Progress => "progress",
            ConditionKind::Info => "info",
        }
    }
}

/// The kind of a condition name. Unknown names are problems.
///
/// * problem: `unregistered`, `moved`, `recovery`, `catalog` (overdue), `stale`,
///   `rejected`, `unreadable`, `bzdone` (the backup log disagrees with its files, would shrink, or
///   skipped a path), `full_disk_access`, `drives` (absent past the grace period)
/// * progress: `pending`
/// * info: `drive_absent` (a source volume is not connected, still within the grace period)
#[must_use]
pub fn condition_kind(name: &str) -> ConditionKind {
    match name {
        "pending" => ConditionKind::Progress,
        "drive_absent" => ConditionKind::Info,
        _ => ConditionKind::Problem,
    }
}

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
    /// The profile was copied from another machine (see [`crate::machine`]).
    pub machine_moved: bool,
    /// Full Disk Access probe result (macOS); `None` when unknown or not applicable.
    pub full_disk_access: Option<bool>,
    /// When this backup was registered (Unix seconds), if known.
    pub registered_at: Option<i64>,
}

/// A configured source that is not present right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbsentSource {
    pub path: String,
    /// The volume label when the volume is known ("Photos SSD"), else the path.
    pub label: String,
    /// When it was last seen (volume known) or first found missing (Unix seconds).
    pub since: i64,
}

pub struct HealthReport {
    pub conditions: Vec<HealthCondition>,
    pub counts: Counts,
    pub drives: Vec<StoredDrive>,
    pub last_backup_at: Option<i64>,
    /// When a scan pass last finished with nothing left to upload. Falls back to the last upload
    /// for an index that predates the record, while nothing is pending.
    pub last_complete_pass_at: Option<i64>,
    /// Configured sources that are not present right now.
    pub absent_sources: Vec<AbsentSource>,
    /// Completed versions the published catalog lacks (normal between throttled publications).
    pub catalog_pending: bool,
    pub catalog_pending_since: Option<i64>,
}

/// The limits health is judged by. The daemon persists its effective values in `daemon.json`,
/// and `status` prefers them so the two never disagree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthLimits {
    pub max_age_hours: u64,
    pub max_drive_absence_days: u64,
    /// The catalog publication throttle in seconds (0 = every pass).
    pub catalog_interval_secs: u64,
}

pub const DEFAULT_MAX_AGE_HOURS: u64 = 26;
pub const DEFAULT_MAX_DRIVE_ABSENCE_DAYS: u64 = 7;
/// Environment variables the daemon reads its limits from.
pub const MAX_AGE_ENV: &str = "BZCLIENT_MAX_AGE_HOURS";
pub const MAX_DRIVE_ABSENCE_ENV: &str = "BZCLIENT_MAX_DRIVE_ABSENCE_DAYS";

fn env_u64(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.trim().parse().ok()
}

impl HealthLimits {
    /// This process's limits from the environment (the daemon's effective limits).
    #[must_use]
    pub fn from_env() -> Self {
        HealthLimits {
            max_age_hours: env_u64(MAX_AGE_ENV).unwrap_or(DEFAULT_MAX_AGE_HOURS),
            max_drive_absence_days: env_u64(MAX_DRIVE_ABSENCE_ENV)
                .unwrap_or(DEFAULT_MAX_DRIVE_ABSENCE_DAYS),
            catalog_interval_secs: crate::catalog::publish_interval().as_secs(),
        }
    }

    /// The limits `status` uses. Precedence, per value: an explicit flag, then what the daemon
    /// persisted in `dir/daemon.json`, then this process's environment, then the default. The
    /// catalog interval has no flag: the daemon's value wins over the environment.
    #[must_use]
    pub fn resolve(
        dir: &Path,
        max_age_hours: Option<u64>,
        max_drive_absence_days: Option<u64>,
    ) -> Self {
        let persisted = crate::daemon::read_state(dir).and_then(|f| f.limits);
        let env = HealthLimits::from_env();
        let base = persisted.unwrap_or(env);
        HealthLimits {
            max_age_hours: max_age_hours.unwrap_or(base.max_age_hours),
            max_drive_absence_days: max_drive_absence_days.unwrap_or(base.max_drive_absence_days),
            catalog_interval_secs: base.catalog_interval_secs,
        }
    }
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
            catalog_interval_secs: limits.catalog_interval_secs,
            now: chrono::Utc::now().timestamp(),
            machine_moved: crate::profile::machine_moved(meta),
            full_disk_access: flags.full_disk_access,
            registered_at: flags
                .registered
                .then(|| crate::profile::registered_at(dir, meta)),
        },
    )
}

#[derive(Clone, Copy)]
pub struct ProfileFlags {
    pub backblaze: bool,
    pub registered: bool,
    pub identity_exists: bool,
    /// Full Disk Access as the daemon (or this process) probed it; `None` = unknown.
    pub full_disk_access: Option<bool>,
}

pub fn evaluate_health(index: &Index, inputs: HealthInputs<'_>) -> Result<HealthReport> {
    let mut conditions = Vec::new();
    if !inputs.registered {
        conditions.push(("unregistered", "host not registered".into()));
    }
    if inputs.machine_moved {
        conditions.push(("moved", crate::profile::MOVED_DETAIL.into()));
    }
    if inputs.missing_recovery {
        conditions.push((
            "recovery",
            "recovery key not set up (data key escrowed with server)".into(),
        ));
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
    let counts = index.counts()?;
    let last_backup_at = index.last_backup_at()?;
    // "Backed up" means a scan pass finished with nothing left to upload, not "something
    // uploaded recently": an unchanged Mac uploads nothing for days and is still healthy. An
    // index from before passes were recorded falls back to its last upload while nothing waits.
    let last_complete_pass_at = index.last_complete_pass_at()?.or_else(|| {
        (counts.pending == 0 && counts.uploaded > 0)
            .then_some(last_backup_at)
            .flatten()
    });
    let age_limit = inputs.max_age_hours.saturating_mul(3600);
    match last_complete_pass_at {
        Some(ts) => {
            let age = inputs.now.saturating_sub(ts).max(0);
            if age as u64 > age_limit {
                conditions.push((
                    "stale",
                    format!(
                        "last complete backup {} ago >{}h",
                        human_age(age),
                        inputs.max_age_hours
                    ),
                ));
            }
        }
        None if !inputs.registered => {
            conditions.push(("stale", "no completed backup recorded".into()));
        }
        None => {
            // Registered, nothing completed yet. While the first backup is under way (sources
            // recorded, files waiting or not scanned yet) that is progress, not staleness.
            let in_progress =
                !inputs.sources.is_empty() && (counts.pending > 0 || counts.total == 0);
            if in_progress {
                if counts.pending == 0 {
                    conditions.push(("pending", "first backup in progress".into()));
                }
            } else {
                let since = inputs.registered_at.unwrap_or(inputs.now);
                let age = inputs.now.saturating_sub(since).max(0);
                if age as u64 > age_limit {
                    conditions.push((
                        "stale",
                        format!(
                            "no completed backup in {} since registration",
                            human_age(age)
                        ),
                    ));
                }
            }
        }
    }
    if counts.pending > 0 {
        let first = last_complete_pass_at.is_none();
        conditions.push((
            "pending",
            if first && !inputs.sources.is_empty() {
                format!(
                    "first backup in progress: {} file(s) waiting",
                    counts.pending
                )
            } else {
                format!("{} file(s) pending upload", counts.pending)
            },
        ));
    }
    if counts.rejected > 0 {
        conditions.push(("rejected", format!("{} file(s) rejected", counts.rejected)));
    }
    let (unreadable, sample) = index.unreadable(1)?;
    if unreadable > 0 {
        let first = sample
            .first()
            .map(|(path, reason)| format!(": first {path} ({reason})"))
            .unwrap_or_default();
        let noun = if unreadable == 1 { "file" } else { "files" };
        conditions.push((
            "unreadable",
            format!("{unreadable} {noun} can't be read{first}"),
        ));
    }
    if let Some(detail) = index.done_alert()? {
        conditions.push(("bzdone", detail));
    }
    // Only when a chosen folder reaches protected data (the home folder, ~/Library, the Photos
    // library): Documents or a drive back up the same with or without it.
    let reaches_protected = match crate::privacy::dirs_home() {
        Some(home) => crate::privacy::sources_need_full_disk_access(inputs.sources, &home),
        None => !inputs.sources.is_empty(),
    };
    if inputs.registered && reaches_protected && inputs.full_disk_access == Some(false) {
        conditions.push((
            "full_disk_access",
            "Full Disk Access is off, so protected data (Mail, Messages, Safari) is skipped: \
             allow it in System Settings > Privacy & Security > Full Disk Access"
                .into(),
        ));
    }
    let drives = index.drives()?;
    let (absent_sources, overdue, within_grace) = absent_drives(index, &drives, &inputs);
    if !overdue.is_empty() {
        conditions.push(("drives", overdue.join("; ")));
    }
    if !within_grace.is_empty() {
        conditions.push(("drive_absent", within_grace.join("; ")));
    }
    Ok(HealthReport {
        conditions,
        counts,
        drives,
        last_backup_at,
        last_complete_pass_at,
        absent_sources,
        catalog_pending,
        catalog_pending_since,
    })
}

/// Sources and known volumes that are not connected. Returns the absent sources (for the
/// report), the messages for those gone longer than the grace period (`drives`), and the
/// messages for those still within it (`drive_absent`).
fn absent_drives(
    index: &Index,
    drives: &[StoredDrive],
    inputs: &HealthInputs<'_>,
) -> (Vec<AbsentSource>, Vec<String>, Vec<String>) {
    let limit =
        i64::try_from(inputs.max_drive_absence_days.saturating_mul(86_400)).unwrap_or(i64::MAX);
    let recorded: std::collections::HashMap<String, i64> = index
        .absent_roots()
        .unwrap_or_default()
        .into_iter()
        .collect();
    // key (volume root or source path) -> (name, since)
    let mut missing: std::collections::BTreeMap<String, (String, i64)> = Default::default();
    let mut absent_sources = Vec::new();
    for source in inputs.sources.iter().filter(|s| !Path::new(s).exists()) {
        // The unplugged volume this source lived on: the longest unmounted root above it. (A
        // mounted root such as `/` is never it: that volume is present.)
        let volume = drives
            .iter()
            .filter(|d| !d.drive.root.exists() && Path::new(source).starts_with(&d.drive.root))
            .max_by_key(|d| d.drive.root.as_os_str().len());
        let (key, name, since) = match volume {
            Some(d) => (
                d.drive.root.display().to_string(),
                d.drive.label.clone(),
                d.last_seen,
            ),
            None => {
                let since = recorded.get(source).copied().unwrap_or_else(|| {
                    // Best effort: start the clock for a source no pass has recorded yet.
                    let _ = index.note_absent_roots(std::slice::from_ref(source), &[], inputs.now);
                    inputs.now
                });
                (source.clone(), source.clone(), since)
            }
        };
        absent_sources.push(AbsentSource {
            path: source.clone(),
            label: name.clone(),
            since,
        });
        missing.entry(key).or_insert((name, since));
    }
    // Volumes the index knows that are gone for good, even if no source names them any more.
    for stored in drives {
        let root = stored.drive.root.display().to_string();
        if !stored.drive.root.exists() && inputs.now.saturating_sub(stored.last_seen) > limit {
            missing
                .entry(root)
                .or_insert((stored.drive.label.clone(), stored.last_seen));
        }
    }
    let (mut overdue, mut within_grace) = (Vec::new(), Vec::new());
    for (name, since) in missing.into_values() {
        let age = inputs.now.saturating_sub(since).max(0);
        let shown = format!("{name} not connected for {}", human_age(age));
        if age > limit {
            overdue.push(shown);
        } else {
            within_grace.push(format!(
                "{shown}; it backs up again when it is back (flagged after {} day(s))",
                inputs.max_drive_absence_days
            ));
        }
    }
    (absent_sources, overdue, within_grace)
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

pub type PassEvent = Result<PreparedBatch>;

/// Read and hash ahead of the consumer ([`UploadJob::prepare`]) on its own thread, one batch
/// queued in the channel, and no further than the memory budget allows: the thread takes a
/// [`Permit`] for each batch's planned bytes before it reads it, and the batch holds it until the
/// upload resolves it. So the batches read, sealed or in flight together never exceed the budget
/// (a single larger batch still goes, alone). The consumer seals each batch for the upload target
/// it will use ([`PreparedBatch::encode`]). Dropping the receiver stops the producer.
///
/// Batches are prepared, and so stamped, in batch order on this one thread.
pub fn seal_pipeline(
    mut job: UploadJob,
    failed: Arc<Mutex<HashSet<usize>>>,
    budget: Arc<Budget>,
) -> (
    tokio::sync::mpsc::Receiver<PassEvent>,
    std::thread::JoinHandle<()>,
) {
    let (tx, rx) = tokio::sync::mpsc::channel(1);
    let producer = std::thread::spawn(move || {
        for batch in 0..job.batch_count() {
            let Some(permit) = budget.acquire(job.planned_len(batch), || tx.is_closed()) else {
                break;
            };
            if tx.is_closed() {
                break;
            }
            let skip = failed.lock().map(|set| set.clone()).unwrap_or_default();
            crate::failpoint::hit("seal.batch");
            let prepared = job.prepare(batch, &skip).map(|mut p| {
                p.hold(permit);
                p
            });
            crate::failpoint::hit("seal.done");
            if tx.blocking_send(prepared).is_err() {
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
            machine_moved: false,
            full_disk_access: None,
            registered_at: None,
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

    use crate::drives::Drive;
    use crate::index::Stat;
    use std::path::PathBuf;

    fn kinds(r: &HealthReport) -> Vec<&'static str> {
        r.conditions.iter().map(|(c, _)| *c).collect()
    }

    fn detail<'a>(r: &'a HealthReport, name: &str) -> &'a str {
        &r.conditions.iter().find(|(c, _)| *c == name).unwrap().1
    }

    fn uploaded_file(ix: &Index, path: &str, at: i64) {
        let st = Stat {
            size: 5,
            mtime_ns: 1,
            inode: 1,
            ctime_ns: 1,
        };
        ix.mark_uploaded(path, &st, &[1; 20], b"key").unwrap();
        ix.record_chunk(&crate::index::ChunkRecord {
            file_id: at as u64,
            path: path.into(),
            chunk_index: 0,
            offset: 0,
            len: 5,
            sealed_key: b"key".to_vec(),
            content_sha1: vec![0; 20],
            batch_fguid: "fg".into(),
            cvt: "cvt".into(),
            uploaded_at: at,
            stamp: String::new(),
        })
        .unwrap();
    }

    #[test]
    fn an_unchanged_mac_stays_healthy_because_stale_follows_the_last_complete_pass() {
        let ix = Index::open_in_memory().unwrap();
        let now = 10_000_000;
        // The last upload was three days ago, but a pass completed (nothing to upload) an hour ago.
        uploaded_file(&ix, "/a", now - 3 * 86_400);
        ix.record_complete_pass(now - 3600).unwrap();
        let r = evaluate_health(&ix, inputs(now, 900)).unwrap();
        assert!(!kinds(&r).contains(&"stale"), "{:?}", r.conditions);
        assert_eq!(r.last_complete_pass_at, Some(now - 3600));
        assert_eq!(r.last_backup_at, Some(now - 3 * 86_400));

        // The same Mac with no pass for 27h is stale, and says how long.
        ix.record_complete_pass(now - 27 * 3600).unwrap();
        let r = evaluate_health(&ix, inputs(now, 900)).unwrap();
        assert!(detail(&r, "stale").starts_with("last complete backup 1d3h ago"));
    }

    #[test]
    fn an_index_without_a_recorded_pass_falls_back_to_its_last_upload_while_nothing_waits() {
        let ix = Index::open_in_memory().unwrap();
        let now = 10_000_000;
        uploaded_file(&ix, "/a", now - 3600);
        let r = evaluate_health(&ix, inputs(now, 900)).unwrap();
        assert!(!kinds(&r).contains(&"stale"));
        assert_eq!(r.last_complete_pass_at, Some(now - 3600));
        // With work waiting the fallback doesn't apply.
        ix.mark_pending("/b", &Stat::default()).unwrap();
        let r = evaluate_health(&ix, inputs(now, 900)).unwrap();
        assert_eq!(r.last_complete_pass_at, None);
    }

    #[test]
    fn the_first_backup_in_progress_is_progress_not_stale() {
        let ix = Index::open_in_memory().unwrap();
        let sources = vec!["/src".to_string()];
        let now = 10_000_000;
        let first = |ix: &Index, registered_at: i64, sources: &'_ [String]| {
            let mut i = inputs(now, 900);
            i.registered_at = Some(registered_at);
            i.sources = Box::leak(sources.to_vec().into_boxed_slice());
            evaluate_health(ix, i).unwrap()
        };
        // Registered long ago, sources recorded, nothing scanned yet: in progress.
        let r = first(&ix, now - 5 * 86_400, &sources);
        assert!(!kinds(&r).contains(&"stale"), "{:?}", r.conditions);
        assert_eq!(detail(&r, "pending"), "first backup in progress");
        // Files waiting: the pending condition says it is the first backup.
        ix.mark_pending("/src/a", &Stat::default()).unwrap();
        let r = first(&ix, now - 5 * 86_400, &sources);
        assert!(!kinds(&r).contains(&"stale"));
        assert_eq!(
            detail(&r, "pending"),
            "first backup in progress: 1 file(s) waiting"
        );
        // Nothing in progress (no sources) and registered longer ago than the limit: stale.
        let ix2 = Index::open_in_memory().unwrap();
        let r = first(&ix2, now - 2 * 86_400, &[]);
        assert!(detail(&r, "stale").starts_with("no completed backup in 2d0h since registration"));
        // ... but not before the limit has passed.
        let r = first(&ix2, now - 3600, &[]);
        assert!(!kinds(&r).contains(&"stale"));
        // Unregistered keeps the original wording.
        let mut i = inputs(now, 900);
        i.registered = false;
        let r = evaluate_health(&ix2, i).unwrap();
        assert_eq!(detail(&r, "stale"), "no completed backup recorded");
    }

    #[test]
    fn moved_and_full_disk_access_are_their_own_conditions() {
        let ix = Index::open_in_memory().unwrap();
        // The home folder holds Mail and Messages; a folder of documents doesn't need it.
        let sources = vec!["/".to_string()];
        let mut i = inputs(1_000_000, 900);
        i.machine_moved = true;
        i.full_disk_access = Some(false);
        i.sources = Box::leak(sources.into_boxed_slice());
        let r = evaluate_health(&ix, i).unwrap();
        assert_eq!(detail(&r, "moved"), "this backup belongs to another Mac");
        assert!(detail(&r, "full_disk_access").contains("Full Disk Access"));
        // Inconclusive or granted: no condition. No sources: nothing to protect.
        for fda in [None, Some(true)] {
            let mut i = inputs(1_000_000, 900);
            i.full_disk_access = fda;
            let r = evaluate_health(&ix, i).unwrap();
            assert!(!kinds(&r).contains(&"full_disk_access"));
        }
        let mut i = inputs(1_000_000, 900);
        i.full_disk_access = Some(false);
        assert!(!kinds(&evaluate_health(&ix, i).unwrap()).contains(&"full_disk_access"));
        let documents = vec!["/Volumes/Work/Documents".to_string()];
        let mut i = inputs(1_000_000, 900);
        i.full_disk_access = Some(false);
        i.sources = Box::leak(documents.into_boxed_slice());
        assert!(!kinds(&evaluate_health(&ix, i).unwrap()).contains(&"full_disk_access"));
    }

    #[test]
    fn unreadable_names_a_count_and_the_first_path() {
        let ix = Index::open_in_memory().unwrap();
        ix.mark_unreadable("/b/locked", "Permission denied")
            .unwrap();
        ix.mark_unreadable("/a/first", "Operation not permitted")
            .unwrap();
        let r = evaluate_health(&ix, inputs(1_000_000, 900)).unwrap();
        assert_eq!(
            detail(&r, "unreadable"),
            "2 files can't be read: first /a/first (Operation not permitted)"
        );
    }

    #[test]
    fn an_absent_source_is_info_until_the_grace_period_ends_then_a_problem() {
        let dir = tempfile::tempdir().unwrap();
        let ssd = dir.path().join("Volumes/Photos SSD");
        let source = ssd.join("Pictures").display().to_string();
        let ix = Index::open_in_memory().unwrap();
        // The volume was seen 3 days ago (it was mounted then); now it isn't.
        let now = 100 * 86_400;
        ix.record_drive(
            &Drive {
                id: "uuid-photos".into(),
                label: "Photos SSD".into(),
                root: ssd.clone(),
                stable: true,
            },
            now - 3 * 86_400,
        )
        .unwrap();
        let sources = vec![source.clone()];
        let at = |now: i64| {
            let mut i = inputs(now, 900);
            i.sources = Box::leak(sources.clone().into_boxed_slice());
            evaluate_health(&ix, i).unwrap()
        };
        let r = at(now);
        assert!(!kinds(&r).contains(&"drives"), "{:?}", r.conditions);
        let info = detail(&r, "drive_absent");
        assert!(
            info.starts_with("Photos SSD not connected for 3d0h"),
            "{info}"
        );
        assert_eq!(condition_kind("drive_absent"), ConditionKind::Info);
        assert_eq!(r.absent_sources.len(), 1);
        assert_eq!(r.absent_sources[0].label, "Photos SSD");
        assert_eq!(r.absent_sources[0].path, source);

        // Past 7 days it escalates, with the same friendly name.
        let r = at(now + 5 * 86_400);
        assert!(!kinds(&r).contains(&"drive_absent"));
        assert!(detail(&r, "drives").starts_with("Photos SSD not connected for 8d0h"));
        assert_eq!(condition_kind("drives"), ConditionKind::Problem);

        // Plugged in again: nothing.
        std::fs::create_dir_all(ssd.join("Pictures")).unwrap();
        let r = at(now + 5 * 86_400);
        assert!(!kinds(&r).contains(&"drives") && !kinds(&r).contains(&"drive_absent"));
        assert!(r.absent_sources.is_empty());
    }

    #[test]
    fn an_absent_source_on_an_unknown_volume_uses_the_recorded_first_missing_time() {
        let ix = Index::open_in_memory().unwrap();
        let sources = vec!["/definitely/not/mounted/here".to_string()];
        let now = 100 * 86_400;
        ix.note_absent_roots(&sources, &[], now - 9 * 86_400)
            .unwrap();
        let mut i = inputs(now, 900);
        i.sources = Box::leak(sources.into_boxed_slice());
        let r = evaluate_health(&ix, i).unwrap();
        assert!(
            detail(&r, "drives").starts_with("/definitely/not/mounted/here not connected for 9d0h"),
            "{:?}",
            r.conditions
        );
        // A known volume that is long gone counts even when no source names it.
        let ix = Index::open_in_memory().unwrap();
        ix.record_drive(
            &Drive {
                id: "mnt-1".into(),
                label: "Old USB".into(),
                root: PathBuf::from("/definitely/not/mounted/usb"),
                stable: false,
            },
            now - 30 * 86_400,
        )
        .unwrap();
        let r = evaluate_health(&ix, inputs(now, 900)).unwrap();
        assert!(detail(&r, "drives").starts_with("Old USB not connected for 30d0h"));
        // An existing volume that merely wasn't scanned lately is not "absent".
        let ix = Index::open_in_memory().unwrap();
        let here = tempfile::tempdir().unwrap();
        ix.record_drive(
            &Drive {
                id: "mnt-2".into(),
                label: "Here".into(),
                root: here.path().to_path_buf(),
                stable: false,
            },
            now - 30 * 86_400,
        )
        .unwrap();
        assert!(!kinds(&evaluate_health(&ix, inputs(now, 900)).unwrap()).contains(&"drives"));
    }

    #[test]
    fn a_log_that_would_shrink_is_a_bzdone_problem() {
        let dir = tempfile::tempdir().unwrap();
        let ix = Index::open_in_memory().unwrap();
        let now = 1_000_000;
        assert!(!kinds(&evaluate_health(&ix, inputs(now, 900)).unwrap()).contains(&"bzdone"));
        // Something longer than the log was published, as after restoring an older index.
        crate::bzdone::record_published(&ix, dir.path(), "20261207", b"a\nb\n").unwrap();
        assert!(crate::bzdone::check_not_shrunk(&ix, dir.path()).is_err());
        let r = evaluate_health(&ix, inputs(now, 900)).unwrap();
        assert!(
            detail(&r, "bzdone").contains("shorter log"),
            "{:?}",
            r.conditions
        );
        assert_eq!(condition_kind("bzdone"), ConditionKind::Problem);
    }

    #[test]
    fn condition_kinds_cover_every_named_condition() {
        for name in HEALTH_CONDITIONS {
            let k = condition_kind(name);
            assert_eq!(
                k == ConditionKind::Progress,
                *name == "pending",
                "{name}: {k:?}"
            );
            assert_eq!(k == ConditionKind::Info, *name == "drive_absent", "{name}");
        }
        assert_eq!(
            condition_kind("problem-we-never-heard-of").as_str(),
            "problem"
        );
    }

    #[test]
    fn limits_prefer_flags_then_the_daemons_persisted_values() {
        let dir = tempfile::tempdir().unwrap();
        // No daemon: defaults (the environment isn't set in tests).
        let d = HealthLimits::resolve(dir.path(), None, None);
        assert_eq!((d.max_age_hours, d.max_drive_absence_days), (26, 7));
        // A daemon that runs with other limits: status follows it.
        let sup = crate::daemon::Supervisor::start(dir.path(), &[]).unwrap();
        sup.set_limits(HealthLimits {
            max_age_hours: 50,
            max_drive_absence_days: 3,
            catalog_interval_secs: 60,
        });
        let l = HealthLimits::resolve(dir.path(), None, None);
        assert_eq!(
            (
                l.max_age_hours,
                l.max_drive_absence_days,
                l.catalog_interval_secs
            ),
            (50, 3, 60)
        );
        // An explicit flag still wins, per value.
        let l = HealthLimits::resolve(dir.path(), Some(1), None);
        assert_eq!((l.max_age_hours, l.max_drive_absence_days), (1, 3));
        sup.shutdown();
    }

    #[test]
    fn no_catalog_condition_when_nothing_is_pending() {
        let ix = Index::open_in_memory().unwrap();
        let r = evaluate_health(&ix, inputs(1_000_000, 900)).unwrap();
        assert!(!r.catalog_pending && r.catalog_pending_since.is_none());
        assert!(!has_catalog(&r));
    }
}
