//! `bzclient inherit` (stage 2): take over the official client's backup.
//!
//! Glaze becomes the same Backblaze computer: the same hguid, cluster and host public key, the
//! official `bz_done` logs kept byte for byte and continued, the fileId counter continued, and an
//! index that already knows every file the log says is uploaded, so the next backup sends only
//! what is new or changed.
//!
//! What is read and what it means is in `state.rs` and docs/protocol/spec.md. What is decided:
//!
//! * **Nothing is signed in or sent.** The official client holds no private key and no session
//!   token Glaze could reuse; `sync_host_info` proves the host with the public key alone, so the
//!   public key (`userPub.pem`) is all the identity needs. The first backup mints a write token.
//! * **The official folder is only read.** Logs are copied, never moved, and every copy is
//!   compared with a hash taken before it.
//! * **Refuse rather than guess.** Two sources that disagree, a log from another hguid, a log
//!   split in several files, a half-written last line, a running official client: all refuse,
//!   with every reason listed, before anything is written. `lenient` overrides only the id
//!   conflicts and the other-OS paths (see [`ApplyRequest::lenient`]).
//! * **State Glaze cannot use is not dropped from the log, only from the index.** The log is
//!   copied whole. A file whose line Glaze cannot read, whose last state is deleted, expired or
//!   half-uploaded, or whose newest version is gone from the disk is not marked uploaded, so it
//!   is uploaded again when it is found; it keeps its old fileId. Nothing that was uploaded is
//!   forgotten: ids stay claimed and the counter stays above all of them.
//! * **Atomic enough.** The new backup is complete only when its identity file exists, and that
//!   is written last. A failure removes what this run created; an interrupted run leaves a
//!   marker that the next run clears.

use super::compare::{path_style, PathStyle};
use super::fold::{Folded, Ingest, PathKind, PathState, Version};
use super::state;
use super::{locate, DayFile, InheritError};
use crate::error::Error;
use crate::index::{Index, Stat};
use crate::profile::{self, Profile, Store, FILE_ID_SAFETY_GAP};
use bzkit::live_client::{LiveEndpoints, LiveIdentity};
use rsa::pkcs8::DecodePublicKey;
use rsa::RsaPublicKey;
use serde::Serialize;
use sha1::{Digest, Sha1};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const APPLY_REPORT_KIND: &str = "inherit";
pub const APPLY_REPORT_VERSION: u32 = 1;

/// The process names of the official client (without `.exe`), matched whole and case-insensitively.
/// Windows names are CONFIRMED; the macOS ones are the same programs and ASSUMED to be named
/// alike. `bzclient` is not in the list.
pub const OFFICIAL_PROCESSES: &[&str] = &[
    "bzserv",
    "bztransmit",
    "bztransmit64",
    "bzfilelist",
    "bzbui",
    "bzbuitray",
    "bzbmenu",
    "bzdownloader",
    "bzrestore",
    "bzfclean",
    "bzdoinstall",
    "bzcli",
];

const MAX_LINE: usize = super::fold::MAX_LINE;

#[derive(Debug)]
pub enum ApplyError {
    /// Nothing was written: every reason the state or the machine can't be taken over.
    Refused(Vec<String>),
    /// Something went wrong while reading or writing; what this run created was removed.
    Failed(String),
}

impl std::fmt::Display for ApplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApplyError::Refused(r) => {
                write!(f, "inherit refused ({} reason(s)):", r.len())?;
                for line in r {
                    write!(f, "\n  - {line}")?;
                }
                Ok(())
            }
            ApplyError::Failed(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for ApplyError {}

impl From<Error> for ApplyError {
    fn from(e: Error) -> Self {
        ApplyError::Failed(e.to_string())
    }
}
impl From<std::io::Error> for ApplyError {
    fn from(e: std::io::Error) -> Self {
        ApplyError::Failed(e.to_string())
    }
}
impl From<rusqlite::Error> for ApplyError {
    fn from(e: rusqlite::Error) -> Self {
        ApplyError::Failed(e.to_string())
    }
}
impl From<InheritError> for ApplyError {
    fn from(e: InheritError) -> Self {
        ApplyError::Failed(e.to_string())
    }
}

/// What to inherit and where to put it.
pub struct ApplyRequest<'a> {
    /// Glaze's data directory (the `--data` root); the backup goes to `profiles/<profile>`.
    pub data_root: &'a Path,
    pub profile: &'a str,
    /// The official `bzdata` folder (a copy works).
    pub bzdata: &'a Path,
    /// Where `userPub.pem` and `bzinstall.xml` are, if not found next to `bzdata`.
    pub install_dir: Option<&'a Path>,
    /// A host public key file, instead of the install's `userPub.pem`.
    pub public_key: Option<&'a Path>,
    /// `production`, or a server URL (a loopback emulator in tests) that speaks the official
    /// protocol. A URL gets the Backblaze envelope too: inherit is always `backblaze`.
    pub server: &'a str,
    /// Go on past id conflicts (the older claim wins, the later one is dropped and that path gets
    /// a fresh id) and past paths in the other OS's style (not imported).
    pub lenient: bool,
    /// Skip the check that the official client is not running. Only for a copy taken from a
    /// machine where it is stopped for good.
    pub skip_running_check: bool,
    /// Lists the running official processes (names), or says why it can't.
    pub processes: &'a dyn Fn() -> Result<Vec<String>, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DayImported {
    pub name: String,
    pub day: String,
    pub bytes: u64,
    pub lines: u64,
    pub sha1: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct FilesImported {
    /// Paths whose newest logged version is a complete upload (live, or only `=` references).
    pub uploaded_in_log: u64,
    /// Of those: on this disk with the logged size and modification time. Marked uploaded as is.
    pub unchanged_on_disk: u64,
    /// On this disk with another size or time. Marked uploaded; the next scan hashes small files
    /// and uploads those that really changed, and uploads a changed large file.
    pub changed_on_disk: u64,
    /// Not on this disk (deleted since, another drive, not mounted).
    pub missing_on_disk: u64,
    /// Paths in the other OS's style or not absolute: not imported (their ids stay claimed).
    pub other_os: u64,
    /// Not imported because the log's last word is not a complete upload.
    pub deleted_in_log: u64,
    pub expired_in_log: u64,
    pub unfinished_in_log: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct IdsImported {
    pub claimed: u64,
    pub from_bzfileids: u64,
    pub bzfileids_present: bool,
    pub last_assigned_file: Option<u64>,
    /// The first id Glaze hands out next.
    pub next_file_id: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApplyReport {
    pub v: u32,
    pub kind: &'static str,
    pub profile: String,
    pub profile_dir: String,
    pub hguid: String,
    pub cluster: String,
    pub server: String,
    pub days: Vec<DayImported>,
    pub log_lines: u64,
    /// `#` marker lines (the client's own filler): kept in the log, not state.
    pub marker_lines: u64,
    /// Lines in the log Glaze can't read (kept in the log, not in the index).
    pub unreadable_lines: u64,
    pub files: FilesImported,
    pub ids: IdsImported,
    pub warnings: Vec<String>,
}

impl ApplyReport {
    /// The human summary, with what to do next.
    #[must_use]
    pub fn summary(&self) -> String {
        use std::fmt::Write as _;
        let mut s = String::new();
        let f = &self.files;
        let _ = writeln!(
            s,
            "Inherited the official backup into profile {:?} ({}).",
            self.profile, self.profile_dir
        );
        let _ = writeln!(
            s,
            "  computer     hguid {}, cluster {}, destination {}",
            self.hguid, self.cluster, self.server
        );
        let _ = writeln!(
            s,
            "  log          {} day file(s), {} line(s) kept byte for byte ({} marker, {} unreadable)",
            self.days.len(),
            self.log_lines,
            self.marker_lines,
            self.unreadable_lines
        );
        let _ = writeln!(
            s,
            "  files        {} uploaded in the log: {} unchanged, {} changed, {} missing on this disk, {} not imported (other OS)",
            f.uploaded_in_log, f.unchanged_on_disk, f.changed_on_disk, f.missing_on_disk, f.other_os
        );
        let _ = writeln!(
            s,
            "  not imported {} deleted, {} expired, {} unfinished: uploaded again if found",
            f.deleted_in_log, f.expired_in_log, f.unfinished_in_log
        );
        let _ = writeln!(
            s,
            "  fileIds      {} claimed; next new file gets {:016x}",
            self.ids.claimed, self.ids.next_file_id
        );
        for w in &self.warnings {
            let _ = writeln!(s, "  note         {w}");
        }
        let _ = writeln!(s);
        let _ = writeln!(s, "Next:");
        let _ = writeln!(
            s,
            "  1. WARNING: never run two writers on this computer. Keep the official client stopped \
             and disabled; if it runs again, both write one backup, and what that does to your \
             recoverable history is not known."
        );
        let _ = writeln!(
            s,
            "  2. bzclient --profile {} backup <the folders you back up>   (uploads only what is new or changed)",
            self.profile
        );
        let _ = writeln!(
            s,
            "  Glaze cannot publish the combined log (bz_comb) to Backblaze yet, so the web \
             restore will not list files Glaze uploads until it can."
        );
        s
    }
}

// ---------------------------------------------------------------------------------------------
// Is the official client running?
// ---------------------------------------------------------------------------------------------

/// The official client's processes running now, by name (see [`OFFICIAL_PROCESSES`]).
///
/// # Errors
/// When the process list can't be read (the check then can't say "stopped").
pub fn running_official_processes() -> Result<Vec<String>, String> {
    let names = if cfg!(windows) {
        let out = std::process::Command::new("tasklist")
            .args(["/FO", "CSV", "/NH"])
            .output()
            .map_err(|e| format!("tasklist: {e}"))?;
        if !out.status.success() {
            return Err("tasklist failed".into());
        }
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| l.trim().strip_prefix('"'))
            .filter_map(|l| l.split('"').next())
            .map(str::to_string)
            .collect::<Vec<_>>()
    } else {
        let out = std::process::Command::new("ps")
            .args(["-axo", "comm="])
            .output()
            .map_err(|e| format!("ps: {e}"))?;
        if !out.status.success() {
            return Err("ps failed".into());
        }
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .collect::<Vec<_>>()
    };
    Ok(official_in(&names))
}

/// The entries of `names` (process names or paths) that are the official client's programs.
#[must_use]
pub fn official_in(names: &[String]) -> Vec<String> {
    let mut found: Vec<String> = names
        .iter()
        .filter_map(|n| {
            let base = n.rsplit(['/', '\\']).next().unwrap_or(n);
            let stem = base
                .strip_suffix(".exe")
                .or_else(|| base.strip_suffix(".EXE"))
                .unwrap_or(base);
            OFFICIAL_PROCESSES
                .iter()
                .any(|p| p.eq_ignore_ascii_case(stem))
                .then(|| stem.to_ascii_lowercase())
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

// ---------------------------------------------------------------------------------------------
// Reading the log
// ---------------------------------------------------------------------------------------------

struct DayRead {
    file: DayFile,
    bytes: u64,
    sha1: [u8; 20],
    lines: u64,
}

struct LogRead {
    days: Vec<DayRead>,
    folded: Folded,
    markers: u64,
    hguids: BTreeMap<String, u64>,
    clusters: BTreeMap<String, u64>,
}

fn sha1_hex(h: [u8; 20]) -> String {
    hex::encode(h)
}

/// Stream every day file through the fold. Collects problems instead of stopping.
fn read_logs(files: &[DayFile], problems: &mut Vec<String>) -> Result<LogRead, ApplyError> {
    let mut ing = Ingest::new(5);
    let mut days = Vec::new();
    let mut markers = 0u64;
    let mut hguids: BTreeMap<String, u64> = BTreeMap::new();
    let mut clusters: BTreeMap<String, u64> = BTreeMap::new();
    for f in files {
        let idx = ing.add_file(&f.name);
        let file = std::fs::File::open(&f.path)
            .map_err(|e| ApplyError::Failed(format!("{}: {e}", f.path.display())))?;
        let mut r = BufReader::with_capacity(1 << 20, file);
        let mut hasher = Sha1::new();
        let (mut bytes, mut lines, mut bad_utf8) = (0u64, 0u64, 0u64);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let n = (&mut r)
                .take(MAX_LINE as u64 + 1)
                .read_until(b'\n', &mut buf)
                .map_err(|e| ApplyError::Failed(format!("{}: {e}", f.path.display())))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf);
            bytes += n as u64;
            lines += 1;
            if !buf.ends_with(b"\n") {
                problems.push(if buf.len() > MAX_LINE {
                    format!("{}: line {lines} is longer than 64 KiB", f.name)
                } else {
                    format!(
                        "{}: the last line has no newline (a write in progress? the official \
                         client may not have stopped cleanly)",
                        f.name
                    )
                });
                break;
            }
            let raw = &buf[..buf.len() - 1];
            let Ok(text) = std::str::from_utf8(raw) else {
                bad_utf8 += 1;
                continue;
            };
            if text.starts_with("#\t") {
                markers += 1;
                continue;
            }
            let cols: Vec<&str> = text.split('\t').collect();
            if cols.len() >= 5 && cols[0] == "5" {
                let g = cols[4];
                if (g.starts_with("4_h") || g.starts_with("r_h")) && g.len() >= 27 {
                    if let Some(h) = g.get(3..27).filter(|h| state::valid_hguid(h)) {
                        *hguids.entry(h.to_string()).or_default() += 1;
                    }
                    if let Some(c) = g.split("_c").nth(1).and_then(|c| c.get(..3)) {
                        if state::valid_cluster(c) {
                            *clusters.entry(c.to_string()).or_default() += 1;
                        }
                    }
                }
            }
            ing.feed(idx, lines, raw, false, false);
        }
        if bad_utf8 > 0 {
            problems.push(format!(
                "{}: {bad_utf8} line(s) are not valid UTF-8; Glaze can't carry them byte for byte",
                f.name
            ));
        }
        days.push(DayRead {
            file: f.clone(),
            bytes,
            sha1: hasher.finalize().into(),
            lines,
        });
    }
    Ok(LogRead {
        days,
        folded: ing.finish(5),
        markers,
        hguids,
        clusters,
    })
}

// ---------------------------------------------------------------------------------------------
// fileIds
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct IdMap {
    by_slot: HashMap<(String, u64), u64>,
    by_id: HashMap<u64, (String, u64)>,
    /// Claims dropped in lenient mode, and conflicts found.
    conflicts: Vec<String>,
}

impl IdMap {
    /// Add one claim. `false` (and a recorded conflict) when it disagrees with an earlier one.
    fn add(&mut self, path: &str, slot: u64, id: u64, source: &str) -> bool {
        let key = (path.to_string(), slot);
        if let Some(&have) = self.by_slot.get(&key) {
            if have == id {
                return true;
            }
            self.conflicts.push(format!(
                "a path has two fileIds for slot {slot} ({have:016x} and {id:016x} from {source})"
            ));
            return false;
        }
        if let Some((other, other_slot)) = self.by_id.get(&id) {
            if other != path || *other_slot != slot {
                self.conflicts.push(format!(
                    "fileId {id:016x} ({source}) belongs to two paths or slots"
                ));
                return false;
            }
        }
        self.by_slot.insert(key, id);
        self.by_id.insert(id, (path.to_string(), slot));
        true
    }
}

// ---------------------------------------------------------------------------------------------
// The disk
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum OnDisk {
    Unchanged(Stat),
    Changed,
    Missing,
    Unreadable,
}

fn ms_of(m: &std::fs::Metadata) -> Option<u64> {
    let d = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(d.as_millis()).ok()
}

fn on_disk(path: &str, v: &Version) -> OnDisk {
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() => {
            if m.len() == v.size && v.mod_ms.is_some() && ms_of(&m) == v.mod_ms {
                OnDisk::Unchanged(Stat::of(&m))
            } else {
                OnDisk::Changed
            }
        }
        Ok(_) => OnDisk::Changed,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => OnDisk::Missing,
        Err(_) => OnDisk::Unreadable,
    }
}

fn logged_stat(v: &Version) -> Stat {
    Stat {
        size: v.size,
        mtime_ns: v
            .mod_ms
            .and_then(|ms| i64::try_from(ms.saturating_mul(1_000_000)).ok())
            .unwrap_or(0),
        inode: 0,
        ctime_ns: 0,
    }
}

/// A native-length opaque version key, derived from the line's fguid so a re-run is identical.
fn version_tag(fguid: &str) -> Vec<u8> {
    let mut h = Sha1::new();
    h.update(b"glaze-inherit\0");
    h.update(fguid.as_bytes());
    h.finalize()[..16].to_vec()
}

fn effective(st: &PathState) -> Option<&Version> {
    st.reference.as_ref().or(st.current.as_ref())
}

// ---------------------------------------------------------------------------------------------
// The profile
// ---------------------------------------------------------------------------------------------

const PARTIAL_MARKER: &str = "inherit.partial";

enum ProfilePlan {
    Fresh,
    /// A directory a failed run left behind: removed first.
    ReplacePartial,
}

fn dir_is_blank(dir: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return true;
    };
    for e in rd.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        match name.as_ref() {
            "profile.json" => {}
            "keys" => {
                if std::fs::read_dir(e.path()).is_ok_and(|mut k| k.next().is_some()) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

fn check_profile(store: &Store, profile: &str, problems: &mut Vec<String>) -> ProfilePlan {
    let dir = store.profile_dir(profile);
    if !dir.exists() {
        return ProfilePlan::Fresh;
    }
    if dir.join(PARTIAL_MARKER).exists() {
        return ProfilePlan::ReplacePartial;
    }
    if dir.join("live-identity.json").exists() {
        problems.push(format!(
            "backup {profile:?} is already registered; inherit into a new one with --profile <name>"
        ));
    } else if !dir_is_blank(&dir) {
        problems.push(format!(
            "backup {profile:?} already holds local state ({}); inherit into a new one with \
             --profile <name>",
            dir.display()
        ));
    }
    ProfilePlan::Fresh
}

// ---------------------------------------------------------------------------------------------
// The whole thing
// ---------------------------------------------------------------------------------------------

/// Everything read and decided, before anything is written.
struct Plan {
    logs: LogRead,
    hguid: String,
    cluster: String,
    nqhost: String,
    account_id: String,
    ibs_code: Option<String>,
    key_pem: String,
    ids: IdMap,
    last_assigned: Option<u64>,
    next_file_id: u64,
    from_bzfileids: u64,
    bzfileids_present: bool,
    warnings: Vec<String>,
    plan: ProfilePlan,
}

fn too_many(items: &[String]) -> String {
    let mut s = items.iter().take(3).cloned().collect::<Vec<_>>().join("; ");
    if items.len() > 3 {
        s.push_str(&format!("; and {} more", items.len() - 3));
    }
    s
}

#[allow(clippy::too_many_lines)]
fn make_plan(req: &ApplyRequest<'_>, store: &Store) -> Result<Plan, ApplyError> {
    let mut problems: Vec<String> = Vec::new();
    let mut overridable: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    if !profile::valid_name(req.profile) {
        return Err(ApplyError::Refused(vec![format!(
            "invalid backup name {:?}",
            req.profile
        )]));
    }
    // 1. The official client must be stopped.
    if !req.skip_running_check {
        match (req.processes)() {
            Ok(running) if running.is_empty() => {}
            Ok(running) => problems.push(format!(
                "the official Backblaze client is running ({}). Stop it and keep it stopped: \
                 two clients writing one backup would corrupt it. Quit it from its menu, then \
                 disable or uninstall it (Windows: `net stop bzserv`; macOS: quit Backblaze and \
                 turn off its login item, or uninstall it)",
                running.join(", ")
            )),
            Err(e) => problems.push(format!(
                "cannot tell whether the official client is running ({e}); stop it, then pass \
                 --skip-running-check"
            )),
        }
    }
    // 2. The state on disk.
    let located = locate(req.bzdata)?;
    if located.files.is_empty() {
        problems.push(
            "the official client has no bz_done log yet: nothing was uploaded, nothing to inherit"
                .into(),
        );
    }
    if let Some(split) = located.files.iter().find(|f| f.split != 0) {
        problems.push(format!(
            "{} is a split log (only `_0` files have been seen); Glaze would misplace its lines",
            split.name
        ));
    }
    if !located.skipped.is_empty() {
        warnings.push(format!(
            "ignored {} file(s) in bzdatacenter that look like logs but don't match bz_done_YYYYMMDD_N.dat: {}",
            located.skipped.len(),
            too_many(&located.skipped)
        ));
    }
    let candidates = state::install_candidates(req.bzdata, req.install_dir);
    let mut idf = state::read_identity_files(req.bzdata, &candidates);
    // 3. The logs.
    let logs = read_logs(&located.files, &mut problems)?;
    if logs.hguids.len() > 1 {
        problems.push(format!(
            "the log holds lines from {} different hguids; the official client repairs these \
             itself (bzstat_last_fix_invalid_hguid_files), so let it finish, stop it, and retry",
            logs.hguids.len()
        ));
    }
    if logs.hguids.len() == 1 {
        let h = logs.hguids.keys().next().cloned();
        idf.hguid.add("bz_done lines", h);
    }
    if logs.clusters.len() == 1 {
        idf.cluster
            .add("bz_done lines", logs.clusters.keys().next().cloned());
    }
    let hguid = idf.hguid.decide("hguid", state::valid_hguid, &mut problems);
    let cluster = idf
        .cluster
        .decide("cluster number", state::valid_cluster, &mut problems);
    let nqhost = idf.nqhost.clone().unwrap_or_else(|| {
        warnings.push("no host name in the state; using this machine's".into());
        profile::default_host_name()
    });
    if !idf.testimony_found && !idf.bzinstall_found {
        warnings.push(
            "neither bzhost_testimony_x.xml nor bzinstall.xml was found: the hguid comes from the \
             log alone"
                .into(),
        );
    }
    // 4. The host public key.
    let key_candidates: Vec<PathBuf> = {
        let mut c = candidates.clone();
        if let Some(d) = &idf.install_dir {
            c.insert(0, d.clone());
        }
        c
    };
    let key_path = req
        .public_key
        .map(Path::to_path_buf)
        .or_else(|| state::find_in(&key_candidates, "userPub.pem"));
    let mut key_pem = String::new();
    match &key_path {
        None => problems.push(format!(
            "userPub.pem (the host public key) was not found; looked in {}. Pass its folder with \
             --install-dir, or the file with --public-key",
            key_candidates
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )),
        Some(p) => match std::fs::read_to_string(p) {
            Err(e) => problems.push(format!("{}: {e}", p.display())),
            Ok(pem) => match RsaPublicKey::from_public_key_pem(&pem) {
                Ok(_) => key_pem = pem,
                Err(e) => problems.push(format!(
                    "{} is not an RSA public key in SPKI PEM form ({e})",
                    p.display()
                )),
            },
        },
    }
    // 5. fileIds: the official files, then the log.
    let ids_path = req.bzdata.join("bzbackup").join("bzfileids.dat");
    let last_path = req.bzdata.join("bzbackup").join("bzlastassignedfileid.dat");
    let fileids = state::read_bzfileids(&ids_path)
        .map_err(|e| ApplyError::Failed(format!("{}: {e}", ids_path.display())))?;
    let last_assigned = match state::read_last_assigned(&last_path) {
        Ok(v) => v,
        Err(e) => {
            problems.push(e);
            None
        }
    };
    if fileids.unparsed > 0 {
        warnings.push(format!(
            "{} line(s) of bzfileids.dat could not be read; the counter does not depend on them",
            fileids.unparsed
        ));
    }
    if fileids.versions.iter().any(|v| v != "5") {
        warnings.push(format!(
            "bzfileids.dat has part-id lines of format version(s) {:?}; only `5` has been seen",
            fileids.versions
        ));
    }
    let mut ids = IdMap::default();
    for (path, id) in &fileids.plain {
        ids.add(path, 0, *id, "bzfileids.dat");
    }
    for (path, part, id) in &fileids.parts {
        ids.add(path, part + 1, *id, "bzfileids.dat");
    }
    let from_bzfileids = ids.by_slot.len() as u64;
    let folded = &logs.folded;
    let mut max_log_id = folded.max_file_id.unwrap_or(0);
    for (path, st) in &folded.paths {
        if let Some(&id) = st
            .current
            .as_ref()
            .map(|v| &v.file_id)
            .or(st.file_ids.last())
        {
            ids.add(path, 0, id, "bz_done");
        }
        if let Some(parts) = st.current.as_ref().and_then(|v| v.parts.as_ref()) {
            for p in parts {
                if let Some(cf) = p.chunk_file_id {
                    max_log_id = max_log_id.max(cf);
                    ids.add(path, u64::from(p.index) + 1, cf, "bz_done");
                }
            }
        }
    }
    if folded.conflicts.path_with_several_ids.count > 0 {
        overridable.push(format!(
            "{} path(s) carry more than one fileId in the log (a path keeps one id for life)",
            folded.conflicts.path_with_several_ids.count
        ));
    }
    if folded.conflicts.id_on_several_paths.count > 0 {
        overridable.push(format!(
            "{} fileId(s) appear on more than one path in the log",
            folded.conflicts.id_on_several_paths.count
        ));
    }
    if !ids.conflicts.is_empty() {
        overridable.push(format!(
            "fileId conflicts between bzfileids.dat and the log: {}",
            too_many(&ids.conflicts)
        ));
    }
    // The counter: above everything seen anywhere.
    let seen = [
        last_assigned,
        fileids.max,
        Some(max_log_id).filter(|m| *m > 0),
    ]
    .into_iter()
    .flatten()
    .max();
    let mut next_file_id = seen.map_or(1, |m| m + 1);
    if last_assigned.is_none() && !fileids.present {
        let risky = folded.counts.large_live > 0
            || folded.counts.incomplete > 0
            || folded.unparsed.count > 0;
        if risky {
            overridable.push(
                "neither bzlastassignedfileid.dat nor bzfileids.dat exists, and the log has large \
                 or unreadable lines: the fileId counter can't be established"
                    .into(),
            );
            next_file_id = next_file_id.saturating_add(FILE_ID_SAFETY_GAP);
        } else {
            warnings
                .push("no fileId counter file: continuing after the highest id in the log".into());
        }
    } else if let (Some(last), Some(m)) = (last_assigned, fileids.max.max(Some(max_log_id))) {
        if last < m {
            warnings.push(format!(
                "bzlastassignedfileid.dat ({last:x}) is below the highest id in use ({m:x}); \
                 continuing after the higher one"
            ));
        }
    }
    let unreadable = folded.unparsed.count;
    if unreadable > 0 {
        warnings.push(format!(
            "{unreadable} log line(s) are not in the version 5 grammar (they stay in the log, \
             and their files are uploaded again)"
        ));
    }
    // 6. Other-OS paths.
    let (mut native, mut foreign) = (0u64, 0u64);
    for (path, st) in &folded.paths {
        if matches!(st.kind(), PathKind::Live | PathKind::ReferenceOnly) && effective(st).is_some()
        {
            match path_style(path) {
                PathStyle::Native => native += 1,
                _ => foreign += 1,
            }
        }
    }
    if native == 0 && foreign > 0 {
        overridable.push(format!(
            "all {foreign} uploaded path(s) are in the other OS's style; this looks like the state \
             of another computer"
        ));
    }
    // 7. The profile.
    let plan = check_profile(store, req.profile, &mut problems);
    if req.lenient {
        warnings.extend(overridable.iter().map(|o| format!("(--lenient) {o}")));
    } else {
        for o in overridable {
            problems.push(format!("{o} (--lenient goes on anyway)"));
        }
    }
    if !problems.is_empty() {
        return Err(ApplyError::Refused(problems));
    }
    let hguid = hguid.unwrap_or_default();
    let cluster = cluster.unwrap_or_default();
    if let Some(url) = idf.ca_url.as_deref() {
        let expected = format!("https://ca{cluster}.backblaze.com");
        if profile::is_production(req.server) && url.trim_end_matches('/') != expected {
            warnings.push(format!(
                "bzinstall.xml names a different cluster authority than ca{cluster}.backblaze.com; \
                 Glaze uses the standard one"
            ));
        }
    }
    Ok(Plan {
        logs,
        hguid,
        cluster,
        nqhost,
        account_id: idf.account_id.unwrap_or_default(),
        ibs_code: idf.ibs_code.clone(),
        key_pem,
        ids,
        last_assigned,
        next_file_id,
        from_bzfileids,
        bzfileids_present: fileids.present,
        warnings,
        plan,
    })
}

fn endpoints_for(server: &str, cluster: &str) -> Result<LiveEndpoints, ApplyError> {
    if server == "production" {
        return Ok(LiveEndpoints::production(cluster));
    }
    let mut e = LiveEndpoints::from_destination(server)
        .map_err(|e| ApplyError::Refused(vec![e.to_string()]))?;
    // Inherit is always the Backblaze protocol, whatever hosts serve it.
    e.cluster_hosts = true;
    Ok(e)
}

/// Take over the official backup. See the module docs.
///
/// # Errors
/// [`ApplyError::Refused`] (nothing written) with every reason, or [`ApplyError::Failed`] after
/// removing what this run created.
pub fn inherit_apply(req: &ApplyRequest<'_>) -> Result<ApplyReport, ApplyError> {
    let store = Store::at(req.data_root);
    let plan = make_plan(req, &store)?;
    let endpoints = endpoints_for(req.server, &plan.cluster)?;
    let dir = store.profile_dir(req.profile);
    if matches!(plan.plan, ProfilePlan::ReplacePartial) {
        std::fs::remove_dir_all(&dir)?;
    }
    let created_profiles = !store.root().join("profiles").exists();
    let store = Store::open(req.data_root)?;
    let profile = store.profile(req.profile)?;
    crate::perm::write(
        &profile.root.join(PARTIAL_MARKER),
        b"an inherit run was interrupted\n",
    )?;
    match write_all(req, &plan, &profile, endpoints) {
        Ok(report) => {
            let _ = std::fs::remove_file(profile.root.join(PARTIAL_MARKER));
            Ok(report)
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&profile.root);
            if created_profiles {
                let _ = std::fs::remove_dir(store.root().join("profiles"));
            }
            Err(e)
        }
    }
}

#[allow(clippy::too_many_lines)]
fn write_all(
    req: &ApplyRequest<'_>,
    plan: &Plan,
    profile: &Profile,
    endpoints: LiveEndpoints,
) -> Result<ApplyReport, ApplyError> {
    let log_dir = crate::bzdone::log_dir(&profile.root);
    crate::perm::create_dir_all(&log_dir)?;
    crate::perm::write(&profile.public_key_path(), plan.key_pem.as_ref())?;
    let ix = profile.index()?;
    let mut days_out = Vec::new();
    let mut files = FilesImported::default();
    let mut claimed = 0u64;
    {
        let tx = ix.begin()?;
        // The logs: copied verbatim and loaded row by row, each checked against the first read.
        let mut day_state: Vec<(String, u64, u64)> = Vec::new();
        for d in &plan.logs.days {
            let (bytes, lines, sha1) = copy_day(&ix, &d.file, &log_dir)?;
            if bytes != d.bytes || sha1 != d.sha1 {
                return Err(ApplyError::Failed(format!(
                    "{} changed while it was being copied; is the official client still running?",
                    d.file.name
                )));
            }
            day_state.push((d.file.day.clone(), bytes, lines));
            days_out.push(DayImported {
                name: d.file.name.clone(),
                day: d.file.day.clone(),
                bytes,
                lines: d.lines,
                sha1: sha1_hex(sha1),
            });
        }
        ix.finish_official_import(&day_state)?;
        // The files.
        for (path, st) in &plan.logs.folded.paths {
            match st.kind() {
                PathKind::Deleted => files.deleted_in_log += 1,
                PathKind::Expired => files.expired_in_log += 1,
                PathKind::Incomplete => files.unfinished_in_log += 1,
                PathKind::Live | PathKind::ReferenceOnly => {
                    let Some(v) = effective(st) else {
                        // `=` without a readable line can't happen (kind comes from the lines).
                        files.unfinished_in_log += 1;
                        continue;
                    };
                    files.uploaded_in_log += 1;
                    if path_style(path) != PathStyle::Native {
                        files.other_os += 1;
                        continue;
                    }
                    let tag = version_tag(&v.fguid);
                    let sha1 = v.sha1.as_ref().map(<[u8; 20]>::as_slice);
                    match on_disk(path, v) {
                        OnDisk::Unchanged(stat) => {
                            files.unchanged_on_disk += 1;
                            ix.import_inherited(path, &stat, sha1, &tag)?;
                        }
                        OnDisk::Changed | OnDisk::Unreadable => {
                            files.changed_on_disk += 1;
                            ix.import_inherited(path, &logged_stat(v), sha1, &tag)?;
                        }
                        OnDisk::Missing => {
                            files.missing_on_disk += 1;
                            ix.import_inherited(path, &logged_stat(v), sha1, &tag)?;
                        }
                    }
                }
            }
        }
        // The ids, then the counter.
        for ((path, slot), id) in &plan.ids.by_slot {
            ix.claim_file_id(path, *slot, *id)?;
            claimed += 1;
        }
        ix.raise_next_file_id(plan.next_file_id)?;
        tx.commit()?;
    }
    // The imported days are now a floor the log may never fall below.
    for (d, out) in plan.logs.days.iter().zip(&days_out) {
        let content = crate::bzdone::read_day(&log_dir, &d.file.day)?;
        if content.len() as u64 != out.bytes {
            return Err(ApplyError::Failed(format!(
                "{} was not copied completely",
                d.file.name
            )));
        }
        crate::bzdone::record_published(&ix, &log_dir, &d.file.day, &content)?;
    }
    // The index and the files must agree before the backup counts as registered.
    crate::bzdone::sync_files(&ix, &log_dir, true)?;

    let id = LiveIdentity {
        account_id: plan.account_id.clone(),
        cluster_num: plan.cluster.clone(),
        hguid: plan.hguid.clone(),
        nqhost: plan.nqhost.clone(),
        // No sign-in happened: the official client keeps no session token, and `sync_host_info`
        // proves the host with the public key.
        auth_token: String::new(),
        client_token: None,
        license: None,
        endpoints,
        host_public_key_pem: Some(plan.key_pem.clone()),
        // Sent as `ibs_code` in every sync_host_info; `none` for a host that has none.
        ibs_code: plan.ibs_code.clone(),
    };
    let record = serde_json::json!({
        "v": 1,
        "kind": "inherited-from-official-client",
        "at": chrono::Utc::now().to_rfc3339(),
        "from": req.bzdata.display().to_string(),
        "hguid": plan.hguid,
        "cluster": plan.cluster,
        "days": days_out,
        "next_file_id": plan.next_file_id,
        "last_assigned_file": plan.last_assigned,
        "note": "the official log files were copied byte for byte (sha1 above); never edit them",
    });
    crate::perm::write(
        &profile.root.join("inherited.json"),
        &serde_json::to_vec_pretty(&record).map_err(|e| ApplyError::Failed(e.to_string()))?,
    )?;
    profile.save_identity(&id, req.server)?;
    let unreadable_lines = plan.logs.folded.unparsed.count;
    Ok(ApplyReport {
        v: APPLY_REPORT_VERSION,
        kind: APPLY_REPORT_KIND,
        profile: req.profile.to_string(),
        profile_dir: profile.root.display().to_string(),
        hguid: plan.hguid.clone(),
        cluster: plan.cluster.clone(),
        server: req.server.to_string(),
        log_lines: plan.logs.days.iter().map(|d| d.lines).sum::<u64>(),
        marker_lines: plan.logs.markers,
        unreadable_lines,
        days: days_out,
        files,
        ids: IdsImported {
            claimed,
            from_bzfileids: plan.from_bzfileids,
            bzfileids_present: plan.bzfileids_present,
            last_assigned_file: plan.last_assigned,
            next_file_id: plan.next_file_id,
        },
        warnings: plan.warnings.clone(),
    })
}

/// Copy one day file into the log directory and load its lines into the index, in one pass.
/// Returns its byte length, line count and SHA-1.
fn copy_day(
    ix: &Index,
    file: &DayFile,
    log_dir: &Path,
) -> Result<(u64, u64, [u8; 20]), ApplyError> {
    let src = std::fs::File::open(&file.path)
        .map_err(|e| ApplyError::Failed(format!("{}: {e}", file.path.display())))?;
    let dest_path = log_dir.join(&file.name);
    let mut dest = crate::perm::options()
        .write(true)
        .create_new(true)
        .open(&dest_path)?;
    let mut r = BufReader::with_capacity(1 << 20, src);
    let mut hasher = Sha1::new();
    let (mut bytes, mut lines) = (0u64, 0u64);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let n = (&mut r)
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut buf)?;
        if n == 0 {
            break;
        }
        if !buf.ends_with(b"\n") {
            return Err(ApplyError::Failed(format!(
                "{} changed while it was being copied",
                file.name
            )));
        }
        let text = std::str::from_utf8(&buf[..buf.len() - 1]).map_err(|_| {
            ApplyError::Failed(format!("{} changed while it was being copied", file.name))
        })?;
        ix.append_done_line(&file.day, text)?;
        dest.write_all(&buf)?;
        hasher.update(&buf);
        bytes += n as u64;
        lines += 1;
    }
    dest.sync_all()?;
    Ok((bytes, lines, hasher.finalize().into()))
}
