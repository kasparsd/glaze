//! Reading the official log line by line and folding it into per-path state, in log order.
//!
//! Lenient by design: real logs mix line versions (`4` and `5` coexist, and the version 4 grammar
//! is not documented), so a bad line is counted and sampled, never fatal.
//!
//! How a line is split: on every tab, and the line must have exactly 14 columns
//! (`bzkit::bzdone::Line::parse`). The path is the last column. A path holding a tab makes a line
//! with more than 14 columns; how the official client writes such a path is unknown, so the line
//! is not guessed at: it is counted as not parsed with that reason.

use super::census::{bump, CensusAcc};
use super::report::{
    Anomalies, ChunkNumbers, ConflictList, Conflicts, IdPaths, Lines, PathCounts, PathIds,
    Unparsed, UnparsedSample,
};
use bzkit::bzdone::{Action, ChunkInfo, Line};
use std::collections::{BTreeMap, HashMap};

/// A line longer than this is cut and counted as not parsed (a path is at most a few KiB).
pub(crate) const MAX_LINE: usize = 64 * 1024;
const SAMPLE_TEXT: usize = 300;
const MAX_PATHS_PER_ID: usize = 5;

// Kept whole for stage 2 (taking over the log), which needs every column.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) struct Part {
    pub index: u32,
    pub sha1: Option<[u8; 20]>,
    pub chunk_file_id: Option<u64>,
    pub fguid: String,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) struct Version {
    pub file_id: u64,
    pub size: u64,
    pub mod_ms: Option<u64>,
    pub create_ms: Option<u64>,
    /// Plaintext SHA-1 of a whole file. `None` for a large file: only its parts have one.
    pub sha1: Option<[u8; 20]>,
    pub fguid: String,
    pub timestamp: String,
    /// `Some` for a large file completed by `!`: the parts seen before it.
    pub parts: Option<Vec<Part>>,
}

struct Pending {
    size: u64,
    mod_ms: Option<u64>,
    parts: BTreeMap<u32, Part>,
}

#[derive(Default)]
pub(crate) struct PathState {
    pub file_ids: Vec<u64>,
    pub current: Option<Version>,
    /// The newest `=` line since the last `+` or `!`: the path's bytes were already on the server,
    /// so nothing was sent, and this line carries the file's size, time and SHA-1 as then seen.
    /// It does not change [`PathKind`] (what `=` means is not documented); apply uses it as the
    /// version to compare the disk with.
    pub reference: Option<Version>,
    pending: Option<Pending>,
    pub deleted: bool,
    pub expired: bool,
    pub versions: u64,
    pub dedup_refs: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PathKind {
    Live,
    Deleted,
    Expired,
    Incomplete,
    ReferenceOnly,
}

impl PathState {
    pub(crate) fn kind(&self) -> PathKind {
        match (&self.current, &self.pending) {
            (Some(_), _) if self.deleted => PathKind::Deleted,
            (Some(_), _) if self.expired => PathKind::Expired,
            (Some(_), _) => PathKind::Live,
            (None, Some(_)) => PathKind::Incomplete,
            (None, None) if self.deleted => PathKind::Deleted,
            (None, None) if self.expired => PathKind::Expired,
            (None, None) => PathKind::ReferenceOnly,
        }
    }

    pub(crate) fn has_unfinished_upload(&self) -> bool {
        self.pending.is_some()
    }
}

pub(crate) struct Folded {
    pub lines: Lines,
    pub unparsed: Unparsed,
    pub counts: PathCounts,
    pub conflicts: Conflicts,
    pub anomalies: Anomalies,
    pub census: super::report::Census,
    pub paths: BTreeMap<String, PathState>,
    pub max_file_id: Option<u64>,
}

pub(crate) struct Ingest {
    samples: usize,
    pub lines: Lines,
    pub unparsed: Unparsed,
    pub files: Vec<String>,
    pub paths: BTreeMap<String, PathState>,
    ids: HashMap<u64, Vec<String>>,
    id_path_counts: HashMap<u64, u64>,
    pub max_file_id: Option<u64>,
    pub anomalies: Anomalies,
    numbers: ChunkNumbers,
    census: CensusAcc,
}

fn parse_error_reason(cols: &[&str], err: &str) -> String {
    if cols[0] != "5" {
        return format!(
            "line version {:?} is not read (grammar undocumented)",
            cols[0]
        );
    }
    match cols.len().cmp(&14) {
        std::cmp::Ordering::Greater => {
            "more than 14 columns (a tab in the path, or extra columns)".into()
        }
        std::cmp::Ordering::Less => "fewer than 14 columns".into(),
        std::cmp::Ordering::Equal => err.trim_start_matches("bz_done: ").to_string(),
    }
}

fn cut(s: &str) -> String {
    if s.chars().count() <= SAMPLE_TEXT {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(SAMPLE_TEXT).collect();
        t.push('…');
        t
    }
}

impl Ingest {
    pub(crate) fn new(samples: usize) -> Self {
        Self {
            samples,
            lines: Lines::default(),
            unparsed: Unparsed::default(),
            files: Vec::new(),
            paths: BTreeMap::new(),
            ids: HashMap::new(),
            id_path_counts: HashMap::new(),
            max_file_id: None,
            anomalies: Anomalies::default(),
            numbers: ChunkNumbers::default(),
            census: CensusAcc::default(),
        }
    }

    pub(crate) fn add_file(&mut self, name: &str) -> usize {
        self.files.push(name.to_string());
        self.files.len() - 1
    }

    fn reject(&mut self, file: usize, line_no: u64, reason: String, text: &str) {
        self.lines.unparsed += 1;
        self.unparsed.count += 1;
        bump(&mut self.unparsed.by_reason, &reason);
        if self.unparsed.samples.len() < self.samples {
            self.unparsed.samples.push(UnparsedSample {
                file: self.files[file].clone(),
                line: line_no,
                reason,
                text: cut(text),
            });
        }
    }

    /// One line without its `\n`. `no_newline` marks the last line of a file that has none (a
    /// write in progress); `too_long` that the line was cut at [`MAX_LINE`].
    pub(crate) fn feed(
        &mut self,
        file: usize,
        line_no: u64,
        raw: &[u8],
        no_newline: bool,
        too_long: bool,
    ) {
        self.lines.total += 1;
        let raw = match raw.strip_suffix(b"\r") {
            Some(r) => {
                self.lines.crlf += 1;
                r
            }
            None => raw,
        };
        if raw.is_empty() {
            self.lines.blank += 1;
            return;
        }
        let (text, valid) = match std::str::from_utf8(raw) {
            Ok(s) => (std::borrow::Cow::Borrowed(s), true),
            Err(_) => (String::from_utf8_lossy(raw), false),
        };
        let cols: Vec<&str> = text.split('\t').collect();
        let mut version = cols[0].to_string();
        if version.chars().count() > 8 {
            version = "(other)".into();
        }
        bump(&mut self.lines.by_version, &version);
        if cols.len() >= 2 {
            let act = if cols[1].chars().count() > 8 {
                "(other)"
            } else {
                cols[1]
            };
            bump(&mut self.lines.by_action, act);
        }
        bump(
            self.lines
                .columns_by_version
                .entry(version.clone())
                .or_default(),
            &cols.len().to_string(),
        );
        if cols[0] == "5" && cols.len() == 14 {
            self.census.observe(&cols);
        }
        if too_long {
            self.lines.too_long += 1;
            return self.reject(file, line_no, "line longer than 64 KiB".into(), &text);
        }
        if !valid {
            return self.reject(file, line_no, "not valid UTF-8".into(), &text);
        }
        match Line::parse(&text) {
            Ok(l) => {
                self.lines.parsed += 1;
                self.apply(l);
            }
            Err(e) => {
                let mut reason = parse_error_reason(&cols, &e.to_string());
                if no_newline {
                    reason = format!("last line has no newline (a write in progress?): {reason}");
                }
                self.reject(file, line_no, reason, &text);
            }
        }
    }

    fn note_id(&mut self, path: &str, id: u64) {
        let paths = self.ids.entry(id).or_default();
        *self.id_path_counts.entry(id).or_insert(0) += 1;
        if paths.len() < MAX_PATHS_PER_ID {
            paths.push(path.to_string());
        }
    }

    #[allow(clippy::too_many_lines)]
    fn apply(&mut self, l: Line) {
        self.max_file_id = Some(self.max_file_id.map_or(l.file_id, |m| m.max(l.file_id)));
        if !self.paths.contains_key(&l.path) {
            self.paths.insert(l.path.clone(), PathState::default());
        }
        let Some(st) = self.paths.get_mut(&l.path) else {
            return;
        };
        let new_id = !st.file_ids.contains(&l.file_id);
        if new_id {
            st.file_ids.push(l.file_id);
        }
        let version = |l: &Line, sha1| Version {
            file_id: l.file_id,
            size: l.size,
            mod_ms: l.mod_ms,
            create_ms: l.create_ms,
            sha1,
            fguid: l.fguid.clone(),
            timestamp: l.timestamp.clone(),
            parts: None,
        };
        match (l.action, l.chunk) {
            (Action::Added, ChunkInfo::Part(i)) => {
                let part = Part {
                    index: i,
                    sha1: l.sha1,
                    chunk_file_id: l.chunk_file_id,
                    fguid: l.fguid.clone(),
                };
                if st
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.size != l.size || p.mod_ms != l.mod_ms)
                {
                    st.pending = None;
                    self.anomalies.abandoned_part_runs += 1;
                }
                let p = st.pending.get_or_insert_with(|| Pending {
                    size: l.size,
                    mod_ms: l.mod_ms,
                    parts: BTreeMap::new(),
                });
                if p.parts.insert(i, part).is_some() {
                    self.anomalies.duplicate_parts += 1;
                }
            }
            (Action::Added, _) => {
                if st.pending.take().is_some() {
                    self.anomalies.abandoned_part_runs += 1;
                }
                st.current = Some(version(&l, l.sha1));
                st.reference = None;
                st.versions += 1;
                st.deleted = false;
                st.expired = false;
            }
            (Action::Reassembled, chunk) => {
                let declared = match chunk {
                    ChunkInfo::Reassembly(n) => Some(n),
                    _ => None,
                };
                let mut v = version(&l, None);
                if let Some(p) = st.pending.take() {
                    let n = u32::try_from(p.parts.len()).unwrap_or(u32::MAX);
                    let complete = p.parts.keys().copied().eq(0..n);
                    self.numbers.large_files_completed += 1;
                    if p.parts.keys().next() == Some(&0) {
                        self.numbers.parts_start_at_zero += 1;
                    }
                    if declared == Some(n) {
                        self.numbers.reassembly_count_equals_parts += 1;
                    }
                    if declared != Some(n) || !complete {
                        self.anomalies.part_count_mismatch += 1;
                    }
                    if p.size != l.size || p.mod_ms != l.mod_ms {
                        self.anomalies.reassembly_differs_from_parts += 1;
                    }
                    v.parts = Some(p.parts.into_values().collect());
                } else {
                    self.anomalies.reassembly_without_parts += 1;
                    v.parts = Some(Vec::new());
                }
                st.current = Some(v);
                st.reference = None;
                st.versions += 1;
                st.deleted = false;
                st.expired = false;
            }
            (Action::Deleted, _) => {
                let label = match &st.current {
                    None => "no earlier version",
                    Some(v) if v.size != l.size => "size differs from last version",
                    Some(v) if v.mod_ms != l.mod_ms => "mtime differs from last version",
                    Some(_) => "size and mtime same as last version",
                };
                self.census.deleted_vs_last(label);
                st.deleted = true;
                st.expired = false;
            }
            (Action::Expired, _) => {
                st.expired = true;
                st.deleted = false;
            }
            (Action::Deduplicated, _) => {
                st.dedup_refs += 1;
                st.reference = Some(version(&l, l.sha1));
            }
        }
        if new_id {
            let path = l.path;
            self.note_id(&path, l.file_id);
        }
    }

    /// The path counts, conflicts and census, and the paths themselves for the comparisons.
    pub(crate) fn finish(self, samples: usize) -> Folded {
        let mut pc = PathCounts::default();
        let mut conflicts = Conflicts::default();
        for (path, st) in &self.paths {
            pc.total += 1;
            pc.versions += st.versions;
            if st.versions > 1 {
                pc.multi_version += 1;
            }
            if st.dedup_refs > 0 {
                pc.with_dedup_refs += 1;
            }
            match st.kind() {
                PathKind::Live => {
                    pc.live += 1;
                    if st.current.as_ref().is_some_and(|v| v.parts.is_some()) {
                        pc.large_live += 1;
                    }
                    if st.has_unfinished_upload() {
                        pc.live_with_unfinished_upload += 1;
                    }
                }
                PathKind::Deleted => pc.deleted += 1,
                PathKind::Expired => pc.expired += 1,
                PathKind::Incomplete => pc.incomplete += 1,
                PathKind::ReferenceOnly => pc.reference_only += 1,
            }
            if st.file_ids.len() > 1 {
                conflicts.path_with_several_ids.count += 1;
                if conflicts.path_with_several_ids.samples.len() < samples {
                    conflicts.path_with_several_ids.samples.push(PathIds {
                        path: path.clone(),
                        file_ids: st.file_ids.iter().map(|i| format!("{i:016x}")).collect(),
                    });
                }
            }
        }
        let mut shared: Vec<(&u64, &Vec<String>)> = self
            .ids
            .iter()
            .filter(|(id, _)| self.id_path_counts.get(id).copied().unwrap_or(0) > 1)
            .collect();
        shared.sort_by_key(|(id, _)| **id);
        let ConflictList { count, samples: s } = &mut conflicts.id_on_several_paths;
        for (id, paths) in shared {
            *count += 1;
            if s.len() < samples {
                s.push(IdPaths {
                    file_id: format!("{id:016x}"),
                    path_count: self.id_path_counts.get(id).copied().unwrap_or(0),
                    paths: paths.clone(),
                });
            }
        }
        let census = self.census.finish(self.numbers);
        Folded {
            lines: self.lines,
            unparsed: self.unparsed,
            counts: pc,
            conflicts,
            anomalies: self.anomalies,
            census,
            paths: self.paths,
            max_file_id: self.max_file_id,
        }
    }
}
