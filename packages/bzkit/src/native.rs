//! Native Backblaze default-account bzff32x envelope.
//!
//! The caller supplies the inner bytes, including any file or catalog records. Backblaze's
//! inner record format and server-side restore remain unverified.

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

/// Wrap a single chunk's inner bytes in a native default-account bzff32x entry using a fresh
/// AES key. Use [`build_bzff_chunk_with_key`] to share one file key across several chunks.
pub fn build_bzff_chunk(
    type_digit: u8,
    hguid: &str,
    file_id: u64,
    timestamp: &str,
    inner: &[u8],
    public_key: &RsaPublicKey,
) -> Result<Bzmany2Entry> {
    build_bzff_chunk_with_key(
        type_digit,
        hguid,
        file_id,
        timestamp,
        inner,
        &crypto::random_aes128_key(),
        public_key,
    )
}

/// Wrap inner bytes using the supplied file key and a fresh IV.
///
/// The payload starts with RSA-2048 PKCS#1 v1.5 ciphertext holding the AES key and IV (16 bytes
/// each), followed by AES-128-CBC with PKCS#7 padding over a zlib stream. The chunk ends in
/// `qbzend` and little-endian JAMCRC.
pub fn build_bzff_chunk_with_key(
    type_digit: u8,
    hguid: &str,
    file_id: u64,
    timestamp: &str,
    inner: &[u8],
    key: &[u8; AES_BLOCK],
    public_key: &RsaPublicKey,
) -> Result<Bzmany2Entry> {
    if public_key.n().bits() != RSA_BITS {
        return Err(BzError::Crypto(
            "native chunk requires an RSA-2048 key".into(),
        ));
    }
    let limit = zlib_len_bound(inner.len())
        .ok_or_else(|| BzError::Format("native zlib size overflow".into()))?;
    let mut compressed = compress(inner, Compression::default())?;
    if compressed.len() > limit {
        compressed = compress(inner, Compression::none())?;
        if compressed.len() > limit {
            return Err(BzError::Format(
                "native zlib stream exceeded its size bound".into(),
            ));
        }
    }

    let mut key_and_iv = [0; 2 * AES_BLOCK];
    let (key_bytes, iv) = key_and_iv.split_at_mut(AES_BLOCK);
    key_bytes.copy_from_slice(key);
    let mut rng = rand::rngs::OsRng;
    rng.fill_bytes(iv);
    let ciphertext = crypto::aes_encrypt(&compressed, key, iv)?;
    let mut payload = public_key
        .encrypt(&mut rng, Pkcs1v15Encrypt, &key_and_iv)
        .map_err(|e| BzError::Crypto(format!("native RSA envelope failed: {e}")))?;
    payload.extend_from_slice(&ciphertext);
    // The shared codec treats the q in qbzend as the last byte of BzffChunk.payload.
    payload.push(BZFF_PAYLOAD_TERMINATOR);
    livewire::build_bzff_chunk_default(type_digit, hguid, file_id, timestamp, &payload)
}

/// Recover the inner bytes of a native bzff32x chunk written by [`build_bzff_chunk_with_key`].
///
/// Checks the JAMCRC trailer and the `q` terminator, unseals the AES key and IV from the first
/// 256 payload bytes with RSA PKCS#1 v1.5, decrypts, and inflates. `keys` are tried in order
/// (the current key first, then retired ones). `max_inner` caps the inflated size, so a corrupt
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
        match open_with_key(envelope, ciphertext, key, max_inner) {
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
) -> Result<Vec<u8>> {
    let key_and_iv = key
        .decrypt(Pkcs1v15Encrypt, envelope)
        .map_err(|e| BzError::Crypto(format!("native RSA envelope did not open: {e}")))?;
    if key_and_iv.len() != 2 * AES_BLOCK {
        return Err(BzError::Crypto("sealed key is not 32 bytes".into()));
    }
    let (aes_key, iv) = key_and_iv.split_at(AES_BLOCK);
    let compressed = crypto::aes_decrypt(ciphertext, aes_key, iv)?;
    let mut inner = Vec::new();
    ZlibDecoder::new(compressed.as_slice())
        .take(max_inner as u64 + 1)
        .read_to_end(&mut inner)
        .map_err(|e| BzError::Format(format!("native zlib stream: {e}")))?;
    if inner.len() > max_inner {
        return Err(BzError::Format(
            "native chunk inflates past its recorded length".into(),
        ));
    }
    Ok(inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_envelope_wraps_caller_bytes() {
        let keys = crypto::generate_rsa_keypair(2048).unwrap();
        let input = b"inner bytes, including \0 and \xff".repeat(32);
        let entry = build_bzff_chunk(
            1,
            "0123456789abcdef01234567",
            42,
            "20261207225836",
            &input,
            &keys.public_key,
        )
        .unwrap();
        let chunk = livewire::decode_bzff_chunk(&entry.chunk).unwrap();
        assert_eq!((chunk.type_digit, chunk.file_id), (1, 42));
        let marker = entry.chunk.len() - 10;
        assert_eq!(&entry.chunk[marker..marker + 6], b"qbzend");
        assert!(livewire::verify_bzff_trailer(&entry.chunk));
        assert_eq!(entry.content_sha1, livewire::sha1(&entry.chunk));

        let envelope = &chunk.payload[..RSA_BYTES];
        let ciphertext = &chunk.payload[RSA_BYTES..chunk.payload.len() - 1];
        let key_and_iv = keys.private_key.decrypt(Pkcs1v15Encrypt, envelope).unwrap();
        assert_eq!(key_and_iv.len(), 32);
        let (key, iv) = key_and_iv.split_at(16);
        let compressed = crypto::aes_decrypt(ciphertext, key, iv).unwrap();
        let mut output = Vec::new();
        ZlibDecoder::new(compressed.as_slice())
            .read_to_end(&mut output)
            .unwrap();
        assert_eq!(output, input);
    }

    #[test]
    fn open_round_trips_and_tries_retired_keys() {
        let (new, old) = (
            crypto::generate_rsa_keypair(2048).unwrap(),
            crypto::generate_rsa_keypair(2048).unwrap(),
        );
        let input = b"hello glaze".repeat(100);
        let entry = build_bzff_chunk(
            0,
            "0123456789abcdef01234567",
            7,
            "20261207225836",
            &input,
            &old.public_key,
        )
        .unwrap();
        let keys = [new.private_key.clone(), old.private_key.clone()];
        assert_eq!(open_bzff_chunk(&entry.chunk, &keys, 4096).unwrap(), input);
        assert!(open_bzff_chunk(&entry.chunk, &keys[..1], 4096).is_err());
        assert!(open_bzff_chunk(&entry.chunk, &keys, input.len() - 1).is_err());
        let mut torn = entry.chunk.clone();
        torn[100] ^= 1;
        assert!(open_bzff_chunk(&torn, &keys, 4096).is_err());
    }

    #[test]
    fn rejects_wrong_rsa_size_and_overflowing_bound() {
        let keys = crypto::generate_rsa_keypair(1024).unwrap();
        assert!(build_bzff_chunk(
            0,
            "0123456789abcdef01234567",
            42,
            "20261207225836",
            b"",
            &keys.public_key
        )
        .is_err());
        assert!(chunk_wire_len_bound(usize::MAX).is_err());
    }
}
