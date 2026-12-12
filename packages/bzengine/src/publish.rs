//! What a Backblaze backup publishes after its uploads, as the official client does
//! (docs/protocol/spec.md section 9): the combined log of each changed day (`upload_bzcomb`), the
//! backup-state extras (`upload_backup_state_extras`, every 24 hours), the host testimony
//! (`host_testimony`) and the log check (`filecheck`), around a `sync_host_info` that carries the
//! real progress. Backblaze's web restore lists a computer's files from the combs, "Inherit
//! Backup State" is built from the combs and the extras, and the computer's last-backup date
//! comes from the `lastbackup` field of the sync.
//!
//! **What triggers what** (CONFIRMED from the official client's logs): a comb is sent for each
//! `bz_done` file that changed since its last comb; the extras go out at install time and then
//! at most once in 24 hours; a testimony goes out with every pass and hourly when idle; the
//! inventory and the file check follow a pass that sent a comb. A pass with nothing to send makes
//! no request at all.
//!
//! **A comb is never smaller than the last one sent for its day** (R25). When the new comb would
//! be, one `#` bloat line is appended to the day's `bz_done` file and the comb is rebuilt, up to
//! [`MAX_BLOAT_ITERATIONS`] times; then the pass fails with an error and sends nothing
//! ([`build_not_smaller`]; CONFIRMED in the official client's log, "NOW_BLOATING", and in its
//! code, `cmp iteration, 0x32`). As in the official client, the bloat lines are lines of the local
//! file, in the position they were added ([`bzdone`] keeps them as log rows). Earlier Glaze
//! builds kept them apart in the index and always at the end of the comb; those are moved into
//! the log once ([`Index::move_bloat_into_log`]), which leaves the bytes sent unchanged.
//!
//! **A non-clean file check is information, not an order** (R22). It is logged and nothing is
//! done about it, as in the official client outside a safety freeze; the instructions a reply
//! could carry (`remove_from_all_bzdone` and the like) are never applied.
//!
//! **`lastbackup` moves with every completed pass** (R24), including a pass that uploaded
//! nothing, and the pass's sync carries it: a completed pass newer than the last one reported
//! makes the publication due, as an official pass always syncs.

use crate::bzdone;
use crate::index::{Index, NATIVE_VERSION_TAG_SIZE};
use crate::volumes::{self, Reported};
use crate::{Error, Result};
use bzkit::catalog::{self, Testimony, Verify, Volume};
use bzkit::live_client::{
    is_rate_limited, CombInventoryEntry, LiveClient, LiveEndpoints, LiveIdentity, SyncProgress,
};
use bzkit::livewire;
use chrono::{DateTime, TimeZone, Utc};
use rsa::RsaPublicKey;
use std::path::Path;
use std::time::Duration;

/// The extras are pushed at most once in 24 hours (CONFIRMED: `bzstat_lastpush_bz_extras.dat`).
pub const EXTRAS_INTERVAL_SECS: i64 = 24 * 3600;
/// The idle testimony is hourly (CONFIRMED: bzserv's `-testify`).
pub const TESTIMONY_INTERVAL_SECS: i64 = 3600;
/// The most `#` bloat lines one comb may need before the pass gives up (the official client's
/// loop ends with an error after 50 iterations: CONFIRMED in code, `cmp iteration, 0x32`).
/// UNKNOWN: whether the 50th rebuild is still tried or the loop stops after 49.
pub const MAX_BLOAT_ITERATIONS: usize = 50;
/// The update check (`clientversion.xml`): once at start, then hourly (machine 3 capture: seven
/// requests, gaps from 352 s at the start to 3629 s, median 3620 s; none per pass).
pub const CLIENTVERSION_INTERVAL_SECS: i64 = 3600;

/// What a publication did.
#[derive(Debug, Default)]
pub struct PublishReport {
    pub combs: usize,
    pub extras: bool,
    pub testimony: bool,
    /// `Some(clean)` once the server answered the file check.
    pub filecheck_clean: Option<bool>,
    /// The first thing that failed. Nothing here stops a backup; the next pass tries again.
    pub error: Option<String>,
    /// The log line for a file check that was not clean (R22). Nothing was done about it.
    pub filecheck_note: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// The index side
// ---------------------------------------------------------------------------------------------

/// What the progress fields and the testimony report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub sel_files: u64,
    pub sel_bytes: u64,
    pub remaining_files: u64,
    pub remaining_bytes: u64,
    /// Unix time of the newest file recorded as uploaded.
    pub last_uploaded: Option<i64>,
}

impl Index {
    /// The files selected for backup, what is left of them, and when the last one went up. A file
    /// the server refused (rejected, retried every pass) is left like a pending one: the official
    /// client counts everything not yet uploaded as remaining (R4). A file recorded in a legacy
    /// format counts as left, as in [`Index::counts_backblaze`].
    ///
    /// # Errors
    /// On a database error.
    pub fn publish_totals(&self) -> Result<Totals> {
        self.publish_totals_where(None, &[])
    }

    /// [`Index::publish_totals`] for the files under `include` (a mount point ending in a
    /// separator) and not under any of `exclude`: one volume's share.
    ///
    /// # Errors
    /// On a database error.
    #[allow(clippy::cast_sign_loss)]
    pub fn publish_totals_where(
        &self,
        include: Option<&str>,
        exclude: &[String],
    ) -> Result<Totals> {
        use rusqlite::types::Value;
        let mut filter = String::new();
        let mut params: Vec<Value> = vec![Value::Integer(
            i64::try_from(NATIVE_VERSION_TAG_SIZE).unwrap_or(16),
        )];
        for (prefix, keep) in include
            .into_iter()
            .map(|p| (p.to_string(), true))
            .chain(exclude.iter().map(|p| (p.clone(), false)))
        {
            let len = i64::try_from(prefix.len()).unwrap_or(0);
            filter.push_str(if keep {
                " AND substr(path, 1, ?) = ?"
            } else {
                " AND substr(path, 1, ?) != ?"
            });
            params.push(Value::Integer(len));
            params.push(Value::Text(prefix));
        }
        let sql = format!(
            "WITH f AS (
                SELECT size, deleted_at, updated_at,
                       CASE WHEN state = 1 AND COALESCE(LENGTH(version_key), 0) != ?
                            THEN 0 ELSE state END AS st
                FROM files WHERE deleted_at IS NULL{filter}
             )
             SELECT COUNT(*), COALESCE(SUM(size), 0),
                    COALESCE(SUM(st != 1), 0),
                    COALESCE(SUM(CASE WHEN st != 1 THEN size ELSE 0 END), 0),
                    MAX(CASE WHEN st = 1 THEN updated_at END)
             FROM f"
        );
        let (files, bytes, rem_files, rem_bytes, last): (i64, i64, i64, i64, Option<i64>) = self
            .conn
            .query_row(&sql, rusqlite::params_from_iter(params), |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?;
        Ok(Totals {
            sel_files: files as u64,
            sel_bytes: bytes as u64,
            remaining_files: rem_files as u64,
            remaining_bytes: rem_bytes as u64,
            last_uploaded: last,
        })
    }
}

fn gmt14(secs: Option<i64>) -> String {
    secs.and_then(|s| Utc.timestamp_opt(s, 0).single())
        .map_or_else(|| "never".into(), catalog::timestamp14)
}

/// What the client remembers of the last comb it sent for a day.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Sent {
    /// SHA-1 of the bytes the comb carried (the log plus bloat).
    done_sha1: String,
    comb_len: usize,
    comb_sha1: String,
    crc_bzff: u32,
    sha1_bzff: String,
    bytes_bzindex: usize,
    sha1_bzindex: String,
    bytes_orig: usize,
}

impl Sent {
    fn verify(&self, day: &str) -> Verify {
        Verify {
            day: day.into(),
            crc_bzff: self.crc_bzff,
            sha1_bzff: self.sha1_bzff.clone(),
            bytes_bzcf: self.comb_len,
            sha1_bzcf: self.comb_sha1.clone(),
            bytes_bzindex: self.bytes_bzindex,
            sha1_bzindex: self.sha1_bzindex.clone(),
            bytes_orig: self.bytes_orig,
        }
    }
}

fn sent_of(ix: &Index, day: &str) -> Result<Option<Sent>> {
    Ok(ix
        .done_meta(&format!("comb:{day}"))?
        .and_then(|v| serde_json::from_str(&v).ok()))
}

fn meta_i64(ix: &Index, key: &str) -> Result<Option<i64>> {
    Ok(ix.done_meta(key)?.and_then(|v| v.parse().ok()))
}

// ---------------------------------------------------------------------------------------------
// Building what is sent
// ---------------------------------------------------------------------------------------------

fn testimony(
    id: &LiveIdentity,
    version: &str,
    t: &Totals,
    steady: bool,
    vols: &[Reported],
) -> Testimony {
    let last = gmt14(t.last_uploaded);
    Testimony {
        hguid: id.hguid.clone(),
        version: version.into(),
        cluster: id.cluster_num.clone(),
        ibs_code: id.ibs_code.clone().unwrap_or_else(|| "none".into()),
        nqhost: id.nqhost.clone(),
        nqhost_dirty: false,
        plat: livewire::PLATFORM.into(),
        backup_stage: if steady {
            "steady_state"
        } else {
            "initial_backup"
        }
        .into(),
        sel_files: t.sel_files,
        sel_bytes: t.sel_bytes,
        remaining_files: t.remaining_files,
        remaining_bytes: t.remaining_bytes,
        latest_uploaded_gmt: last,
        top_level_drive: bzkit::volumes::top_level_drive_name(),
        volumes: vols
            .iter()
            .map(|v| Volume {
                guid: v.guid.clone(),
                mount_point: v.mount.clone(),
                type_code: "gm".into(),
                name: v.name.clone(),
                filesystem: v.filesystem.clone(),
                kind: v.kind.clone(),
                boot: v.boot,
                included: v.included,
                last_uploaded_gmt: gmt14(v.totals.last_uploaded),
                sel_files: v.totals.sel_files,
                sel_bytes: v.totals.sel_bytes,
                remaining_files: v.totals.remaining_files,
                remaining_bytes: v.totals.remaining_bytes,
                free: v.free,
                used: v.total.saturating_sub(v.free),
                total: v.total,
            })
            .collect(),
    }
}

fn xml_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

/// The ten files of the extras zip (names and order CONFIRMED; the contents are the official
/// client's shapes with Glaze's values, ASSUMED where a Mac differs from the Windows capture).
#[allow(clippy::too_many_arguments)]
fn extras_zip(
    id: &LiveIdentity,
    login: &str,
    t: &Totals,
    vols: &[Reported],
    last_complete_ms: i64,
    last_assigned: u64,
    sync_reply: &str,
    now: DateTime<Utc>,
) -> Result<Vec<u8>> {
    let ms = now.timestamp_millis();
    let boot = vols.iter().find(|v| v.boot).or(vols.first());
    let mount = boot.map_or("/", |v| v.mount.as_str());
    let guid = boot.map_or("", |v| v.guid.as_str());
    let selected: Vec<&Reported> = vols.iter().filter(|v| v.included).collect();
    let drives_to_backup: String = selected
        .iter()
        .map(|v| {
            format!(
                "    <bzvolume bzVolumeGuid=\"{}\" mountPointPath=\"{}\" />\n",
                v.guid,
                xml_text(&v.mount)
            )
        })
        .collect();
    let dir_filters: String = selected
        .iter()
        .map(|v| {
            format!(
                "    <bzdirfilter dir=\"{}\" whichfiles=\"all\" /> \n",
                xml_text(&v.mount)
            )
        })
        .collect();
    let info = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<bzinfo>\n<myidentity online_hostname=\"{}\" bzlogin=\"{}\" />\n\n\
         <myprefs allow_network_tests=\"true\" use_time_machine_excludes=\"false\" show_help_tips=\"true\" numdays_warn_if_no_backup=\"7\" lock_schedule=\"false\" lock_exclusion=\"false\" lock_PEK=\"false\" suppress_notification=\"false\" />\n\n\
         <uilang bzui_locale=\"default\" />\n\n{}\n\
         <mountpoints mountpoints_to_watch=\"{}\" />\n\n\
         <scratch_drive scratch_vol_guid=\"{guid}\" scratch_mountpoint=\"{}\" />\n\
         <hard_drives_to_backup>\n{drives_to_backup}</hard_drives_to_backup>\n\n\
         <do_backup dst_type=\"bzdatacenter\" dst_fileformat=\"bzff\" max_filesize_mb=\"1000000000\" backup_on_battery=\"true\" net_auto_throttle=\"true\" net_throttle=\"50\" num_backup_threads=\"1\" backup_schedule_type=\"continuously\" backup_schedule_detail=\"none\" backup_schedule_end_hour=\"none\" >\n{dir_filters}</do_backup>\n</bzinfo>\n",
        xml_text(&id.nqhost),
        xml_text(login),
        include_str!("official_bzinfo_filesets.xml").trim_end(),
        xml_text(mount),
        xml_text(mount),
    );
    let vols_xml = volumes::bzvolumes_xml(vols, ms, &catalog::timestamp14(now));
    let totals = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<contents>\n<totals totnumfilesforbackup=\"{}\" totnumbytesforbackup=\"{}\" />\n{}</contents>\n",
        t.sel_files,
        t.sel_bytes,
        vols.iter()
            .map(|v| format!(
                "<bzvolume bzVolumeGuid=\"{}\" pervol_sel_for_backup_numfiles=\"{}\" pervol_sel_for_backup_numbytes=\"{}\" />\n",
                v.guid, v.totals.sel_files, v.totals.sel_bytes
            ))
            .collect::<String>()
    );
    let completed = Utc
        .timestamp_millis_opt(last_complete_ms)
        .single()
        .unwrap_or(now);
    let last = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<contents>\n<lastbackupcompleted gmt_millis=\"{last_complete_ms}\" localdatetime=\"{}\" />\n</contents>\n",
        catalog::timestamp14(completed.with_timezone(&chrono::Local).naive_local().and_utc())
    );
    let geo = format!(
        "t_backupstate_extras_sent_{}_wifi_seen_none",
        catalog::timestamp14(now)
    );
    let assigned = format!("{last_assigned:x}");
    let first = last_complete_ms.to_string();
    let beat = ms.to_string();
    catalog::build_zip(
        &[
            ("bzinfo.xml", info.as_bytes()),
            (
                "bzexcluderules_editable.xml",
                include_str!("official_bzexcluderules_editable.xml").as_bytes(),
            ),
            ("bzvolumes.xml", vols_xml.as_bytes()),
            ("bzlastassignedfileid.dat", assigned.as_bytes()),
            ("bzdc_synchostinfo.xml", sync_reply.as_bytes()),
            ("bzgeo_in_backupstate_extras.dat", geo.as_bytes()),
            ("bzstat_endfirstbackupmillis.txt", first.as_bytes()),
            ("bzstat_totalbackup.xml", totals.as_bytes()),
            ("bzstat_lastbackupcompleted.xml", last.as_bytes()),
            ("bzserv_heartbeat.txt", beat.as_bytes()),
        ],
        now,
    )
    .map_err(Error::from)
}

/// The account's login, as `profile.json` holds it, for the places the official client names it
/// (`bzinfo.xml`, `filecheck`). `none` when the backup was set up without one.
fn login_of(dir: &Path) -> String {
    dir.ancestors()
        .nth(4)
        .map(|root| crate::profile::read_meta(root, "").account)
        .and_then(|a| a)
        .unwrap_or_else(|| "none".into())
}

/// Build one day's comb from the day's file, never smaller than `previous` bytes (the comb last
/// sent for the day, or the size the server holds, whichever is larger).
///
/// Equal is fine (the official log says "same or larger"). While it is smaller, one bloat line
/// is appended to the payload and the comb rebuilt (a rebuild stamps the record with the build
/// time, so a few bytes of difference either way are normal, CONFIRMED: 1 to 3 bytes in four
/// captured cases). After [`MAX_BLOAT_ITERATIONS`] lines it is an error: nothing smaller than
/// what is stored is ever returned.
///
/// Returns the comb, the payload it holds (the file plus the bloat lines) and the lines added, in
/// order, each without its newline.
///
/// # Errors
/// If the comb cannot be built, or is still smaller after the last iteration.
#[allow(clippy::too_many_arguments)]
pub fn build_not_smaller(
    hguid: &str,
    cluster: &str,
    day: &str,
    now: DateTime<Utc>,
    local: &str,
    file: &[u8],
    previous: usize,
    public_key: &RsaPublicKey,
) -> Result<(catalog::Comb, Vec<u8>, Vec<String>)> {
    let mut payload = file.to_vec();
    let mut added = Vec::new();
    let mut comb = catalog::build_comb(hguid, cluster, day, now, local, &payload, public_key)?;
    while comb.bytes.len() < previous {
        if added.len() >= MAX_BLOAT_ITERATIONS {
            return Err(Error::Other(format!(
                "the comb for {day} is still smaller than the stored one ({} < {previous} bytes)                  after {MAX_BLOAT_ITERATIONS} bloat lines: not sent",
                comb.bytes.len()
            )));
        }
        let line = catalog::bloat_line(hguid, cluster, now);
        payload.extend_from_slice(line.as_bytes());
        payload.push(b'\n');
        added.push(line);
        comb = catalog::build_comb(hguid, cluster, day, now, local, &payload, public_key)?;
    }
    Ok((comb, payload, added))
}

impl Index {
    /// Move the bloat lines an earlier build kept in the index (`bloat:<day>`, always at the end
    /// of the comb) into the day's log, where the official client keeps them. The comb of a day
    /// is the file plus those lines, so its bytes do not change. Returns how many lines moved.
    ///
    /// # Errors
    /// On a database error.
    pub fn move_bloat_into_log(&self) -> Result<usize> {
        let rows: Vec<(String, String)> = self
            .conn
            .prepare_cached("SELECT k, v FROM done_meta WHERE k LIKE 'bloat:%' ORDER BY k")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut moved = 0;
        let tx = self.begin()?;
        for (key, text) in rows {
            let day = key.trim_start_matches("bloat:");
            for line in text.split_terminator('\n') {
                self.append_done_line(day, line)?;
                moved += 1;
            }
            self.set_done_meta(&key, None)?;
        }
        tx.commit()?;
        Ok(moved)
    }

    /// Add the bloat lines of a sent comb to its day's log.
    ///
    /// # Errors
    /// On a database error.
    pub fn log_bloat(&self, day: &str, lines: &[String]) -> Result<()> {
        let tx = self.begin()?;
        for line in lines {
            self.append_done_line(day, line)?;
        }
        tx.commit()?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// The pass
// ---------------------------------------------------------------------------------------------

/// Publish after a backup pass. Does nothing, and makes no request, when nothing changed since
/// the last publication and neither the extras nor the testimony is due. Failures are reported,
/// never raised: the next pass resends whatever did not go through.
///
/// `dir` is the profile's `bz_done` directory ([`bzdone::log_dir`]). `post_client_info` allows the
/// hourly update check (`clientversion.xml`); without it the check is never sent.
///
/// # Errors
/// Only on a failure of the local index.
pub async fn publish_pass(
    ix: &Index,
    id: LiveIdentity,
    public_key: &RsaPublicKey,
    dir: &Path,
    post_client_info: bool,
    now: DateTime<Utc>,
) -> Result<PublishReport> {
    let mut report = PublishReport::default();
    let stamp = now.timestamp();
    // Bloat lines an earlier build kept in the index join the log first (the comb's bytes do not
    // change); the sync below then writes them into the day's file.
    ix.move_bloat_into_log()?;
    if let Err(e) =
        bzdone::sync_files(ix, dir, true).and_then(|()| bzdone::check_not_shrunk(ix, dir))
    {
        // A log that would shrink is never published (Backblaze would freeze the backup).
        report.error = Some(e.to_string());
        return Ok(report);
    }

    // Which days have a log that differs from the last comb sent.
    let mut changed: Vec<(String, Vec<u8>)> = Vec::new();
    for day in bzdone::days(ix)? {
        let file = bzdone::read_day(dir, &day)?;
        if file.is_empty() {
            continue;
        }
        if sent_of(ix, &day)?.is_none_or(|s| s.done_sha1 != livewire::sha1_hex(&file)) {
            changed.push((day, file));
        }
    }
    let extras_due =
        meta_i64(ix, "extras_pushed_at")?.is_none_or(|t| stamp - t >= EXTRAS_INTERVAL_SECS);
    // A pass completed since the last sync told the server so (R24): the official client syncs
    // and testifies with every pass, including one that uploaded nothing.
    let complete = ix.last_complete_pass_at()?;
    let synced = meta_i64(ix, "lastbackup_synced")?;
    let lastbackup_due = complete.is_some_and(|c| synced.is_none_or(|t| c > t));
    let testimony_due = !changed.is_empty()
        || lastbackup_due
        || meta_i64(ix, "testimony_at")?.is_none_or(|t| stamp - t >= TESTIMONY_INTERVAL_SECS);
    // The update check carries `bzpostinfo`, a report about the computer. Glaze sends it only when
    // the user asks (`--post-client-info`); the official client always does (a deliberate
    // difference, see protocol-parity.md R27).
    let clientversion_due = post_client_info
        && meta_i64(ix, "clientversion_at")?
            .is_none_or(|t| stamp - t >= CLIENTVERSION_INTERVAL_SECS);
    if changed.is_empty() && !extras_due && !testimony_due && !clientversion_due {
        return Ok(report);
    }

    let totals = ix.publish_totals()?;
    let steady = complete.is_some();
    let progress = SyncProgress {
        // What the official client sends (machine 3 capture, 89 of 90 steady-state syncs; the one
        // left had no testimony beside it): the files and bytes already backed up, selected minus
        // remaining, and 0 for `curbytes`. (Machine 2 shows `curbytes` non-zero twice: UNKNOWN.)
        totfiles: totals.sel_files.saturating_sub(totals.remaining_files),
        curbytes: 0,
        totbytes: totals.sel_bytes.saturating_sub(totals.remaining_bytes),
        lastbackup_ms: complete.map_or(0, |s| u64::try_from(s).unwrap_or(0) * 1000),
        last_file_uploaded_gmt: gmt14(totals.last_uploaded),
        backup_stage: if steady {
            "steady_state"
        } else {
            "initial_backup"
        }
        .into(),
    };
    let login = login_of(dir);
    let hguid = id.hguid.clone();
    // The volumes the testimony and the extras report; their ids are made once, under `bzdata`.
    let bzdata = dir.ancestors().nth(2).unwrap_or(dir);
    let vols = volumes::collect(ix, bzdata, now.timestamp_millis())?;
    let cluster = id.cluster_num.clone();
    let live = LiveClient::new(LiveEndpoints::default(), Some(id.clone()))?;
    live.set_progress(progress);

    let result = async {
        let hs = live.sync_host_info("1234", "none", false).await?;
        if let Some(c) = complete {
            // This sync carried the completed pass's time as `lastbackup`.
            ix.set_done_meta("lastbackup_synced", Some(&c.to_string()))?;
        }
        let testimony_xml =
            catalog::testimony_body(&testimony(&id, &live.version, &totals, steady, &vols));
        if clientversion_due {
            // As the official client, right after the sync. A failed check is not a failed pass.
            // Never fails a pass, but say so: an update check the server refuses is worth knowing.
            if let Err(e) = live.clientversion(&testimony_xml).await {
                eprintln!("warning: update check (clientversion.xml) not accepted: {e}");
            }
            ix.set_done_meta("clientversion_at", Some(&stamp.to_string()))?;
        }
        // The sizes the server holds are the floor of each new comb. Without them a smaller comb
        // could go out, so a failed inventory fails the pass (the next one asks again).
        let known: Vec<CombInventoryEntry> = if changed.is_empty() {
            Vec::new()
        } else {
            live.bz_comb_inventory(&hs).await?
        };

        live.host_testimony(&hs, &testimony_xml).await?;
        ix.set_done_meta("testimony_at", Some(&stamp.to_string()))?;
        report.testimony = true;

        for (day, file) in changed {
            let name = bzdone::bz_comb_file_name(&day);
            let local = dir
                .join(format!("bz_done_{day}_0.dat"))
                .to_string_lossy()
                .into_owned();
            // Never smaller than the last comb, the one we sent or the one the server holds.
            let on_server = known
                .iter()
                .find(|e| e.filename.starts_with(&format!("bz_comb_{day}_")))
                .map_or(0, |e| usize::try_from(e.size_in_bytes).unwrap_or(0));
            let previous = sent_of(ix, &day)?.map_or(0, |s| s.comb_len).max(on_server);
            let (comb, payload, bloat) = build_not_smaller(
                &hguid, &cluster, &day, now, &local, &file, previous, public_key,
            )?;
            live.upload_bzcomb(&hs, &name, comb.bytes.clone()).await?;
            // The bloat lines join the day's file, where the official client has them.
            if !bloat.is_empty() {
                ix.log_bloat(&day, &bloat)?;
                bzdone::sync_files(ix, dir, false)?;
            }
            let state = Sent {
                done_sha1: livewire::sha1_hex(&payload),
                comb_len: comb.bytes.len(),
                comb_sha1: comb.sha1.clone(),
                crc_bzff: comb.chunk_crc,
                sha1_bzff: comb.chunk_sha1.clone(),
                bytes_bzindex: comb.zip_len,
                sha1_bzindex: comb.index_sha1.clone(),
                bytes_orig: comb.bz_done_len,
            };
            ix.set_done_meta(
                &format!("comb:{day}"),
                Some(&serde_json::to_string(&state).map_err(|e| Error::Other(e.to_string()))?),
            )?;
            bzdone::record_published(ix, dir, &day, &payload)?;
            report.combs += 1;
        }

        if extras_due {
            let assigned = ix.next_file_id()?.map_or(0, |n| n.saturating_sub(1));
            let zip = extras_zip(
                &id,
                &login,
                &totals,
                &vols,
                complete.map_or(stamp * 1000, |s| s * 1000),
                assigned,
                &hs.raw,
                now,
            )?;
            let path = dir.ancestors().nth(2).map_or_else(
                || "bzbackup_state_extras.zip".into(),
                |p| {
                    p.join("bzbackup_state_extras.zip")
                        .to_string_lossy()
                        .into_owned()
                },
            );
            let up = catalog::build_extras_upload(&hguid, &cluster, now, &path, &zip, public_key)?;
            live.upload_backup_state_extras(&hs, up).await?;
            ix.set_done_meta("extras_pushed_at", Some(&stamp.to_string()))?;
            report.extras = true;
        }

        if report.combs > 0 {
            // The server's view of the combs must equal ours before the check names them.
            let inv = live.bz_comb_inventory(&hs).await?;
            for day in bzdone::days(ix)? {
                let Some(s) = sent_of(ix, &day)? else {
                    continue;
                };
                let mine = inv
                    .iter()
                    .find(|e| e.filename.starts_with(&format!("bz_comb_{day}_")));
                if mine
                    .is_some_and(|e| e.sha1 != s.comb_sha1 || e.size_in_bytes != s.comb_len as u64)
                {
                    // Resend next pass.
                    ix.set_done_meta(&format!("comb:{day}"), None)?;
                    return Err(Error::Other(format!(
                        "the server's comb for {day} differs from the one sent"
                    )));
                }
            }
            let mut verifies = Vec::new();
            for day in bzdone::days(ix)? {
                if let Some(s) = sent_of(ix, &day)? {
                    verifies.push(s.verify(&day));
                }
            }
            let xml = catalog::filecheck_xml(&hguid, &live.version, &login, &verifies);
            let mut wait = 5;
            let mut attempt = 0;
            let reply = loop {
                match live.filecheck(&hs, &xml).await {
                    Err(e) if is_rate_limited(&e) && attempt < 3 => {
                        attempt += 1;
                        tokio::time::sleep(Duration::from_secs(wait)).await;
                        wait *= 3;
                    }
                    other => break other?,
                }
            };
            report.filecheck_clean = Some(reply.clean);
            // Information, not an order (R22): log it, change nothing, apply no instruction.
            if let Some(note) = reply.describe() {
                eprintln!("note: {note}");
                report.filecheck_note = Some(note);
            }
            // The official client ends its pass with a sync.
            live.sync_host_info("1234", "none", false).await?;
            if let Some(frozen) = reply.frozen {
                return Err(Error::Other(format!(
                    "the server says this backup is frozen ({frozen}); nothing was changed"
                )));
            }
        }
        Ok::<(), Error>(())
    }
    .await;
    if let Err(e) = result {
        report.error = Some(e.to_string());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::Stat;

    fn identity() -> LiveIdentity {
        LiveIdentity {
            account_id: "0123456789ab".into(),
            cluster_num: "003".into(),
            hguid: "0123456789abcdef01234567".into(),
            nqhost: "host_2026_12_11".into(),
            auth_token: String::new(),
            client_token: None,
            license: None,
            endpoints: LiveEndpoints::default(),
            host_public_key_pem: None,
            ibs_code: None,
        }
    }

    fn stat(size: u64) -> Stat {
        Stat {
            size,
            mtime_ns: 1,
            inode: 1,
            ctime_ns: 1,
        }
    }

    #[test]
    fn the_totals_count_selected_and_remaining_files() {
        let ix = Index::open_in_memory().unwrap();
        assert_eq!(ix.publish_totals().unwrap(), Totals::default());
        ix.mark_pending("/a", &stat(10)).unwrap();
        ix.mark_pending("/b", &stat(32)).unwrap();
        let t = ix.publish_totals().unwrap();
        assert_eq!((t.sel_files, t.sel_bytes), (2, 42));
        assert_eq!((t.remaining_files, t.remaining_bytes), (2, 42));
        assert_eq!(t.last_uploaded, None);
    }

    #[test]
    fn bloat_an_older_build_kept_in_the_index_moves_into_the_log_once() {
        let ix = Index::open_in_memory().unwrap();
        ix.append_done_line("20261209", "5\t+\tfirst").unwrap();
        let b1 = catalog::bloat_line("0123456789abcdef01234567", "003", Utc::now());
        let b2 = catalog::bloat_line("0123456789abcdef01234567", "003", Utc::now());
        ix.set_done_meta("bloat:20261209", Some(&format!("{b1}\n{b2}\n")))
            .unwrap();
        assert_eq!(ix.move_bloat_into_log().unwrap(), 2);
        let rows: Vec<String> = ix
            .done_lines()
            .unwrap()
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(rows, ["5\t+\tfirst", b1.as_str(), b2.as_str()]);
        assert_eq!(ix.done_meta("bloat:20261209").unwrap(), None);
        assert_eq!(ix.move_bloat_into_log().unwrap(), 0, "moved once");
    }

    #[test]
    fn a_comb_is_never_smaller_than_the_stored_one_and_the_loop_ends_at_fifty() {
        let key = bzkit::crypto::generate_rsa_keypair(2048)
            .unwrap()
            .public_key;
        let now = DateTime::from_timestamp(1_796_947_548, 0).unwrap();
        let hguid = "0123456789abcdef01234567";
        let file = b"5\t+\tx\n".to_vec();
        let build = |previous| {
            build_not_smaller(hguid, "003", "20261209", now, "/l", &file, previous, &key)
        };
        // Nothing stored: no bloat. Equal to the stored size: no bloat.
        let (comb, payload, added) = build(0).unwrap();
        assert!(added.is_empty() && payload == file);
        let (_, _, added) = build(comb.bytes.len() - 3).unwrap();
        assert!(
            added.is_empty(),
            "within the rebuild noise, still not smaller"
        );
        // One byte over what a bare comb is: bloat until it is not smaller.
        let (comb2, payload, added) = build(comb.bytes.len() + 1_000).unwrap();
        assert!(comb2.bytes.len() >= comb.bytes.len() + 1_000);
        assert!(!added.is_empty() && added.len() <= MAX_BLOAT_ITERATIONS);
        assert_eq!(
            payload,
            [
                file.clone(),
                added
                    .iter()
                    .flat_map(|l| format!("{l}\n").into_bytes())
                    .collect()
            ]
            .concat()
        );
        // Unreachable: an error after exactly the limit, nothing returned.
        let err = build(100_000_000).unwrap_err().to_string();
        assert!(err.contains("50 bloat lines"), "{err}");
    }

    #[test]
    fn the_extras_zip_has_the_ten_official_files_in_order() {
        let now = DateTime::from_timestamp(1_796_947_548, 0).unwrap();
        let t = Totals {
            sel_files: 3,
            sel_bytes: 99,
            ..Totals::default()
        };
        let zip = extras_zip(
            &identity(),
            "me@example.com",
            &t,
            &[],
            1_796_947_000_000,
            0x20,
            "<content/>",
            now,
        )
        .unwrap();
        let files = catalog::read_zip(&zip).unwrap();
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, catalog::EXTRAS_ENTRY_NAMES);
        let get = |n: &str| {
            String::from_utf8(files.iter().find(|(m, _)| m == n).unwrap().1.clone()).unwrap()
        };
        assert_eq!(get("bzlastassignedfileid.dat"), "20");
        assert_eq!(get("bzdc_synchostinfo.xml"), "<content/>");
        assert!(get("bzinfo.xml")
            .contains("online_hostname=\"host_2026_12_11\" bzlogin=\"me@example.com\""));
        assert!(get("bzstat_totalbackup.xml")
            .contains("totnumfilesforbackup=\"3\" totnumbytesforbackup=\"99\""));
        assert!(get("bzstat_lastbackupcompleted.xml").contains("gmt_millis=\"1796947000000\""));
        assert!(
            get("bzexcluderules_editable.xml")
                .matches("<excludefname_rule")
                .count()
                >= 70
        );
        assert_eq!(
            get("bzgeo_in_backupstate_extras.dat"),
            "t_backupstate_extras_sent_20261211000548_wifi_seen_none"
                .replace("20261211000548", &catalog::timestamp14(now))
        );
    }

    #[test]
    fn a_testimony_for_a_fresh_backup_says_initial_backup() {
        let t = testimony(&identity(), "10.0.4.1081", &Totals::default(), false, &[]);
        let body = catalog::testimony_body(&t);
        assert!(catalog::testimony_is_intact(&body));
        assert!(
            body.contains("backup_stage=\"initial_backup\"")
                && body.contains("latest_file_on_computer_uploaded_gmt=\"never\"")
        );
    }
}
