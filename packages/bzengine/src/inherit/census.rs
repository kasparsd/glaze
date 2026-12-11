//! The format census: what each column of the official log looks like, and how that compares with
//! the values Glaze ASSUMES (`bzkit::bzdone`, docs/protocol/spec.md §4 "ASSUMED values").
//!
//! The census reads the raw columns of every version 5 line with 14 columns, even one the strict
//! parser refuses (an upper-case hex digit, say), so a real difference shows up here instead of
//! only as an unparsed line.
//!
//! Shapes: `dashes(N)`, `digits(N)`, `hex(N)` (hex digits; `hex-upper(N)` or `hex-mixed(N)` if a
//! letter is not lower case), `text(N)`, `empty`. A chunkInfo is shown as `k5_n[hex(5)]`, a
//! chunkFileRef as `cf[hex(16)]` or `dashes(1)`, an fguid as its parts.

use super::report::{ActionCensus, Census, Verdict};
use crate::bzdone::{self as writer, FileFacts};
use bzkit::bzdone;
use std::collections::BTreeMap;

pub(crate) type Counts = BTreeMap<String, u64>;
/// Distinct values kept per counter; the rest go to `(other)`.
const CAP: usize = 50;

pub(crate) fn bump(m: &mut Counts, key: &str) {
    if let Some(v) = m.get_mut(key) {
        *v += 1;
    } else if m.len() < CAP {
        m.insert(key.to_string(), 1);
    } else {
        *m.entry("(other)".into()).or_insert(0) += 1;
    }
}

fn is_hex(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `lower`, `upper`, `mixed` or `no letters`, for a string of hex digits.
fn case_of(s: &str) -> Option<&'static str> {
    if !is_hex(s) {
        return None;
    }
    let lower = s.bytes().any(|b| (b'a'..=b'f').contains(&b));
    let upper = s.bytes().any(|b| (b'A'..=b'F').contains(&b));
    Some(match (lower, upper) {
        (true, false) => "lower",
        (false, true) => "upper",
        (true, true) => "mixed",
        (false, false) => "no letters",
    })
}

/// Shape of a column that is not hex.
pub(crate) fn shape(s: &str) -> String {
    let n = s.chars().count();
    if s.is_empty() {
        "empty".into()
    } else if s.bytes().all(|b| b == b'-') {
        format!("dashes({n})")
    } else if s.bytes().all(|b| b.is_ascii_digit()) {
        format!("digits({n})")
    } else {
        format!("text({n})")
    }
}

/// Shape of a column that should be hex.
pub(crate) fn hexshape(s: &str) -> String {
    let n = s.chars().count();
    match case_of(s) {
        Some("upper") => format!("hex-upper({n})"),
        Some("mixed") => format!("hex-mixed({n})"),
        Some(_) => format!("hex({n})"),
        None => shape(s),
    }
}

fn chunk_shape(s: &str) -> String {
    match (s.get(..4), s.get(4..)) {
        (Some(p), Some(rest)) if p.starts_with('k') && p.ends_with("_n") => {
            format!("{p}[{}]", hexshape(rest))
        }
        _ => shape(s),
    }
}

fn ref_shape(s: &str) -> String {
    match s.strip_prefix("cf") {
        Some(rest) => format!("cf[{}]", hexshape(rest)),
        None => shape(s),
    }
}

/// The fguid, split as spec §1 says: `4_h<24>_f<16>_d<8>_m<6>_c<3>_v<7>_t<4>`.
struct Fguid<'a> {
    prefix: &'a str,
    hguid: &'a str,
    file: &'a str,
    date: &'a str,
    time: &'a str,
    tail: [&'a str; 3],
}

fn split_fguid(s: &str) -> Option<Fguid<'_>> {
    if s.len() != 83 || !s.is_ascii() {
        return None;
    }
    let seps = [
        (27, "_f"),
        (45, "_d"),
        (55, "_m"),
        (63, "_c"),
        (68, "_v"),
        (77, "_t"),
    ];
    if s.get(1..3) != Some("_h") || seps.iter().any(|&(i, p)| s.get(i..i + 2) != Some(p)) {
        return None;
    }
    Some(Fguid {
        prefix: &s[..3],
        hguid: &s[3..27],
        file: &s[29..45],
        date: &s[47..55],
        time: &s[57..63],
        tail: [&s[65..68], &s[70..77], &s[79..83]],
    })
}

fn fguid_shape(s: &str) -> String {
    match split_fguid(s) {
        Some(f) => format!(
            "{}[{}]_f[{}]_d[{}]_m[{}]_c[{}]_v[{}]_t[{}]",
            f.prefix,
            hexshape(f.hguid),
            hexshape(f.file),
            shape(f.date),
            shape(f.time),
            shape(f.tail[0]),
            shape(f.tail[1]),
            shape(f.tail[2])
        ),
        None => shape(s),
    }
}

fn raw_or_shape(s: &str) -> String {
    if s.chars().count() <= 8 {
        s.to_string()
    } else {
        shape(s)
    }
}

#[derive(Default)]
pub(crate) struct CensusAcc {
    lines: u64,
    actions: BTreeMap<String, ActionCensus>,
    fguid_file_id: BTreeMap<String, Counts>,
    timestamp_vs_fguid: BTreeMap<String, Counts>,
    hex_case: BTreeMap<String, Counts>,
    hguids: Counts,
    create_vs_mod: Counts,
    deleted_vs_last: Counts,
}

fn hex_u64(s: &str) -> Option<u64> {
    if s.len() == 16 && is_hex(s) {
        u64::from_str_radix(s, 16).ok()
    } else {
        None
    }
}

impl CensusAcc {
    /// Record one version 5 line (14 columns).
    pub(crate) fn observe(&mut self, c: &[&str]) {
        debug_assert_eq!(c.len(), 14);
        self.lines += 1;
        let action = c[1].to_string();
        let a = self.actions.entry(action.clone()).or_default();
        a.lines += 1;
        let mut put = |name: &'static str, v: String| {
            bump(a.columns.entry(name).or_default(), &v);
        };
        put("flags", raw_or_shape(c[2]));
        put("timestamp", shape(c[3]));
        put("fguid", fguid_shape(c[4]));
        put("thread", raw_or_shape(c[5]));
        put("fileId", hexshape(c[6]));
        put("chunkInfo", chunk_shape(c[7]));
        put("sha1", hexshape(c[8]));
        put("createTime", hexshape(c[9]));
        put("modTime", hexshape(c[10]));
        put("chunkFileRef", ref_shape(c[11]));
        put(
            "size",
            if c[12].bytes().all(|b| b.is_ascii_digit()) && !c[12].is_empty() {
                "decimal".into()
            } else {
                shape(c[12])
            },
        );

        let cf = c[11].strip_prefix("cf").unwrap_or("");
        let fg = split_fguid(c[4]);
        let mut case = |col: &str, s: &str| {
            if let Some(k) = case_of(s) {
                bump(self.hex_case.entry(col.into()).or_default(), k);
            }
        };
        case("fileId", c[6]);
        case("sha1", c[8]);
        case("createTime", c[9]);
        case("modTime", c[10]);
        case("chunkFileRef", cf);
        case("chunkInfo", c[7].get(4..).unwrap_or(""));
        if let Some(f) = &fg {
            case("fguid hguid", f.hguid);
            case("fguid fileId", f.file);
            if is_hex(f.hguid) {
                bump(&mut self.hguids, f.hguid);
            }
        }

        if let Some(f) = &fg {
            let kind = c[7].get(..2).unwrap_or("?");
            let rel = if f.file.bytes().all(|b| b == b'-') {
                "dashes"
            } else {
                match hex_u64(f.file) {
                    None => "not 16 hex",
                    Some(0) => "zero",
                    Some(v) => {
                        let is_id = hex_u64(c[6]) == Some(v);
                        let is_cf = hex_u64(cf) == Some(v);
                        match (is_id, is_cf) {
                            (true, true) => "equals fileId and chunkFileRef",
                            (true, false) => "equals fileId",
                            (false, true) => "equals chunkFileRef",
                            _ => "other",
                        }
                    }
                }
            };
            bump(
                self.fguid_file_id
                    .entry(format!("{action} {kind}"))
                    .or_default(),
                rel,
            );
            let stamp = if f.date.bytes().all(|b| b.is_ascii_digit())
                && f.time.bytes().all(|b| b.is_ascii_digit())
            {
                if format!("{}{}", f.date, f.time) == c[3] {
                    "equals fguid date and time"
                } else {
                    "differs from fguid date and time"
                }
            } else {
                "fguid has no date and time"
            };
            bump(
                self.timestamp_vs_fguid.entry(action.clone()).or_default(),
                stamp,
            );
        }

        if c[1] == "+" {
            let rel = match (hex_u64(c[9]), hex_u64(c[10])) {
                (Some(x), Some(y)) if x == y => "create time equals modification time",
                (Some(x), Some(y)) if x < y => "create time before modification time",
                (Some(_), Some(_)) => "create time after modification time",
                _ => "a time is missing",
            };
            bump(&mut self.create_vs_mod, rel);
        }
    }

    pub(crate) fn deleted_vs_last(&mut self, label: &str) {
        bump(&mut self.deleted_vs_last, label);
    }

    pub(crate) fn finish(self, numbers: super::report::ChunkNumbers) -> Census {
        let mut c = Census {
            lines: self.lines,
            actions: self.actions,
            fguid_file_id: self.fguid_file_id,
            timestamp_vs_fguid: self.timestamp_vs_fguid,
            hex_case: self.hex_case,
            hguids: self.hguids,
            create_vs_mod: self.create_vs_mod,
            deleted_vs_last_version: self.deleted_vs_last,
            chunk_numbers: numbers,
            verdicts: Vec::new(),
        };
        c.verdicts = verdicts(&c);
        c
    }
}

// ---------------------------------------------------------------------------------------------
// Glaze's side
// ---------------------------------------------------------------------------------------------

/// The columns Glaze's own writer produces for each line kind, taken from the writer itself so
/// the verdicts follow the code, not a copy of it.
struct GlazeCols {
    whole: Vec<String>,
    part: Vec<String>,
    reasm: Vec<String>,
    del: Vec<String>,
}

fn glaze_cols() -> GlazeCols {
    let batch = format!(
        "4_h{}_f0000000000000000_d20261207_m225836_c001_v0001234_t0021",
        "a".repeat(24)
    );
    let fguid = writer::file_fguid(&batch, 0x1234, "20261207225836");
    let f = FileFacts {
        path: "/x",
        file_id: 0x1234,
        size: 5,
        create_ms: Some(1),
        mod_ms: 2,
    };
    let cols = |l: bzdone::Line| -> Vec<String> {
        l.encode()
            .unwrap_or_default()
            .split('\t')
            .map(str::to_string)
            .collect()
    };
    GlazeCols {
        whole: cols(writer::added_whole(&f, [0xab; 20], &fguid, "u08", false)),
        part: cols(writer::added_part(&f, 1, 0x5678, [0xab; 20], &fguid)),
        reasm: cols(writer::reassembled(&f, 3, &fguid)),
        del: cols(writer::deleted(
            "/x",
            0x1234,
            "20261208000000",
            "0123456789abcdef01234567",
            "003",
        )),
    }
}

fn kv(m: &Counts) -> String {
    if m.is_empty() {
        return "none".into();
    }
    m.iter()
        .map(|(k, v)| format!("{k} x{v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn col(c: &Census, action: &str, name: &str) -> Counts {
    c.actions
        .get(action)
        .and_then(|a| a.columns.get(name))
        .cloned()
        .unwrap_or_default()
}

/// matches / differs / not_seen: every observed key must be one of `ok`.
fn judge(id: &'static str, item: &str, glaze: String, observed: &Counts, ok: &[String]) -> Verdict {
    let status = if observed.is_empty() {
        "not_seen"
    } else if observed.keys().all(|k| ok.contains(k)) {
        "matches"
    } else {
        "differs"
    };
    Verdict {
        id,
        item: item.into(),
        glaze,
        status,
        observed: kv(observed),
    }
}

fn union(parts: &[Counts]) -> Counts {
    let mut out = Counts::new();
    for p in parts {
        for (k, v) in p {
            *out.entry(k.clone()).or_insert(0) += v;
        }
    }
    out
}

#[allow(clippy::too_many_lines)]
fn verdicts(c: &Census) -> Vec<Verdict> {
    let g = glaze_cols();
    let mut out = Vec::new();

    // flags and thread, per action Glaze writes.
    for (action, name, cols) in [
        ("+", "added", &g.whole),
        ("!", "reassembled", &g.reasm),
        ("-", "deleted", &g.del),
    ] {
        out.push(judge(
            "flags",
            &format!("flags on `{action}` ({name}) lines"),
            format!("`{}`", cols[2]),
            &col(c, action, "flags"),
            // `+` covers whole files (`m--`) and large-file parts (`---`).
            &if action == "+" {
                vec![cols[2].clone(), bzkit::bzdone::FLAGS_DEFAULT.to_string()]
            } else {
                vec![cols[2].clone()]
            },
        ));
    }
    for (action, name, cols) in [
        ("+", "added", &g.whole),
        ("!", "reassembled", &g.reasm),
        ("-", "deleted", &g.del),
    ] {
        out.push(judge(
            "thread",
            &format!("thread on `{action}` ({name}) lines"),
            format!("`{}`", cols[5]),
            &col(c, action, "thread"),
            // A whole file's thread is its request's number (`u00` to `u19` seen); parts are `u--`.
            &if action == "+" {
                (0..20)
                    .map(|n| format!("u{n:02}"))
                    .chain([bzkit::bzdone::THREAD_UPLOAD.to_string()])
                    .collect()
            } else {
                vec![cols[5].clone()]
            },
        ));
    }

    // Timestamp.
    let ts = union(&[
        col(c, "+", "timestamp"),
        col(c, "!", "timestamp"),
        col(c, "-", "timestamp"),
    ]);
    out.push(judge(
        "timestamp-shape",
        "timestamp column",
        shape(&g.whole[3]),
        &ts,
        &[shape(&g.whole[3])],
    ));
    let rel = c.timestamp_vs_fguid.get("+").cloned().unwrap_or_default();
    out.push(Verdict {
        id: "timestamp-utc",
        item: "timestamp is UTC".into(),
        glaze: "UTC, the fguid's date and time".into(),
        status: "unchecked",
        observed: format!(
            "the log has no zone; on `+` lines against the fguid's date and time: {}",
            kv(&rel)
        ),
    });

    // fguid.
    let rel = |key: &str| c.fguid_file_id.get(key).cloned().unwrap_or_default();
    out.push(judge(
        "fguid-whole",
        "fileId inside the fguid of a whole file (`+ k0`)",
        "the line's fileId".into(),
        &rel("+ k0"),
        &["equals fileId".into()],
    ));
    out.push(judge(
        "fguid-part",
        "fileId inside the fguid of a part (`+ k5`)",
        "the part's own `cf` id".into(),
        &rel("+ k5"),
        &["equals chunkFileRef".into()],
    ));
    out.push(judge(
        "fguid-reassembly",
        "fguid on `!` lines",
        fguid_shape(&g.reasm[4]),
        &col(c, "!", "fguid"),
        &[fguid_shape(&g.reasm[4])],
    ));
    out.push(judge(
        "fguid-deleted",
        "fguid on `-` lines",
        fguid_shape(&g.del[4]),
        &col(c, "-", "fguid"),
        &[fguid_shape(&g.del[4])],
    ));
    out.push(Verdict {
        id: "hguid",
        item: "hguid inside the fguids".into(),
        glaze: "this backup's own hguid".into(),
        status: "unchecked",
        observed: format!(
            "{} distinct: {}",
            c.hguids.len(),
            c.hguids
                .iter()
                .map(|(k, v)| format!("{k} x{v}"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    });

    // Fillers and chunk columns.
    for (action, name, cols) in [("!", "reassembled", &g.reasm), ("-", "deleted", &g.del)] {
        out.push(judge(
            "sha1-filler",
            &format!("SHA-1 column on `{action}` ({name}) lines"),
            shape(&cols[8]),
            &col(c, action, "sha1"),
            &[shape(&cols[8])],
        ));
    }
    out.push(judge(
        "sha1-added",
        "SHA-1 column on `+` lines",
        hexshape(&g.whole[8]),
        &col(c, "+", "sha1"),
        &[hexshape(&g.whole[8])],
    ));
    out.push(judge(
        "times-deleted-create",
        "create time on `-` lines",
        shape(&g.del[9]),
        &col(c, "-", "createTime"),
        &[shape(&g.del[9])],
    ));
    out.push(judge(
        "times-deleted-mod",
        "modification time on `-` lines",
        hexshape(&g.del[10]),
        &col(c, "-", "modTime"),
        &[hexshape(&g.del[10])],
    ));
    out.push(judge(
        "chunkinfo-added",
        "chunkInfo on `+` lines",
        format!(
            "{} or {}",
            chunk_shape(&g.whole[7]),
            chunk_shape(&g.part[7])
        ),
        &col(c, "+", "chunkInfo"),
        &[chunk_shape(&g.whole[7]), chunk_shape(&g.part[7])],
    ));
    out.push(judge(
        "chunkinfo-reassembly",
        "chunkInfo on `!` lines",
        chunk_shape(&g.reasm[7]),
        &col(c, "!", "chunkInfo"),
        &[chunk_shape(&g.reasm[7])],
    ));
    out.push(judge(
        "chunkinfo-deleted",
        "chunkInfo on `-` lines",
        format!("`{}`", g.del[7]),
        &col(c, "-", "chunkInfo"),
        &[chunk_shape(&g.del[7])],
    ));
    out.push(judge(
        "chunkref-added",
        "chunkFileRef on `+` lines",
        format!("{} or {}", ref_shape(&g.whole[11]), ref_shape(&g.part[11])),
        &col(c, "+", "chunkFileRef"),
        &[ref_shape(&g.whole[11]), ref_shape(&g.part[11])],
    ));
    for (action, cols) in [("!", &g.reasm), ("-", &g.del)] {
        out.push(judge(
            "chunkref-other",
            &format!("chunkFileRef on `{action}` lines"),
            ref_shape(&cols[11]),
            &col(c, action, "chunkFileRef"),
            &[ref_shape(&cols[11])],
        ));
    }
    let del = &c.deleted_vs_last_version;
    out.push(judge(
        "deleted-size-time",
        "size and modification time on `-` lines",
        "size 0 and dashes for both times (CONFIRMED, official client)".into(),
        del,
        &[
            "size differs from last version".into(),
            "mtime differs from last version".into(),
        ],
    ));

    // Chunk numbers.
    let n = &c.chunk_numbers;
    let from_zero = |id, item: &str, glaze: &str, hits: u64| Verdict {
        id,
        item: item.into(),
        glaze: glaze.into(),
        status: if n.large_files_completed == 0 {
            "not_seen"
        } else if hits == n.large_files_completed {
            "matches"
        } else {
            "differs"
        },
        observed: format!(
            "{hits} of {} completed large files",
            n.large_files_completed
        ),
    };
    out.push(from_zero(
        "parts-from-zero",
        "part numbers count from 0",
        "first part is `k5_n00000`",
        n.parts_start_at_zero,
    ));
    out.push(from_zero(
        "reassembly-count",
        "`k1_n` number is the part count",
        "number of parts",
        n.reassembly_count_equals_parts,
    ));

    // Hex case.
    let mut cases = Counts::new();
    for m in c.hex_case.values() {
        for (k, v) in m {
            *cases.entry(k.clone()).or_insert(0) += v;
        }
    }
    let status = if cases.contains_key("upper") || cases.contains_key("mixed") {
        "differs"
    } else if cases.contains_key("lower") {
        "matches"
    } else {
        "not_seen"
    };
    out.push(Verdict {
        id: "hex-case",
        item: "hex digits are lower case".into(),
        glaze: "lower case".into(),
        status,
        observed: kv(&cases),
    });

    // What the log cannot settle, or Glaze never writes.
    out.push(Verdict {
        id: "create-time",
        item: "create time of a file".into(),
        glaze: "the file's birth time, else its modification time".into(),
        status: "unchecked",
        observed: kv(&c.create_vs_mod),
    });
    for (action, why) in [
        ("=", "Glaze never writes `=` (no dedup across paths)"),
        ("x", "Glaze never writes `x` (no source says when)"),
    ] {
        let a = c.actions.get(action);
        out.push(Verdict {
            id: "unwritten-action",
            item: format!("`{action}` lines"),
            glaze: why.into(),
            status: if a.is_some() { "unchecked" } else { "not_seen" },
            observed: a.map_or_else(
                || "none".into(),
                |a| {
                    format!(
                        "{} line(s); flags {}; thread {}; fguid {}; sha1 {}; chunkInfo {}",
                        a.lines,
                        kv(a.columns.get("flags").unwrap_or(&Counts::new())),
                        kv(a.columns.get("thread").unwrap_or(&Counts::new())),
                        kv(a.columns.get("fguid").unwrap_or(&Counts::new())),
                        kv(a.columns.get("sha1").unwrap_or(&Counts::new())),
                        kv(a.columns.get("chunkInfo").unwrap_or(&Counts::new()))
                    )
                },
            ),
        });
    }
    out
}
