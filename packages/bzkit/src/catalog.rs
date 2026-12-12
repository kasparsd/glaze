//! What the official client publishes after a backup pass besides the data itself: the combined
//! log (`upload_bzcomb`), the backup-state extras (`upload_backup_state_extras`), the host
//! testimony (`host_testimony`) and the log check (`filecheck`). Pure builders and checkers;
//! the requests are in [`crate::live_client`].
//!
//! Evidence labels follow docs/protocol/spec.md section 9: CONFIRMED means seen in the
//! 2026-12-10/11 captures of the official 10.0.4.1081 Windows client (12 combs, 3 extras
//! pushes, 55 testimonies, 24 file checks; every comb here was decrypted and re-derived byte for
//! byte), ASSUMED means a value only a Windows client showed that Glaze fills in its own way.

use crate::crypto;
use crate::error::{BzError, Result};
use crate::livewire::{self, jamcrc32, sha1_hex};
use chrono::{DateTime, Datelike, Timelike, Utc};
use flate2::{
    read::DeflateDecoder, read::ZlibDecoder, write::DeflateEncoder, write::ZlibEncoder, Compression,
};
use rand::RngCore;
use rsa::{Pkcs1v15Encrypt, RsaPrivateKey, RsaPublicKey};
use std::io::{Read, Write};

const BZFF_HEADER: usize = 80;
const BZEND_LEN: usize = 10; // "qbzend" + 4 bytes of JAMCRC
const COMB_MAGIC: &str = "bzcf_vr1";
const COMB_END: &str = "bzcf_end";

// ---------------------------------------------------------------------------------------------
// The catalog chunk: a bzff32 chunk with a dashed header
// ---------------------------------------------------------------------------------------------

/// The 80-byte header of a catalog chunk (CONFIRMED): `bzff32`, the type digit, `_`, the hguid,
/// then 43 dashes (no fileId, no timestamp, flags `-------------_n___`).
fn catalog_header(type_digit: u8, hguid: &str) -> Result<String> {
    if hguid.len() != 24 || !hguid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BzError::Format("hguid must be 24 hex characters".into()));
    }
    let h = format!("bzff32{type_digit}_{hguid}{}_n___", "-".repeat(43));
    debug_assert_eq!(h.len(), BZFF_HEADER);
    Ok(h)
}

/// `<8 hex: len(line)+1>_<line>` NUL `data` sealed into a catalog chunk. Type digit `1`: the
/// plaintext is zlib (level 6) compressed (CONFIRMED for combs and extras).
///
/// # Errors
/// On a bad hguid or a failed encryption.
pub fn build_catalog_chunk(
    hguid: &str,
    line: &str,
    data: &[u8],
    public_key: &RsaPublicKey,
) -> Result<Vec<u8>> {
    let header = catalog_header(1, hguid)?;
    let mut inner = format!("{:08x}_{line}", line.len() + 1).into_bytes();
    inner.push(0);
    inner.extend_from_slice(data);
    let mut z = ZlibEncoder::new(Vec::new(), Compression::new(6));
    z.write_all(&inner)?;
    let body = z.finish()?;
    let mut key_iv = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut key_iv);
    let ct = crypto::aes_encrypt(&body, &key_iv[..16], &key_iv[16..])?;
    let sealed = public_key
        .encrypt(&mut rand::rngs::OsRng, Pkcs1v15Encrypt, &key_iv)
        .map_err(|e| BzError::Crypto(format!("RSA envelope failed: {e}")))?;
    let mut chunk = Vec::with_capacity(BZFF_HEADER + sealed.len() + ct.len() + BZEND_LEN);
    chunk.extend_from_slice(header.as_bytes());
    chunk.extend_from_slice(&sealed);
    chunk.extend_from_slice(&ct);
    chunk.extend_from_slice(b"qbzend");
    let crc = jamcrc32(&chunk);
    chunk.extend_from_slice(&crc.to_le_bytes());
    Ok(chunk)
}

/// Open a catalog chunk: the record line and the data after the NUL.
///
/// # Errors
/// If the chunk is malformed, its trailer is wrong or the key does not open it.
pub fn open_catalog_chunk(chunk: &[u8], key: &RsaPrivateKey) -> Result<(String, Vec<u8>)> {
    if chunk.len() < BZFF_HEADER + 256 + BZEND_LEN || !chunk.starts_with(b"bzff32") {
        return Err(BzError::Format("not a bzff32 chunk".into()));
    }
    if !livewire::verify_bzff_trailer(chunk) {
        return Err(BzError::Format("bzff trailer mismatch".into()));
    }
    let digit = chunk[6];
    let body = &chunk[BZFF_HEADER..chunk.len() - BZEND_LEN];
    let key_iv = key
        .decrypt(Pkcs1v15Encrypt, &body[..256])
        .map_err(|e| BzError::Crypto(format!("RSA open failed: {e}")))?;
    if key_iv.len() != 32 {
        return Err(BzError::Crypto("sealed key is not 32 bytes".into()));
    }
    let plain = crypto::aes_decrypt(&body[256..], &key_iv[..16], &key_iv[16..])?;
    let inner = if digit == b'1' {
        let mut out = Vec::new();
        ZlibDecoder::new(&plain[..]).read_to_end(&mut out)?;
        out
    } else {
        plain
    };
    let n = inner
        .get(..8)
        .and_then(|b| std::str::from_utf8(b).ok())
        .and_then(|s| usize::from_str_radix(s, 16).ok())
        .ok_or_else(|| BzError::Format("record length prefix".into()))?;
    if inner.get(8 + n) != Some(&0) || inner.get(8) != Some(&b'_') {
        return Err(BzError::Format("record does not end at a NUL".into()));
    }
    let line = String::from_utf8_lossy(&inner[9..8 + n]).into_owned();
    Ok((line, inner[8 + n + 1..].to_vec()))
}

fn dashes(n: usize) -> String {
    "-".repeat(n)
}

/// The `bz_done`-style record of a catalog item (CONFIRMED, combs and extras): a `+` line with
/// every identity column dashed. `size` is the item's own size, `path` where it lives locally.
#[must_use]
pub fn catalog_record_line(
    now: DateTime<Utc>,
    cluster: &str,
    hguid: &str,
    size: u64,
    path: &str,
) -> String {
    [
        "5".to_string(),
        "+".into(),
        "---".into(),
        timestamp14(now),
        format!(
            "r_h{hguid}_f{}_d{}_m{}_c{cluster}_v{}_t{}",
            dashes(16),
            dashes(8),
            dashes(6),
            dashes(7),
            dashes(4)
        ),
        "u--".into(),
        dashes(16),
        "k-_n-----".into(),
        dashes(40),
        dashes(16),
        dashes(16),
        "-".into(),
        size.to_string(),
        path.into(),
    ]
    .join("\t")
}

/// `YYYYMMDDHHMMSS` in UTC.
#[must_use]
pub fn timestamp14(t: DateTime<Utc>) -> String {
    format!(
        "{:04}{:02}{:02}{:02}{:02}{:02}",
        t.year(),
        t.month(),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

// ---------------------------------------------------------------------------------------------
// A tiny zip: one entry, raw deflate (CONFIRMED layout)
// ---------------------------------------------------------------------------------------------

/// Standard CRC-32 (the zip one).
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    !jamcrc32(data)
}

fn dos_time(t: DateTime<Utc>) -> (u16, u16) {
    let year = u16::try_from((t.year() - 1980).clamp(0, 127)).unwrap_or(0);
    let time = (u16::try_from(t.hour()).unwrap_or(0) << 11)
        | (u16::try_from(t.minute()).unwrap_or(0) << 5)
        | u16::try_from(t.second() / 2).unwrap_or(0);
    let date = (year << 9)
        | (u16::try_from(t.month()).unwrap_or(1) << 5)
        | u16::try_from(t.day()).unwrap_or(1);
    (time, date)
}

/// A zip file made of the given entries, in order. Layout as the official client writes it
/// (CONFIRMED): deflate (level 6), version 20, flags 0, no data descriptor, no extra field,
/// central directory made-by 0, internal attributes 1, external 0, no comment. The entry time is
/// `when` (UTC in the capture; the zone is ASSUMED).
///
/// # Errors
/// On a compression failure.
pub fn build_zip(entries: &[(&str, &[u8])], when: DateTime<Utc>) -> Result<Vec<u8>> {
    let (time, date) = dos_time(when);
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::new(6));
        enc.write_all(data)?;
        let packed = enc.finish()?;
        let crc = crc32(data);
        let offset =
            u32::try_from(out.len()).map_err(|_| BzError::Format("zip too large".into()))?;
        let (csize, usize_) = (packed.len() as u32, data.len() as u32);
        let nlen = name.len() as u16;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&time.to_le_bytes());
        out.extend_from_slice(&date.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&csize.to_le_bytes());
        out.extend_from_slice(&usize_.to_le_bytes());
        out.extend_from_slice(&nlen.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&packed);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // made by
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&8u16.to_le_bytes());
        central.extend_from_slice(&time.to_le_bytes());
        central.extend_from_slice(&date.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&csize.to_le_bytes());
        central.extend_from_slice(&usize_.to_le_bytes());
        central.extend_from_slice(&nlen.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&1u16.to_le_bytes()); // internal attributes
        central.extend_from_slice(&0u32.to_le_bytes()); // external attributes
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

/// The entries of a zip written by [`build_zip`] or the official client (name, bytes), read
/// from the central directory and checked against each entry's CRC.
///
/// # Errors
/// On a malformed or unsupported zip.
pub fn read_zip(zip: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let bad = |m: &str| BzError::Format(format!("zip: {m}"));
    let u16at = |o: usize| -> Result<usize> {
        zip.get(o..o + 2)
            .map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
            .ok_or_else(|| bad("short"))
    };
    let u32at = |o: usize| -> Result<usize> {
        zip.get(o..o + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
            .ok_or_else(|| bad("short"))
    };
    if zip.len() < 22 {
        return Err(bad("too short"));
    }
    let eocd = zip.len() - 22;
    if u32at(eocd)? != 0x0605_4b50 {
        return Err(bad("no end record"));
    }
    let count = u16at(eocd + 10)?;
    let mut at = u32at(eocd + 16)?;
    let mut out = Vec::new();
    for _ in 0..count {
        if u32at(at)? != 0x0201_4b50 {
            return Err(bad("bad central entry"));
        }
        let method = u16at(at + 10)?;
        let crc = u32at(at + 16)?;
        let csize = u32at(at + 20)?;
        let nlen = u16at(at + 28)?;
        let xlen = u16at(at + 30)?;
        let clen = u16at(at + 32)?;
        let local = u32at(at + 42)?;
        let name = String::from_utf8_lossy(
            zip.get(at + 46..at + 46 + nlen)
                .ok_or_else(|| bad("name"))?,
        )
        .into_owned();
        if u32at(local)? != 0x0403_4b50 {
            return Err(bad("bad local header"));
        }
        let start = local + 30 + u16at(local + 26)? + u16at(local + 28)?;
        let packed = zip.get(start..start + csize).ok_or_else(|| bad("data"))?;
        let data = match method {
            0 => packed.to_vec(),
            8 => {
                let mut d = Vec::new();
                DeflateDecoder::new(packed).read_to_end(&mut d)?;
                d
            }
            _ => return Err(bad("unsupported method")),
        };
        if crc32(&data) as usize != crc {
            return Err(bad("crc mismatch"));
        }
        out.push((name, data));
        at += 46 + nlen + xlen + clen;
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// bz_comb
// ---------------------------------------------------------------------------------------------

/// The index the zip inside a comb carries: every `bz_done` line, in order, cut to 12 columns
/// (CONFIRMED on 12 combs, 2,000 files with unicode names and `-`, `!` and `=` lines): the
/// created and modified times (columns 9 and 10) are dropped and the path becomes its extension
/// (what follows the last `.` of the last path component, else `.`). `#` bloat lines are left
/// out. Every line ends in a newline. The extension follows the official client's rule
/// ([`index_extension`]; static analysis of `bztransmit.exe`, no wire sample has an upper-case or
/// dot-leading name).
#[must_use]
pub fn index_body(bz_done: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(bz_done);
    let mut out = String::new();
    for line in text.split('\n') {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != 14 || cols[0] == "#" {
            continue;
        }
        let ext = index_extension(cols[13]);
        for c in cols[..9]
            .iter()
            .chain([&cols[11], &cols[12], &ext.as_str()])
        {
            out.push_str(c);
            out.push('\t');
        }
        out.pop();
        out.push('\n');
    }
    out.into_bytes()
}

/// The extension column of an index line for a path (docs/protocol/spec.md section 9, R20; the
/// official client's rule from static analysis of `bztransmit.exe` 10.0.4.1081):
///
/// - the text after the last `.` of the last path component (`/`, `\\` and a tab end the scan);
/// - lower-cased for ASCII `A`-`Z` only (bytes of 128 and above, such as `\u{c9}`, are untouched);
/// - `.bashrc` gives `bashrc`, `archive.tar.gz` gives `gz`;
/// - no `.` in the last component, or a trailing `.` (empty extension), gives `.`.
///
/// UNKNOWN: the client's scan has a bound of 100 (`0x64`) whose meaning is unresolved, so an
/// extension far from the end of a very long path may be `.` officially; Glaze does not copy it.
#[must_use]
pub fn index_extension(path: &str) -> String {
    let name = path.rsplit(['\\', '/', '\t']).next().unwrap_or("");
    match name.rsplit_once('.') {
        Some((_, ext)) if !ext.is_empty() => ext.to_ascii_lowercase(),
        _ => ".".to_string(),
    }
}

/// A built comb and the numbers `filecheck` repeats.
#[derive(Clone, Debug)]
pub struct Comb {
    /// The `bz_comb_YYYYMMDD_1.bzcf` file.
    pub bytes: Vec<u8>,
    /// SHA-1 of the whole file (what `bz_comb_inventory` reports).
    pub sha1: String,
    /// The bzff chunk: its SHA-1, JAMCRC (the chunk's own trailer, CONFIRMED) and length.
    pub chunk_sha1: String,
    pub chunk_crc: u32,
    pub chunk_len: usize,
    /// The zip's length and the SHA-1 of the index body (without its first line).
    pub zip_len: usize,
    pub index_sha1: String,
    /// The `bz_done` bytes inside, bloat included.
    pub bz_done_len: usize,
}

/// Build the comb of one day's `bz_done` file (the whole file, bloat lines included).
///
/// Layout (CONFIRMED): `bzcf_vr1`, hguid (24), date (8), `bzx` + 9 hex (chunk length), `bzy` +
/// 9 hex (zip length), `bsbsbsbs`, the chunk, the zip, `bzcf_end`, then 40 hex of the SHA-1 of
/// everything before those 40 characters. The chunk holds a record line, a NUL and the file;
/// the zip holds `bz_index_<date>.dat`: `# bzindex_sha1_<sha1 of the body>__bz_done_sha1_<sha1
/// of the chunk>` and the body from [`index_body`].
///
/// # Errors
/// On a bad hguid, key or compression failure.
pub fn build_comb(
    hguid: &str,
    cluster: &str,
    day: &str,
    now: DateTime<Utc>,
    local_path: &str,
    bz_done: &[u8],
    public_key: &RsaPublicKey,
) -> Result<Comb> {
    if day.len() != 8 || !day.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BzError::Format("day must be YYYYMMDD".into()));
    }
    let record = catalog_record_line(now, cluster, hguid, bz_done.len() as u64, local_path);
    let chunk = build_catalog_chunk(hguid, &record, bz_done, public_key)?;
    let body = index_body(bz_done);
    let index_sha1 = sha1_hex(&body);
    let chunk_sha1 = sha1_hex(&chunk);
    let mut index =
        format!("# bzindex_sha1_{index_sha1}__bz_done_sha1_{chunk_sha1}\n").into_bytes();
    index.extend_from_slice(&body);
    let zip = build_zip(&[(&format!("bz_index_{day}.dat"), &index)], now)?;
    let mut bytes = Vec::with_capacity(chunk.len() + zip.len() + 100);
    bytes.extend_from_slice(COMB_MAGIC.as_bytes());
    bytes.extend_from_slice(hguid.as_bytes());
    bytes.extend_from_slice(day.as_bytes());
    bytes.extend_from_slice(
        format!("bzx{:09x}bzy{:09x}bsbsbsbs", chunk.len(), zip.len()).as_bytes(),
    );
    bytes.extend_from_slice(&chunk);
    bytes.extend_from_slice(&zip);
    bytes.extend_from_slice(COMB_END.as_bytes());
    let tail = sha1_hex(&bytes);
    bytes.extend_from_slice(tail.as_bytes());
    Ok(Comb {
        sha1: sha1_hex(&bytes),
        chunk_crc: u32::from_le_bytes(chunk[chunk.len() - 4..].try_into().unwrap_or([0; 4])),
        chunk_len: chunk.len(),
        chunk_sha1,
        zip_len: zip.len(),
        index_sha1,
        bz_done_len: bz_done.len(),
        bytes,
    })
}

/// The parts of a comb, checked: the trailer SHA-1 and the lengths.
#[derive(Debug)]
pub struct ParsedComb<'a> {
    pub hguid: &'a str,
    pub day: &'a str,
    pub chunk: &'a [u8],
    pub zip: &'a [u8],
}

/// Split and check a comb file.
///
/// # Errors
/// If the layout, the lengths or the trailer SHA-1 are wrong.
pub fn parse_comb(bytes: &[u8]) -> Result<ParsedComb<'_>> {
    let bad = |m: &str| BzError::Format(format!("bzcf: {m}"));
    const HEAD: usize = 8 + 24 + 8 + 12 + 12 + 8;
    if bytes.len() < HEAD + 48 || !bytes.starts_with(COMB_MAGIC.as_bytes()) {
        return Err(bad("not a bzcf"));
    }
    let text = |a: usize, b: usize| std::str::from_utf8(&bytes[a..b]).map_err(|_| bad("not ascii"));
    let hguid = text(8, 32)?;
    let day = text(32, 40)?;
    let hex9 = |at: usize, tag: &str| -> Result<usize> {
        let s = text(at, at + 12)?;
        s.strip_prefix(tag)
            .and_then(|h| usize::from_str_radix(h, 16).ok())
            .ok_or_else(|| bad("bad length field"))
    };
    let (x, y) = (hex9(40, "bzx")?, hex9(52, "bzy")?);
    if text(64, 72)? != "bsbsbsbs" {
        return Err(bad("missing bsbsbsbs"));
    }
    if bytes.len() != HEAD + x + y + 48 {
        return Err(bad("lengths do not add up"));
    }
    let end = bytes.len() - 48;
    if &bytes[end..end + 8] != COMB_END.as_bytes() {
        return Err(bad("missing bzcf_end"));
    }
    if text(end + 8, bytes.len())? != sha1_hex(&bytes[..bytes.len() - 40]) {
        return Err(bad("trailer SHA-1 mismatch"));
    }
    Ok(ParsedComb {
        hguid,
        day,
        chunk: &bytes[HEAD..HEAD + x],
        zip: &bytes[HEAD + x..HEAD + x + y],
    })
}

/// Everything a server can derive from a comb: the `bz_done` bytes, and whether the index in the
/// zip agrees with them (what the real server must check before it restores or inherits).
///
/// # Errors
/// If the comb, its chunk or its zip is wrong, or the index does not match the file.
pub fn open_comb(bytes: &[u8], key: &RsaPrivateKey) -> Result<(String, Vec<u8>)> {
    let p = parse_comb(bytes)?;
    let (record, bz_done) = open_catalog_chunk(p.chunk, key)?;
    let cols: Vec<&str> = record.split('\t').collect();
    if cols.len() != 14 || cols[1] != "+" || cols[12] != bz_done.len().to_string() {
        return Err(BzError::Format(
            "bzcf: record does not describe the file".into(),
        ));
    }
    let entries = read_zip(p.zip)?;
    let [(name, index)] = &entries[..] else {
        return Err(BzError::Format(
            "bzcf: the zip holds more or fewer than one entry".into(),
        ));
    };
    if *name != format!("bz_index_{}.dat", p.day) {
        return Err(BzError::Format("bzcf: index entry name".into()));
    }
    let nl = index
        .iter()
        .position(|&b| b == b'\n')
        .ok_or_else(|| BzError::Format("bzcf: index has no header".into()))?;
    let body = &index[nl + 1..];
    let want = format!(
        "# bzindex_sha1_{}__bz_done_sha1_{}",
        sha1_hex(body),
        sha1_hex(p.chunk)
    );
    if index[..nl] != *want.as_bytes() {
        return Err(BzError::Format("bzcf: index header does not match".into()));
    }
    if body != index_body(&bz_done) {
        return Err(BzError::Format(
            "bzcf: index does not match the bz_done file".into(),
        ));
    }
    Ok((p.day.to_string(), bz_done))
}

/// A `#` line the client appends to a `bz_done` file when its comb would be smaller than the
/// last one sent (CONFIRMED in `bztransmit`'s log and in the files: "NOW_BLOATING"; the line
/// shape is CONFIRMED, the 39 random hex digits and the random path tail are random).
#[must_use]
pub fn bloat_line(hguid: &str, cluster: &str, now: DateTime<Utc>) -> String {
    let mut r = [0u8; 40];
    rand::rngs::OsRng.fill_bytes(&mut r);
    let rh = hex::encode(r);
    let ms = format!("{:016x}", now.timestamp_millis());
    [
        "#".to_string(),
        "+".into(),
        "b--".into(),
        timestamp14(now),
        format!(
            "r_h{hguid}_f{}_d{}_m{}_c{cluster}_v{}_t{}",
            dashes(16),
            dashes(8),
            dashes(6),
            dashes(7),
            dashes(4)
        ),
        "u--".into(),
        "0123456789abcdef".into(),
        "k-_n-----".into(),
        format!("g{}", &rh[..39]),
        ms.clone(),
        ms,
        "-".into(),
        "1".into(),
        format!("C:\\zzz_bloat_yyy\\0000000000000000\\{}", &rh[39..71]),
    ]
    .join("\t")
}

// ---------------------------------------------------------------------------------------------
// filecheck
// ---------------------------------------------------------------------------------------------

/// One `<verify>` of a `filecheck` request: the numbers of one sent comb (CONFIRMED; the same
/// ones the client keeps in `bz_sent/bz_done_<date>_1_stats.xml`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verify {
    pub day: String,
    pub crc_bzff: u32,
    pub sha1_bzff: String,
    pub bytes_bzcf: usize,
    pub sha1_bzcf: String,
    pub bytes_bzindex: usize,
    pub sha1_bzindex: String,
    pub bytes_orig: usize,
}

impl Verify {
    #[must_use]
    pub fn of(day: &str, c: &Comb) -> Self {
        Verify {
            day: day.into(),
            crc_bzff: c.chunk_crc,
            sha1_bzff: c.chunk_sha1.clone(),
            bytes_bzcf: c.bytes.len(),
            sha1_bzcf: c.sha1.clone(),
            bytes_bzindex: c.zip_len,
            sha1_bzindex: c.index_sha1.clone(),
            bytes_orig: c.bz_done_len,
        }
    }
}

/// The `bzdata` XML of `filecheck` (CONFIRMED): the version and the account's login, then one
/// `<verify>` per day that has a sent comb. `\n` after every element.
#[must_use]
pub fn filecheck_xml(hguid: &str, version: &str, bzlogin: &str, verifies: &[Verify]) -> String {
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<filecheck>\n");
    x.push_str(&format!(
        "<metainfo hguid=\"{hguid}\" version=\"{version}\" bzlogin=\"{}\" />\n",
        xml_attr(bzlogin)
    ));
    for v in verifies {
        x.push_str(&format!(
            "<verify filename=\"bz_done_{}_1.bzff\" crcbzff=\"{}\" sha1_bzff=\"{}\" numbytesbzcf=\"{}\" sha1_bzcf=\"{}\" numbytes_bzindex=\"{}\" sha1_bzindex=\"{}\" numbytesorig=\"{}\" />\n",
            v.day, v.crc_bzff, v.sha1_bzff, v.bytes_bzcf, v.sha1_bzcf, v.bytes_bzindex, v.sha1_bzindex, v.bytes_orig
        ));
    }
    x.push_str("</filecheck>\n");
    x
}

/// What a `filecheck` reply says: clean or not, and anything the server added.
///
/// **Information, never an order (R22).** The official client acts on a non-clean reply only
/// inside a safety-freeze healing pass; in an ordinary pass it just logs it (CONFIRMED on the
/// wire: three machines sent the same non-clean check pass after pass and changed nothing). Glaze
/// does the same: it reads these fields so they can be logged, and no code applies them.
/// `remove_from_all_bzdone`, `bzcomb_shrunk` and the `age_*_out_in_all_bzdone` instructions are
/// listed in [`FilecheckReply::instructions`] by name only and are never executed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilecheckReply {
    pub clean: bool,
    pub frozen: Option<String>,
    /// Each `<verify_failed filename=".." reason=".."/>` (CONFIRMED: `wrong_size_bz_comb_<n>`).
    pub failed: Vec<(String, String)>,
    /// The names of any other element the reply carried (instructions such as
    /// `remove_from_all_bzdone`; none was ever seen on the wire). For the log only.
    pub instructions: Vec<String>,
}

impl FilecheckReply {
    /// One line for the log when the reply is not clean (or carries anything unexpected), else
    /// `None`. Never contains a secret: file names, reasons and element names only.
    #[must_use]
    pub fn describe(&self) -> Option<String> {
        if self.clean
            && self.frozen.is_none()
            && self.failed.is_empty()
            && self.instructions.is_empty()
        {
            return None;
        }
        let mut parts = vec![format!(
            "file check not clean (file_check_is_clean={}, safety_frozen={})",
            self.clean,
            self.frozen.as_deref().unwrap_or("not_frozen")
        )];
        for (file, reason) in &self.failed {
            parts.push(format!("{file}: {reason}"));
        }
        if !self.instructions.is_empty() {
            parts.push(format!(
                "instructions ignored: {}",
                self.instructions.join(", ")
            ));
        }
        Some(parts.join("; "))
    }
}

/// Read `<filecheckresponse><metainfo file_check_is_clean=".." safety_frozen=".." /> ..`.
#[must_use]
pub fn parse_filecheck_reply(xml: &str) -> FilecheckReply {
    let a = livewire::xml_attributes(xml, "metainfo");
    let mut failed = Vec::new();
    let mut instructions = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        match name.as_str() {
            "" | "filecheckresponse" | "metainfo" => {}
            "verify_failed" => {
                // Only the element's own tag, so a later element's attributes are not mixed in.
                let tag = rest.split('>').next().unwrap_or("");
                let at = livewire::xml_attributes(
                    &format!("<verify_failed{}>", &tag[name.len()..]),
                    "verify_failed",
                );
                failed.push((
                    at.get("filename").cloned().unwrap_or_default(),
                    at.get("reason").cloned().unwrap_or_default(),
                ));
            }
            _ if !name.starts_with('?') && !instructions.contains(&name) => {
                instructions.push(name.clone());
            }
            _ => {}
        }
    }
    FilecheckReply {
        clean: a.get("file_check_is_clean").map(String::as_str) == Some("true"),
        frozen: a
            .get("safety_frozen")
            .filter(|f| f.as_str() != "not_frozen")
            .cloned(),
        failed,
        instructions,
    }
}

// ---------------------------------------------------------------------------------------------
// host_testimony
// ---------------------------------------------------------------------------------------------

/// One volume of a testimony. Glaze reports the volumes it backs up. The guid is `v`, a 3-hex
/// short id and a 24-character hguid-style id (CONFIRMED by the official client's code); the
/// `<mountpoint>` fields follow the macOS writer by static analysis (INFERRED, no wire sample).
#[derive(Clone, Debug)]
pub struct Volume {
    pub guid: String,
    /// The mount point with its trailing separator (`/`, `/Volumes/Photos SSD/`, `C:\`).
    pub mount_point: String,
    /// `typeOfVolumeTwoCharCode`: `gm` for a general-media volume.
    pub type_code: String,
    /// The volume's own name (`user_readable_name`): `Macintosh HD`, `Photos SSD`, `C:`.
    pub name: String,
    /// The real filesystem name (`apfs`, `exfat`); empty when unknown.
    pub filesystem: String,
    /// `Internal`, `External`, `Network` (macOS) or `Fixed` (the Windows capture).
    pub kind: String,
    pub boot: bool,
    pub included: bool,
    pub last_uploaded_gmt: String,
    pub sel_files: u64,
    pub sel_bytes: u64,
    pub remaining_files: u64,
    pub remaining_bytes: u64,
    pub free: u64,
    pub used: u64,
    pub total: u64,
}

#[derive(Clone, Debug)]
pub struct Testimony {
    pub hguid: String,
    pub version: String,
    pub cluster: String,
    pub ibs_code: String,
    pub nqhost: String,
    pub nqhost_dirty: bool,
    pub plat: String,
    pub backup_stage: String,
    pub sel_files: u64,
    pub sel_bytes: u64,
    pub remaining_files: u64,
    pub remaining_bytes: u64,
    /// `YYYYMMDDHHMMSS` or `never`.
    pub latest_uploaded_gmt: String,
    /// The boot volume's name (`top_level_drive_name_hex` carries its hex); `none` off macOS.
    pub top_level_drive: String,
    pub volumes: Vec<Volume>,
}

pub const TESTIMONY_BZCHK: &str = "0123456789";
const TESTIMONY_SUFFIX: &str = "_zxqj_end_sha1_";
const TESTIMONY_END: &str = "_zxqk_end_testify_";

fn xml_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

/// The `bzpostinfo` of `host_testimony` (CONFIRMED on 55 requests): the XML, then
/// `_zxqj_end_sha1_<sha1 of the XML>_zxqk_end_testify_`. It is sent as `bzdatat.zip` but is not
/// compressed.
#[must_use]
pub fn testimony_body(t: &Testimony) -> String {
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" ?><content_testify>");
    x.push_str(&format!(
        "<host_testimony hguid=\"{}\" version=\"{}\" bzchk=\"{TESTIMONY_BZCHK}\" cluster_num=\"{}\" ibs_code=\"{}\" nqhost_hex=\"{}\" nqhost_dirty=\"{}\" top_level_drive_name_hex=\"{}\" tot_sel_for_backup_numfiles=\"{}\" tot_sel_for_backup_numbytes=\"{}\" tot_remaining_files_numfiles=\"{}\" tot_remaining_files_numbytes=\"{}\" latest_file_on_computer_uploaded_gmt=\"{}\" plat=\"{}\" backup_stage=\"{}\" />",
        t.hguid, t.version, t.cluster, xml_attr(&t.ibs_code), livewire::hex_ascii(&t.nqhost), t.nqhost_dirty,
        livewire::hex_ascii(&t.top_level_drive), t.sel_files, t.sel_bytes, t.remaining_files, t.remaining_bytes,
        t.latest_uploaded_gmt, t.plat, t.backup_stage
    ));
    x.push_str("<zbytes_history></zbytes_history><per_volume_testimony>");
    for v in &t.volumes {
        x.push_str(&format!(
            "<bzvolume bzVolumeGuid=\"{}\" mountPointNameHex=\"{}\" vol_is_included_in_backup=\"{}\" latest_file_on_this_vol_uploaded_gmt=\"{}\" pervol_sel_for_backup_numfiles=\"{}\" pervol_sel_for_backup_numbytes=\"{}\" pervol_remaining_files_numfiles=\"{}\" pervol_remaining_files_numbytes=\"{}\" typeOfVolumeTwoCharCode=\"{}\" numBytesFreeOnVolume=\"{}\" numBytesUsedOnVolume=\"{}\" numBytesTotalOnVolume=\"{}\" />",
            v.guid, livewire::hex_ascii(&v.mount_point), v.included, v.last_uploaded_gmt, v.sel_files, v.sel_bytes,
            v.remaining_files, v.remaining_bytes, xml_attr(&v.type_code), v.free, v.used, v.total
        ));
    }
    x.push_str("</per_volume_testimony><mountpoints>");
    for v in &t.volumes {
        x.push_str(&format!(
            "<mountpoint type=\"{}\" filepath=\"{}\" filesystem=\"{}\" user_readable_name=\"{}\" removable=\"false\" readable=\"true\" writable=\"true\" boot_drive=\"{}\" case_sensitive=\"false\" selected_for_backup=\"{}\" total_bytes=\"{}\" free_bytes=\"{}\" bus.protocol=\"\" />",
            xml_attr(&v.kind), xml_attr(&v.mount_point), xml_attr(&v.filesystem), xml_attr(&v.name), v.boot, v.included, v.total, v.free
        ));
    }
    x.push_str("</mountpoints></content_testify>");
    let sha = sha1_hex(x.as_bytes());
    x.push_str(&format!("{TESTIMONY_SUFFIX}{sha}{TESTIMONY_END}"));
    x
}

/// Whether a testimony body ends in the SHA-1 of what precedes it (the server's check).
#[must_use]
pub fn testimony_is_intact(body: &str) -> bool {
    let Some(rest) = body.strip_suffix(TESTIMONY_END) else {
        return false;
    };
    let Some(at) = rest.rfind(TESTIMONY_SUFFIX) else {
        return false;
    };
    rest[at + TESTIMONY_SUFFIX.len()..] == sha1_hex(&rest.as_bytes()[..at])
}

// ---------------------------------------------------------------------------------------------
// backup state extras
// ---------------------------------------------------------------------------------------------

/// The `bzdata` of `upload_backup_state_extras` (CONFIRMED): `bzx` + 9 hex (chunk length),
/// `bzy000000000`, `bsbsbsbs`, then the chunk. No `bzcf_end` trailer.
///
/// # Errors
/// On a bad hguid or a failed encryption.
pub fn build_extras_upload(
    hguid: &str,
    cluster: &str,
    now: DateTime<Utc>,
    local_path: &str,
    zip: &[u8],
    public_key: &RsaPublicKey,
) -> Result<Vec<u8>> {
    let record = catalog_record_line(now, cluster, hguid, zip.len() as u64, local_path);
    let chunk = build_catalog_chunk(hguid, &record, zip, public_key)?;
    let mut out = format!("bzx{:09x}bzy000000000bsbsbsbs", chunk.len()).into_bytes();
    out.extend_from_slice(&chunk);
    Ok(out)
}

/// Open an extras upload: the chunk's record and the zip.
///
/// # Errors
/// If the framing, the chunk or the key is wrong.
pub fn open_extras_upload(bytes: &[u8], key: &RsaPrivateKey) -> Result<Vec<u8>> {
    let bad = || BzError::Format("extras: bad framing".into());
    let head = bytes.get(..32).ok_or_else(bad)?;
    let n = std::str::from_utf8(&head[3..12])
        .ok()
        .and_then(|s| usize::from_str_radix(s, 16).ok())
        .ok_or_else(bad)?;
    if !head.starts_with(b"bzx")
        || &head[12..24] != b"bzy000000000"
        || &head[24..] != b"bsbsbsbs"
        || bytes.len() != 32 + n
    {
        return Err(bad());
    }
    Ok(open_catalog_chunk(&bytes[32..], key)?.1)
}

/// The files of the extras zip, in the official order (CONFIRMED).
pub const EXTRAS_ENTRY_NAMES: [&str; 10] = [
    "bzinfo.xml",
    "bzexcluderules_editable.xml",
    "bzvolumes.xml",
    "bzlastassignedfileid.dat",
    "bzdc_synchostinfo.xml",
    "bzgeo_in_backupstate_extras.dat",
    "bzstat_endfirstbackupmillis.txt",
    "bzstat_totalbackup.xml",
    "bzstat_lastbackupcompleted.xml",
    "bzserv_heartbeat.txt",
];

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::RsaPrivateKey;

    const HGUID: &str = "0123456789abcdef01234567";

    fn key() -> RsaPrivateKey {
        RsaPrivateKey::new(&mut rand::rngs::OsRng, 2048).unwrap()
    }

    fn line(action: &str, id: u64, size: u64, path: &str) -> String {
        [
            "5",
            action,
            "m--",
            "20261211000000",
            &format!("4_h{HGUID}_f{id:016x}_d20261211_m000000_c003_v0000001_t0001"),
            "u00",
            &format!("{id:016x}"),
            "k0_n00000",
            &"ab".repeat(20),
            "0000019f00000001",
            "0000019f00000002",
            "-",
            &size.to_string(),
            path,
        ]
        .join("\t")
    }

    fn now() -> DateTime<Utc> {
        DateTime::from_timestamp(1_796_947_548, 0).unwrap()
    }

    #[test]
    fn the_index_keeps_twelve_columns_and_the_extension() {
        let log = format!(
            "{}\n{}\n{}\n#\t+\tb--\tx\n{}\n",
            line("+", 1, 10, "C:\\a\\b.txt"),
            line("+", 2, 0, "/home/u/Makefile"),
            line("-", 3, 5, "C:\\dir\\archive.tar.GZ"),
            line("!", 4, 9, "/x/y.\u{e9}t\u{e9}"),
        );
        let body = String::from_utf8(index_body(log.as_bytes())).unwrap();
        let rows: Vec<Vec<&str>> = body.lines().map(|l| l.split('\t').collect()).collect();
        assert_eq!(rows.len(), 4, "the # line is not indexed");
        assert!(rows.iter().all(|r| r.len() == 12));
        assert_eq!(rows[0][11], "txt");
        assert_eq!(rows[1][11], ".", "no dot: a lone dot");
        assert_eq!(rows[2][11], "gz", "ASCII upper case is lower-cased");
        assert_eq!(rows[3][11], "\u{e9}t\u{e9}");
        assert_eq!(rows[0][9], "-", "the chunk column survives");
        assert_eq!(rows[0][10], "10", "so does the size");
    }

    #[test]
    fn the_extension_follows_the_official_rule() {
        for (path, want) in [
            ("C:\\a\\FILE.TXT", "txt"),
            ("/home/u/.bashrc", "bashrc"),
            ("/home/u/.BashRC", "bashrc"),
            ("/x/a.b.", "."),
            ("/x/a.", "."),
            ("/x/x.tar.gz", "gz"),
            ("/x/Makefile", "."),
            // The scan stops at a separator: a dot in a directory does not count.
            ("/x.d/Makefile", "."),
            ("C:\\x.d\\Makefile", "."),
            // Only ASCII A-Z folds; other letters stay as they are.
            ("/x/y.\u{c9}T\u{c9}", "\u{c9}t\u{c9}"),
            ("/x/y.\u{3a3}", "\u{3a3}"),
            ("", "."),
        ] {
            assert_eq!(index_extension(path), want, "{path:?}");
        }
    }

    #[test]
    fn a_comb_round_trips_and_every_check_holds() {
        let k = key();
        let mut log = format!(
            "{}\n{}\n",
            line("+", 1, 10, "C:\\a\\b.txt"),
            line("+", 2, 3, "C:\\c")
        );
        log.push_str(&bloat_line(HGUID, "003", now()));
        log.push('\n');
        let c = build_comb(
            HGUID,
            "003",
            "20261211",
            now(),
            "/p/bz_done_20261211_0.dat",
            log.as_bytes(),
            &RsaPublicKey::from(&k),
        )
        .unwrap();
        assert!(c.bytes.starts_with(b"bzcf_vr1"));
        assert_eq!(c.sha1, sha1_hex(&c.bytes));
        let (day, got) = open_comb(&c.bytes, &k).unwrap();
        assert_eq!(day, "20261211");
        assert_eq!(got, log.as_bytes());
        // The trailer covers everything before it.
        let mut broken = c.bytes.clone();
        broken[100] ^= 1;
        assert!(parse_comb(&broken).is_err());
        // Fields are 9 hex digits.
        assert_eq!(&c.bytes[40..43], b"bzx");
        assert_eq!(&c.bytes[52..55], b"bzy");
        assert_eq!(&c.bytes[64..72], b"bsbsbsbs");
        // The chunk header is the dashed one.
        let p = parse_comb(&c.bytes).unwrap();
        assert_eq!(
            &p.chunk[..80],
            format!("bzff321_{HGUID}{}_n___", "-".repeat(43)).as_bytes()
        );
        assert_eq!(c.chunk_crc, jamcrc32(&p.chunk[..p.chunk.len() - 4]));
        assert!(livewire::verify_bzff_trailer(p.chunk));
    }

    #[test]
    fn the_record_has_fourteen_columns_with_dashed_identity() {
        let r = catalog_record_line(now(), "003", HGUID, 635_295, "/p/bz_done_20261211_0.dat");
        let c: Vec<&str> = r.split('\t').collect();
        assert_eq!(c.len(), 14);
        assert_eq!(c[2], "---");
        assert_eq!(c[3].len(), 14);
        assert_eq!(
            c[4],
            format!("r_h{HGUID}_f----------------_d--------_m------_c003_v-------_t----")
        );
        assert_eq!((c[6], c[7]), ("----------------", "k-_n-----"));
        assert_eq!(c[8].len(), 40);
        assert_eq!(c[12], "635295");
    }

    #[test]
    fn the_zip_reads_back_and_is_laid_out_like_the_official_one() {
        let z = build_zip(
            &[("a.txt", b"hello hello hello"), ("b.bin", &[7u8; 300])],
            now(),
        )
        .unwrap();
        let got = read_zip(&z).unwrap();
        assert_eq!(got[0], ("a.txt".to_string(), b"hello hello hello".to_vec()));
        assert_eq!(got[1].1, vec![7u8; 300]);
        assert_eq!(&z[..4], &[0x50, 0x4b, 3, 4]);
        assert_eq!(
            &z[4..10],
            &[20, 0, 0, 0, 8, 0],
            "version 20, flags 0, deflate"
        );
        assert_eq!(
            &z[z.len() - 22..z.len() - 18],
            &[0x50, 0x4b, 5, 6],
            "no archive comment"
        );
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn the_testimony_trailer_is_the_sha1_of_the_xml() {
        let t = Testimony {
            hguid: HGUID.into(),
            version: "10.0.4.1081".into(),
            cluster: "003".into(),
            ibs_code: "none".into(),
            nqhost: "host_2026_12_11".into(),
            nqhost_dirty: false,
            plat: "mac".into(),
            backup_stage: "steady_state".into(),
            sel_files: 3,
            sel_bytes: 99,
            remaining_files: 0,
            remaining_bytes: 0,
            latest_uploaded_gmt: "20261211080000".into(),
            top_level_drive: "Macintosh HD".into(),
            volumes: vec![Volume {
                guid: "v000000000000000000000000001".into(),
                mount_point: "/".into(),
                type_code: "gm".into(),
                name: "Macintosh HD".into(),
                filesystem: "apfs".into(),
                kind: "Internal".into(),
                boot: true,
                included: true,
                last_uploaded_gmt: "20261211080000".into(),
                sel_files: 3,
                sel_bytes: 99,
                remaining_files: 0,
                remaining_bytes: 0,
                free: 1,
                used: 2,
                total: 3,
            }],
        };
        let b = testimony_body(&t);
        assert!(testimony_is_intact(&b));
        assert!(!testimony_is_intact(&b.replace(
            "sel_for_backup_numfiles=\"3\"",
            "sel_for_backup_numfiles=\"4\""
        )));
        assert!(b.contains("bzchk=\"0123456789\""));
        assert!(b.contains("top_level_drive_name_hex=\"4d6163696e746f7368204844\""));
        assert!(b.contains("mountPointNameHex=\"2f\""));
        assert!(b.contains(
            "<mountpoint type=\"Internal\" filepath=\"/\" filesystem=\"apfs\" user_readable_name=\"Macintosh HD\""
        ));
        assert!(b.contains("typeOfVolumeTwoCharCode=\"gm\""));
    }

    #[test]
    fn a_filecheck_names_each_comb_and_reads_the_reply() {
        let k = key();
        let c = build_comb(
            HGUID,
            "003",
            "20261211",
            now(),
            "/p",
            b"x\n",
            &RsaPublicKey::from(&k),
        )
        .unwrap();
        let x = filecheck_xml(
            HGUID,
            "10.0.4.1081",
            "me@example.com",
            &[Verify::of("20261211", &c)],
        );
        assert!(x.starts_with(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<filecheck>\n<metainfo hguid="
        ));
        assert!(x.contains(&format!(
            "filename=\"bz_done_20261211_1.bzff\" crcbzff=\"{}\"",
            c.chunk_crc
        )));
        assert!(x.contains(&format!("numbytesbzcf=\"{}\"", c.bytes.len())));
        let ok = parse_filecheck_reply("<filecheckresponse><metainfo bypass=\"false\" hguid=\"x\" file_check_is_clean=\"true\" safety_frozen=\"not_frozen\" /></filecheckresponse>");
        assert!(ok.clean && ok.frozen.is_none());
        assert!(!parse_filecheck_reply("<filecheckresponse><metainfo file_check_is_clean=\"false\" safety_frozen=\"frozen\" /></filecheckresponse>").clean);
    }

    #[test]
    fn a_non_clean_reply_is_read_for_the_log_only() {
        let clean = parse_filecheck_reply(
            "<filecheckresponse><metainfo bypass=\"false\" hguid=\"h\" file_check_is_clean=\"true\" safety_frozen=\"not_frozen\" /></filecheckresponse>",
        );
        assert!(clean.clean && clean.failed.is_empty() && clean.instructions.is_empty());
        assert_eq!(clean.describe(), None);

        // The shape seen on three machines after an inherit (CONFIRMED), plus the instructions
        // no capture has shown: they are named in the log line and nothing more.
        let bad = parse_filecheck_reply(
            "<filecheckresponse>\n<metainfo bypass=\"false\" hguid=\"h\" file_check_is_clean=\"false\" safety_frozen=\"not_frozen\" />\n\
             <verify_failed filename=\"bz_done_20261209_1.bzff\" reason=\"wrong_size_bz_comb_3424\" />\n\
             <remove_from_all_bzdone bzfileid_short=\"0123456789abcdef\" backupdatetime=\"20261209000000\"/>\n\
             <bzcomb_shrunk filename=\"bz_comb_20261209_.bzcf\"/>\n</filecheckresponse>",
        );
        assert!(!bad.clean && bad.frozen.is_none());
        assert_eq!(
            bad.failed,
            vec![(
                "bz_done_20261209_1.bzff".to_string(),
                "wrong_size_bz_comb_3424".to_string()
            )]
        );
        assert_eq!(
            bad.instructions,
            ["remove_from_all_bzdone", "bzcomb_shrunk"]
        );
        let line = bad.describe().unwrap();
        assert!(line.contains("wrong_size_bz_comb_3424") && line.contains("instructions ignored"));
        assert!(
            !line.contains("0123456789abcdef"),
            "no fileId from an instruction is echoed"
        );
    }

    #[test]
    fn an_extras_upload_round_trips() {
        let k = key();
        let zip = build_zip(&[("bzlastassignedfileid.dat", b"20")], now()).unwrap();
        let up = build_extras_upload(
            HGUID,
            "003",
            now(),
            "/p/bzbackup_state_extras.zip",
            &zip,
            &RsaPublicKey::from(&k),
        )
        .unwrap();
        assert!(up.starts_with(b"bzx"));
        assert_eq!(&up[12..24], b"bzy000000000");
        assert_eq!(open_extras_upload(&up, &k).unwrap(), zip);
    }
}
