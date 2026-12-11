//! The official `bz_done` backup log: what Glaze writes locally, and the gated upload.
//!
//! The official client keeps `bz_done_YYYYMMDD_0.dat` files (version 5 lines, see
//! [`bzkit::bzdone`]) and uploads them as `bz_comb` (`upload_bzcomb`). Backblaze's web
//! View/Restore, version pruning, USB restore and the mobile apps all read that log
//! (docs/protocol/spec.md §4), so Glaze keeps it the same way.
//!
//! **The index is the source of truth.** Every line is a row of the index's `done_log` table,
//! written in the same transaction that marks the file uploaded ([`crate::upload::commit_batch`]).
//! The daily files are a materialisation of those rows ([`sync_files`]). A crash between the
//! commit and the file append loses nothing and duplicates nothing: the next sync compares the
//! file with the rows and appends what is missing, completing a half-written last line.
//!
//! **Never shrinking.** Backblaze safety-freezes a backup whose log gets shorter. The files only
//! ever grow, the sync never truncates, and [`check_not_shrunk`] refuses to publish a log shorter
//! than (or different from) the last published one. The published length is kept in the index and
//! in a sidecar file next to the log, so a client restored from an older index snapshot still
//! knows it.
//!
//! **Upload is gated.** [`upload_bz_comb`] returns [`Error::BzCombUnverified`]: the byte layout
//! of `bz_comb` is not documented well enough to produce it (docs/approach/protocol-parity.md,
//! "Capture still needed").

use crate::error::{Error, Result};
use crate::index::Index;
use bzkit::bzdone::{self, Action, ChunkInfo, Line};
use rusqlite::OptionalExtension;
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Where the official client keeps its logs, below the profile directory:
/// `bzdata/bzbackup/bzdatacenter/` (spec §4, capture-log §7).
#[must_use]
pub fn log_dir(profile_root: &Path) -> PathBuf {
    profile_root
        .join("bzdata")
        .join("bzbackup")
        .join("bzdatacenter")
}

/// The official client looks for deleted files at most once in 24 hours (CONFIRMED, capture:
/// its log says "already ran within the last 24 hours, so skip"). See
/// [`Index::log_due_deletions`].
pub const DELETION_CHECK_SECS: i64 = 24 * 3600;

/// The sidecar that remembers what was published, outside the index.
const PUBLISHED_FILE: &str = "bz_published.json";

fn day_file(dir: &Path, day: &str) -> PathBuf {
    dir.join(format!("bz_done_{day}_0.dat"))
}

// ---------------------------------------------------------------------------------------------
// Building lines
// ---------------------------------------------------------------------------------------------

/// What a line says about a file.
#[derive(Clone, Copy, Debug)]
pub struct FileFacts<'a> {
    pub path: &'a str,
    /// The path's own fileId (slot 0 of `Index::path_file_ids`).
    pub file_id: u64,
    pub size: u64,
    /// Birth time in ms. `None` where the platform has none: the line then carries the
    /// modification time (ASSUMED stand-in).
    pub create_ms: Option<u64>,
    pub mod_ms: u64,
}

fn base(f: &FileFacts<'_>, action: Action, fguid: &str) -> Line {
    Line {
        action,
        flags: bzdone::FLAGS_DEFAULT.into(),
        timestamp: timestamp_of(fguid),
        fguid: fguid.into(),
        thread: bzdone::THREAD_UPLOAD.into(),
        file_id: f.file_id,
        chunk: ChunkInfo::None,
        sha1: None,
        create_ms: Some(f.create_ms.unwrap_or(f.mod_ms)),
        mod_ms: Some(f.mod_ms),
        chunk_file_id: None,
        size: f.size,
        path: f.path.into(),
    }
}

/// `+` for a file uploaded whole: `k0_n00000`, the plaintext SHA-1. `thread` is the upload
/// request's number ([`bzdone::request_thread`]), the same on every line of one request. A file
/// inside an `upload_batch_of_files` has flags `m--`; one sent alone by `upload_to_vault` has
/// `---` (CONFIRMED, capture).
#[must_use]
pub fn added_whole(
    f: &FileFacts<'_>,
    sha1: [u8; 20],
    fguid: &str,
    thread: &str,
    vault: bool,
) -> Line {
    Line {
        flags: if vault {
            bzdone::FLAGS_DEFAULT
        } else {
            bzdone::FLAGS_WHOLE
        }
        .into(),
        thread: thread.into(),
        chunk: ChunkInfo::Whole,
        sha1: Some(sha1),
        ..base(f, Action::Added, fguid)
    }
}

/// `+` for one 10 MiB part of a large file: `k5_nXXXXX`, the part's plaintext SHA-1 and its
/// own `cf<16hex>` id. `f.size` must be the PART's size (10,485,760 for all but the last part):
/// the official line carries the part size, not the file's (CONFIRMED, capture).
#[must_use]
pub fn added_part(
    f: &FileFacts<'_>,
    part: u32,
    part_id: u64,
    part_sha1: [u8; 20],
    fguid: &str,
) -> Line {
    Line {
        chunk: ChunkInfo::Part(part),
        sha1: Some(part_sha1),
        chunk_file_id: Some(part_id),
        ..base(f, Action::Added, fguid)
    }
}

/// `!` once every part is uploaded: `k1_n<count>` and the file's total size. No SHA-1: the
/// official client has no whole-file hash for large files (spec §4).
#[must_use]
///
/// `fguid` is the file's own fguid: the line's timestamp comes from it, and its hguid and cluster
/// go into the record's `r_h` fguid ([`bzdone::reassembly_fguid`], REPORTED).
pub fn reassembled(f: &FileFacts<'_>, parts: u32, fguid: &str) -> Line {
    let r_fguid = match (fguid.get(3..27), fguid.split("_c").nth(1)) {
        (Some(hguid), Some(rest)) if fguid.starts_with("4_h") => {
            let cluster = rest.split('_').next().unwrap_or_default();
            bzdone::reassembly_fguid(hguid, cluster)
        }
        _ => fguid.to_string(),
    };
    Line {
        chunk: ChunkInfo::Reassembly(parts),
        fguid: r_fguid,
        ..base(f, Action::Reassembled, fguid)
    }
}

/// `=` for a file whose bytes were already uploaded, so nothing was sent (CONFIRMED, capture).
/// `target_fguid` locates the earlier upload; the line's time is `timestamp` (the pass's), the
/// fileId the path's own, the SHA-1 and size those of the file now, the modification time the
/// file's. `same_path` is the path's own earlier version (flags `dp-`, the same fileId: only the
/// modification time changed), as opposed to another path with the same content (flags `d--`: a
/// copy, a rename, a later empty file). Thread `u--`, chunkFileRef `-`.
#[must_use]
pub fn deduplicated(
    f: &FileFacts<'_>,
    sha1: [u8; 20],
    target_fguid: &str,
    timestamp: &str,
    same_path: bool,
) -> Line {
    Line {
        flags: if same_path {
            bzdone::FLAGS_DEDUP_SAME_PATH
        } else {
            bzdone::FLAGS_DEDUP
        }
        .into(),
        timestamp: timestamp.into(),
        thread: bzdone::THREAD_NONE.into(),
        chunk: ChunkInfo::Whole,
        sha1: Some(sha1),
        ..base(f, Action::Deduplicated, target_fguid)
    }
}

/// `-` for a file deleted locally (CONFIRMED, capture): flags `---`, thread `u--`, the fguid of
/// a `!` record (`r_h<hguid>_f----...`, from `reference_fguid`'s hguid and cluster), the path's
/// fileId, `k-_n-----`, dashes for the SHA-1 and both times, chunkFileRef `-`, size `0`.
#[must_use]
pub fn deleted(path: &str, file_id: u64, timestamp: &str, hguid: &str, cluster: &str) -> Line {
    Line {
        action: Action::Deleted,
        flags: bzdone::FLAGS_DEFAULT.into(),
        timestamp: timestamp.into(),
        fguid: bzdone::reassembly_fguid(hguid, cluster),
        thread: bzdone::THREAD_NONE.into(),
        file_id,
        chunk: ChunkInfo::None,
        sha1: None,
        create_ms: None,
        mod_ms: None,
        chunk_file_id: None,
        size: 0,
        path: path.into(),
    }
}

/// The fguid that locates one uploaded file or part in the datacenter, for the line's fguid
/// column. The client's author describes each `bz_done` line as a map from "the fguid ... that
/// locates your file in the Backblaze datacenter" to its path (REPORTED,
/// docs/plan/brianwski/archive/2020.md), so it carries the chunk's own fileId and the upload's
/// date and time, not the batch header's fileId `0`. Built from the batch fguid (same hguid and
/// cvt) with `file_id` and the chunk header's `stamp` (`YYYYMMDDHHMMSS`) put in. A malformed
/// input is returned unchanged.
#[must_use]
pub fn file_fguid(batch_fguid: &str, file_id: u64, stamp: &str) -> String {
    // 4_h<hguid:24>_f<fileId:16>_d<YYYYMMDD>_m<HHMMSS>_c...
    let well_formed = batch_fguid.len() > 61
        && batch_fguid.is_char_boundary(61)
        && batch_fguid.get(..3) == Some("4_h")
        && batch_fguid.get(27..29) == Some("_f")
        && batch_fguid.get(45..47) == Some("_d")
        && batch_fguid.get(55..57) == Some("_m");
    if !well_formed {
        return batch_fguid.to_string();
    }
    let (date, time) = match (stamp.get(..8), stamp.get(8..14)) {
        (Some(d), Some(t)) if stamp.len() == 14 && stamp.bytes().all(|b| b.is_ascii_digit()) => {
            (d.to_string(), t.to_string())
        }
        _ => (
            batch_fguid[47..55].to_string(),
            batch_fguid[57..63].to_string(),
        ),
    };
    format!(
        "{}_f{file_id:016x}_d{date}_m{time}{}",
        &batch_fguid[..27],
        &batch_fguid[63..]
    )
}

/// The `YYYYMMDDHHMMSS` of an fguid's `_d<date>_m<time>_` (UTC), or the current time when `fguid`
/// is not an fguid.
#[must_use]
pub fn timestamp_of(fguid: &str) -> String {
    fguid_stamp(fguid).unwrap_or_else(|| chrono::Utc::now().format("%Y%m%d%H%M%S").to_string())
}

fn fguid_stamp(fguid: &str) -> Option<String> {
    let d = fguid.split("_d").nth(1)?.get(..8)?;
    let m = fguid.split("_m").nth(1)?.get(..6)?;
    let stamp = format!("{d}{m}");
    (stamp.len() == 14 && stamp.bytes().all(|b| b.is_ascii_digit())).then_some(stamp)
}

/// The day (`YYYYMMDD`) whose file a line appended now belongs in.
#[must_use]
pub fn day_of(fguid: &str) -> String {
    timestamp_of(fguid)[..8].to_string()
}

// ---------------------------------------------------------------------------------------------
// The files
// ---------------------------------------------------------------------------------------------

/// Bring the daily files in line with the index rows, appending only what is missing.
///
/// A `full` sync checks every day's file; otherwise only days that gained rows since the last
/// sync are looked at. A full sync also clears a stale `bzdone` alert and re-checks the
/// never-shrink rule against what was published. Run one when a pass starts: it repairs a crash
/// between a commit and the file append.
///
/// # Errors
/// On an I/O or index error, or when a file disagrees with the index (not a prefix of it), which
/// is also raised as the `bzdone` health condition.
pub fn sync_files(ix: &Index, dir: &Path, full: bool) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let head = ix.done_max_seq()?;
    let days = if full {
        // Days on disk too: an index restored from an older snapshot may not know a whole day
        // the log already holds, and must read it back rather than ignore it.
        let mut days: std::collections::BTreeSet<String> =
            ix.done_days_after(0)?.into_iter().collect();
        for entry in std::fs::read_dir(dir)? {
            let name = entry?.file_name();
            let Some(day) = name
                .to_str()
                .and_then(|n| n.strip_prefix("bz_done_"))
                .and_then(|n| n.strip_suffix("_0.dat"))
            else {
                continue;
            };
            if day.len() == 8 && day.bytes().all(|b| b.is_ascii_digit()) {
                days.insert(day.to_string());
            }
        }
        days.into_iter().collect()
    } else {
        ix.done_days_after(ix.done_synced_seq()?)?
    };
    for day in days {
        if let Err(e) = sync_day(ix, dir, &day) {
            ix.set_done_alert("sync", Some(&e.to_string()))?;
            return Err(e);
        }
    }
    ix.set_done_synced_seq(head)?;
    if full {
        ix.set_done_alert("sync", None)?;
        check_not_shrunk(ix, dir)?;
    }
    Ok(())
}

/// The state of one day's file as the index last saw it.
struct DayState {
    bytes: u64,
    lines: u64,
    last_seq: i64,
}

fn sync_day(ix: &Index, dir: &Path, day: &str) -> Result<()> {
    let path = day_file(dir, day);
    let state = ix.done_file_state(day)?;
    let len = match std::fs::metadata(&path) {
        Ok(m) => Some(m.len()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let (mut lines, mut seq) = match (&state, len) {
        // The file is exactly what the index last wrote: append the rows after it.
        (Some(s), Some(len)) if len == s.bytes => (s.lines, s.last_seq),
        (None, None) => (0, 0),
        // Anything else (a crash mid-append, a restored index, a file that was cut or removed):
        // compare the file with the rows.
        _ => reconcile(ix, &path, day)?,
    };
    let rows = ix.done_rows_after(day, seq)?;
    if !rows.is_empty() {
        let mut text = String::new();
        for (s, line) in &rows {
            text.push_str(line);
            text.push('\n');
            seq = seq.max(*s);
        }
        append(&path, text.as_bytes())?;
        lines += rows.len() as u64;
    }
    let bytes = std::fs::metadata(&path)?.len();
    ix.set_done_file_state(day, bytes, lines, seq)
}

fn append(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    f.write_all(bytes)?;
    f.sync_data()?;
    Ok(())
}

/// The complete lines of a file (up to and including its last newline) and the incomplete tail.
fn split_complete(bytes: &[u8]) -> (&[u8], &[u8]) {
    let end = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    bytes.split_at(end)
}

/// Compare a day's file with its rows. Returns how many lines the file holds in step with the
/// index and the last row seq it covers.
///
/// - The file's lines must be a prefix of the rows, line by line, or the log has diverged.
/// - Lines the file has beyond the rows (the index was restored from an older snapshot) are
///   adopted into the index: the log is never cut to fit.
/// - A half-written last line is completed from the row it belongs to.
fn reconcile(ix: &Index, path: &Path, day: &str) -> Result<(u64, i64)> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.into()),
    };
    let (complete, tail) = split_complete(&bytes);
    let text = std::str::from_utf8(complete)
        .map_err(|_| Error::BzDone(format!("{} is not UTF-8", path.display())))?;
    let rows = ix.done_rows_after(day, 0)?;
    let diverged = |n: usize| {
        Error::BzDone(format!(
            "{} differs from the index at line {}; not touching it",
            path.display(),
            n + 1
        ))
    };
    let mut file = text.split_terminator('\n');
    let mut matched = 0usize;
    let mut seq = 0i64;
    let mut adopt: Vec<&str> = Vec::new();
    for line in file.by_ref() {
        match rows.get(matched + adopt.len()) {
            Some((s, row)) if adopt.is_empty() => {
                if row != line {
                    return Err(diverged(matched));
                }
                seq = *s;
                matched += 1;
            }
            _ => adopt.push(line),
        }
    }
    let mut next_row = matched;
    if !tail.is_empty() {
        // The tail is a line the crash cut short. It must be the start of the next row.
        let rest = match rows.get(next_row) {
            Some((s, row)) if adopt.is_empty() && row.as_bytes().starts_with(tail) => {
                seq = *s;
                next_row += 1;
                Some(&row.as_bytes()[tail.len()..])
            }
            _ => return Err(diverged(matched + adopt.len())),
        };
        if let Some(rest) = rest {
            let mut done = rest.to_vec();
            done.push(b'\n');
            append(path, &done)?;
        }
    }
    let mut lines = (next_row) as u64;
    if !adopt.is_empty() {
        for line in &adopt {
            ix.append_done_line(day, line)?;
            // A log line names fileIds this index may not know (an older snapshot): claim them,
            // so a path keeps its fileId and no other path is ever given it.
            if let Ok(l) = bzkit::bzdone::Line::parse(line) {
                ix.claim_file_id(&l.path, 0, l.file_id)?;
                if let (bzkit::bzdone::ChunkInfo::Part(i), Some(cf)) = (l.chunk, l.chunk_file_id) {
                    ix.claim_file_id(&l.path, u64::from(i) + 1, cf)?;
                }
            }
        }
        lines += adopt.len() as u64;
        seq = ix.done_max_seq_of_day(day)?;
    }
    Ok((lines, seq))
}

// ---------------------------------------------------------------------------------------------
// Never publish a shorter log
// ---------------------------------------------------------------------------------------------

/// What was last published for one day's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    pub bytes: u64,
    pub sha1: String,
}

fn read_sidecar(dir: &Path) -> BTreeMap<String, Published> {
    #[derive(serde::Deserialize)]
    struct Entry {
        bytes: u64,
        sha1: String,
    }
    #[derive(serde::Deserialize, Default)]
    struct File {
        days: BTreeMap<String, Entry>,
    }
    std::fs::read(dir.join(PUBLISHED_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<File>(&b).ok())
        .map(|f| {
            f.days
                .into_iter()
                .map(|(d, e)| {
                    (
                        d,
                        Published {
                            bytes: e.bytes,
                            sha1: e.sha1,
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn write_sidecar(dir: &Path, days: &BTreeMap<String, Published>) -> Result<()> {
    let value = serde_json::json!({
        "v": 1,
        "days": days.iter().map(|(d, p)| (d.clone(), serde_json::json!({"bytes": p.bytes, "sha1": p.sha1}))).collect::<serde_json::Map<_, _>>(),
    });
    let tmp = dir.join(format!("{PUBLISHED_FILE}.tmp"));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec_pretty(&value)?)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, dir.join(PUBLISHED_FILE))?;
    Ok(())
}

/// The longest published record per day, from the index and the sidecar. Either may be missing:
/// the index after a restore from an older snapshot, the sidecar if someone deleted it.
fn published_all(ix: &Index, dir: &Path) -> Result<BTreeMap<String, Published>> {
    let mut all = read_sidecar(dir);
    for (day, bytes, sha1) in ix.done_published_all()? {
        let theirs = Published { bytes, sha1 };
        match all.get(&day) {
            Some(mine) if mine.bytes >= theirs.bytes => {}
            _ => {
                all.insert(day, theirs);
            }
        }
    }
    Ok(all)
}

/// The log as it stands: the complete lines of each day's file.
///
/// # Errors
/// On an I/O error other than a missing file.
pub fn read_day(dir: &Path, day: &str) -> Result<Vec<u8>> {
    match std::fs::read(day_file(dir, day)) {
        Ok(b) => Ok(split_complete(&b).0.to_vec()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

fn sha1_hex(bytes: &[u8]) -> String {
    Sha1::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Refuse to publish a log shorter than, or not starting with, the last published one.
///
/// Backblaze safety-freezes a backup whose log shrinks (spec §4), so this runs before any upload
/// and fails closed. A failure is also recorded as the `bzdone` health condition; success clears
/// it.
///
/// # Errors
/// [`Error::BzDone`] naming the day when a file is shorter than what was published, or its first
/// published bytes differ.
pub fn check_not_shrunk(ix: &Index, dir: &Path) -> Result<()> {
    let result = (|| {
        for (day, p) in published_all(ix, dir)? {
            let local = read_day(dir, &day)?;
            if (local.len() as u64) < p.bytes {
                return Err(Error::BzDone(format!(
                    "the log for {day} has {} bytes, but {} were already published: refusing to \
                     publish a shorter log (Backblaze would freeze this backup)",
                    local.len(),
                    p.bytes
                )));
            }
            let head = &local[..usize::try_from(p.bytes).unwrap_or(usize::MAX)];
            if sha1_hex(head) != p.sha1 {
                return Err(Error::BzDone(format!(
                    "the log for {day} no longer starts with what was published: refusing to \
                     publish a rewritten log"
                )));
            }
        }
        Ok(())
    })();
    ix.set_done_alert(
        "publish",
        result.as_ref().err().map(ToString::to_string).as_deref(),
    )?;
    result
}

/// Remember that `bytes` of `day`'s log were published, in the index and in the sidecar. Called
/// after a verified upload; nothing calls it yet because the upload is gated.
///
/// # Errors
/// On an I/O or index error.
pub fn record_published(ix: &Index, dir: &Path, day: &str, content: &[u8]) -> Result<()> {
    let p = Published {
        bytes: content.len() as u64,
        sha1: sha1_hex(content),
    };
    let mut all = read_sidecar(dir);
    all.insert(day.to_string(), p.clone());
    std::fs::create_dir_all(dir)?;
    write_sidecar(dir, &all)?;
    ix.set_done_published(day, p.bytes, &p.sha1)
}

/// The days that have a log, sorted.
///
/// # Errors
/// On an index error.
pub fn days(ix: &Index) -> Result<Vec<String>> {
    ix.done_days_after(0)
}

// ---------------------------------------------------------------------------------------------
// The gated upload
// ---------------------------------------------------------------------------------------------

/// The name the official client gives the uploaded combined file: `bz_comb_YYYYMMDD_1.bzcf`
/// (capture-log §6, `dstfilename` of `upload_bzcomb`).
#[must_use]
pub fn bz_comb_file_name(day: &str) -> String {
    format!("bz_comb_{day}_1.bzcf")
}

/// Upload `day`'s log the way the official client does (`upload_bzcomb`).
///
/// **Not implemented: the format is unverified.** What a capture shows is the container's
/// start (`bzcf_vr1`, the 24-hex hguid, the date, `bzx<7 digits>`, `bzy<7 digits>`, `sbsbsbsb`,
/// then a `bzff32` chunk) and the multipart fields (`bzdata`, `dstfilename`). What no source
/// gives is what `bzx` and `bzy` count, what the stripped metadata section holds, or its
/// encoding. Guessing would write something Backblaze's readers might misparse or reject for
/// the whole backup, so this checks the never-shrink rule and stops.
///
/// The capture needed is in docs/approach/protocol-parity.md.
///
/// # Errors
/// [`Error::BzDone`] when the never-shrink rule fails, otherwise always
/// [`Error::BzCombUnverified`].
pub fn upload_bz_comb(ix: &Index, dir: &Path, _day: &str) -> Result<()> {
    sync_files(ix, dir, true)?;
    check_not_shrunk(ix, dir)?;
    Err(Error::BzCombUnverified)
}

// ---------------------------------------------------------------------------------------------
// The index side: rows, staging, file state, published length, alerts
// ---------------------------------------------------------------------------------------------

impl Index {
    /// Append lines to the log. A line that cannot be written (a path with a tab or newline would
    /// not parse back) is not appended and is counted, which raises the `bzdone` health
    /// condition. Call it inside the transaction that marks the file uploaded.
    ///
    /// # Errors
    /// On a database error.
    pub fn log_done(&self, day: &str, lines: &[Line]) -> Result<()> {
        for line in lines {
            match line.encode() {
                Ok(text) => {
                    self.append_done_line(day, &text)?;
                    if matches!(line.action, Action::Added | Action::Deduplicated) {
                        self.conn
                            .execute("DELETE FROM done_deleted WHERE path = ?1", [&line.path])?;
                    }
                }
                Err(_) => {
                    let n: i64 = self
                        .done_meta("unlogged")?
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    self.set_done_meta("unlogged", Some(&(n + 1).to_string()))?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn append_done_line(&self, day: &str, text: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO done_log(day, line) VALUES (?1, ?2)",
            rusqlite::params![day, text],
        )?;
        Ok(())
    }

    /// Hold a large file's part line until the whole file is uploaded. A part is logged only
    /// with its file's other parts and the `!` record, so a file abandoned half-way leaves no
    /// part lines behind (spec §4: chunks of an abandoned file are never recorded; ASSUMED to
    /// mean the log has no line for them).
    ///
    /// # Errors
    /// On a database error.
    pub fn stage_done_part(&self, version_key: &[u8], part: u32, line: &Line) -> Result<()> {
        let Ok(text) = line.encode() else {
            return Ok(());
        };
        self.conn.execute(
            "INSERT OR REPLACE INTO done_parts(path, version_key, chunk_index, line)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![line.path, version_key, part, text],
        )?;
        Ok(())
    }

    /// Move a file's held part lines into the log, in the order the parts finished (CONFIRMED,
    /// capture: finish order, not part order). They go into the day of the first part's line,
    /// the log that was current when the file was prepared (CONFIRMED: a file started at 23:44
    /// has its parts and its `!` in the earlier day's log, though it finished after midnight).
    /// Returns that day, or `None` when nothing was held.
    ///
    /// # Errors
    /// On a database error.
    pub fn release_done_parts(&self, path: &str, version_key: &[u8]) -> Result<Option<String>> {
        let lines: Vec<String> = self
            .conn
            .prepare_cached(
                "SELECT line FROM done_parts WHERE path = ?1 AND version_key = ?2
                 ORDER BY rowid",
            )?
            .query_map(rusqlite::params![path, version_key], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let day = lines
            .first()
            .and_then(|l| l.split('\t').nth(3))
            .and_then(|t| t.get(..8))
            .map(str::to_string);
        if let Some(day) = &day {
            for line in &lines {
                self.append_done_line(day, line)?;
            }
        }
        self.conn.execute(
            "DELETE FROM done_parts WHERE path = ?1 AND version_key = ?2",
            rusqlite::params![path, version_key],
        )?;
        Ok(day)
    }

    /// Drop held part lines: of one path, or all of them. An upload plan does not call this: it
    /// keeps the lines of unfinished versions it resumes and drops the rest
    /// ([`Index::discard_orphan_done_parts`]).
    ///
    /// # Errors
    /// On a database error.
    pub fn discard_done_parts(&self, path: Option<&str>) -> Result<()> {
        match path {
            Some(p) => self
                .conn
                .execute("DELETE FROM done_parts WHERE path = ?1", [p])?,
            None => self.conn.execute("DELETE FROM done_parts", [])?,
        };
        Ok(())
    }

    /// Log a new modification time on a file whose bytes did not change: a `=` line with flags
    /// `dp-` (CONFIRMED, capture), the path's own fileId and the fguid of its latest upload,
    /// the new time, the SHA-1 and size unchanged. Nothing is uploaded. Returns whether a line
    /// was written: not for a version in the older Glaze payload, a large file (no whole-file
    /// hash line to point at) or a path with no recorded upload.
    ///
    /// # Errors
    /// On a database error.
    pub fn log_touched(
        &self,
        path: &str,
        stat: &crate::index::Stat,
        timestamp: &str,
    ) -> Result<bool> {
        let chunks = self.latest_version(path)?;
        let Some(row) = self.get(path)? else {
            return Ok(false);
        };
        let file_id: Option<i64> = self
            .conn
            .query_row(
                "SELECT file_id FROM file_ids WHERE path = ?1 AND part = 0",
                [path],
                |r| r.get(0),
            )
            .optional()?;
        let (Some(file_id), Some(sha1)) = (file_id, row.sha1.as_deref()) else {
            return Ok(false);
        };
        let Ok(sha1) = <[u8; 20]>::try_from(sha1) else {
            return Ok(false);
        };
        // The fguid of the earlier upload: from the chunk Glaze wrote, or, for a path taken over
        // from the official client (`inherit` keeps no chunk rows), from the log line that
        // uploaded it (the official client does the same: it names the old line's fguid).
        let target = match chunks.first() {
            Some(chunk)
                if chunks.len() == 1
                    && chunk.sealed_key.len() == crate::index::NATIVE_VERSION_TAG_SIZE
                    && !chunk.batch_fguid.is_empty() =>
            {
                file_fguid(&chunk.batch_fguid, chunk.file_id, &chunk.stamp)
            }
            Some(_) => return Ok(false),
            None => match self.logged_whole_fguid(path, file_id, &sha1)? {
                Some(t) => t,
                None => return Ok(false),
            },
        };
        let facts = FileFacts {
            path,
            #[allow(clippy::cast_sign_loss)]
            file_id: file_id as u64,
            size: stat.size,
            create_ms: None,
            #[allow(clippy::cast_sign_loss)]
            mod_ms: (stat.mtime_ns / 1_000_000).max(0) as u64,
        };
        let line = deduplicated(&facts, sha1, &target, timestamp, true);
        self.log_done(&timestamp[..8], std::slice::from_ref(&line))?;
        Ok(true)
    }

    /// The fguid of the log line that last stored `path` whole (`+` or `=`, `k0_n00000`, the
    /// same fileId and plaintext SHA-1), if there is one. Used for a path whose chunk rows Glaze
    /// does not have.
    fn logged_whole_fguid(
        &self,
        path: &str,
        file_id: i64,
        sha1: &[u8; 20],
    ) -> Result<Option<String>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT line FROM done_log WHERE substr(line, -length(?1) - 1) = char(9) || ?1 \
             ORDER BY rowid DESC",
        )?;
        let mut rows = stmt.query([path])?;
        let want_sha = hex::encode(sha1);
        while let Some(r) = rows.next()? {
            let line: String = r.get(0)?;
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() == 14
                && matches!(f[1], "+" | "=")
                && f[7] == "k0_n00000"
                && f[8] == want_sha
                && i64::from_str_radix(f[6], 16).ok() == Some(file_id)
            {
                return Ok(Some(f[4].to_string()));
            }
        }
        Ok(None)
    }

    /// The official client's "check for deleted files": at most once per 24 hours
    /// ([`DELETION_CHECK_SECS`]), write a `-` line for every file that is gone, all at the time of
    /// the check. Returns how many lines were written (0 when the check is not due).
    ///
    /// CONFIRMED (10.0.4.1081 capture): every pass asks, and skips while the stamp
    /// (`bzlastcheckfordeletedfiles.dat`, Unix ms) is under a day old; the stamp's first value is
    /// the first pass. Deletions seen in between (8 hours, no line); forcing the stamp 25 hours
    /// back made the next pass write seven `-` lines at once, into the current day's file, in no
    /// particular order, and rewrite the stamp. A deleted file whose bytes are still under
    /// another path still gets its line. Other skip conditions the client has (one young log
    /// file, no volume list) are not copied.
    ///
    /// The index keeps the tombstone from the scan that saw the file gone, so it stays listed and
    /// restorable before and after its line; a file that comes back before the check never
    /// gets one.
    ///
    /// # Errors
    /// On a database error.
    pub fn log_due_deletions(&self, now: i64) -> Result<usize> {
        let last: Option<i64> = self
            .done_meta("deletion_check_ms")?
            .and_then(|v| v.parse().ok());
        let now_ms = now.saturating_mul(1000);
        if last.is_some_and(|l| now_ms.saturating_sub(l) < DELETION_CHECK_SECS * 1000) {
            return Ok(0);
        }
        let due: Vec<String> = self
            .conn
            .prepare_cached(
                "SELECT path FROM files WHERE deleted_at IS NOT NULL ORDER BY deleted_at, path",
            )?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let stamp = chrono::DateTime::from_timestamp(now, 0)
            .unwrap_or_default()
            .format("%Y%m%d%H%M%S")
            .to_string();
        let tx = self.begin()?;
        let mut written = 0;
        for path in &due {
            written += usize::from(self.log_deleted(path, &stamp)?);
        }
        self.set_done_meta("deletion_check_ms", Some(&now_ms.to_string()))?;
        tx.commit()?;
        Ok(written)
    }

    /// Make the next [`Index::log_due_deletions`] run its check: forget when the last one ran.
    /// What the capture did by rewriting the stamp file 25 hours back.
    ///
    /// # Errors
    /// On a database error.
    pub fn force_deletion_check(&self) -> Result<()> {
        self.set_done_meta("deletion_check_ms", None)
    }

    /// The hguid and cluster (`c<NNN>`) the log's own lines carry, for the fguid of a `-` line:
    /// read from the latest `+` or `=` line. `None` while the log has none.
    fn log_identity(&self) -> Result<Option<(String, String)>> {
        let line: Option<String> = self
            .conn
            .query_row(
                "SELECT line FROM done_log WHERE line LIKE '5' || char(9) || '+' || char(9) || '%'
                   OR line LIKE '5' || char(9) || '=' || char(9) || '%'
                 ORDER BY seq DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let Some(line) = line else { return Ok(None) };
        let fguid = line.split('\t').nth(4).unwrap_or_default();
        Ok(match (fguid.get(3..27), fguid.split("_c").nth(1)) {
            (Some(h), Some(rest)) if fguid.starts_with("4_h") => Some((
                h.to_string(),
                rest.split('_').next().unwrap_or_default().to_string(),
            )),
            _ => None,
        })
    }

    /// Log that `path` was deleted locally (a `-` line), once per upload. Returns whether a line
    /// was written: nothing is written for a path that was never uploaded, or already logged as
    /// deleted since its last upload, or while the log has no line to take the hguid from.
    ///
    /// [`Index::log_due_deletions`] calls it for tombstoned files.
    ///
    /// # Errors
    /// On a database error.
    pub fn log_deleted(&self, path: &str, timestamp: &str) -> Result<bool> {
        let file_id: Option<i64> = self
            .conn
            .query_row(
                "SELECT file_id FROM file_ids WHERE path = ?1 AND part = 0",
                [path],
                |r| r.get(0),
            )
            .optional()?;
        let uploaded: bool = self
            .conn
            .prepare_cached("SELECT 1 FROM file_versions WHERE path = ?1")?
            .exists([path])?;
        let (Some(file_id), true) = (file_id, uploaded) else {
            return Ok(false);
        };
        let already: bool = self
            .conn
            .prepare_cached("SELECT 1 FROM done_deleted WHERE path = ?1")?
            .exists([path])?;
        if already {
            return Ok(false);
        }
        let Some((hguid, cluster)) = self.log_identity()? else {
            return Ok(false);
        };
        #[allow(clippy::cast_sign_loss)]
        let line = deleted(path, file_id as u64, timestamp, &hguid, &cluster);
        let day = timestamp[..8].to_string();
        self.log_done(&day, std::slice::from_ref(&line))?;
        self.conn.execute(
            "INSERT OR IGNORE INTO done_deleted(path) VALUES (?1)",
            [path],
        )?;
        Ok(true)
    }

    /// Every log line in order, `(day, line)`.
    ///
    /// # Errors
    /// On a database error.
    pub fn done_lines(&self) -> Result<Vec<(String, String)>> {
        Ok(self
            .conn
            .prepare_cached("SELECT day, line FROM done_log ORDER BY seq")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn done_rows_after(&self, day: &str, seq: i64) -> Result<Vec<(i64, String)>> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT seq, line FROM done_log WHERE day = ?1 AND seq > ?2 ORDER BY seq",
            )?
            .query_map(rusqlite::params![day, seq], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn done_days_after(&self, seq: i64) -> Result<Vec<String>> {
        Ok(self
            .conn
            .prepare_cached("SELECT DISTINCT day FROM done_log WHERE seq > ?1 ORDER BY day")?
            .query_map([seq], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn done_max_seq(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT COALESCE(MAX(seq), 0) FROM done_log", [], |r| {
                r.get(0)
            })?)
    }

    fn done_max_seq_of_day(&self, day: &str) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM done_log WHERE day = ?1",
            [day],
            |r| r.get(0),
        )?)
    }

    fn done_synced_seq(&self) -> Result<i64> {
        Ok(self
            .done_meta("synced_seq")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0))
    }

    fn set_done_synced_seq(&self, seq: i64) -> Result<()> {
        self.set_done_meta("synced_seq", Some(&seq.to_string()))
    }

    fn done_file_state(&self, day: &str) -> Result<Option<DayState>> {
        Ok(self
            .conn
            .query_row(
                "SELECT bytes, lines, last_seq FROM done_files WHERE day = ?1",
                [day],
                |r| {
                    #[allow(clippy::cast_sign_loss)]
                    Ok(DayState {
                        bytes: r.get::<_, i64>(0)? as u64,
                        lines: r.get::<_, i64>(1)? as u64,
                        last_seq: r.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    #[allow(clippy::cast_possible_wrap)]
    fn set_done_file_state(&self, day: &str, bytes: u64, lines: u64, seq: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO done_files(day, bytes, lines, last_seq) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(day) DO UPDATE SET bytes = ?2, lines = ?3, last_seq = ?4",
            rusqlite::params![day, bytes as i64, lines as i64, seq],
        )?;
        Ok(())
    }

    fn done_published_all(&self) -> Result<Vec<(String, u64, String)>> {
        Ok(self
            .conn
            .prepare_cached("SELECT day, bytes, sha1 FROM done_published")?
            .query_map([], |r| {
                #[allow(clippy::cast_sign_loss)]
                Ok((r.get(0)?, r.get::<_, i64>(1)? as u64, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    #[allow(clippy::cast_possible_wrap)]
    fn set_done_published(&self, day: &str, bytes: u64, sha1: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO done_published(day, bytes, sha1) VALUES (?1, ?2, ?3)
             ON CONFLICT(day) DO UPDATE SET bytes = ?2, sha1 = ?3",
            rusqlite::params![day, bytes as i64, sha1],
        )?;
        Ok(())
    }

    /// Close an `inherit` import: record each imported day's file state (its bytes and line
    /// count, with the rows already inserted through [`Index::append_done_line`]) and mark every
    /// row as already written to the files, so the first sync appends only what comes after.
    pub(crate) fn finish_official_import(&self, days: &[(String, u64, u64)]) -> Result<()> {
        for (day, bytes, lines) in days {
            let seq = self.done_max_seq_of_day(day)?;
            self.set_done_file_state(day, *bytes, *lines, seq)?;
        }
        self.set_done_synced_seq(self.done_max_seq()?)
    }

    fn done_meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT v FROM done_meta WHERE k = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    fn set_done_meta(&self, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => self.conn.execute(
                "INSERT INTO done_meta(k, v) VALUES (?1, ?2)
                 ON CONFLICT(k) DO UPDATE SET v = ?2",
                [key, v],
            )?,
            None => self
                .conn
                .execute("DELETE FROM done_meta WHERE k = ?1", [key])?,
        };
        Ok(())
    }

    fn set_done_alert(&self, which: &str, text: Option<&str>) -> Result<()> {
        self.set_done_meta(&format!("alert_{which}"), text)
    }

    /// What is wrong with the `bz_done` log, if anything: the `bzdone` health condition. A file
    /// that disagrees with the index, a log that would shrink, or files that could not be logged.
    ///
    /// # Errors
    /// On a database error.
    pub fn done_alert(&self) -> Result<Option<String>> {
        let mut parts = Vec::new();
        for which in ["sync", "publish"] {
            if let Some(t) = self.done_meta(&format!("alert_{which}"))? {
                parts.push(t);
            }
        }
        if let Some(n) = self.done_meta("unlogged")?.filter(|n| n != "0") {
            parts.push(format!(
                "{n} file(s) are backed up but not in the bz_done log: the path holds a tab or newline"
            ));
        }
        Ok((!parts.is_empty()).then(|| parts.join("; ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stamp_and_day_come_from_the_fguid() {
        let fguid =
            "4_hbbbbbbbbbbbbbbbbbbbbbbbb_f0000000000000000_d20261207_m225836_c000_v0001418_t0012";
        assert_eq!(timestamp_of(fguid), "20261207225836");
        assert_eq!(day_of(fguid), "20261207");
        // Not an fguid: the clock.
        assert_eq!(timestamp_of("fg").len(), 14);
    }

    #[test]
    fn the_comb_file_name_follows_the_capture() {
        assert_eq!(bz_comb_file_name("20261207"), "bz_comb_20261207_1.bzcf");
    }
}

#[cfg(test)]
mod fguid_tests {
    use super::file_fguid;

    #[test]
    fn a_line_fguid_carries_the_file_id_and_upload_time() {
        let batch =
            "4_h0123456789abcdef01234567_f0000000000000000_d20261207_m225836_c000_v0001418_t0012";
        assert_eq!(
            file_fguid(batch, 0x13, "20261208093000"),
            "4_h0123456789abcdef01234567_f0000000000000013_d20261208_m093000_c000_v0001418_t0012"
        );
        // A bad stamp keeps the batch's date and time; a bad fguid comes back unchanged.
        assert_eq!(
            file_fguid(batch, 0x13, ""),
            "4_h0123456789abcdef01234567_f0000000000000013_d20261207_m225836_c000_v0001418_t0012"
        );
        assert_eq!(file_fguid("nope", 1, "20261208093000"), "nope");
    }
}
