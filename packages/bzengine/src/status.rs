//! The machine-readable status report (`status --all --json`): the daemon plus every backup
//! under the data directory.
//!
//! It never creates a backup or a profile, but it isn't a pure read: it opens each index
//! read-write (so an old index gains the current schema) and, as health does, starts the clock
//! for a pending catalog or an absent source it hasn't seen before.

use crate::app::{condition_kind, evaluate_profile_health, HealthLimits, ProfileFlags};
use crate::daemon::{self, DaemonStatus};
use crate::index::Index;
use crate::profile::{self, Store};
use crate::Result;
use bzkit::live_client::LiveIdentity;
use serde::{Deserialize, Serialize};

/// Bumps only on a breaking change to the report.
pub const REPORT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Destination {
    Glaze,
    Backblaze,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Recovery {
    Ready,
    NotSetUp,
    Unsupported,
    Unregistered,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub condition: String,
    pub detail: String,
    /// `problem`, `progress` or `info` (see [`crate::app::condition_kind`]). Readers that predate
    /// the field classify by `condition`.
    #[serde(default)]
    pub kind: String,
}

/// A configured source that isn't present right now (an unplugged drive).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbsentSource {
    pub path: String,
    /// The volume label when known ("Photos SSD"), else the path.
    pub label: String,
    /// When it was last seen (volume known) or first found missing (Unix seconds).
    pub since: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupReport {
    pub name: String,
    pub registered: bool,
    pub server: Option<String>,
    /// What the person calls this backup, when they named it.
    pub label: Option<String>,
    /// The email address signed in with. `null` for a backup registered before it was recorded.
    #[serde(default)]
    pub account: Option<String>,
    pub destination: Destination,
    pub recovery: Recovery,
    pub sources: Vec<String>,
    pub files: u64,
    pub uploaded: u64,
    pub pending: u64,
    pub rejected: u64,
    /// Files deleted from the Mac whose backed-up versions are kept. Counted in `files` and
    /// `uploaded` too, never in `pending` or `rejected`. Absent from older engines.
    #[serde(default)]
    pub deleted: u64,
    pub last_backup_at: Option<i64>,
    /// When a scan pass last finished with nothing left to upload (what `stale` is measured
    /// from). `null` until the first backup completes.
    #[serde(default)]
    pub last_complete_pass_at: Option<i64>,
    /// Configured sources that aren't present right now (they are skipped, and the rest back
    /// up). Empty when every source is present.
    #[serde(default)]
    pub absent_sources: Vec<AbsentSource>,
    /// The recovery catalog lags the index. Normal between throttled publications; it becomes
    /// a `catalog` health condition only after twice the publication interval.
    #[serde(default)]
    pub catalog_pending: bool,
    #[serde(default)]
    pub catalog_pending_since: Option<i64>,
    pub health: Vec<Health>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusReport {
    pub v: u32,
    /// The version of the engine that wrote this report: the `bzclient` the caller ran. Next to
    /// `daemon.version` it shows whether the daemon runs that same binary.
    #[serde(default)]
    pub engine_version: Option<String>,
    pub daemon: DaemonStatus,
    pub backups: Vec<BackupReport>,
}

/// Build the report for every backup in `store`.
///
/// # Errors
/// If the backup list can't be read. A backup whose index can't be read is reported with zero
/// counts and an `index` health condition.
pub fn report(store: &Store, limits: HealthLimits) -> Result<StatusReport> {
    let mut backups = Vec::new();
    // The daemon's own probe wins: launchd attributes access to the daemon binary.
    let fda = daemon::full_disk_access(store.root());
    for name in store.used_names()? {
        backups.push(backup_report(store, &name, limits, fda));
    }
    Ok(StatusReport {
        v: REPORT_VERSION,
        engine_version: Some(crate::version().to_string()),
        daemon: daemon::status(store.root()),
        backups,
    })
}

fn backup_report(
    store: &Store,
    name: &str,
    limits: HealthLimits,
    full_disk_access: Option<bool>,
) -> BackupReport {
    let dir = store.profile_dir(name);
    let identity_path = dir.join("live-identity.json");
    let identity = std::fs::read(&identity_path)
        .ok()
        .and_then(|b| serde_json::from_slice::<LiveIdentity>(&b).ok());
    let registered = identity.is_some();
    let meta = profile::read_meta(&dir, name);
    let backblaze = identity.as_ref().map_or_else(
        || meta.server.as_deref().is_some_and(profile::is_production),
        |id| id.endpoints.cluster_hosts,
    );
    let recovery = if !registered {
        Recovery::Unregistered
    } else if backblaze {
        Recovery::Unsupported
    } else if std::fs::read(dir.join("keys/catalog.key")).is_ok_and(|k| k.len() == 32) {
        Recovery::Ready
    } else {
        Recovery::NotSetUp
    };
    let mut r = BackupReport {
        name: name.to_string(),
        registered,
        server: meta.server.clone(),
        account: meta.account.clone(),
        label: meta.label.clone(),
        destination: if backblaze {
            Destination::Backblaze
        } else {
            Destination::Glaze
        },
        recovery,
        sources: meta.sources.clone(),
        files: 0,
        uploaded: 0,
        pending: 0,
        rejected: 0,
        deleted: 0,
        last_backup_at: None,
        last_complete_pass_at: None,
        absent_sources: Vec::new(),
        catalog_pending: false,
        catalog_pending_since: None,
        health: Vec::new(),
    };
    let index_path = dir.join("index.sqlite");
    let result = (|| -> Result<_> {
        if !index_path.exists() {
            return Ok(None);
        }
        // Read-only: no schema setup, no chmod, no writer contention with the daemon.
        let ix = Index::open_read_only(&index_path)?;
        evaluate_profile_health(
            &ix,
            &dir,
            &meta,
            ProfileFlags {
                backblaze,
                registered,
                identity_exists: identity_path.exists(),
                full_disk_access,
            },
            limits,
        )
        .map(Some)
    })();
    match result {
        Ok(Some(h)) => {
            r.files = h.counts.total;
            r.uploaded = h.counts.uploaded;
            r.pending = h.counts.pending;
            r.rejected = h.counts.rejected;
            r.deleted = h.counts.deleted;
            r.last_backup_at = h.last_backup_at;
            r.last_complete_pass_at = h.last_complete_pass_at;
            r.absent_sources = h
                .absent_sources
                .into_iter()
                .map(|a| AbsentSource {
                    path: a.path,
                    label: a.label,
                    since: a.since,
                })
                .collect();
            r.catalog_pending = h.catalog_pending;
            r.catalog_pending_since = h.catalog_pending_since;
            r.health = h
                .conditions
                .into_iter()
                .map(|(c, detail)| Health {
                    condition: c.to_string(),
                    detail,
                    kind: condition_kind(c).as_str().to_string(),
                })
                .collect();
        }
        Ok(None) => {
            if !registered {
                r.health.push(Health {
                    condition: "unregistered".into(),
                    detail: "host not registered".into(),
                    kind: condition_kind("unregistered").as_str().to_string(),
                });
            }
            if crate::profile::machine_moved(&meta) {
                r.health.push(Health {
                    condition: "moved".into(),
                    detail: crate::profile::MOVED_DETAIL.into(),
                    kind: condition_kind("moved").as_str().to_string(),
                });
            }
        }
        Err(e) => r.health.push(Health {
            condition: "index".into(),
            detail: e.to_string(),
            kind: condition_kind("index").as_str().to_string(),
        }),
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_store_reports_no_backups() {
        let d = tempfile::tempdir().unwrap();
        let r = report(
            &Store::at(d.path()),
            HealthLimits {
                max_age_hours: 26,
                max_drive_absence_days: 7,
                catalog_interval_secs: 900,
            },
        )
        .unwrap();
        assert_eq!(r.v, 1);
        assert!(r.backups.is_empty() && !r.daemon.running);
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(json["daemon"]["state"], "stopped");
    }

    #[test]
    fn unregistered_backup_with_sources() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        let p = store.profile("default").unwrap();
        let mut meta = p.meta();
        meta.sources = vec!["/nonexistent-src".into()];
        p.save_meta(&meta).unwrap();
        p.index().unwrap();
        let r = report(
            &store,
            HealthLimits {
                max_age_hours: 26,
                max_drive_absence_days: 7,
                catalog_interval_secs: 900,
            },
        )
        .unwrap();
        let b = &r.backups[0];
        assert_eq!(b.recovery, Recovery::Unregistered);
        assert_eq!(b.destination, Destination::Glaze);
        assert!(b.health.iter().any(|h| h.condition == "unregistered"));
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(json["backups"][0]["recovery"], "unregistered");
        assert!(json["backups"][0]["last_backup_at"].is_null());
    }
}
