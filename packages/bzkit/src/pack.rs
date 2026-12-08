//! Upload planning, plus the legacy Glaze chunk payload.
//!
//! * a large file is split into standard chunks (≈62 KB plaintext each, [`CHUNK_PLAINTEXT_DEFAULT`]);
//! * every chunk gets its own consecutive fileId and multiple chunks share a batch;
//! * uploads use the official envelope ([`crate::native`]); its chunks are compressed, so plans
//!   use a worst-case bound ([`plan_native_upload`]) before files are read;
//! * [`seal_chunk`] and [`open_chunk`] are the older Glaze payload (`0x7d ‖ IV ‖ AES-CBC`, no
//!   zlib, fixed size for a given input length, so [`plan_upload`] is exact). No client writes it
//!   any more. [`open_chunk`] reads chunks already stored that way, and [`seal_chunk`] builds
//!   them for tests.

use crate::crypto;
use crate::error::{BzError, Result};
use crate::livewire::{
    self, Bzmany2Entry, AES_BLOCK, BZFF_FLAG, BZFF_PAYLOAD_TERMINATOR, CHUNK_OVERHEAD, MF_HEADER,
    MF_INDEX_ENTRY,
};
use crate::native;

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

/// One planned `bz_many_files_2` batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchPlan {
    pub chunks: Vec<ChunkSpec>,
    /// Exact for self-hosted chunks, an upper bound for native chunks.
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
/// If `chunk_plaintext` is zero, a full chunk cannot fit in `max_batch_bytes`, or the source's
/// chunk count or fileId range overflows.
pub fn plan_upload(
    sizes: &[u64],
    first_file_id: u64,
    chunk_plaintext: usize,
    max_batch_bytes: usize,
) -> Result<Vec<BatchPlan>> {
    plan_with_wire_len(
        sizes,
        first_file_id,
        chunk_plaintext,
        max_batch_bytes,
        |len| {
            len.checked_add(2 * AES_BLOCK + CHUNK_OVERHEAD + 1)
                .map(|_| chunk_wire_len(len))
                .ok_or_else(|| BzError::Format("self-hosted chunk size overflow".into()))
        },
    )
}

/// Plan sources whose raw slices will serve as the inner bytes of native bzff32x chunks.
/// Each planned batch uses the maximum size allowed by the native writer's compression bound.
pub fn plan_native_upload(
    sizes: &[u64],
    first_file_id: u64,
    chunk_plaintext: usize,
    max_batch_bytes: usize,
) -> Result<Vec<BatchPlan>> {
    plan_with_wire_len(
        sizes,
        first_file_id,
        chunk_plaintext,
        max_batch_bytes,
        native::chunk_wire_len_bound,
    )
}

fn plan_with_wire_len(
    sizes: &[u64],
    first_file_id: u64,
    chunk_plaintext: usize,
    max_batch_bytes: usize,
    wire_len: impl Fn(usize) -> Result<usize>,
) -> Result<Vec<BatchPlan>> {
    if chunk_plaintext == 0 {
        return Err(BzError::Format("chunk_plaintext must be > 0".into()));
    }
    // The totalSize field holds at most eight hex digits. Subtract the fixed batch overhead
    // before comparing so the check also works on 32-bit clients.
    let max_batch_bytes = max_batch_bytes.min(u32::MAX as usize);
    if wire_len(chunk_plaintext)? > max_batch_bytes.saturating_sub(batch_wire_len([0])) {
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
            let add = MF_INDEX_ENTRY + wire_len(len)?;
            if !current.is_empty()
                && (add > max_batch_bytes - current_len || current.len() == 0xffff)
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

/// Encrypt one planned chunk in the legacy Glaze payload and build its bzff32x entry. No upload
/// path calls this any more (uploads use [`native::build_bzff_chunk_with_key`]); it remains for
/// tests that need chunks as older clients stored them.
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

/// Recover a legacy Glaze-payload chunk's plaintext from its bzff32x bytes with the file's key.
/// Chunks in the official envelope open with [`native::open_bzff_chunk`] instead.
///
/// # Errors
/// If the chunk is malformed, its trailer is wrong, or decryption fails.
pub fn open_chunk(chunk: &[u8], key: &[u8]) -> Result<Vec<u8>> {
    if !livewire::verify_bzff_trailer(chunk) {
        return Err(BzError::Format("bzff trailer (JAMCRC) mismatch".into()));
    }
    let c = livewire::decode_bzff_chunk(chunk)?;
    let p = &c.payload;
    // flag(1) + IV(16) + ≥1 ciphertext block + terminator(1). The flag value is opaque;
    // body alignment and the 0x71 terminator are required.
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
    fn self_hosted_wire_lengths_include_full_padding_blocks() {
        assert_eq!(chunk_wire_len(62_095), 62_203);
        assert_eq!(chunk_wire_len(CHUNK_PLAINTEXT_DEFAULT), 62_219);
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
