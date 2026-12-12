//! Native Backblaze default-account bzff32x envelope.
//!
//! A chunk is `sealed_FEK(256) ‖ AES-128-CBC(zlib or stored record + file bytes) ‖ q`
//! (docs/protocol/spec.md section 4). [`build_official_chunk`] writes it, [`open_bzff_chunk`] reads it.

use crate::crypto;
use crate::error::{BzError, Result};
use crate::livewire::{self, Bzmany2Entry, AES_BLOCK, BZFF_PAYLOAD_TERMINATOR, CHUNK_OVERHEAD};
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use rand::RngCore;
use rsa::{traits::PublicKeyParts, Pkcs1v15Encrypt, RsaPrivateKey, RsaPublicKey};
use std::io::{Read, Write};

const RSA_BITS: usize = 2048;
const RSA_BYTES: usize = RSA_BITS / 8;

fn zlib_len_bound(inner_len: usize) -> Option<usize> {
    // Reserve room for a zlib header, Adler-32, and five bytes of overhead per 16 KiB
    // stored block, including a possible final empty block.
    inner_len.checked_add(6 + 5 * (inner_len / (16 * 1024) + 1))
}

/// Upper bound for the full chunk length, including compression, AES padding and framing.
pub fn chunk_wire_len_bound(inner_len: usize) -> Result<usize> {
    zlib_len_bound(inner_len)
        // CBC padding adds between 1 and 16 bytes.
        .and_then(|len| len.checked_add(AES_BLOCK))
        .and_then(|len| (len / AES_BLOCK * AES_BLOCK).checked_add(RSA_BYTES + CHUNK_OVERHEAD))
        .ok_or_else(|| BzError::Format("native chunk size overflow".into()))
}

fn compress(inner: &[u8], level: Compression) -> Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), level);
    encoder.write_all(inner)?;
    Ok(encoder.finish()?)
}

/// Seal `body` (already compressed, or stored) under `key` with a fresh IV and frame it.
fn seal_payload(
    type_digit: u8,
    hguid: &str,
    file_id: u64,
    timestamp: &str,
    body: &[u8],
    key: &[u8; AES_BLOCK],
    public_key: &RsaPublicKey,
) -> Result<Bzmany2Entry> {
    let mut key_and_iv = [0; 2 * AES_BLOCK];
    let (key_bytes, iv) = key_and_iv.split_at_mut(AES_BLOCK);
    key_bytes.copy_from_slice(key);
    let mut rng = rand::rngs::OsRng;
    rng.fill_bytes(iv);
    let ciphertext = crypto::aes_encrypt(body, key, iv)?;
    let mut payload = public_key
        .encrypt(&mut rng, Pkcs1v15Encrypt, &key_and_iv)
        .map_err(|e| BzError::Crypto(format!("native RSA envelope failed: {e}")))?;
    payload.extend_from_slice(&ciphertext);
    // The shared codec treats the q in qbzend as the last byte of BzffChunk.payload.
    payload.push(BZFF_PAYLOAD_TERMINATOR);
    livewire::build_bzff_chunk_default(type_digit, hguid, file_id, timestamp, &payload)
}

/// Longest the fixed columns of a record can be: the 83-byte fguid, 40-hex SHA-1, three 16-hex
/// ids and times, a `cf` id, a 20-digit size, flags, thread, chunkInfo, the 8-hex length prefix
/// and the separators. A record is at most this plus the path's bytes, then a NUL.
pub const RECORD_FIXED_MAX: usize = 400;

/// The official client's chunk plaintext starts with a record (CONFIRMED, 10.0.4.1081 capture,
/// 28 decrypted chunks): `<8 lowercase hex: byte length of what follows>_<the file's own
/// bz_done "+" line>`, no newline, then a `0x00`, then the file bytes. `line` is that
/// `bz_done` line (version `5` first).
#[must_use]
pub fn encode_record(line: &str) -> Vec<u8> {
    let mut out = format!("{:08x}_{line}", line.len() + 1).into_bytes();
    out.push(0);
    out
}

/// Split a record off the front of `inner`, returning its `bz_done` line text and the file
/// bytes. `None` unless the whole record checks out: the length prefix, a `5` line of 14
/// columns, and the line's SHA-1 equals the SHA-1 of the bytes after it. That last check is
/// what tells a record from arbitrary bytes.
#[must_use]
pub fn split_record(inner: &[u8]) -> Option<(&str, &[u8])> {
    let n = usize::from_str_radix(std::str::from_utf8(inner.get(..8)?).ok()?, 16).ok()?;
    if !inner[..8]
        .iter()
        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    let text = inner.get(8..8usize.checked_add(n)?)?;
    if *inner.get(8 + n)? != 0 {
        return None;
    }
    let line = std::str::from_utf8(text).ok()?.strip_prefix("_5")?;
    let line = format!("5{line}");
    let parsed = crate::bzdone::Line::parse(&line).ok()?;
    let data = &inner[8 + n + 1..];
    let sha1 = parsed.sha1?;
    (sha1[..] == livewire::sha1(data)[..] && parsed.size == data.len() as u64).then(|| {
        (
            std::str::from_utf8(&inner[8..8 + n]).unwrap_or_default(),
            data,
        )
    })
}

/// Whether the official client compresses a chunk (type digit `1`) or stores it (`0`).
///
/// CONFIRMED (10.0.4.1081 capture, files of 0 to 200,000 bytes, text and random, `.txt` and
/// `.bin`): a `.txt` file is always compressed, even random bytes of 200,000 (where zlib makes
/// it larger). Otherwise a file of 1 to 8 bytes is stored whatever it holds; random data of 12
/// to 800 bytes is compressed (the record in front of it compresses) and of 1000 bytes or more
/// is stored (1000, 1024, 2000 ... 5 MiB, every part of a 120 MiB file); text-like data is
/// compressed at every size tried (16 bytes to 15,600). An empty file was stored.
///
/// ASSUMED where the capture is silent: only `.txt` counts as a text extension (no other was
/// probed); 9 to 11 bytes compress; random data from 800 up to 900 bytes compresses and from 900
/// up is stored (the true edge lies between 800 and 1000); and "text-like" means zlib shrinks a
/// sample of the first 64 KiB to under 90%.
#[must_use]
pub fn compresses(path: &str, data: &[u8]) -> bool {
    const PROBE: usize = 64 * 1024;
    if path
        .rsplit(['/', '\\'])
        .next()
        .and_then(|name| name.rsplit_once('.'))
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("txt"))
    {
        return true;
    }
    if data.len() <= 8 {
        return false;
    }
    if data.len() < 900 {
        return true;
    }
    let sample = &data[..data.len().min(PROBE)];
    compress(sample, Compression::default()).is_ok_and(|z| z.len() * 10 < sample.len() * 9)
}

/// Build a chunk the way the official client does: the record (see [`encode_record`]) then the
/// file bytes, as zlib (type digit `1`) or stored (`0`), as [`compresses`] decides for `path`.
///
/// # Errors
/// If the key is not RSA-2048 or the header fields are invalid.
#[allow(clippy::too_many_arguments)]
pub fn build_official_chunk(
    hguid: &str,
    file_id: u64,
    timestamp: &str,
    path: &str,
    line: &str,
    data: &[u8],
    key: &[u8; AES_BLOCK],
    public_key: &RsaPublicKey,
) -> Result<Bzmany2Entry> {
    if public_key.n().bits() != RSA_BITS {
        return Err(BzError::Crypto(
            "native chunk requires an RSA-2048 key".into(),
        ));
    }
    let mut inner = encode_record(line);
    inner.extend_from_slice(data);
    if compresses(path, data) {
        let limit = zlib_len_bound(inner.len())
            .ok_or_else(|| BzError::Format("native zlib size overflow".into()))?;
        let mut z = compress(&inner, Compression::default())?;
        if z.len() > limit {
            z = compress(&inner, Compression::none())?;
        }
        return seal_payload(1, hguid, file_id, timestamp, &z, key, public_key);
    }
    seal_payload(0, hguid, file_id, timestamp, &inner, key, public_key)
}

/// Recover the file bytes of a native bzff32x chunk (a record, then the bytes, see
/// [`build_official_chunk`]).
///
/// Checks the JAMCRC trailer and the `q` terminator, unseals the AES key and IV from the first
/// 256 payload bytes with RSA PKCS#1 v1.5, decrypts, and inflates. `keys` are tried in order
/// (the current key first, then retired ones). `max_inner` caps the inflated size (record included), so a corrupt
/// or hostile chunk can't expand without bound.
///
/// # Errors
/// If the chunk is malformed, no key opens it, or the inflated data is longer than `max_inner`.
pub fn open_bzff_chunk(chunk: &[u8], keys: &[RsaPrivateKey], max_inner: usize) -> Result<Vec<u8>> {
    if !livewire::verify_bzff_trailer(chunk) {
        return Err(BzError::Format("bzff trailer (JAMCRC) mismatch".into()));
    }
    let decoded = livewire::decode_bzff_chunk(chunk)?;
    let payload = decoded
        .payload
        .strip_suffix(&[BZFF_PAYLOAD_TERMINATOR])
        .ok_or_else(|| BzError::Format("payload missing the q terminator".into()))?;
    if payload.len() <= RSA_BYTES || !(payload.len() - RSA_BYTES).is_multiple_of(AES_BLOCK) {
        return Err(BzError::Format(
            "payload is not sealed key + AES-CBC ciphertext".into(),
        ));
    }
    let (envelope, ciphertext) = payload.split_at(RSA_BYTES);
    let mut last = BzError::Crypto("no key given".into());
    for key in keys {
        match open_with_key(envelope, ciphertext, key, max_inner, decoded.type_digit) {
            Ok(inner) => return Ok(inner),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn open_with_key(
    envelope: &[u8],
    ciphertext: &[u8],
    key: &RsaPrivateKey,
    max_inner: usize,
    type_digit: u8,
) -> Result<Vec<u8>> {
    let key_and_iv = key
        .decrypt(Pkcs1v15Encrypt, envelope)
        .map_err(|e| BzError::Crypto(format!("native RSA envelope did not open: {e}")))?;
    if key_and_iv.len() != 2 * AES_BLOCK {
        return Err(BzError::Crypto("sealed key is not 32 bytes".into()));
    }
    let (aes_key, iv) = key_and_iv.split_at(AES_BLOCK);
    let body = crypto::aes_decrypt(ciphertext, aes_key, iv)?;
    // Type 0 is a stored record, anything else a zlib stream holding one.
    let inner = if type_digit == 0 {
        body
    } else {
        let mut inner = Vec::new();
        ZlibDecoder::new(body.as_slice())
            .take(max_inner as u64 + 1)
            .read_to_end(&mut inner)
            .map_err(|e| BzError::Format(format!("native zlib stream: {e}")))?;
        if inner.len() > max_inner {
            return Err(BzError::Format(
                "native chunk inflates past its recorded length".into(),
            ));
        }
        inner
    };
    let (_, data) = split_record(&inner)
        .ok_or_else(|| BzError::Format("chunk does not hold a valid record".into()))?;
    check_len(data.to_vec(), max_inner)
}

fn check_len(data: Vec<u8>, max_inner: usize) -> Result<Vec<u8>> {
    if data.len() > max_inner {
        return Err(BzError::Format(
            "native chunk is longer than its recorded length".into(),
        ));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk_of(data: &[u8], public_key: &RsaPublicKey) -> Result<Bzmany2Entry> {
        build_official_chunk(
            "0123456789abcdef01234567",
            7,
            "20261210234431",
            "a.bin",
            &line_for(data, 7),
            data,
            &crypto::random_aes128_key(),
            public_key,
        )
    }

    #[test]
    fn open_round_trips_and_tries_retired_keys() {
        let (new, old) = (
            crypto::generate_rsa_keypair(2048).unwrap(),
            crypto::generate_rsa_keypair(2048).unwrap(),
        );
        let input = b"hello glaze".repeat(100);
        let entry = chunk_of(&input, &old.public_key).unwrap();
        let keys = [new.private_key.clone(), old.private_key.clone()];
        let cap = input.len() + RECORD_FIXED_MAX;
        assert_eq!(open_bzff_chunk(&entry.chunk, &keys, cap).unwrap(), input);
        assert!(open_bzff_chunk(&entry.chunk, &keys[..1], cap).is_err());
        assert!(open_bzff_chunk(&entry.chunk, &keys, input.len() - 1).is_err());
        let mut torn = entry.chunk.clone();
        torn[100] ^= 1;
        assert!(open_bzff_chunk(&torn, &keys, cap).is_err());
    }

    #[test]
    fn rejects_wrong_rsa_size_and_overflowing_bound() {
        let keys = crypto::generate_rsa_keypair(1024).unwrap();
        assert!(chunk_of(b"", &keys.public_key).is_err());
        assert!(chunk_wire_len_bound(usize::MAX).is_err());
    }

    fn line_for(data: &[u8], file_id: u64) -> String {
        use crate::bzdone::{Action, ChunkInfo, Line};
        Line {
            action: Action::Added,
            flags: "m--".into(),
            timestamp: "20261210234431".into(),
            fguid: format!(
                "4_h0123456789abcdef01234567_f{file_id:016x}_d20261210_m234431_c003_v0312048_t0052"
            ),
            thread: "u08".into(),
            file_id,
            chunk: ChunkInfo::Whole,
            sha1: Some(livewire::sha1(data)[..].try_into().unwrap()),
            create_ms: Some(1),
            mod_ms: Some(2),
            chunk_file_id: None,
            size: data.len() as u64,
            path: "C:\\users\\wine\\hello.txt".into(),
        }
        .encode()
        .unwrap()
    }

    #[test]
    fn official_chunks_carry_a_record_and_pick_zlib_or_stored() {
        let keys = crypto::generate_rsa_keypair(2048).unwrap();
        let hguid = "0123456789abcdef01234567";
        let key = crypto::random_aes128_key();
        // 1 MiB, as captured: zlib's per-block overhead then outweighs what the record saves.
        let random = crypto::random_bytes(1 << 20);
        let cases: [(&str, &[u8], u8); 6] = [
            ("a.bin", b"hello hello hello hello hello hello", 1),
            ("a.bin", &random, 0),
            ("a.bin", b"", 0),
            ("a.bin", b"1234567", 0),
            ("a.bin", b"123456789012", 1),
            ("C:\\x\\a.TXT", &random, 1),
        ];
        for (path, data, digit) in cases {
            let line = line_for(data, 7);
            let e = build_official_chunk(
                hguid,
                7,
                "20261210234431",
                path,
                &line,
                data,
                &key,
                &keys.public_key,
            )
            .unwrap();
            let c = livewire::decode_bzff_chunk(&e.chunk).unwrap();
            assert_eq!(c.type_digit, digit, "{} bytes", data.len());
            let cap = data.len() + RECORD_FIXED_MAX + 64;
            assert_eq!(
                open_bzff_chunk(&e.chunk, std::slice::from_ref(&keys.private_key), cap).unwrap(),
                data
            );
        }
    }

    #[test]
    fn the_record_is_length_prefixed_and_checked_against_the_bytes() {
        let line = line_for(b"abc", 1);
        let mut inner = encode_record(&line);
        let n = usize::from_str_radix(std::str::from_utf8(&inner[..8]).unwrap(), 16).unwrap();
        assert_eq!(n, line.len() + 1);
        assert_eq!(&inner[8..10], b"_5");
        inner.extend_from_slice(b"abc");
        assert_eq!(
            split_record(&inner).map(|(l, d)| (l.len(), d)),
            Some((n, &b"abc"[..]))
        );
        // Other bytes after the same record: the SHA-1 no longer matches, so it is not a record.
        let last = inner.len() - 1;
        inner[last] = b'x';
        assert!(split_record(&inner).is_none());
        assert!(split_record(b"00000000_5\t").is_none());
        assert!(split_record(b"plain file bytes that look nothing like it").is_none());
    }
}
