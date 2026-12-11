//! Upload planning, plus the legacy Glaze chunk payload.
//!
//! * [`plan_official`] plans what the official client uploads (docs/protocol/spec.md §4):
//!   small files whole and batched together, medium files whole, one per batch, and large
//!   files in 10 MiB parts, one part per batch. [`Sizing`] holds the cutoffs and cites the
//!   evidence for each;
//! * a chunk's header fileId comes from the path's id slots ([`ChunkSpec::id_slot`]); the
//!   planner leaves `file_id` at zero and the caller fills it from the index;
//! * uploads use the official envelope ([`crate::native`]); its chunks are compressed, so plans
//!   use a worst-case bound ([`native::chunk_wire_len_bound`]) before files are read;
//! * [`plan_upload`], [`seal_chunk`] and [`open_chunk`] are the older Glaze plan and payload
//!   (`0x7d ‖ IV ‖ AES-CBC`, no zlib, 62,096-byte chunks with consecutive fileIds, fixed size
//!   for a given input length, so the plan is exact). No client writes it any more.
//!   [`open_chunk`] reads chunks already stored that way, and the other two build them for
//!   tests.

use crate::crypto;
use crate::error::{BzError, Result};
use crate::livewire::{
    self, Bzmany2Entry, AES_BLOCK, BZFF_FLAG, BZFF_PAYLOAD_TERMINATOR, CHUNK_OVERHEAD, MF_HEADER,
    MF_INDEX_ENTRY,
};
use crate::native;

pub use crate::livewire::CHUNK_PLAINTEXT_DEFAULT;

/// Batch byte budget of the legacy Glaze plan ([`plan_upload`]). ASSUMED: the server's limit is unknown; the genuine client sent a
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
    /// The fileId this chunk is uploaded under. [`plan_upload`] makes it consecutive across the
    /// plan. [`plan_official`] leaves it at zero: the caller assigns it from the path's id
    /// slots (see [`ChunkSpec::id_slot`]).
    pub file_id: u64,
    /// Whether this chunk is a 10 MiB part of a large file (`k5_nXXXXX`), as opposed to a
    /// whole file (`k0_n00000`).
    pub large: bool,
}

impl ChunkSpec {
    /// Which of the path's lifetime ids this chunk's header carries. Slot 0 is the path's
    /// fileId, which a whole file's single chunk uses. Part `i` of a large file uses slot
    /// `i + 1`, a chunk-specific id (the `cf<16hex>` of bz_done's chunkFileRef column).
    ///
    /// ASSUMED. The record layout says each large part has its own chunk id next to the file's
    /// fileId, but no capture shows which of the two the part's bzff32x header and batch index
    /// carry. The chunk's own id is the conservative reading: two parts of one file can't share
    /// a (fileId, timestamp) key on the pod. This is the one place that decides it.
    #[must_use]
    pub const fn id_slot(&self) -> u64 {
        if self.large {
            self.chunk_index as u64 + 1
        } else {
            0
        }
    }
}

/// The official client's size tiers and batch limits. Every cutoff is version-specific and
/// REPORTED, never seen on the wire; capture them from the current client to confirm
/// (docs/protocol/capture-plan.md). Evidence for each is in docs/protocol/spec.md §4. Units: the
/// author's "MBytes" is read as MiB, because he calls a 10,485,760-byte chunk "10 MBytes".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sizing {
    /// Files up to this size may join a batch; a larger file goes alone by `upload_to_vault`.
    pub small_max: u64,
    /// A batch holds at most this many files; it is sent when it reaches that many.
    pub batch_max_files: usize,
    /// A file joins the open batch only if the total stays within this many plaintext bytes
    /// (an empty batch takes any file up to `small_max`).
    pub batch_max_bytes: u64,
    /// A batch whose plaintext total reaches this is sent at once, the file that crossed it
    /// included.
    pub batch_flush_bytes: u64,
    /// Files larger than this are large: split into parts. A file of exactly this size is
    /// medium.
    pub large_min: u64,
    /// Plaintext bytes in each part of a large file; the last part is the remainder.
    pub part_bytes: usize,
}

/// Largest file that goes into a batch, and the most a batch holds: 15,000,000 bytes of
/// plaintext. CONFIRMED (10.0.4.1081 capture, 2026-12-11): a 15,000,000-byte file went alone in
/// `upload_batch_of_files` (15,000,825 B on the wire, accepted); 15,728,640 B and every larger
/// file up to 99 MiB went whole by `upload_to_vault`. The rule that fits every observation is
/// INFERRED (spec §4, "Whole files"): a file above this is sent alone by `upload_to_vault`; a
/// file at or below it joins the open batch unless the batch already holds files and the
/// total would pass this limit, in which case the batch is sent and that file goes alone by
/// `upload_to_vault`. The older figure of 2.5 MiB (REPORTED, 2022) is not what this client does.
pub const SMALL_FILE_MAX_BYTES: u64 = 15_000_000;

/// Files in one batch: 999. CONFIRMED (a 1,200-file run sent batches of 999 and 201), and
/// REPORTED repeatedly by the author, 2018 to 2022.
pub const BATCH_MAX_FILES: usize = 999;

/// The batch cap on plaintext bytes: see [`SMALL_FILE_MAX_BYTES`].
pub const BATCH_MAX_BYTES: u64 = SMALL_FILE_MAX_BYTES;

/// A batch is sent as soon as its plaintext sum reaches 10 MiB (10,485,760), the file that
/// crosses it included. CONFIRMED on all 6 full batches of a 2,000-file run (every sum was at
/// least 10,485,760 and stayed below it without the last file). Counts plaintext before
/// compression and encryption.
pub const BATCH_FLUSH_BYTES: u64 = 10_485_760;

/// Large-file cutoff: files above it are split into 10 MiB parts. 100 MiB. REPORTED by the
/// author in 2019, 2022 and 2025 ("larger than 100 MBytes"). CONFIRMED only that a 99 MiB file
/// went whole and a 120 MiB file went in parts; where between 99 and 120 MiB the cutoff sits is
/// not known, so 100 MiB stays the ASSUMED figure.
pub const LARGE_FILE_MIN_BYTES: u64 = 104_857_600;

/// Plaintext bytes in each part of a large file: 10 MiB (10,485,760). REPORTED ("all chunks are
/// always exactly 10,485,760 bytes long, except the last", 2025) and in the 2020 notes. The
/// chunk is read into RAM once, and the author gives about 30 MB of RAM per sender thread.
pub const LARGE_PART_BYTES: usize = 10_485_760;

impl Default for Sizing {
    fn default() -> Self {
        Sizing {
            small_max: SMALL_FILE_MAX_BYTES,
            batch_max_files: BATCH_MAX_FILES,
            batch_max_bytes: BATCH_MAX_BYTES,
            batch_flush_bytes: BATCH_FLUSH_BYTES,
            large_min: LARGE_FILE_MIN_BYTES,
            part_bytes: LARGE_PART_BYTES,
        }
    }
}

/// How a file of a given size is uploaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Whole, batched with other files into one `upload_batch_of_files`.
    Small,
    /// Whole, alone, by `upload_to_vault`.
    Medium,
    /// 10 MiB parts, one part per POST.
    Large,
}

impl Sizing {
    /// # Errors
    /// If a limit is zero, or a small file could not fit in a batch, or the cutoffs overlap.
    pub fn validate(&self) -> Result<()> {
        if self.part_bytes == 0 || self.batch_max_files == 0 || self.small_max == 0 {
            return Err(BzError::Format("upload sizing limits must be > 0".into()));
        }
        if self.small_max > self.batch_max_bytes || self.small_max > self.large_min {
            return Err(BzError::Format(
                "upload sizing: the small-file cutoff must fit a batch and sit below the large-file cutoff"
                    .into(),
            ));
        }
        Ok(())
    }

    #[must_use]
    pub const fn tier(&self, size: u64) -> Tier {
        if size > self.large_min {
            Tier::Large
        } else if size <= self.small_max {
            Tier::Small
        } else {
            Tier::Medium
        }
    }

    /// Chunks a file of `size` bytes uploads as: one unless it is large. An empty file is one
    /// empty chunk.
    #[must_use]
    pub fn chunk_count(&self, size: u64) -> u64 {
        match self.tier(size) {
            Tier::Large => size.div_ceil(self.part_bytes as u64),
            _ => 1,
        }
    }

    /// Lifetime ids a file of `size` bytes needs: slot 0, the path's fileId, plus one
    /// chunk-specific id per part of a large file (see [`ChunkSpec::id_slot`]).
    #[must_use]
    pub fn id_slots(&self, size: u64) -> u64 {
        match self.tier(size) {
            Tier::Large => 1 + self.chunk_count(size),
            _ => 1,
        }
    }
}

/// One planned `bz_many_files_2` batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchPlan {
    pub chunks: Vec<ChunkSpec>,
    /// Sent as one bare chunk by `upload_to_vault` (a whole medium file, or a part of a large
    /// file) rather than as a `bz_many_files_2` batch.
    pub vault: bool,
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

/// Plan sources the way the official client uploads them, in queue order. Each source is a file
/// size. `file_id` stays zero in the result; the caller fills it from the index.
///
/// * files up to [`Sizing::small_max`] join the open batch, which is sent once its plaintext
///   reaches [`Sizing::batch_flush_bytes`] (the crossing file included) or holds
///   [`Sizing::batch_max_files`] files; a file that would take a non-empty batch past
///   [`Sizing::batch_max_bytes`] sends the batch and goes alone by `upload_to_vault`;
/// * a larger file up to [`Sizing::large_min`] goes whole, alone, by `upload_to_vault`;
/// * a large file is cut into [`Sizing::part_bytes`] parts, one part per `upload_to_vault`.
///
/// A file that goes alone closes the open batch, so the queue order is kept. The queue is
/// smallest first. `encoded_len` is an upper bound, because chunks are compressed
/// ([`native::chunk_wire_len_bound`]).
///
/// # Errors
/// If the sizing is invalid, or a count overflows.
pub fn plan_official(sizes: &[u64], sizing: &Sizing) -> Result<Vec<BatchPlan>> {
    plan_official_records(sizes, &[], sizing)
}

/// [`plan_official`] with the room each file's record needs: `record_extra[i]` is the bytes the
/// `bz_done` line of source `i` adds in front of its data ([`native::RECORD_FIXED_MAX`] plus the
/// path's bytes). A missing entry counts as the fixed part alone.
///
/// # Errors
/// If the sizing is invalid, or a count overflows.
pub fn plan_official_records(
    sizes: &[u64],
    record_extra: &[usize],
    sizing: &Sizing,
) -> Result<Vec<BatchPlan>> {
    sizing.validate()?;
    let bound = |source: usize, len: usize| {
        native::chunk_wire_len_bound(
            len + record_extra
                .get(source)
                .copied()
                .unwrap_or(native::RECORD_FIXED_MAX),
        )
    };
    /// The batch being filled.
    struct Open {
        chunks: Vec<ChunkSpec>,
        len: usize,
        plain: u64,
    }
    impl Open {
        fn new() -> Self {
            Open {
                chunks: Vec::new(),
                len: batch_wire_len([]),
                plain: 0,
            }
        }
        fn close(&mut self, batches: &mut Vec<BatchPlan>) {
            let done = std::mem::replace(self, Open::new());
            if !done.chunks.is_empty() {
                batches.push(BatchPlan {
                    chunks: done.chunks,
                    vault: false,
                    encoded_len: done.len,
                });
            }
        }
    }
    let spec = |source: usize, k: u64, offset: u64, len: usize, large: bool| -> Result<ChunkSpec> {
        Ok(ChunkSpec {
            source,
            chunk_index: u32::try_from(k)
                .map_err(|_| BzError::Format("too many chunks in one source".into()))?,
            offset,
            len,
            file_id: 0,
            large,
        })
    };
    // One whole file, alone, by `upload_to_vault`.
    let alone = |source: usize, size: u64| -> Result<BatchPlan> {
        let len =
            usize::try_from(size).map_err(|_| BzError::Format("file size overflow".into()))?;
        Ok(BatchPlan {
            chunks: vec![spec(source, 0, 0, len, false)?],
            vault: true,
            encoded_len: batch_wire_len([bound(source, len)?]),
        })
    };
    let mut batches = Vec::new();
    let mut open = Open::new();
    for (source, &size) in sizes.iter().enumerate() {
        match sizing.tier(size) {
            Tier::Small => {
                let len = usize::try_from(size)
                    .map_err(|_| BzError::Format("small file size overflow".into()))?;
                // The batch is sent, and this file goes alone, when the file would push a
                // non-empty batch past the cap (INFERRED, CONFIRMED on 8 MiB after 9 MiB).
                if !open.chunks.is_empty() && open.plain + size > sizing.batch_max_bytes {
                    open.close(&mut batches);
                    batches.push(alone(source, size)?);
                    continue;
                }
                open.chunks.push(spec(source, 0, 0, len, false)?);
                open.len += MF_INDEX_ENTRY + bound(source, len)?;
                open.plain += size;
                if open.plain >= sizing.batch_flush_bytes
                    || open.chunks.len() >= sizing.batch_max_files
                {
                    open.close(&mut batches);
                }
            }
            Tier::Medium => {
                open.close(&mut batches);
                batches.push(alone(source, size)?);
            }
            Tier::Large => {
                open.close(&mut batches);
                let step = sizing.part_bytes as u64;
                for k in 0..size.div_ceil(step) {
                    let offset = k * step;
                    let len =
                        usize::try_from((size - offset).min(step)).unwrap_or(sizing.part_bytes);
                    batches.push(BatchPlan {
                        chunks: vec![spec(source, k, offset, len, true)?],
                        vault: true,
                        encoded_len: batch_wire_len([bound(source, len)?]),
                    });
                }
            }
        }
    }
    open.close(&mut batches);
    Ok(batches)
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
                    vault: false,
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
                large: false,
            });
            current_len += add;
            next_id = next_id
                .checked_add(1)
                .ok_or_else(|| BzError::Format("fileId counter overflow".into()))?;
        }
    }
    if !current.is_empty() {
        batches.push(BatchPlan {
            vault: false,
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
    /// (source, chunk index, offset, length, large) of one chunk.
    type Shape = (usize, u32, u64, usize, bool);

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

    fn tiny() -> Sizing {
        Sizing {
            small_max: 100,
            batch_max_files: 3,
            batch_max_bytes: 150,
            batch_flush_bytes: 120,
            large_min: 1000,
            part_bytes: 400,
        }
    }

    #[test]
    fn official_defaults_match_the_reported_client() {
        let s = Sizing::default();
        assert_eq!(s.small_max, 15_000_000);
        assert_eq!(s.batch_max_bytes, s.small_max);
        assert_eq!(s.batch_flush_bytes, 10 * 1024 * 1024);
        assert_eq!(s.batch_max_files, 999);
        assert_eq!(s.large_min, 100 * 1024 * 1024);
        assert_eq!(s.part_bytes, 10_485_760);
        assert!(s.validate().is_ok());
        assert_eq!(s.tier(0), Tier::Small);
        assert_eq!(s.tier(s.small_max), Tier::Small);
        assert_eq!(s.tier(s.small_max + 1), Tier::Medium);
        assert_eq!(s.tier(s.large_min), Tier::Medium);
        assert_eq!(s.tier(s.large_min + 1), Tier::Large);
        assert_eq!(s.chunk_count(s.large_min + 1), 11);
        assert_eq!(s.id_slots(s.large_min + 1), 12);
        assert_eq!(s.id_slots(5), 1);
    }

    #[test]
    fn official_plan_batches_small_files_and_isolates_the_rest() {
        let s = tiny();
        // 3 files fill a batch; 40 + 100 reach the 120-byte flush; a medium file (500) goes alone
        // by vault; 5 is a batch of one; large (1300 bytes = 4 parts).
        let sizes = [10, 20, 30, 40, 100, 500, 5, 1300];
        let plan = plan_official(&sizes, &s).unwrap();
        let shape: Vec<Vec<Shape>> = plan
            .iter()
            .map(|b| {
                b.chunks
                    .iter()
                    .map(|c| (c.source, c.chunk_index, c.offset, c.len, c.large))
                    .collect()
            })
            .collect();
        assert_eq!(
            shape,
            vec![
                vec![
                    (0, 0, 0, 10, false),
                    (1, 0, 0, 20, false),
                    (2, 0, 0, 30, false)
                ],
                vec![(3, 0, 0, 40, false), (4, 0, 0, 100, false)],
                vec![(5, 0, 0, 500, false)],
                vec![(6, 0, 0, 5, false)],
                vec![(7, 0, 0, 400, true)],
                vec![(7, 1, 400, 400, true)],
                vec![(7, 2, 800, 400, true)],
                vec![(7, 3, 1200, 100, true)],
            ]
        );
        // Whole medium files and parts go by vault; batches of small files do not.
        assert_eq!(
            plan.iter().map(|b| b.vault).collect::<Vec<_>>(),
            vec![false, false, true, false, true, true, true, true]
        );
        assert!(plan.iter().flat_map(|b| &b.chunks).all(|c| c.file_id == 0));
        // 90 + 60 fits 150 and reaches the flush, then 80 starts a new batch.
        let plan = plan_official(&[90, 60, 80], &s).unwrap();
        assert_eq!(
            plan.iter().map(|b| b.chunks.len()).collect::<Vec<_>>(),
            vec![2, 1]
        );
        // A file that would take an open batch past the cap sends the batch and goes alone by
        // vault (8 MiB after 9 MiB in the capture); without a flush a batch stays open.
        let roomy = Sizing {
            batch_flush_bytes: 1000,
            ..s
        };
        let plan = plan_official(&[90, 70, 5], &roomy).unwrap();
        assert_eq!(
            plan.iter()
                .map(|b| (b.chunks.len(), b.vault))
                .collect::<Vec<_>>(),
            vec![(1, false), (1, true), (1, false)]
        );
        for b in &plan {
            let bound =
                batch_wire_len(b.chunks.iter().map(|c| {
                    native::chunk_wire_len_bound(c.len + native::RECORD_FIXED_MAX).unwrap()
                }));
            assert_eq!(b.encoded_len, bound);
        }
        // Empty files are small and upload one empty chunk.
        let plan = plan_official(&[0, 0], &s).unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].chunks.len(), 2);
        assert!(plan_official(&[1], &Sizing { part_bytes: 0, ..s }).is_err());
        assert!(plan_official(
            &[1],
            &Sizing {
                small_max: 500,
                ..s
            }
        )
        .is_err());
    }

    #[test]
    fn id_slots_name_the_file_and_its_parts() {
        let whole = ChunkSpec {
            source: 0,
            chunk_index: 0,
            offset: 0,
            len: 1,
            file_id: 0,
            large: false,
        };
        assert_eq!(whole.id_slot(), 0);
        let part = |i| ChunkSpec {
            chunk_index: i,
            large: true,
            ..whole.clone()
        };
        assert_eq!((part(0).id_slot(), part(3).id_slot()), (1, 4));
    }

    #[test]
    fn open_chunk_rejects_tampering() {
        let spec = ChunkSpec {
            source: 0,
            chunk_index: 0,
            offset: 0,
            len: 3,
            file_id: 1,
            large: false,
        };
        let key = crypto::random_bytes(16);
        let mut e = seal_chunk(&spec, b"abc", &key, 0, HG, TS).unwrap();
        assert_eq!(open_chunk(&e.chunk, &key).unwrap(), b"abc");
        e.chunk[100] ^= 1;
        assert!(open_chunk(&e.chunk, &key).is_err());
        assert!(seal_chunk(&spec, b"abcd", &key, 0, HG, TS).is_err());
    }
}
