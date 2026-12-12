//! The Restore App's wire formats (CONFIRMED, bzrestore 10.0.4.1081 capture, `docs/protocol/spec.md`
//! section 6): the candidate-list "hunk" file, its tab-separated lines, and the zip that
//! `download_b1_files_from_vault` answers with. Pure parsing and building; no network.

use crate::catalog::{build_zip, read_zip};
use crate::{BzError, Result};
use chrono::{DateTime, Utc};
use sha1::{Digest, Sha1};

const PRELUDE: &[u8] = b"bzhnk001t_aaaaaa";

fn bad(m: &str) -> BzError {
    BzError::Format(format!("restore: {m}"))
}

/// One line of `candidate_list.txt`: a file the server holds a version of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// 16 hex.
    pub file_id: String,
    /// Column 5, `k<kind>_n<index, 5 hex>`. A whole file is `k0_n00000` (CONFIRMED, small files).
    /// A part of a large file is probably `k5_n<part>` and the reassembly record `k1_n<count>`, as
    /// in the `bz_done` log; no capture has a large file's candidate lines (UNKNOWN), so this is
    /// kept only to refuse anything that is not a whole file.
    pub chunk: String,
    /// The 83-character fguid the vault download asks for.
    pub fguid: String,
    /// 40 hex SHA-1 of the file's bytes.
    pub sha1: String,
    /// 16 hex: creation and modification times in Unix milliseconds (CONFIRMED: the captured
    /// line's value is the file's mtime to the millisecond).
    pub create: String,
    pub modified: String,
    pub size: u64,
    pub path: String,
}

/// Wrap a candidate list the way the server stores it: `bzhnk001t_aaaaaa`, `bzhnkZZA` and the
/// 16-digit total length, `bzhnk001` and the zip's 16-digit length, `bzhnkZZB`, the zip,
/// `bzhnksha` and the zip's SHA-1 (hex), `bzhnkend`. The SHA-1 covers the zip only (CONFIRMED).
#[must_use]
pub fn encode_hunk(zip: &[u8]) -> Vec<u8> {
    let total = 16 + 8 + 16 + 8 + 16 + 8 + zip.len() + 8 + 40 + 8;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(PRELUDE);
    out.extend_from_slice(
        format!("bzhnkZZA{total:016}bzhnk001{:016}bzhnkZZB", zip.len()).as_bytes(),
    );
    out.extend_from_slice(zip);
    out.extend_from_slice(b"bzhnksha");
    out.extend_from_slice(hex::encode(Sha1::digest(zip)).as_bytes());
    out.extend_from_slice(b"bzhnkend");
    out
}

/// Check a hunk file's framing and SHA-1 and return the zip inside.
///
/// # Errors
/// On a framing, length or SHA-1 mismatch.
pub fn decode_hunk(b: &[u8]) -> Result<Vec<u8>> {
    let num = |at: usize| -> Result<usize> {
        std::str::from_utf8(b.get(at..at + 16).ok_or_else(|| bad("hunk too short"))?)
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| bad("hunk length is not 16 digits"))
    };
    let tag = |at: usize, t: &[u8]| -> Result<()> {
        if b.get(at..at + t.len()) == Some(t) {
            Ok(())
        } else {
            Err(bad(&format!("hunk lacks {}", String::from_utf8_lossy(t))))
        }
    };
    tag(0, PRELUDE)?;
    tag(16, b"bzhnkZZA")?;
    let total = num(24)?;
    tag(40, b"bzhnk001")?;
    let zlen = num(48)?;
    tag(64, b"bzhnkZZB")?;
    if total != b.len() || 72 + zlen + 56 != b.len() {
        return Err(bad("hunk length fields disagree with its size"));
    }
    let zip = &b[72..72 + zlen];
    tag(72 + zlen, b"bzhnksha")?;
    let want = std::str::from_utf8(&b[80 + zlen..120 + zlen]).map_err(|_| bad("hunk sha"))?;
    tag(120 + zlen, b"bzhnkend")?;
    if hex::encode(Sha1::digest(zip)) != want {
        return Err(bad("hunk SHA-1 mismatch"));
    }
    Ok(zip.to_vec())
}

/// The hunk's `candidate_list.txt`, as the server wrote it.
///
/// # Errors
/// If the zip is bad or holds no list.
pub fn candidate_text(zip: &[u8]) -> Result<String> {
    let entries = read_zip(zip)?;
    let (_, data) = entries
        .iter()
        .find(|(n, _)| n == "candidate_list.txt")
        .ok_or_else(|| bad("no candidate_list.txt in the hunk"))?;
    Ok(String::from_utf8_lossy(data).into_owned())
}

/// Parse the hunk's `candidate_list.txt` (11 tab-separated columns per line).
///
/// # Errors
/// On a line with too few columns or a bad number.
pub fn parse_candidates(zip: &[u8]) -> Result<Vec<Candidate>> {
    let text = candidate_text(zip)?;
    let mut out = Vec::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let c: Vec<&str> = line.splitn(11, '\t').collect();
        if c.len() < 11 {
            return Err(bad("candidate line has fewer than 11 columns"));
        }
        out.push(Candidate {
            file_id: c[3].into(),
            chunk: c[4].into(),
            fguid: c[5].into(),
            sha1: c[6].into(),
            create: c[7].into(),
            modified: c[8].into(),
            size: c[9].parse().map_err(|_| bad("candidate size"))?,
            path: c[10].into(),
        });
    }
    Ok(out)
}

/// The zip of a candidate list (the emulator's side). One line per candidate.
///
/// # Errors
/// If the zip cannot be built.
pub fn build_candidate_zip(list: &[Candidate], when: DateTime<Utc>) -> Result<Vec<u8>> {
    let mut text = String::new();
    for c in list {
        text.push_str(&format!(
            "1\t5\ts--\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            c.file_id, c.chunk, c.fguid, c.sha1, c.create, c.modified, c.size, c.path
        ));
    }
    build_zip(&[("candidate_list.txt", text.as_bytes())], when)
}

/// One file of a vault download's `response.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultFile {
    pub fguid: String,
    pub ok: bool,
    pub reason: String,
    /// The file's bytes. The server decrypts them for a host without a private encryption key
    /// (CONFIRMED); with `aesKey`/`aesIv` set in the reply the file would be sealed (UNKNOWN).
    pub data: Option<Vec<u8>>,
    pub sealed: bool,
}

/// Read a `download_b1_files_from_vault` reply: `<fguid>.dat` per file plus `response.json`.
///
/// # Errors
/// On a malformed zip or `response.json`.
pub fn read_vault_zip(zip: &[u8]) -> Result<Vec<VaultFile>> {
    let entries = read_zip(zip)?;
    let (_, rj) = entries
        .iter()
        .find(|(n, _)| n == "response.json")
        .ok_or_else(|| bad("vault reply has no response.json"))?;
    let j: serde_json::Value = serde_json::from_slice(rj).map_err(|e| bad(&e.to_string()))?;
    let mut out = Vec::new();
    for f in j["listOfFileIdsToRestore"].as_array().into_iter().flatten() {
        let fguid = f["fguid"].as_str().unwrap_or("").to_string();
        let data = entries
            .iter()
            .find(|(n, _)| *n == format!("{fguid}.dat"))
            .map(|(_, d)| d.clone());
        out.push(VaultFile {
            ok: f["result"].as_bool().unwrap_or(false),
            reason: f["reason"].as_str().unwrap_or("").to_string(),
            sealed: !f["aesKey"].is_null() || !f["aesIv"].is_null(),
            fguid,
            data,
        });
    }
    Ok(out)
}

/// Build a vault reply (the emulator's side): `(fguid, bytes)` per file that is present.
///
/// # Errors
/// If the zip cannot be built.
pub fn build_vault_zip(
    files: &[(String, Option<Vec<u8>>)],
    when: DateTime<Utc>,
) -> Result<Vec<u8>> {
    let list: Vec<serde_json::Value> = files
        .iter()
        .map(|(g, d)| {
            serde_json::json!({
                "aesIv": null, "aesKey": null, "fguid": g,
                "code": if d.is_some() { "ok" } else { "not_found" },
                "reason": if d.is_some() { "ok" } else { "not_found" },
                "result": d.is_some(),
            })
        })
        .collect();
    let rj = serde_json::to_vec(&serde_json::json!({"listOfFileIdsToRestore": list}))
        .map_err(|e| bad(&e.to_string()))?;
    let names: Vec<String> = files
        .iter()
        .filter(|(_, d)| d.is_some())
        .map(|(g, _)| format!("{g}.dat"))
        .collect();
    let mut entries: Vec<(&str, &[u8])> = Vec::new();
    let mut i = 0;
    for (_, d) in files {
        if let Some(d) = d {
            entries.push((names[i].as_str(), d.as_slice()));
            i += 1;
        }
    }
    entries.push(("response.json", &rj));
    build_zip(&entries, when)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(n: u8) -> Candidate {
        Candidate {
            file_id: format!("{:016x}", 0xd40 + u64::from(n)),
            chunk: "k0_n00000".into(),
            fguid: "x".repeat(83),
            sha1: "ab".repeat(20),
            create: "0".repeat(16),
            modified: "1".repeat(16),
            size: 40 + u64::from(n),
            path: format!("/tmp/synthetic/file {n}.txt"),
        }
    }

    #[test]
    fn hunk_round_trip_and_tamper() {
        let list = vec![cand(0), cand(1)];
        let zip = build_candidate_zip(&list, Utc::now()).unwrap();
        let hunk = encode_hunk(&zip);
        assert_eq!(
            parse_candidates(&decode_hunk(&hunk).unwrap()).unwrap(),
            list
        );
        let mut t = hunk.clone();
        t[80] ^= 1;
        assert!(decode_hunk(&t).is_err());
        assert!(decode_hunk(&hunk[..hunk.len() - 1]).is_err());
    }

    #[test]
    fn vault_zip_round_trip() {
        let files = vec![
            ("g1".to_string(), Some(b"hello".to_vec())),
            ("g2".to_string(), None),
        ];
        let got = read_vault_zip(&build_vault_zip(&files, Utc::now()).unwrap()).unwrap();
        assert_eq!(got.len(), 2);
        assert!(got[0].ok && got[0].data.as_deref() == Some(&b"hello"[..]) && !got[0].sealed);
        assert!(!got[1].ok && got[1].data.is_none());
    }
}
