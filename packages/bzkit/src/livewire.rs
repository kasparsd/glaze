//! Wire helpers for the PRODUCTION personal-backup flow, as captured from the genuine
//! client (10.0.4.1081) — see `docs/protocol/spec.md` (normative) and
//! `docs/protocol/capture-log.md` (evidence). Pure logic, no OS/crypto crates beyond
//! SHA-1, so it is testable anywhere and byte-identical on Windows, macOS and Linux.
//!
//! Byte-for-byte port of `packages/BackblazeKit/Sources/BackblazeKit/Format/LiveWire.swift`, which is
//! itself a port of the capture-validated `packages/protocol-ts/src/bzmany2.ts`. CONFIRMED = observed on
//! the wire. ASSUMED = the capture is redacted/silent there.

use crate::error::{BzError, Result};
use chrono::{DateTime, Datelike, Timelike, Utc};
use std::collections::HashMap;

pub const CLIENT_VERSION: &str = "10.0.4.1081"; // CONFIRMED (win build captured)
pub const MANY_FILES_MAGIC: &str = "bz_many_files_2";
/// `plat` in `sync_host_info`: "win32" from the Windows client (CONFIRMED, also on 64-bit
/// Windows). The Mac client's value isn't captured; "mac" is ASSUMED.
#[cfg(windows)]
pub const PLATFORM: &str = "win32";
#[cfg(not(windows))]
pub const PLATFORM: &str = "mac";
pub const MANY_FILES_LEAD: &str = "0";

pub fn user_agent_installer() -> String {
    format!("BackblazeInstaller/{CLIENT_VERSION}")
}
pub fn user_agent_agent() -> String {
    format!("backblaze_agent/{CLIENT_VERSION}")
}

// ---- layout constants ----
pub const MF_FGUID_LEN: usize = 83;
pub const MF_INDEX_ENTRY: usize = 44;
pub const MF_BZFF_HEADER: usize = 80;
const BZEND: &str = "bzend";

/// The flag byte in glaze's self-hosted payload.
pub const BZFF_FLAG: u8 = 0x7d;

/// The leading `q` of `qbzend`. The shared bzff codec includes this byte in the payload.
pub const BZFF_PAYLOAD_TERMINATOR: u8 = 0x71;

/// AES block size.
pub const AES_BLOCK: usize = 16;
/// Observed large-file encrypted payload length before `qbzend`, including the RSA envelope.
pub const STD_CHUNK_CIPHERTEXT: usize = 3882 * 16;
/// 80-byte header + 1 byte preceding "bzend" + "bzend"(5) + trailer(4).
pub const CHUNK_OVERHEAD: usize = 80 + 1 + 5 + 4;

/// Default flags field in a bzff32x header.
pub const DEFAULT_FLAGS: &str = "000000-------_n___";

// ============================================================================
// identifiers
// ============================================================================

/// SHA-1 of `data` (20 bytes). Self-contained so the codec needs no platform crypto.
pub fn sha1(data: &[u8]) -> [u8; 20] {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    h.update(data);
    h.finalize().into()
}

pub fn sha1_hex(data: &[u8]) -> String {
    hex::encode(sha1(data))
}

/// Client-generated host GUID: 24 lowercase hex, built the way the official installer builds it
/// (bzdoinstall.exe 10.0.4.1081, function 0x14005a2c0; CONFIRMED by disassembly and by the two
/// hguids it generated in our capture, which decode to their install times):
///
/// - even positions: the Unix time in milliseconds, its low 6 bytes little-endian, each byte
///   high nibble first;
/// - odd positions: a 12-digit node id. The installer uses the MAC address and, when `SendARP`
///   fails, three `rand() % 100000000` values in decimal plus `"1234567890"`, keeping the last 12
///   characters. Glaze always takes that fallback path, which the official client really uses
///   (both captured hguids came from it), so no hardware address leaves the machine;
/// - character 1 is then replaced by a random hex digit, and an hguid starting `99` gets a
///   random decimal digit there instead.
///
/// Backblaze refuses registration (`at_install_time_add_host` HTTP 400) for 24 random hex
/// digits, presumably because their timestamp is implausible.
pub fn generate_hguid() -> String {
    use rand::Rng;
    let mut rng = rand::rngs::OsRng;
    let node: String = (0..3)
        .map(|_| rng.gen_range(0..100_000_000u32).to_string())
        .chain(std::iter::once("1234567890".to_string()))
        .collect();
    let node = &node[node.len() - 12..];
    let millis = Utc::now().timestamp_millis().max(0) as u64;
    hguid_from_parts(millis, node, rng.gen_range(0..16))
}

/// The official interleave of a millisecond timestamp and a 12-character node id; `nibble`
/// replaces character 1 (see [`generate_hguid`]).
pub fn hguid_from_parts(millis: u64, node12: &str, nibble: u8) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let time = &(millis & 0xFFFF_FFFF_FFFF).to_le_bytes()[..6];
    let time_hex: Vec<u8> = time
        .iter()
        .flat_map(|b| [HEX[(b >> 4) as usize], HEX[(b & 15) as usize]])
        .collect();
    let mut h: Vec<u8> = time_hex
        .iter()
        .zip(node12.to_ascii_lowercase().bytes())
        .flat_map(|(t, n)| [*t, n])
        .collect();
    h[1] = HEX[(nibble & 15) as usize];
    if h[0] == b'9' && h[1] == b'9' {
        h[1] = b'0' + (nibble % 9);
    }
    String::from_utf8(h).expect("ascii")
}

/// The millisecond timestamp in an hguid's even positions (see [`generate_hguid`]).
pub fn hguid_millis(hguid: &str) -> Option<u64> {
    if hguid.len() != 24 || !hguid.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let even: String = hguid.chars().step_by(2).collect();
    let bytes = hex::decode(even).ok()?;
    let mut le = [0u8; 8];
    le[..6].copy_from_slice(&bytes);
    Some(u64::from_le_bytes(le))
}

/// nqhost = `"<computer name>_<YYYY>_<MM>_<DD>"` (UTC date of registration). Sent hex-encoded as
/// nqhostHex. CONFIRMED form in the machine 2/3 and restore captures (a name with letters, digits
/// and a dash); ASSUMED: the name is the OS computer name, unchanged (the capture machines are Wine
/// hosts, so a Mac or Linux name form is not shown).
pub fn nqhost(host_name: &str, date: DateTime<Utc>) -> String {
    format!(
        "{}_{:04}_{:02}_{:02}",
        host_name,
        date.year(),
        date.month(),
        date.day()
    )
}

/// Lowercase hex of the UTF-8 bytes of `s`.
pub fn hex_ascii(s: &str) -> String {
    hex::encode(s.as_bytes())
}

/// bzsanity = sha1(hex(email)) hex chars at [1,3,5,7].
pub fn bzsanity(email: &str) -> String {
    let h = sha1_hex(hex_ascii(email).as_bytes());
    let c: Vec<char> = h.chars().collect();
    [c[1], c[3], c[5], c[7]].iter().collect()
}

/// "c000_v0001418_t0012" → ("000", "0001418", "0012").
pub fn parse_cvt(cvt: &str) -> Result<(String, String, String)> {
    let parts: Vec<&str> = cvt.split('_').collect();
    if parts.len() != 3
        || !parts[0].starts_with('c')
        || !parts[1].starts_with('v')
        || !parts[2].starts_with('t')
    {
        return Err(BzError::Format(format!("bad cvt: {cvt}")));
    }
    Ok((
        parts[0][1..].to_string(),
        parts[1][1..].to_string(),
        parts[2][1..].to_string(),
    ))
}

fn is_lower_hex(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

/// The real 83-char fguid (CONFIRMED layout):
///   `4_h<24hex hguid>_f<16hex fileid>_d<YYYYMMDD>_m<HHMMSS>_c<cluster>_v<vault>_t<target>`
/// The batch header uses fileid 0. It carries NO content SHA-1; dedup is client-side (`filecheck` is a state check, spec §5).
pub fn fguid(hguid: &str, file_id: u64, cvt: &str, date: DateTime<Utc>) -> Result<String> {
    if hguid.len() != 24 || !is_lower_hex(hguid) {
        return Err(BzError::Format("hguid must be 24 lowercase hex".into()));
    }
    let (c, v, t) = parse_cvt(cvt)?;
    let s = format!(
        "4_h{hguid}_f{file_id:016x}_d{:04}{:02}{:02}_m{:02}{:02}{:02}_c{c}_v{v}_t{t}",
        date.year(),
        date.month(),
        date.day(),
        date.hour(),
        date.minute(),
        date.second(),
    );
    if s.len() != MF_FGUID_LEN {
        return Err(BzError::Format(format!(
            "fguid length {} != {} (cvt {cvt})",
            s.len(),
            MF_FGUID_LEN
        )));
    }
    Ok(s)
}

/// A chunk header's 14-digit `YYYYMMDDHHMMSS` timestamp as a UTC time.
pub fn stamp_time(stamp: &str) -> Option<DateTime<Utc>> {
    chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%d%H%M%S")
        .ok()
        .map(|n| n.and_utc())
}

// ============================================================================
// upload_batch_of_files body  (byte-exact port of packages/protocol-ts/src/bzmany2.ts)
// ============================================================================
//
//   "bz_many_files_2"                     15  ASCII magic
//   "0"                                    1  constant lead byte
//   <fguid>                               83  ASCII (fguid)
//   <count>                                4  ASCII hex — number of chunks
//   <totalSize>                            8  ASCII hex — full batch length
//   index[count] × 44:  <fileId>16 hex  <chunkLen>8 hex  <contentSha1>20 raw
//   <indexSha1>                           20  raw — SHA-1( bytes[0 .. end of index] )
//   chunk[count] (chunkLen bytes each): a bzff32x container (see BzffChunk)
//
// contentSha1 is the SHA-1 of the WHOLE chunk bytes (header+payload+bzend+trailer); the pod
// validates it. Build chunks with `build_bzff_chunk`, which computes it and the JAMCRC trailer.

/// A bzff32x per-file chunk: 80-byte ASCII header + payload + "bzend" + 4-byte trailer.
///
/// `type_digit` marks the batch's **lead entry**: `0` for the first chunk of a batch, `1` for
/// every other chunk — including whole small files (capture-log §4: the 2698-byte whole
/// file `f` carries `1`). It is *not* "small file vs large-file chunk".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BzffChunk {
    pub type_digit: u8,
    pub hguid: String,
    pub file_id: u64,
    pub timestamp: String, // 14 chars YYYYMMDDHHMMSS
    pub flags: String,
    pub payload: Vec<u8>,
    pub trailer: Vec<u8>, // 4 bytes
}

/// One batch entry: the chunk's fileId, the whole-chunk SHA-1, and the full bzff32x chunk bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bzmany2Entry {
    pub file_id: u64,
    pub content_sha1: Vec<u8>, // 20 bytes — SHA-1 of the whole chunk
    pub chunk: Vec<u8>,        // full bzff32x chunk bytes
}

#[derive(Clone, Debug)]
pub struct DecodedBzmany2 {
    pub fguid: String,
    pub total_size: usize,
    pub index_sha1_valid: bool,
    pub entries: Vec<Bzmany2Entry>,
}

#[inline]
fn hx(n: u64, width: usize) -> String {
    format!("{n:0width$x}")
}

fn bzff_header(
    type_digit: u8,
    hguid: &str,
    file_id: u64,
    timestamp: &str,
    flags: &str,
) -> Result<String> {
    if type_digit > 1 {
        return Err(BzError::Format(format!(
            "type digit must be 0 or 1, got {type_digit}"
        )));
    }
    if hguid.len() != 24 || !is_lower_hex(hguid) {
        return Err(BzError::Format("hguid must be 24 lowercase hex".into()));
    }
    if timestamp.len() != 14 || !timestamp.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BzError::Format(
            "timestamp must be 14 digits (YYYYMMDDHHMMSS)".into(),
        ));
    }
    if flags.len() != 18 || !flags.is_ascii() {
        return Err(BzError::Format("flags must be 18 ASCII chars".into()));
    }
    let header = format!(
        "bzff32{type_digit}_{hguid}{}{timestamp}{flags}",
        hx(file_id, 16)
    );
    if header.len() != MF_BZFF_HEADER {
        return Err(BzError::Format(format!(
            "bzff header must be {MF_BZFF_HEADER} bytes, got {}",
            header.len()
        )));
    }
    Ok(header)
}

pub fn encode_bzff_chunk(c: &BzffChunk) -> Result<Vec<u8>> {
    if c.trailer.len() != 4 {
        return Err(BzError::Format("trailer must be 4 bytes".into()));
    }
    let header = bzff_header(c.type_digit, &c.hguid, c.file_id, &c.timestamp, &c.flags)?;
    let mut out = Vec::with_capacity(MF_BZFF_HEADER + c.payload.len() + 9);
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(&c.payload);
    out.extend_from_slice(BZEND.as_bytes());
    out.extend_from_slice(&c.trailer);
    Ok(out)
}

/// ASCII field `buf[lo..hi]` as `&str`, or a format error naming `what`. Never panics.
fn ascii_field<'a>(buf: &'a [u8], lo: usize, hi: usize, what: &str) -> Result<&'a str> {
    let bytes = buf.get(lo..hi).ok_or_else(|| {
        BzError::Format(format!(
            "truncated: {what} at {lo}..{hi}, have {}",
            buf.len()
        ))
    })?;
    if !bytes.is_ascii() {
        return Err(BzError::Format(format!("non-ASCII {what}")));
    }
    // ASCII is valid UTF-8.
    std::str::from_utf8(bytes).map_err(|_| BzError::Format(format!("non-ASCII {what}")))
}

fn hex_field(buf: &[u8], lo: usize, hi: usize, what: &str) -> Result<u64> {
    let s = ascii_field(buf, lo, hi, what)?;
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BzError::Format(format!("{what} is not hex: {s:?}")));
    }
    u64::from_str_radix(s, 16).map_err(|_| BzError::Format(format!("{what} out of range: {s:?}")))
}

/// Decode one bzff32x chunk. Validates the header shape and the bzend marker; does **not**
/// check the JAMCRC trailer (use [`verify_bzff_trailer`]). Returns an error, never panics,
/// on any malformed or truncated input.
pub fn decode_bzff_chunk(buf: &[u8]) -> Result<BzffChunk> {
    let n = buf.len();
    if n < MF_BZFF_HEADER + 9 {
        return Err(BzError::Format(format!("bzff chunk too short ({n} bytes)")));
    }
    let header = ascii_field(buf, 0, MF_BZFF_HEADER, "bzff header")?;
    if !header.starts_with("bzff32") || header.as_bytes()[7] != b'_' {
        return Err(BzError::Format("bad bzff32x header".into()));
    }
    // bzend sits exactly 9 bytes from the end (5 "bzend" + 4 trailer)
    if &buf[(n - 9)..(n - 4)] != BZEND.as_bytes() {
        return Err(BzError::Format("bzff chunk missing bzend/trailer".into()));
    }
    let type_digit = match header.as_bytes()[6] {
        b'0' => 0,
        b'1' => 1,
        other => {
            return Err(BzError::Format(format!(
                "bad type digit {:?}",
                other as char
            )))
        }
    };
    let hguid = &header[8..32];
    if !is_lower_hex(hguid) {
        return Err(BzError::Format("bzff hguid is not lowercase hex".into()));
    }
    let file_id = hex_field(buf, 32, 48, "bzff fileId")?;
    let timestamp = &header[48..62];
    if !timestamp.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BzError::Format("bzff timestamp is not 14 digits".into()));
    }
    Ok(BzffChunk {
        type_digit,
        hguid: hguid.to_string(),
        file_id,
        timestamp: timestamp.to_string(),
        flags: header[62..80].to_string(),
        payload: buf[MF_BZFF_HEADER..(n - 9)].to_vec(),
        trailer: buf[(n - 4)..].to_vec(),
    })
}

pub fn encode_bzmany2(fguid: &str, entries: &[Bzmany2Entry]) -> Result<Vec<u8>> {
    if fguid.len() != MF_FGUID_LEN {
        return Err(BzError::Format(format!(
            "fguid must be {MF_FGUID_LEN} chars"
        )));
    }
    for e in entries {
        if e.content_sha1.len() != 20 {
            return Err(BzError::Format("contentSha1 must be 20 bytes".into()));
        }
    }

    let mut head = Vec::new();
    head.extend_from_slice(MANY_FILES_MAGIC.as_bytes()); // 15
    head.extend_from_slice(MANY_FILES_LEAD.as_bytes()); // +1
    head.extend_from_slice(fguid.as_bytes()); // +83 → 99
    let count = hx(entries.len() as u64, 4).into_bytes(); // 4

    let mut index = Vec::new();
    for e in entries {
        index.extend_from_slice(hx(e.file_id, 16).as_bytes());
        index.extend_from_slice(hx(e.chunk.len() as u64, 8).as_bytes());
        index.extend_from_slice(&e.content_sha1);
    }
    let sum_chunks: usize = entries.iter().map(|e| e.chunk.len()).sum();
    let total_size = head.len() + count.len() + 8 + index.len() + 20 + sum_chunks;
    let size_field = hx(total_size as u64, 8).into_bytes();

    let mut up_to_index = head;
    up_to_index.extend_from_slice(&count);
    up_to_index.extend_from_slice(&size_field);
    up_to_index.extend_from_slice(&index);

    let mut out = up_to_index.clone();
    out.extend_from_slice(&sha1(&up_to_index));
    for e in entries {
        out.extend_from_slice(&e.chunk);
    }
    Ok(out)
}

/// Fixed batch header length: magic(15) + lead(1) + fguid(83) + count(4) + totalSize(8).
pub const MF_HEADER: usize = 15 + 1 + MF_FGUID_LEN + 4 + 8;

/// Decode a `bz_many_files_2` batch. Bounds-checks every field against the buffer and
/// returns an error (never panics) on truncated, oversized or malformed input. A declared
/// `totalSize` that disagrees with the buffer length is an error, as are trailing bytes.
pub fn decode_bzmany2(buf: &[u8]) -> Result<DecodedBzmany2> {
    if ascii_field(buf, 0, MANY_FILES_MAGIC.len(), "magic").ok() != Some(MANY_FILES_MAGIC) {
        return Err(BzError::Format("bad bz_many_files_2 magic".into()));
    }
    if buf.len() < MF_HEADER + 20 {
        return Err(BzError::Format(format!(
            "batch too short ({} bytes)",
            buf.len()
        )));
    }
    let mut p = MANY_FILES_MAGIC.len() + MANY_FILES_LEAD.len();
    let fguid = ascii_field(buf, p, p + MF_FGUID_LEN, "fguid")?.to_string();
    p += MF_FGUID_LEN;
    let count = usize::try_from(hex_field(buf, p, p + 4, "count")?)
        .map_err(|_| BzError::Format("count out of range".into()))?;
    p += 4;
    let total_size = usize::try_from(hex_field(buf, p, p + 8, "totalSize")?)
        .map_err(|_| BzError::Format("totalSize out of range".into()))?;
    p += 8;
    if total_size != buf.len() {
        return Err(BzError::Format(format!(
            "totalSize field {total_size} != buffer length {}",
            buf.len()
        )));
    }
    // The index alone must fit before we allocate for it (guards a hostile `count`).
    let index_end = count
        .checked_mul(MF_INDEX_ENTRY)
        .and_then(|n| n.checked_add(p))
        .filter(|&end| end.saturating_add(20) <= buf.len())
        .ok_or_else(|| BzError::Format(format!("index of {count} entries overruns the batch")))?;

    let mut index: Vec<(u64, usize, &[u8])> = Vec::with_capacity(count);
    while p < index_end {
        let file_id = hex_field(buf, p, p + 16, "index fileId")?;
        let len = usize::try_from(hex_field(buf, p + 16, p + 24, "index chunkLen")?)
            .map_err(|_| BzError::Format("chunkLen out of range".into()))?;
        index.push((file_id, len, &buf[(p + 24)..(p + 44)]));
        p += MF_INDEX_ENTRY;
    }
    let index_sha1_valid = sha1(&buf[0..p])[..] == buf[p..(p + 20)];
    p += 20;

    let mut entries = Vec::with_capacity(count);
    for (file_id, len, sha) in index {
        let end = p
            .checked_add(len)
            .filter(|&e| e <= buf.len())
            .ok_or_else(|| {
                BzError::Format(format!(
                    "chunk {file_id:x} ({len} bytes) overruns the batch"
                ))
            })?;
        entries.push(Bzmany2Entry {
            file_id,
            content_sha1: sha.to_vec(),
            chunk: buf[p..end].to_vec(),
        });
        p = end;
    }
    if p != buf.len() {
        return Err(BzError::Format(format!(
            "{} trailing bytes after last chunk",
            buf.len() - p
        )));
    }
    Ok(DecodedBzmany2 {
        fguid,
        total_size,
        index_sha1_valid,
        entries,
    })
}

// ============================================================================
// JAMCRC trailer + payload framing + chunk planning
// ============================================================================

/// CRC-32/JAMCRC = ~crc32: standard reflected CRC-32 (poly 0xedb88320, init 0xffffffff)
/// WITHOUT the final inversion. The 4-byte bzff trailer is this over header..bzend, LE.
pub fn jamcrc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (0u32.wrapping_sub(crc & 1)));
        }
    }
    crc // jamcrc omits the usual `^ 0xffffffff`
}

/// true if the chunk's last 4 bytes (LE) equal jamcrc32 over everything before them.
pub fn verify_bzff_trailer(buf: &[u8]) -> bool {
    let n = buf.len();
    if n < 4 {
        return false;
    }
    let want = u32::from_le_bytes([buf[n - 4], buf[n - 3], buf[n - 2], buf[n - 1]]);
    jamcrc32(&buf[0..(n - 4)]) == want
}

/// Produce the bzff32x chunk and its batch index entry, including JAMCRC and whole-chunk SHA-1.
/// Callers writing the `qbzend` marker pass its leading `q` as the last payload byte.
pub fn build_bzff_chunk(
    type_digit: u8,
    hguid: &str,
    file_id: u64,
    timestamp: &str,
    flags: &str,
    payload: &[u8],
) -> Result<Bzmany2Entry> {
    let header = bzff_header(type_digit, hguid, file_id, timestamp, flags)?;
    let mut pre_trailer = Vec::with_capacity(MF_BZFF_HEADER + payload.len() + 5);
    pre_trailer.extend_from_slice(header.as_bytes());
    pre_trailer.extend_from_slice(payload);
    pre_trailer.extend_from_slice(BZEND.as_bytes());
    let crc = jamcrc32(&pre_trailer);
    let mut chunk = pre_trailer;
    chunk.extend_from_slice(&crc.to_le_bytes());
    let content_sha1 = sha1(&chunk).to_vec();
    Ok(Bzmany2Entry {
        file_id,
        content_sha1,
        chunk,
    })
}

/// Convenience: `build_bzff_chunk` with the default flags field.
pub fn build_bzff_chunk_default(
    type_digit: u8,
    hguid: &str,
    file_id: u64,
    timestamp: &str,
    payload: &[u8],
) -> Result<Bzmany2Entry> {
    build_bzff_chunk(
        type_digit,
        hguid,
        file_id,
        timestamp,
        DEFAULT_FLAGS,
        payload,
    )
}

/// Prepend the 1-byte flag to a block-aligned body (codec-level parity with the TS reference's
/// `framePayload`). For an uploadable payload use [`frame_upload_payload`], which also appends
/// the required `0x71` terminator.
pub fn frame_payload(flag: u8, ciphertext: &[u8]) -> Result<Vec<u8>> {
    if !ciphertext.len().is_multiple_of(AES_BLOCK) {
        return Err(BzError::Format(
            "ciphertext must be a multiple of 16".into(),
        ));
    }
    let mut out = Vec::with_capacity(1 + ciphertext.len());
    out.push(flag);
    out.extend_from_slice(ciphertext);
    Ok(out)
}

/// The legacy self-hosted payload: `flag + IV + ciphertext + 0x71`.
/// `iv_and_ciphertext` must be block-aligned (IV + AES-CBC output).
pub fn frame_upload_payload(flag: u8, iv_and_ciphertext: &[u8]) -> Result<Vec<u8>> {
    let mut out = frame_payload(flag, iv_and_ciphertext)?;
    out.push(BZFF_PAYLOAD_TERMINATOR);
    Ok(out)
}

/// Check for the leading `q` of the `qbzend` marker on the decoded payload.
#[must_use]
pub fn payload_is_terminated(payload: &[u8]) -> bool {
    payload.last() == Some(&BZFF_PAYLOAD_TERMINATOR)
}

/// Default size of the raw file slices used by glaze, independent of compression.
pub const CHUNK_PLAINTEXT_DEFAULT: usize = (3882 * 16) - 16;

/// Plaintext length of each raw slice for a large file.
pub fn plan_chunks(plaintext_size: usize, chunk_plaintext: usize) -> Vec<usize> {
    if plaintext_size <= chunk_plaintext {
        return vec![plaintext_size];
    }
    let mut out = Vec::new();
    let mut off = 0;
    while off < plaintext_size {
        out.push(chunk_plaintext.min(plaintext_size - off));
        off += chunk_plaintext;
    }
    out
}

// ============================================================================
// CA XML replies
// ============================================================================

/// Attributes of the first `<response …/>` (or named) element, e.g. sync_host_info's
/// `bz_auth_token`, `bz_upload_url`, `bz_cvt`, or an upload's `result="true"`.
pub fn xml_attributes(xml: &str, element: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let open = format!("<{element}");
    let Some(start) = xml.find(&open) else {
        return out;
    };
    let after_open = start + open.len();
    let Some(rel_end) = xml[after_open..].find('>') else {
        return out;
    };
    let body = &xml[after_open..after_open + rel_end];

    let mut rest = body;
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].trim();
        let after_eq = rest[eq + 1..].trim_start_matches(' ');
        if !after_eq.starts_with('"') {
            break;
        }
        let val_region = &after_eq[1..];
        let Some(val_end) = val_region.find('"') else {
            break;
        };
        if !key.is_empty() {
            out.insert(key.to_string(), val_region[..val_end].to_string());
        }
        rest = &val_region[val_end + 1..];
    }
    out
}

/// Convenience for the common `<response>` element.
pub fn response_attributes(xml: &str) -> HashMap<String, String> {
    xml_attributes(xml, "response")
}

// ============================================================================
// multipart/form-data (control-plane POSTs to caNNN are multipart — CONFIRMED)
// ============================================================================

pub struct MultipartFile {
    pub name: String,
    pub filename: String,
    pub data: Vec<u8>,
}

pub struct Multipart {
    pub body: Vec<u8>,
    pub content_type: String,
}

pub fn multipart(fields: &[(&str, &str)], files: &[MultipartFile]) -> Multipart {
    let boundary = format!("------------------------{}", &generate_hguid()[..16]);
    let mut body = Vec::new();
    for (k, v) in fields {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n")
                .as_bytes(),
        );
    }
    for f in files {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: binary\r\n\r\n",
                f.name, f.filename
            )
            .as_bytes(),
        );
        body.extend_from_slice(&f.data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Multipart {
        body,
        content_type: format!("multipart/form-data; boundary={boundary}"),
    }
}

// ============================================================================
// tests — mirror packages/BackblazeKit/Tests/BackblazeKitTests/LiveWireTests.swift
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn when() -> DateTime<Utc> {
        Utc.timestamp_opt(1_796_684_316, 0).unwrap() // 2026-12-07 22:58:36 UTC
    }

    #[test]
    fn hguid_layout_matches_the_official_installer() {
        // Both generated by the official 10.0.4.1081 installer in our capture (fallback node id).
        for (h, installed) in [
            ("c735f90521f06325a1210819", "2026-12-10 23:00:38"),
            ("c8789082d2736233a1200116", "2026-12-11 06:43:23"),
        ] {
            let ms = hguid_millis(h).unwrap();
            let t = Utc.timestamp_millis_opt(ms as i64).unwrap();
            assert_eq!(t.format("%Y-%m-%d %H:%M:%S").to_string(), installed, "{h}");
            // Rebuilt from its own parts (node id = odd positions, character 1 kept).
            let node: String = h.chars().skip(1).step_by(2).collect();
            let nibble = u8::from_str_radix(&h[1..2], 16).unwrap();
            assert_eq!(hguid_from_parts(ms, &node, nibble), h);
        }
        for _ in 0..1000 {
            let h = generate_hguid();
            assert_eq!(h.len(), 24);
            assert!(
                h.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')),
                "{h}"
            );
            assert!(!h.starts_with("99"), "{h}");
            let age = Utc::now().timestamp_millis() - hguid_millis(&h).unwrap() as i64;
            assert!(
                (0..60_000).contains(&age),
                "{h} encodes a time {age} ms ago"
            );
            // Fallback node id: decimal digits only (character 1 excepted).
            assert!(
                h.chars().skip(3).step_by(2).all(|c| c.is_ascii_digit()),
                "{h}"
            );
        }
    }

    #[test]
    fn fguid_matches_captured_layout() {
        let hguid = "a".repeat(24);
        let fg = fguid(&hguid, 0, "c000_v0001418_t0012", when()).unwrap();
        assert_eq!(
            fg,
            format!("4_h{hguid}_f0000000000000000_d20261207_m225836_c000_v0001418_t0012")
        );
        assert_eq!(fg.len(), 83);
        assert!(fguid("XYZ", 0, "c000_v0001418_t0012", when()).is_err());
    }

    #[test]
    fn cvt_and_nqhost() {
        let (c, v, t) = parse_cvt("c000_v0000666_t6666").unwrap();
        assert_eq!(
            (c.as_str(), v.as_str(), t.as_str()),
            ("000", "0000666", "6666")
        );
        assert_eq!(nqhost("0123456789ab", when()), "0123456789ab_2026_12_07");
        assert_eq!(hex_ascii("ab_1"), "61625f31");
        let h = generate_hguid();
        assert_eq!(h.len(), 24);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn xml_attributes_parse() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8" ?><content><response result="true" reason="none" bz_upload_url="https://pod-000-0666-00.backblaze.com" bz_auth_token="1_x" bz_cvt="c000_v0000666_t6666"/></content>"#;
        let a = response_attributes(xml);
        assert_eq!(a.get("result").map(String::as_str), Some("true"));
        assert_eq!(
            a.get("bz_upload_url").map(String::as_str),
            Some("https://pod-000-0666-00.backblaze.com")
        );
        assert_eq!(
            a.get("bz_cvt").map(String::as_str),
            Some("c000_v0000666_t6666")
        );
        assert_eq!(a.get("version"), None); // the <?xml …?> prolog must not be picked up
    }

    #[test]
    fn sha1_known_vector() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn bzff_chunk_round_trip() {
        let hguid = "b".repeat(24);
        let payload: Vec<u8> = (0..1000).map(|i| (i & 0xff) as u8).collect();
        let chunk = encode_bzff_chunk(&BzffChunk {
            type_digit: 0,
            hguid: hguid.clone(),
            file_id: 0x0e,
            timestamp: "20261207225836".into(),
            flags: DEFAULT_FLAGS.into(),
            payload: payload.clone(),
            trailer: vec![1, 2, 3, 4],
        })
        .unwrap();
        // 80-byte ASCII header, then payload, "bzend", 4-byte trailer
        assert_eq!(
            std::str::from_utf8(&chunk[0..80]).unwrap(),
            format!("bzff320_{hguid}000000000000000e20261207225836000000-------_n___")
        );
        assert_eq!(chunk.len(), 80 + payload.len() + 5 + 4);
        let d = decode_bzff_chunk(&chunk).unwrap();
        assert_eq!(d.type_digit, 0);
        assert_eq!(d.hguid, hguid);
        assert_eq!(d.file_id, 0x0e);
        assert_eq!(d.timestamp, "20261207225836");
        assert_eq!(d.payload, payload);
        assert_eq!(d.trailer, vec![1, 2, 3, 4]);
    }

    #[test]
    fn chunking_model() {
        // bzff payload = 1 flag byte + ciphertext (whole 16-byte blocks); payload ≡ 1 (mod 16).
        let ct = vec![0u8; 3882 * 16];
        let payload = frame_payload(0, &ct).unwrap();
        assert_eq!(payload.len(), 62113);
        assert_eq!(payload.len() % 16, 1);
        assert_eq!(payload[0], 0);
        assert!(frame_payload(0, &[0u8; 17]).is_err()); // not 16-aligned
        assert_eq!(STD_CHUNK_CIPHERTEXT, 62112);
        assert_eq!(CHUNK_OVERHEAD, 90);

        // large files split into standard-size plaintext chunks, remainder last; reassembly by order.
        let cp = STD_CHUNK_CIPHERTEXT - 16; // 62096
        assert_eq!(CHUNK_PLAINTEXT_DEFAULT, cp);
        assert_eq!(plan_chunks(100, cp), vec![100]);
        assert_eq!(plan_chunks(cp, cp), vec![cp]);
        assert_eq!(plan_chunks(cp + 10, cp), vec![cp, 10]);
        assert_eq!(plan_chunks(2 * cp, cp), vec![cp, cp]);
    }

    #[test]
    fn jamcrc32_known_vector() {
        // CRC-32("123456789") = 0xCBF43926; JAMCRC = ~that = 0x340BC6D9.
        assert_eq!(jamcrc32(b"123456789"), 0x340B_C6D9);
        assert_eq!(jamcrc32(b""), 0xFFFF_FFFF);
    }

    #[test]
    fn bzmany2_round_trip() {
        let hguid = "b".repeat(24);
        let cvt = "c000_v0001418_t0012";
        let batch = fguid(&hguid, 0, cvt, when()).unwrap(); // fileId 0
                                                            // real payload shape: 0x7d flag + IV(16) + AES-CBC ciphertext (length ≡ 1 mod 16)
        let payloads = [
            frame_payload(BZFF_FLAG, &[0u8; 32]).unwrap(),
            frame_payload(
                BZFF_FLAG,
                &(0..48).map(|i| (i & 0xff) as u8).collect::<Vec<u8>>(),
            )
            .unwrap(),
        ];
        let entries: Vec<Bzmany2Entry> = payloads
            .iter()
            .enumerate()
            .map(|(i, p)| {
                build_bzff_chunk_default(
                    if i == 0 { 0 } else { 1 },
                    &hguid,
                    0x1234 + i as u64,
                    "20261207225836",
                    p,
                )
                .unwrap()
            })
            .collect();
        let body = encode_bzmany2(&batch, &entries).unwrap();

        // header layout
        assert_eq!(
            std::str::from_utf8(&body[0..16]).unwrap(),
            "bz_many_files_20"
        );
        assert_eq!(std::str::from_utf8(&body[16..99]).unwrap(), batch);
        assert_eq!(std::str::from_utf8(&body[99..103]).unwrap(), "0002"); // count hex4
        assert_eq!(
            std::str::from_utf8(&body[103..111]).unwrap(),
            format!("{:08x}", body.len())
        );

        let dec = decode_bzmany2(&body).unwrap();
        assert!(dec.index_sha1_valid);
        assert_eq!(dec.fguid, batch);
        assert_eq!(
            dec.entries.iter().map(|e| e.file_id).collect::<Vec<_>>(),
            vec![0x1234, 0x1235]
        );
        assert_eq!(
            dec.entries.iter().map(|e| &e.chunk).collect::<Vec<_>>(),
            entries.iter().map(|e| &e.chunk).collect::<Vec<_>>()
        );
        // each chunk's JAMCRC trailer verifies, the index SHA-1 is the WHOLE chunk, and the
        // bzff32x round-trips (type digit 0 for the lead, 1 for the rest)
        for e in &dec.entries {
            assert!(verify_bzff_trailer(&e.chunk));
        }
        assert_eq!(
            dec.entries[0].content_sha1,
            sha1(&dec.entries[0].chunk).to_vec()
        );
        assert_eq!(
            decode_bzff_chunk(&dec.entries[0].chunk).unwrap().type_digit,
            0
        );
        assert_eq!(
            decode_bzff_chunk(&dec.entries[1].chunk).unwrap().type_digit,
            1
        );
        assert_eq!(
            decode_bzff_chunk(&dec.entries[1].chunk).unwrap().payload,
            payloads[1]
        );
    }

    fn fixture_batch() -> Vec<u8> {
        let hguid = "b".repeat(24);
        let fg = fguid(&hguid, 0, "c000_v0001418_t0012", when()).unwrap();
        let p0 = frame_payload(BZFF_FLAG, &[0u8; 32]).unwrap();
        let p1 = frame_payload(BZFF_FLAG, &[7u8; 48]).unwrap();
        let e0 = build_bzff_chunk_default(0, &hguid, 0x1234, "20261207225836", &p0).unwrap();
        let e1 = build_bzff_chunk_default(1, &hguid, 0x1235, "20261207225836", &p1).unwrap();
        encode_bzmany2(&fg, &[e0, e1]).unwrap()
    }

    #[test]
    fn decoders_reject_every_truncation_without_panicking() {
        let body = fixture_batch();
        assert!(decode_bzmany2(&body).is_ok());
        for k in 0..body.len() {
            assert!(
                decode_bzmany2(&body[..k]).is_err(),
                "prefix {k} should be rejected"
            );
        }
        let mut longer = body.clone();
        longer.push(0);
        assert!(
            decode_bzmany2(&longer).is_err(),
            "trailing bytes must be rejected"
        );

        let chunk = decode_bzmany2(&body).unwrap().entries.remove(0).chunk;
        for k in 0..chunk.len() {
            let _ = decode_bzff_chunk(&chunk[..k]); // must not panic
            let _ = verify_bzff_trailer(&chunk[..k]);
        }
    }

    #[test]
    fn decoders_survive_byte_flips() {
        let body = fixture_batch();
        for i in 0..body.len() {
            for flip in [0x01u8, 0x80, 0xff] {
                let mut b = body.clone();
                b[i] ^= flip;
                if let Ok(d) = decode_bzmany2(&b) {
                    for e in &d.entries {
                        let _ = decode_bzff_chunk(&e.chunk);
                        let _ = verify_bzff_trailer(&e.chunk);
                    }
                }
            }
        }
    }

    #[test]
    fn hostile_count_is_rejected_before_allocation() {
        let mut body = fixture_batch();
        body[99..103].copy_from_slice(b"ffff");
        let err = decode_bzmany2(&body).unwrap_err().to_string();
        assert!(err.contains("overruns"), "{err}");
    }

    #[test]
    fn header_builder_validates_inputs() {
        let h = "b".repeat(24);
        let p = frame_payload(BZFF_FLAG, &[0u8; 16]).unwrap();
        assert!(build_bzff_chunk_default(2, &h, 1, "20261207225836", &p).is_err());
        assert!(build_bzff_chunk_default(0, &"B".repeat(24), 1, "20261207225836", &p).is_err());
        assert!(build_bzff_chunk_default(0, &h, 1, "2026120722583x", &p).is_err());
        assert!(build_bzff_chunk(0, &h, 1, "20261207225836", "short", &p).is_err());
    }

    #[test]
    fn upload_payload_is_flag_body_terminator() {
        let p = frame_upload_payload(BZFF_FLAG, &[9u8; 32]).unwrap();
        assert_eq!(p.len(), 1 + 32 + 1);
        assert_eq!((p[0], *p.last().unwrap()), (BZFF_FLAG, 0x71));
        assert!(payload_is_terminated(&p));
        assert!(!payload_is_terminated(
            &frame_payload(BZFF_FLAG, &[9u8; 32]).unwrap()[..33]
        ));
        assert!(frame_upload_payload(BZFF_FLAG, &[0u8; 17]).is_err());
    }

    #[test]
    fn multipart_shape() {
        let mp = multipart(&[("hguid", "abc"), ("cluster_num", "000")], &[]);
        assert!(mp
            .content_type
            .starts_with("multipart/form-data; boundary="));
        let s = String::from_utf8(mp.body).unwrap();
        assert!(s.contains("name=\"hguid\"\r\n\r\nabc\r\n"));
        assert!(s.ends_with("--\r\n"));
    }
}
