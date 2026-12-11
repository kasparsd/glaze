//! The `bz_done_YYYYMMDD_0.dat` version 5 line codec: port of
//! `packages/protocol-ts/src/bzdone.ts`, checked by `conformance/vectors/bzdone-v5.json`.
//!
//! One line is 14 tab-separated columns (docs/protocol/spec.md §4, "bz_done v5"):
//! `5 | action | flags | timestamp | fguid | thread | fileId | chunkInfo | plaintextSha1 |
//! createTimeMs | modTimeMs | chunkFileRef | sizeBytes | path`.
//!
//! The column order comes from public parsers and the client author's decoder ring. A real client
//! line with `k0_n00000`, the plaintext SHA-1, the size and the path is CONFIRMED on disk
//! (capture-log §7). Real `+ k5` and `!` lines quoted by the client's author settle
//! [`THREAD_UPLOAD`] and [`reassembly_fguid`] (REPORTED). Every value no source shows is ASSUMED,
//! and is named in this module only: [`FLAGS_DEFAULT`], [`THREAD_NONE`] and the `-`
//! filler of a column that does not apply.

use crate::error::{BzError, Result};

pub const VERSION: &str = "5";
pub const FIELDS: usize = 14;

/// CONFIRMED (10.0.4.1081 capture, 33 lines): `---` on a large-file part `+` and on the `!`
/// record. The other flag values and where the official client writes them are below.
pub const FLAGS_DEFAULT: &str = "---";
/// CONFIRMED (capture, 2,000 small files and the medium-file runs): `m--` on every `+ k0` line
/// of a file sent inside an `upload_batch_of_files`, including a batch of one. A whole file sent
/// alone by `upload_to_vault` carries [`FLAGS_DEFAULT`] (`---`) instead. What `m` stands for is
/// not known.
pub const FLAGS_WHOLE: &str = "m--";
/// CONFIRMED: `=` for a file deduplicated against another path's identical content (a copy, a
/// rename, an empty file); the `d` is the first flag.
pub const FLAGS_DEDUP: &str = "d--";
/// CONFIRMED: `=` for a file whose bytes did not change but whose modification time did: the
/// same fileId and the path's own earlier fguid; `p` is the second flag.
pub const FLAGS_DEDUP_SAME_PATH: &str = "dp-";
/// The thread column of a whole-file `+` line: `u<NN>`, two decimal digits, the same on every
/// line of one upload request and different between requests (CONFIRMED: `u00` to `u19` seen,
/// `u02` on 1,748 lines and `u08` on 251 in one run; not the worker index 0 to 3, and no source
/// says what NN counts). OPEN: Glaze numbers its requests `batch % 20`.
#[must_use]
pub fn request_thread(batch: usize) -> String {
    format!("u{:02}", batch % 20)
}
/// CONFIRMED (capture) and REPORTED (the author's quoted lines): `u--` on every `+ k5` part,
/// every `!`, `-` and `=` line. A whole-file `+` line carries [`request_thread`] instead.
pub const THREAD_UPLOAD: &str = "u--";
/// CONFIRMED: a line no upload request wrote (the `-` line).
pub const THREAD_NONE: &str = "u--";

/// An fguid of dashes. Glaze wrote this on `-` lines (ASSUMED) before the capture showed the
/// `r_h...` form ([`reassembly_fguid`]); nothing writes it now.
pub const FGUID_NONE: &str =
    "-----------------------------------------------------------------------------------";

/// The fguid column of a `!` reassembly record, and of a `-` deletion record (CONFIRMED, 10.0.4.1081 capture: the same text on both). REPORTED from real lines quoted by the client's
/// author (docs/plan/brianwski/archive/2022.md, 2023.md): `r_h<hguid>` then dashes for the
/// fileId, date, time, vault and tome, keeping only the cluster:
/// `r_h<hguid:24>_f----------------_d--------_m------_c<cluster>_v-------_t----`.
/// The record names no upload of its own, so nothing locates it.
#[must_use]
pub fn reassembly_fguid(hguid: &str, cluster: &str) -> String {
    format!("r_h{hguid}_f----------------_d--------_m------_c{cluster}_v-------_t----")
}

const SHA1_NONE: &str = "----------------------------------------";
const TIME_NONE: &str = "----------------";

/// Column 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// `+`: a chunk or file was uploaded.
    Added,
    /// `=`: deduplicated against content already sent: nothing was uploaded.
    Deduplicated,
    /// `-`: the file was deleted locally.
    Deleted,
    /// `x`: a version expired. Glaze never writes it: no source says when the client does.
    Expired,
    /// `!`: all parts of a large file are uploaded (reassembly record).
    Reassembled,
}

impl Action {
    #[must_use]
    pub const fn as_char(self) -> char {
        match self {
            Action::Added => '+',
            Action::Deduplicated => '=',
            Action::Deleted => '-',
            Action::Expired => 'x',
            Action::Reassembled => '!',
        }
    }

    fn from_str(s: &str) -> Option<Self> {
        Some(match s {
            "+" => Action::Added,
            "=" => Action::Deduplicated,
            "-" => Action::Deleted,
            "x" => Action::Expired,
            "!" => Action::Reassembled,
            _ => return None,
        })
    }
}

/// Column 8: `k0_n00000` (whole file), `k5_nXXXXX` (part of a large file), `k1_nXXXXX`
/// (reassembly) or `k-_n-----`. The number is 5 lowercase hex digits (ASSUMED lowercase and
/// 0-based; spec: `k1_n<total_chunks_hex>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChunkInfo {
    Whole,
    Part(u32),
    Reassembly(u32),
    None,
}

impl ChunkInfo {
    fn text(self) -> String {
        match self {
            ChunkInfo::Whole => "k0_n00000".into(),
            ChunkInfo::Part(n) => format!("k5_n{n:05x}"),
            ChunkInfo::Reassembly(n) => format!("k1_n{n:05x}"),
            ChunkInfo::None => "k-_n-----".into(),
        }
    }

    fn parse(s: &str) -> Result<Self> {
        match s {
            "k0_n00000" => return Ok(ChunkInfo::Whole),
            "k-_n-----" => return Ok(ChunkInfo::None),
            _ => {}
        }
        let digits = s.get(4..).filter(|d| d.len() == 5 && is_lower_hex(d));
        match (s.get(..4), digits) {
            (Some("k5_n"), Some(d)) => Ok(ChunkInfo::Part(u32::from_str_radix(d, 16).unwrap_or(0))),
            (Some("k1_n"), Some(d)) => Ok(ChunkInfo::Reassembly(
                u32::from_str_radix(d, 16).unwrap_or(0),
            )),
            _ => Err(bad(format!("bad chunkInfo {s:?}"))),
        }
    }
}

/// One decoded line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub action: Action,
    pub flags: String,
    /// 14 digits, `YYYYMMDDHHMMSS`, UTC (ASSUMED UTC: the fguid's date and time are).
    pub timestamp: String,
    pub fguid: String,
    pub thread: String,
    pub file_id: u64,
    pub chunk: ChunkInfo,
    /// SHA-1 of the plaintext (of the part, for `k5`). `None` prints 40 dashes.
    pub sha1: Option<[u8; 20]>,
    pub create_ms: Option<u64>,
    pub mod_ms: Option<u64>,
    /// The `cf<16hex>` id of a large-file part. `None` prints `-`.
    pub chunk_file_id: Option<u64>,
    pub size: u64,
    pub path: String,
}

fn bad(msg: String) -> BzError {
    BzError::Format(format!("bz_done: {msg}"))
}

fn is_lower_hex(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn no_separator(name: &str, v: &str) -> Result<()> {
    if v.contains(['\t', '\r', '\n']) {
        return Err(bad(format!("{name} has a tab or newline")));
    }
    Ok(())
}

fn is_timestamp(s: &str) -> bool {
    s.len() == 14 && s.bytes().all(|b| b.is_ascii_digit())
}

impl Line {
    /// Encode the line, without a trailing newline.
    ///
    /// # Errors
    /// If a column holds a tab or newline (a path can; the line would not parse back), or the
    /// timestamp is not 14 digits.
    pub fn encode(&self) -> Result<String> {
        for (name, v) in [
            ("flags", &self.flags),
            ("fguid", &self.fguid),
            ("thread", &self.thread),
            ("path", &self.path),
        ] {
            no_separator(name, v)?;
        }
        if !is_timestamp(&self.timestamp) {
            return Err(bad("timestamp must be 14 digits".into()));
        }
        let sha1 = self.sha1.as_ref().map_or_else(
            || SHA1_NONE.to_string(),
            |h| h.iter().map(|b| format!("{b:02x}")).collect(),
        );
        let time =
            |t: Option<u64>| t.map_or_else(|| TIME_NONE.to_string(), |t| format!("{t:016x}"));
        let chunk_file = self
            .chunk_file_id
            .map_or_else(|| "-".to_string(), |id| format!("cf{id:016x}"));
        Ok([
            VERSION,
            &self.action.as_char().to_string(),
            &self.flags,
            &self.timestamp,
            &self.fguid,
            &self.thread,
            &format!("{:016x}", self.file_id),
            &self.chunk.text(),
            &sha1,
            &time(self.create_ms),
            &time(self.mod_ms),
            &chunk_file,
            &self.size.to_string(),
            &self.path,
        ]
        .join("\t"))
    }

    /// Parse one line (no trailing newline).
    ///
    /// # Errors
    /// If the line is not a version 5 line with 14 columns of the documented shapes.
    pub fn parse(line: &str) -> Result<Self> {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != FIELDS {
            return Err(bad(format!("{} columns, want {FIELDS}", f.len())));
        }
        if f[0] != VERSION {
            return Err(bad(format!("version {:?} is not 5", f[0])));
        }
        let action = Action::from_str(f[1]).ok_or_else(|| bad(format!("bad action {:?}", f[1])))?;
        if !is_timestamp(f[3]) {
            return Err(bad("timestamp must be 14 digits".into()));
        }
        if f[6].len() != 16 || !is_lower_hex(f[6]) {
            return Err(bad("fileId must be 16 lowercase hex".into()));
        }
        let opt_hex = |s: &str, width: usize| -> Result<Option<u64>> {
            if s.len() == width && s.bytes().all(|b| b == b'-') {
                return Ok(None);
            }
            if s.len() != width || !is_lower_hex(s) {
                return Err(bad(format!("bad hex column {s:?}")));
            }
            u64::from_str_radix(s, 16)
                .map(Some)
                .map_err(|_| bad(format!("bad hex column {s:?}")))
        };
        let sha1 = if f[8] == SHA1_NONE {
            None
        } else {
            if f[8].len() != 40 || !is_lower_hex(f[8]) {
                return Err(bad("sha1 must be 40 lowercase hex".into()));
            }
            let mut h = [0u8; 20];
            for (i, b) in h.iter_mut().enumerate() {
                *b = u8::from_str_radix(&f[8][2 * i..2 * i + 2], 16).unwrap_or(0);
            }
            Some(h)
        };
        let chunk_file_id = if f[11] == "-" {
            None
        } else {
            let id = f[11]
                .strip_prefix("cf")
                .filter(|d| d.len() == 16 && is_lower_hex(d))
                .ok_or_else(|| bad(format!("bad chunkFileRef {:?}", f[11])))?;
            u64::from_str_radix(id, 16).ok()
        };
        if f[12].is_empty() || !f[12].bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad("size must be decimal".into()));
        }
        Ok(Line {
            action,
            flags: f[2].to_string(),
            timestamp: f[3].to_string(),
            fguid: f[4].to_string(),
            thread: f[5].to_string(),
            file_id: u64::from_str_radix(f[6], 16).unwrap_or(0),
            chunk: ChunkInfo::parse(f[7])?,
            sha1,
            create_ms: opt_hex(f[9], 16)?,
            mod_ms: opt_hex(f[10], 16)?,
            chunk_file_id,
            size: f[12].parse().map_err(|_| bad("size out of range".into()))?,
            path: f[13].to_string(),
        })
    }
}

/// The daily file a line belongs in: `bz_done_YYYYMMDD_0.dat`, dated by its timestamp.
#[must_use]
pub fn file_name(timestamp: &str) -> String {
    format!("bz_done_{}_0.dat", timestamp.get(..8).unwrap_or("00000000"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole() -> Line {
        Line {
            action: Action::Added,
            flags: FLAGS_DEFAULT.into(),
            timestamp: "20261207225836".into(),
            fguid: "f".repeat(83),
            thread: THREAD_UPLOAD.into(),
            file_id: 0x1234,
            chunk: ChunkInfo::Whole,
            sha1: Some([0xab; 20]),
            create_ms: Some(1),
            mod_ms: Some(2),
            chunk_file_id: None,
            size: 5,
            path: "/a/b c.txt".into(),
        }
    }

    #[test]
    fn fguid_filler_is_83_dashes() {
        assert_eq!(FGUID_NONE.len(), 83);
        assert!(FGUID_NONE.bytes().all(|b| b == b'-'));
    }

    #[test]
    fn a_line_round_trips_and_has_14_columns() {
        let l = whole();
        let text = l.encode().unwrap();
        assert_eq!(text.split('\t').count(), FIELDS);
        assert_eq!(Line::parse(&text).unwrap(), l);
    }

    #[test]
    fn every_chunk_kind_round_trips() {
        for chunk in [
            ChunkInfo::Whole,
            ChunkInfo::Part(0),
            ChunkInfo::Part(0x1f),
            ChunkInfo::Reassembly(32),
            ChunkInfo::None,
        ] {
            let l = Line { chunk, ..whole() };
            assert_eq!(Line::parse(&l.encode().unwrap()).unwrap(), l);
        }
    }

    #[test]
    fn a_path_with_a_tab_or_newline_is_refused() {
        for path in ["/a\tb", "/a\nb", "/a\rb"] {
            let l = Line {
                path: path.into(),
                ..whole()
            };
            assert!(l.encode().is_err(), "{path:?}");
        }
    }

    #[test]
    fn a_bad_line_is_refused() {
        let good = whole().encode().unwrap();
        for bad in [
            good.replacen('5', "4", 1),
            good.replacen("\t+\t", "\t?\t", 1),
            good.replace("k0_n00000", "k9_n00000"),
            good.split('\t').take(13).collect::<Vec<_>>().join("\t"),
        ] {
            assert!(Line::parse(&bad).is_err(), "{bad:?}");
        }
    }
}
