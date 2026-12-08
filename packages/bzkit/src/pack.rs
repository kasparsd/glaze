//! Protocol-faithful upload planning and chunk sealing (docs/protocol/spec.md; capture-log §4, §7).
//!
//! What the capture shows, and what this module reproduces:
//! * a large file is split into standard chunks (≈62 KB plaintext each, [`CHUNK_PLAINTEXT_DEFAULT`]);
//! * every chunk gets its own **consecutive fileId** — the server reassembles by fileId order,
//!   the bzff header carries no offset;
//! * many chunks (from many files) share one `bz_many_files_2` batch; the captured batch was
//!   563,829 bytes / 11 chunks;
//! * the type digit is `0` on each batch's first chunk and `1` on the rest;
//! * each chunk payload is `flag + IV(16) + AES-128-CBC(PKCS7) + 0x71`, with a fresh IV per chunk
//!   and the client's own per-file key. The trailing `0x71` is the only payload byte the pod
//!   validates (capture-log §7).
//!
//! The plan is computed from file sizes alone: a chunk's wire length is a pure function of its
//! plaintext length, so batches are packed to an exact byte budget before any file is read.

use crate::crypto;
use crate::error::{BzError, Result};
use crate::livewire::{
    self, Bzmany2Entry, AES_BLOCK, BZFF_FLAG, BZFF_PAYLOAD_TERMINATOR, CHUNK_OVERHEAD, MF_HEADER,
    MF_INDEX_ENTRY,
};

pub use crate::livewire::CHUNK_PLAINTEXT_DEFAULT;

/// Default batch byte budget. ASSUMED: the server's limit is unknown; the genuine client sent a
/// 563,829-byte batch, and this budget (576 KiB) holds nine standard chunks plus framing, the
/// same order of magnitude. Override per call when experimenting.
pub const DEFAULT_MAX_BATCH_BYTES: usize = 576 * 1024;

/// One planned chunk: which source, which byte range, and the fileId it is uploaded under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkSpec {
    /// Index into the `sizes` slice given to [`plan_upload`].
    pub source: usize,
    /// 0-based chunk number within its source.
    pub chunk_index: u32,
    /// Plaintext byte offset within the source.
    pub offset: u64,
    /// Plaintext length of this chunk.
    pub len: usize,
    /// The fileId this chunk is uploaded under (consecutive across the whole plan).
    pub file_id: u64,
}

/// One planned `bz_many_files_2` batch and its exact encoded size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchPlan {
    pub chunks: Vec<ChunkSpec>,
    pub encoded_len: usize,
}

/// AES-128-CBC/PKCS7 ciphertext length for `plain` bytes (padding is always 1..=16 bytes).
#[must_use]
pub const fn pkcs7_len(plain: usize) -> usize {
    (plain / AES_BLOCK + 1) * AES_BLOCK
}

/// Full bzff32x chunk length on the wire for `plain` plaintext bytes:
/// header 80 + flag 1 + IV 16 + ciphertext + terminator 1 + "bzend" 5 + trailer 4.
#[must_use]
pub const fn chunk_wire_len(plain: usize) -> usize {
    CHUNK_OVERHEAD + AES_BLOCK + pkcs7_len(plain) + 1
}

/// Encoded batch length for chunks of the given wire lengths.
#[must_use]
pub fn batch_wire_len(chunk_wire_lens: impl IntoIterator<Item = usize>) -> usize {
    let (n, sum) = chunk_wire_lens
        .into_iter()
        .fold((0, 0), |(n, s), l| (n + 1, s + l));
    MF_HEADER + n * MF_INDEX_ENTRY + 20 + sum
}

/// Plan the upload of sources with the given sizes.
///
/// Sources are chunked in order with consecutive fileIds starting at `first_file_id`; an empty
/// source still yields one (empty-plaintext) chunk. Chunks are packed greedily into batches
/// whose encoded size never exceeds `max_batch_bytes`.
///
/// # Errors
/// If `chunk_plaintext` is zero, a single chunk cannot fit in `max_batch_bytes`, a batch would
/// exceed the format's 0xffff-entry limit, or fileIds would overflow `u64`.
pub fn plan_upload(
    sizes: &[u64],
    first_file_id: u64,
    chunk_plaintext: usize,
    max_batch_bytes: usize,
) -> Result<Vec<BatchPlan>> {
    if chunk_plaintext == 0 {
        return Err(BzError::Format("chunk_plaintext must be > 0".into()));
    }
    if batch_wire_len([chunk_wire_len(chunk_plaintext)]) > max_batch_bytes {
        return Err(BzError::Format(format!(
            "max_batch_bytes {max_batch_bytes} cannot hold one {chunk_plaintext}-byte chunk"
        )));
    }
    let step = chunk_plaintext as u64;
    let mut batches = Vec::new();
    let mut current: Vec<ChunkSpec> = Vec::new();
    let mut current_len = batch_wire_len([]);
    let mut next_id = first_file_id;

    for (source, &size) in sizes.iter().enumerate() {
        let n_chunks = if size == 0 { 1 } else { size.div_ceil(step) };
        for k in 0..n_chunks {
            let offset = k * step;
            // Each chunk is at most `chunk_plaintext`, so this fits in usize.
            let len = usize::try_from((size - offset).min(step)).unwrap_or(chunk_plaintext);
            let add = MF_INDEX_ENTRY + chunk_wire_len(len);
            if !current.is_empty()
                && (current_len + add > max_batch_bytes || current.len() == 0xffff)
            {
                batches.push(BatchPlan {
                    chunks: std::mem::take(&mut current),
                    encoded_len: current_len,
                });
                current_len = batch_wire_len([]);
            }
            current.push(ChunkSpec {
                source,
                chunk_index: u32::try_from(k)
                    .map_err(|_| BzError::Format("too many chunks in one source".into()))?,
                offset,
                len,
                file_id: next_id,
            });
            current_len += add;
            next_id = next_id
                .checked_add(1)
                .ok_or_else(|| BzError::Format("fileId counter overflow".into()))?;
        }
    }
    if !current.is_empty() {
        batches.push(BatchPlan {
            chunks: current,
            encoded_len: current_len,
        });
    }
    Ok(batches)
}

/// Encrypt one planned chunk and build its bzff32x entry.
///
/// `position_in_batch` decides the type digit (0 for the batch's lead chunk). A fresh random IV
/// is drawn per chunk; `key` is the source file's AES-128 key (keep it: it is the only way to
/// restore). `plaintext.len()` must equal `spec.len`.
///
/// # Errors
/// On a length mismatch, a bad key, or invalid header fields.
pub fn seal_chunk(
    spec: &ChunkSpec,
    plaintext: &[u8],
    key: &[u8],
    position_in_batch: usize,
    hguid: &str,
    timestamp: &str,
) -> Result<Bzmany2Entry> {
    if plaintext.len() != spec.len {
        return Err(BzError::Format(format!(
            "chunk {} plaintext is {} bytes, plan says {}",
            spec.file_id,
            plaintext.len(),
            spec.len
        )));
    }
    let iv = crypto::random_bytes(AES_BLOCK);
    let mut blob = Vec::with_capacity(AES_BLOCK + pkcs7_len(plaintext.len()));
    blob.extend_from_slice(&iv);
    blob.extend_from_slice(&crypto::aes_encrypt(plaintext, key, &iv)?);
    let payload = livewire::frame_upload_payload(BZFF_FLAG, &blob)?;
    let type_digit = u8::from(position_in_batch != 0);
    let entry =
        livewire::build_bzff_chunk_default(type_digit, hguid, spec.file_id, timestamp, &payload)?;
    debug_assert_eq!(entry.chunk.len(), chunk_wire_len(spec.len));
    Ok(entry)
}

/// Recover a chunk's plaintext from its bzff32x bytes with the file's key (restore path).
///
/// # Errors
/// If the chunk is malformed, its trailer is wrong, or decryption fails.
pub fn open_chunk(chunk: &[u8], key: &[u8]) -> Result<Vec<u8>> {
    if !livewire::verify_bzff_trailer(chunk) {
        return Err(BzError::Format("bzff trailer (JAMCRC) mismatch".into()));
    }
    let c = livewire::decode_bzff_chunk(chunk)?;
    let p = &c.payload;
    // flag(1) + IV(16) + ≥1 ciphertext block + terminator(1); the flag value is not checked
    // (the real client varies it), but body alignment and the 0x71 terminator are.
    if p.len() < 2 + 2 * AES_BLOCK
        || (p.len() - 2) % AES_BLOCK != 0
        || p.last() != Some(&BZFF_PAYLOAD_TERMINATOR)
    {
        return Err(BzError::Format(
            "payload is not flag + IV + ciphertext + 0x71".into(),
        ));
    }
    let body = &p[1..p.len() - 1];
    crypto::aes_decrypt(&body[AES_BLOCK..], key, &body[..AES_BLOCK])
}

#[cfg(test)]
mod tests {
    use super::*;

    const HG: &str = "0123456789abcdef01234567";
    const TS: &str = "20261207225836";

    #[test]
    fn wire_lengths_match_the_capture() {
        // A standard captured chunk: 62095 plaintext → 62096 ct → +IV = 62112 = 3882 blocks,
        // 62202 bytes total. The real client's 0x71 sits inside that block-aligned region; ours is
        // appended after the ciphertext, so our chunk is exactly one byte longer.
        assert_eq!(chunk_wire_len(62_095), 62_202 + 1);
        assert_eq!(
            AES_BLOCK + pkcs7_len(62_095),
            livewire::STD_CHUNK_CIPHERTEXT
        );
        // The default chunk (62096) needs one more pad block: the capture's 3883-block chunk.
        assert_eq!(AES_BLOCK + pkcs7_len(CHUNK_PLAINTEXT_DEFAULT), 3883 * 16);
    }

    #[test]
    fn large_file_gets_consecutive_file_ids_in_order() {
        let cp = CHUNK_PLAINTEXT_DEFAULT as u64;
        let plan = plan_upload(
            &[100, 3 * cp + 5, 0],
            0x10,
            CHUNK_PLAINTEXT_DEFAULT,
            DEFAULT_MAX_BATCH_BYTES,
        )
        .unwrap();
        let all: Vec<&ChunkSpec> = plan.iter().flat_map(|b| &b.chunks).collect();
        assert_eq!(all.len(), 1 + 4 + 1);
        let ids: Vec<u64> = all.iter().map(|c| c.file_id).collect();
        assert_eq!(ids, (0x10..0x16).collect::<Vec<_>>());
        let big: Vec<_> = all.iter().filter(|c| c.source == 1).collect();
        assert_eq!(
            big.iter().map(|c| c.offset).collect::<Vec<_>>(),
            vec![0, cp, 2 * cp, 3 * cp]
        );
        assert_eq!(big.last().unwrap().len, 5);
        assert_eq!(all.last().unwrap().len, 0); // empty file → one empty chunk
    }

    #[test]
    fn batches_respect_the_budget() {
        let sizes = vec![40 * CHUNK_PLAINTEXT_DEFAULT as u64, 10, 20_000, 1];
        let plan =
            plan_upload(&sizes, 1, CHUNK_PLAINTEXT_DEFAULT, DEFAULT_MAX_BATCH_BYTES).unwrap();
        assert!(plan.len() > 1);
        for b in &plan {
            assert!(b.encoded_len <= DEFAULT_MAX_BATCH_BYTES);
            assert_eq!(
                b.encoded_len,
                batch_wire_len(b.chunks.iter().map(|c| chunk_wire_len(c.len)))
            );
        }
        assert!(plan_upload(&[1], 0, CHUNK_PLAINTEXT_DEFAULT, 1000).is_err());
        assert!(plan_upload(&[1], 0, 0, DEFAULT_MAX_BATCH_BYTES).is_err());
        assert!(plan_upload(&[1, 1], u64::MAX, 16, DEFAULT_MAX_BATCH_BYTES).is_err());
    }

    #[test]
    fn sealed_batches_encode_to_planned_size_and_round_trip() {
        // Three files, small chunk size so the big one spans batches.
        let files: Vec<Vec<u8>> = vec![
            (0..5000u32).map(|i| (i % 251) as u8).collect(),
            b"hello".to_vec(),
            Vec::new(),
        ];
        let keys: Vec<Vec<u8>> = files.iter().map(|_| crypto::random_bytes(16)).collect();
        let sizes: Vec<u64> = files.iter().map(|f| f.len() as u64).collect();
        let budget = batch_wire_len([chunk_wire_len(1024); 3]);
        let plan = plan_upload(&sizes, 7, 1024, budget).unwrap();
        assert!(plan.len() >= 2);

        let mut restored: Vec<Vec<u8>> = vec![Vec::new(); files.len()];
        for b in &plan {
            let entries: Vec<Bzmany2Entry> = b
                .chunks
                .iter()
                .enumerate()
                .map(|(pos, c)| {
                    let off = usize::try_from(c.offset).unwrap();
                    seal_chunk(
                        c,
                        &files[c.source][off..off + c.len],
                        &keys[c.source],
                        pos,
                        HG,
                        TS,
                    )
                    .unwrap()
                })
                .collect();
            let fg = livewire::fguid(HG, 0, "c000_v0001418_t0012", chrono::Utc::now()).unwrap();
            let body = livewire::encode_bzmany2(&fg, &entries).unwrap();
            assert_eq!(body.len(), b.encoded_len, "planned size must be exact");

            let dec = livewire::decode_bzmany2(&body).unwrap();
            assert!(dec.index_sha1_valid);
            for (pos, (e, c)) in dec.entries.iter().zip(&b.chunks).enumerate() {
                assert_eq!(e.file_id, c.file_id);
                assert_eq!(
                    livewire::decode_bzff_chunk(&e.chunk).unwrap().type_digit,
                    u8::from(pos != 0)
                );
                assert_eq!(e.content_sha1, livewire::sha1(&e.chunk).to_vec());
                assert!(livewire::payload_is_terminated(
                    &livewire::decode_bzff_chunk(&e.chunk).unwrap().payload
                ));
                restored[c.source].extend(open_chunk(&e.chunk, &keys[c.source]).unwrap());
            }
        }
        assert_eq!(restored, files);
    }

    #[test]
    fn open_chunk_rejects_tampering() {
        let spec = ChunkSpec {
            source: 0,
            chunk_index: 0,
            offset: 0,
            len: 3,
            file_id: 1,
        };
        let key = crypto::random_bytes(16);
        let mut e = seal_chunk(&spec, b"abc", &key, 0, HG, TS).unwrap();
        assert_eq!(open_chunk(&e.chunk, &key).unwrap(), b"abc");
        e.chunk[100] ^= 1;
        assert!(open_chunk(&e.chunk, &key).is_err());
        assert!(seal_chunk(&spec, b"abcd", &key, 0, HG, TS).is_err());
    }
}
