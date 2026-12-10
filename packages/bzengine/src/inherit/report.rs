//! The report `import-official` produces, and its human summary.
//!
//! The JSON schema is versioned: [`REPORT_VERSION`] is the `v` field. Adding a field keeps the
//! version; renaming, removing or retyping one raises it. Documented in `apps/bzclient/README.md`.
//! FileIds are 16-digit lowercase hex strings (a u64 does not survive every JSON reader); sizes
//! and counts are plain numbers.

use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The `v` field of the JSON report.
pub const REPORT_VERSION: u32 = 1;

/// The `kind` field of the JSON report.
pub const REPORT_KIND: &str = "inherit-dry-run";

/// Said in every report: reading never changes the official client's state.
pub const NOTHING_CHANGED: &str =
    "Read-only: nothing was changed, created, locked or uploaded. The official client's files were only read.";

#[derive(Debug, Serialize)]
pub struct InheritReport {
    pub v: u32,
    /// Always `inherit-dry-run`: which report this is.
    pub kind: &'static str,
    pub read_only: bool,
    pub note: &'static str,
    pub source: Source,
    pub bzfileids: BzFileIds,
    pub days: Days,
    pub files: Vec<DayFileReport>,
    pub lines: Lines,
    pub unparsed: Unparsed,
    pub paths: PathCounts,
    /// The highest fileId any line carries (16 hex), for adopting the log later.
    pub max_file_id: Option<String>,
    pub conflicts: Conflicts,
    pub anomalies: Anomalies,
    pub disk: Disk,
    pub glaze: GlazeCompare,
    pub census: Census,
}

#[derive(Debug, Serialize)]
pub struct Source {
    pub bzdata: String,
    pub datacenter: String,
    pub os: &'static str,
    /// `bz_done*` names in the folder that are not `bz_done_YYYYMMDD_<n>.dat` (not read).
    pub skipped_names: Vec<String>,
}

/// `bzbackup/bzfileids.dat`: only its presence and size are reported. Its format is not
/// documented, so it is never opened.
#[derive(Clone, Debug, Serialize)]
pub struct BzFileIds {
    pub path: String,
    /// `present`, `absent` or `unreadable`.
    pub state: &'static str,
    pub bytes: Option<u64>,
    pub opened: bool,
}

#[derive(Debug, Serialize)]
pub struct Days {
    pub count: usize,
    pub first: Option<String>,
    pub last: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DayFileReport {
    pub name: String,
    pub day: String,
    /// The `<n>` of `bz_done_<day>_<n>.dat`.
    pub split: u32,
    pub bytes: u64,
    pub lines: u64,
    /// Set if reading stopped early.
    pub error: Option<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct Lines {
    pub total: u64,
    pub blank: u64,
    /// Lines that ended `\r\n` (the `\r` is not part of the path).
    pub crlf: u64,
    /// Lines longer than the 64 KiB read limit (counted unparsed, cut).
    pub too_long: u64,
    pub parsed: u64,
    pub unparsed: u64,
    /// By the first column (the line version), whatever else is wrong with the line.
    pub by_version: BTreeMap<String, u64>,
    /// By the second column.
    pub by_action: BTreeMap<String, u64>,
    /// Per line version, how many tab-separated columns the line has.
    pub columns_by_version: BTreeMap<String, BTreeMap<String, u64>>,
}

#[derive(Debug, Default, Serialize)]
pub struct Unparsed {
    pub count: u64,
    pub by_reason: BTreeMap<String, u64>,
    /// At most `--samples` of them, in log order.
    pub samples: Vec<UnparsedSample>,
}

#[derive(Debug, Serialize)]
pub struct UnparsedSample {
    pub file: String,
    pub line: u64,
    pub reason: String,
    /// The line, cut at 300 characters, invalid UTF-8 shown as U+FFFD.
    pub text: String,
}

#[derive(Debug, Default, Serialize)]
pub struct PathCounts {
    pub total: u64,
    /// A completed version, not deleted or expired by a later line.
    pub live: u64,
    /// Last lifecycle line is `-`.
    pub deleted: u64,
    /// Last lifecycle line is `x` (what `x` means is not documented; see the notes).
    pub expired: u64,
    /// Large-file parts with no `!` and no earlier completed version.
    pub incomplete: u64,
    /// Only `=` lines: no completed version is logged for the path.
    pub reference_only: u64,
    /// Live paths whose newest large-file upload is unfinished (the older version stands).
    pub live_with_unfinished_upload: u64,
    pub large_live: u64,
    pub with_dedup_refs: u64,
    pub versions: u64,
    pub multi_version: u64,
}

#[derive(Debug, Default, Serialize)]
pub struct Conflicts {
    pub path_with_several_ids: ConflictList<PathIds>,
    pub id_on_several_paths: ConflictList<IdPaths>,
}

#[derive(Debug, Serialize)]
pub struct ConflictList<T> {
    pub count: u64,
    pub samples: Vec<T>,
}

impl<T> Default for ConflictList<T> {
    fn default() -> Self {
        Self {
            count: 0,
            samples: Vec::new(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PathIds {
    pub path: String,
    pub file_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct IdPaths {
    pub file_id: String,
    pub path_count: u64,
    /// The first few paths.
    pub paths: Vec<String>,
}

/// Things in the log that look wrong or incomplete. Counts only; none stops the import.
#[derive(Debug, Default, Serialize)]
pub struct Anomalies {
    /// `!` with no part lines before it (the official client logs this one as an inconsistency).
    pub reassembly_without_parts: u64,
    /// `!` whose `k1_n` count is not the number of distinct parts seen.
    pub part_count_mismatch: u64,
    /// A part number repeated for one upload.
    pub duplicate_parts: u64,
    /// Parts of one upload dropped because a different upload of the path began first.
    pub abandoned_part_runs: u64,
    /// `!` whose size or modification time differs from its parts'.
    pub reassembly_differs_from_parts: u64,
}

#[derive(Debug, Default, Serialize)]
pub struct Counted {
    pub count: u64,
    pub bytes: u64,
}

#[derive(Debug, Default, Serialize)]
pub struct Disk {
    /// False when there was nothing to compare.
    pub compared: bool,
    pub os: &'static str,
    pub live_paths: u64,
    /// Logged on the other OS's path style (a `C:\` path on macOS): not looked at.
    pub foreign: u64,
    /// Neither this OS's absolute style nor the other's: not looked at.
    pub not_absolute: u64,
    /// Not on disk: deleted locally since the last backup.
    pub missing: Counted,
    /// Size and modification time (ms) match the log.
    pub matching: Counted,
    /// Present, but size or modification time differ.
    pub differing: Counted,
    /// Of `differing`: same size, only the modification time differs.
    pub size_same_mtime_differs: u64,
    /// A directory or something else where a file was logged.
    pub not_a_file: u64,
    /// `stat` failed for a reason other than "not found".
    pub unreadable: u64,
    pub sha1: Option<Sha1Check>,
    /// Matching files stage 2 could take over without uploading them again.
    pub would_import: Counted,
    /// Files whose current state is not what the log holds: they would be uploaded.
    pub would_upload: Counted,
    pub samples: Vec<DiskSample>,
}

#[derive(Debug, Default, Serialize)]
pub struct Sha1Check {
    pub same: u64,
    /// Size and time match, content differs (counted in `would_upload`).
    pub content_differs: u64,
    /// Large files: the log holds only per-part hashes, none of the whole file. Not read.
    pub unverifiable_large: u64,
    pub read_errors: u64,
}

#[derive(Debug, Serialize)]
pub struct DiskSample {
    pub path: String,
    /// `missing`, `differs`, `content_differs`, `not_a_file` or `unreadable`.
    pub outcome: &'static str,
    pub logged_size: u64,
    pub logged_mod_ms: Option<u64>,
    pub disk_size: Option<u64>,
    pub disk_mod_ms: Option<u64>,
}

#[derive(Debug, Default, Serialize)]
pub struct GlazeCompare {
    /// `not_requested`, `no_profile`, `unreadable` or `compared`.
    pub state: &'static str,
    pub index: Option<String>,
    pub error: Option<String>,
    pub compared: u64,
    pub same_id: u64,
    /// Official paths Glaze has no fileId for.
    pub unknown_to_glaze: u64,
    pub different_id: ConflictList<IdDiff>,
    /// Official fileIds Glaze gave to another path.
    pub id_on_other_path: ConflictList<IdElsewhere>,
}

#[derive(Debug, Serialize)]
pub struct IdDiff {
    pub path: String,
    pub official: String,
    pub glaze: String,
}

#[derive(Debug, Serialize)]
pub struct IdElsewhere {
    pub path: String,
    pub file_id: String,
    pub glaze_path: String,
}

/// What each column of the log looks like, per action, plus the verdicts against the values
/// Glaze ASSUMES (`bzkit::bzdone`, spec §4 "ASSUMED values").
#[derive(Debug, Default, Serialize)]
pub struct Census {
    /// Version 5 lines with 14 columns, whether or not the strict parser accepted them.
    pub lines: u64,
    /// By action: line count and, per column, each distinct value or shape with its count.
    pub actions: BTreeMap<String, ActionCensus>,
    /// Per `"<action> <chunk kind>"`: how the fguid's `_f<16hex>` relates to the line.
    pub fguid_file_id: BTreeMap<String, BTreeMap<String, u64>>,
    /// Per action: whether the line's timestamp is the fguid's date and time.
    pub timestamp_vs_fguid: BTreeMap<String, BTreeMap<String, u64>>,
    /// Per column: letter case of hex digits seen (`lower`, `upper`, `mixed`, `no letters`).
    pub hex_case: BTreeMap<String, BTreeMap<String, u64>>,
    /// Distinct hguids inside fguids, with line counts (the backup's identity).
    pub hguids: BTreeMap<String, u64>,
    /// `+` lines: create time against modification time.
    pub create_vs_mod: BTreeMap<String, u64>,
    /// `-` lines against the path's last logged version.
    pub deleted_vs_last_version: BTreeMap<String, u64>,
    pub chunk_numbers: ChunkNumbers,
    pub verdicts: Vec<Verdict>,
}

#[derive(Debug, Default, Serialize)]
pub struct ActionCensus {
    pub lines: u64,
    /// Column name to value-or-shape to count. See the README for the shape notation.
    pub columns: BTreeMap<&'static str, BTreeMap<String, u64>>,
}

#[derive(Debug, Default, Serialize)]
pub struct ChunkNumbers {
    pub large_files_completed: u64,
    /// Completed uploads whose part numbers start at 0.
    pub parts_start_at_zero: u64,
    /// Completed uploads whose `k1_n` number equals the number of parts.
    pub reassembly_count_equals_parts: u64,
}

#[derive(Debug, Serialize)]
pub struct Verdict {
    pub id: &'static str,
    /// What Glaze assumes or writes.
    pub item: String,
    pub glaze: String,
    /// `matches`, `differs`, `not_seen` or `unchecked` (the log cannot settle it).
    pub status: &'static str,
    /// What the log shows, with counts.
    pub observed: String,
}

// ---------------------------------------------------------------------------------------------
// Human summary
// ---------------------------------------------------------------------------------------------

fn kv(map: &BTreeMap<String, u64>) -> String {
    if map.is_empty() {
        return "none".into();
    }
    map.iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    #[allow(clippy::cast_precision_loss)]
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {} ({n} B)", UNITS[u])
    }
}

impl InheritReport {
    /// A short plain-text summary.
    #[must_use]
    pub fn summary(&self) -> String {
        let mut o = String::new();
        let w = &mut o;
        let _ = writeln!(w, "{}", self.note);
        let _ = writeln!(w, "Official state: {}", self.source.bzdata);
        let _ = writeln!(
            w,
            "bzfileids.dat: {}{} (not opened: its format is not documented)",
            self.bzfileids.state,
            self.bzfileids
                .bytes
                .map_or_else(String::new, |b| format!(", {b} bytes"))
        );
        let _ = writeln!(
            w,
            "bz_done files: {} over {} day(s){}",
            self.files.len(),
            self.days.count,
            match (&self.days.first, &self.days.last) {
                (Some(a), Some(b)) => format!(" ({a} to {b})"),
                _ => String::new(),
            }
        );
        for f in self.files.iter().filter(|f| f.error.is_some()) {
            let _ = writeln!(
                w,
                "  warning: {} stopped early: {}",
                f.name,
                f.error.as_deref().unwrap_or("")
            );
        }
        let l = &self.lines;
        let _ = writeln!(
            w,
            "Lines: {} ({} parsed, {} not parsed, {} blank)",
            l.total, l.parsed, l.unparsed, l.blank
        );
        let _ = writeln!(w, "  by version: {}", kv(&l.by_version));
        let _ = writeln!(w, "  by action:  {}", kv(&l.by_action));
        if self.unparsed.count > 0 {
            let _ = writeln!(
                w,
                "  not parsed, by reason: {}",
                kv(&self.unparsed.by_reason)
            );
            for s in &self.unparsed.samples {
                let _ = writeln!(w, "    {}:{}: {}", s.file, s.line, s.reason);
            }
        }
        let p = &self.paths;
        let _ = writeln!(
            w,
            "Paths: {} ({} live, {} deleted locally, {} expired, {} incomplete, {} reference only)",
            p.total, p.live, p.deleted, p.expired, p.incomplete, p.reference_only
        );
        let _ = writeln!(
            w,
            "  {} version(s) in all; {} path(s) with more than one; {} live large file(s); {} with an unfinished newer upload",
            p.versions, p.multi_version, p.large_live, p.live_with_unfinished_upload
        );
        if let Some(id) = &self.max_file_id {
            let _ = writeln!(w, "  highest fileId: {id}");
        }
        let c = &self.conflicts;
        let _ = writeln!(
            w,
            "Conflicts: {} path(s) with several fileIds, {} fileId(s) on several paths",
            c.path_with_several_ids.count, c.id_on_several_paths.count
        );
        let a = &self.anomalies;
        let _ = writeln!(
            w,
            "Anomalies: {} reassembly without parts, {} part count mismatch, {} duplicate part, {} abandoned part run, {} reassembly differs from parts",
            a.reassembly_without_parts,
            a.part_count_mismatch,
            a.duplicate_parts,
            a.abandoned_part_runs,
            a.reassembly_differs_from_parts
        );
        let d = &self.disk;
        if d.compared {
            let _ = writeln!(
                w,
                "Disk ({}): {} live path(s): {} missing ({}), {} differ, {} match",
                d.os,
                d.live_paths,
                d.missing.count,
                bytes(d.missing.bytes),
                d.differing.count,
                d.matching.count
            );
            if d.foreign + d.not_absolute + d.not_a_file + d.unreadable > 0 {
                let _ = writeln!(
                    w,
                    "  not checked: {} foreign path style, {} not absolute; {} not a file, {} unreadable",
                    d.foreign, d.not_absolute, d.not_a_file, d.unreadable
                );
            }
            let _ = writeln!(
                w,
                "  would import without uploading: {} file(s), {}",
                d.would_import.count,
                bytes(d.would_import.bytes)
            );
            let _ = writeln!(
                w,
                "  would upload: {} file(s), {}",
                d.would_upload.count,
                bytes(d.would_upload.bytes)
            );
            if let Some(s) = &d.sha1 {
                let _ = writeln!(
                    w,
                    "  SHA-1 check: {} same, {} content differs, {} large (no whole-file hash), {} unreadable",
                    s.same, s.content_differs, s.unverifiable_large, s.read_errors
                );
            }
        } else {
            let _ = writeln!(w, "Disk: no live paths to compare");
        }
        let g = &self.glaze;
        match g.state {
            "compared" => {
                let _ = writeln!(
                    w,
                    "Glaze index: {} path(s) compared: {} same fileId, {} different, {} unknown to Glaze, {} official fileId(s) on another Glaze path",
                    g.compared,
                    g.same_id,
                    g.different_id.count,
                    g.unknown_to_glaze,
                    g.id_on_other_path.count
                );
            }
            "no_profile" => {
                let _ = writeln!(w, "Glaze index: no profile here, not compared");
            }
            "unreadable" => {
                let _ = writeln!(
                    w,
                    "Glaze index: could not be read: {}",
                    g.error.as_deref().unwrap_or("")
                );
            }
            _ => {}
        }
        let _ = writeln!(w, "Census against Glaze's ASSUMED values:");
        for v in &self.census.verdicts {
            let _ = writeln!(
                w,
                "  [{}] {}: Glaze {}; log {}",
                v.status.to_uppercase(),
                v.item,
                v.glaze,
                v.observed
            );
        }
        o
    }
}
