//! The upload pipeline: plan → seal → (caller uploads) → commit/reject.
//!
//! * **Plan** ([`UploadJob::plan`], [`UploadJob::plan_backblaze`]): read pending files from the
//!   index, cut them into chunks the way the official client does ([`Sizing`]: small files whole
//!   and batched, medium files whole, large files in 10 MiB parts), assign fileIds, and pack the
//!   chunks into batches. Both destinations plan the same way: every path keeps one fileId for
//!   life, plus a chunk-specific id per part of a large file (`Index::path_file_ids`), so every
//!   version of a path reuses its ids. Each file version has a fresh AES-128 key and a random
//!   opaque version tag for the index. Every batch is stamped with its own timestamp (chunk
//!   headers, batch fguid, `bz_done` lines), as the official client does ([`StampClock`]): unique
//!   and strictly increasing within a pass and across passes, because a pod refuses an fguid
//!   it already accepted and a self-hosted server keys a stored chunk by fileId plus that
//!   timestamp. A fallback target gets the same batch with the same stamp (only the cvt changes). **Resume:** a large file whose stat is unchanged since an
//!   interrupted upload skips the parts already accepted ([`crate::resume`]) and uploads the rest
//!   under the same version tag, with a fresh stamp. Before its first remaining part is sealed,
//!   the skipped prefix is read again to check each part against the SHA-1 saved when it was
//!   accepted and to hash it into the whole-file SHA-1. A mismatch drops the saved progress.
//! * **Seal** ([`UploadJob::seal`]): per batch, read each chunk sequentially (I/O), then
//!   compress, encrypt and frame them in parallel (CPU, rayon). Both destinations get the
//!   official envelope, `sealed_FEK(256) ‖ AES-128-CBC(zlib(data))` (docs/protocol/spec.md §4),
//!   so the key travels inside each chunk and the index keeps none. Each file's stat is re-checked before every read:
//!   a file that changes mid-job is dropped from the job and stays queued for the next pass,
//!   rather than being uploaded torn.
//! * **Memory.** A batch is read into memory whole, and a medium file is one batch, as in the
//!   official client (its author says files under 100 MB are read into RAM once). The largest
//!   batch is therefore [`Sizing::large_min`] bytes of plaintext (100 MiB), and sealing it holds
//!   about four copies at its peak: the plaintext, the zlib stream, the ciphertext and the
//!   framed chunk. Up to four batches are in flight ([`crate::flight`]), so the pass keeps a
//!   byte budget ([`crate::flight::INFLIGHT_BYTES`], 192 MiB of planned batch size): the reading
//!   thread ([`crate::app::seal_pipeline`]) takes each batch's planned bytes before it reads it and
//!   the batch gives them back when it is resolved. One batch always goes, so a 100 MiB file
//!   still does, with fewer others beside it; four ordinary batches (up to 15 MB) always fit. At
//!   most two batches are compressed and encrypted at once. A batch that has finished waits to be
//!   recorded without its payload.
//! * **Commit / reject** ([`commit_batch`], [`reject_batch`]): record accepted chunks; a file is
//!   marked uploaded only when *all* of its chunks — possibly spread over several batches — were
//!   accepted. A [`SealedBatch`] is self-contained, so sealing can run on a worker thread ahead
//!   of the network while the caller commits on its own thread.
//!
//! The engine never talks to the network: the caller (bzclient) uploads each sealed batch.
//!
//! [`commit_batch`] also writes the `bz_done` log (docs/protocol/spec.md §4, [`crate::bzdone`]):
//! a `+` line per whole file, a staged `+` line per part of a large file, released with the `!`
//! reassembly record when the last part is accepted. The lines are index rows written in the
//! same transaction as the file's completion. The file's own fileId is slot 0 of
//! `Index::path_file_ids`, and a part's `cf<16hex>` is the chunk's `file_id`.

use crate::bzdone;
use crate::drives::DriveCache;
use crate::error::{Error, Result};
use crate::index::{ChunkRecord, DedupSource, Index, Stat, NATIVE_VERSION_TAG_SIZE};
use crate::resume::Resumable;
use bzkit::crypto;
use bzkit::livewire::{self, Bzmany2Entry, AES_BLOCK};
use bzkit::native;
use bzkit::pack::{self, BatchPlan, ChunkSpec, Sizing};
use rayon::prelude::*;
use rsa::{RsaPrivateKey, RsaPublicKey};
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Chunk and batch sizing. The default is the official client's (see [`Sizing`] for the
/// evidence behind each figure); tests shrink it to exercise every tier on small files.
pub type UploadOptions = Sizing;

#[derive(Clone, Debug)]
pub struct PendingFile {
    pub path: String,
    pub stat: Stat,
}

/// A file whose last chunk is in a batch: if that batch (and all earlier ones carrying the
/// file) succeed, the file is uploaded.
#[derive(Clone, Debug)]
pub struct CompletedFile {
    pub source: usize,
    pub path: String,
    pub stat: Stat,
    pub sha1: [u8; 20],
    /// The version's opaque tag (see [`NATIVE_VERSION_TAG_SIZE`]).
    pub sealed_key: Vec<u8>,
    /// The path's own fileId (slot 0), which the `bz_done` lines carry.
    pub file_id: u64,
    /// Chunks the file was uploaded in, and whether they are 10 MiB parts of a large file.
    pub chunks: u64,
    pub large: bool,
    /// Birth time in ms, where the platform has one.
    pub created_ms: Option<u64>,
}

/// What a `bz_done` line needs to know about one sealed chunk, beyond its index record.
#[derive(Clone, Copy, Debug)]
pub struct PartFacts {
    /// SHA-1 of the chunk's plaintext (the part's, for a large file).
    pub plain_sha1: [u8; 20],
    /// The path's own fileId (slot 0); the chunk's own `file_id` is its `cf` id for a part.
    pub path_file_id: u64,
    pub large: bool,
    pub created_ms: Option<u64>,
    /// The whole file's size and modification time (ms) when planned.
    pub size: u64,
    pub mod_ms: u64,
    /// The file's stat when planned, which a resumed upload must find unchanged.
    pub stat: Stat,
}

/// A file whose bytes are already on the server, so nothing is uploaded for it: the official
/// client writes a `=` line and no chunk (CONFIRMED, capture). [`commit_batch`] records it as a
/// new version of the path that points at the earlier chunk.
#[derive(Clone, Debug)]
pub struct Dedup {
    pub source: usize,
    pub path: String,
    pub stat: Stat,
    pub sha1: [u8; 20],
    /// The path's own fileId (slot 0).
    pub path_file_id: u64,
    pub created_ms: Option<u64>,
    pub mod_ms: u64,
    /// The earlier upload with the same size and SHA-1 (the path's own, if it has one).
    pub target: DedupSource,
    /// The new version's tag, for a different path (the path's own version is kept as is).
    pub version_key: Vec<u8>,
}

impl Dedup {
    /// The same path's own earlier version: only its modification time changed.
    #[must_use]
    pub fn same_path(&self) -> bool {
        self.target.path == self.path
    }
}

/// Finds an earlier upload of the same bytes: `(sha1, size, path)`. Runs on the sealing thread,
/// so it has its own read-only view of the index.
pub type DedupLookup = Box<dyn FnMut(&[u8; 20], u64, &str) -> Option<DedupSource> + Send>;

/// One sealed batch, ready to encode (`bz_many_files_2`) and upload.
#[derive(Clone, Debug)]
pub struct SealedBatch {
    pub batch: usize,
    /// Index of the upload target this batch was sealed for; upload it there.
    pub target: usize,
    /// That target's cvt, the one its records name.
    pub cvt: String,
    /// Sent as one bare chunk by `upload_to_vault` instead of a `bz_many_files_2` batch: a
    /// whole medium file, or a part of a large file. A whole file's `+` line then has flags
    /// `---` instead of `m--`.
    pub vault: bool,
    /// The job's chunk-header timestamp, which `=` lines carry as their time.
    pub stamp: String,
    /// Files in this batch that need no upload: see [`Dedup`].
    pub dedups: Vec<Dedup>,
    /// Completed files of this batch belong in the encrypted catalog. True for a self-hosted
    /// destination, false for Backblaze: the job's destination decides it.
    pub catalog: bool,
    pub entries: Vec<Bzmany2Entry>,
    /// Parallel to `entries`: the source index of each chunk.
    pub sources: Vec<usize>,
    /// Parallel to `entries`: index records (fguid/cvt filled in by [`commit_batch`]).
    pub records: Vec<ChunkRecord>,
    /// Parallel to `entries`: what the `bz_done` lines need.
    pub parts: Vec<PartFacts>,
    pub completed: Vec<CompletedFile>,
    /// Paths dropped because they changed on disk since planning; they remain queued.
    pub changed: Vec<String>,
    /// Paths among `changed` whose saved progress no longer matches the file (a skipped part
    /// reads differently from when it was accepted). The caller abandons that progress with
    /// [`Index::abandon_partial`], so the next pass starts the file over.
    pub torn: Vec<String>,
    /// Paths that could not be opened or read (permission denied, a failing disk): not the same
    /// as `changed`. They remain queued; the caller records them ([`Index::mark_unreadable`]) so
    /// health names the file and the reason.
    pub unreadable: Vec<(String, String)>,
}

impl SealedBatch {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Whether the caller has anything to do with this batch: upload it, or only commit it
    /// (every file in it was deduplicated).
    #[must_use]
    pub fn has_work(&self) -> bool {
        !self.entries.is_empty() || !self.dedups.is_empty()
    }
    #[must_use]
    pub fn wire_len(&self) -> usize {
        pack::batch_wire_len(self.entries.iter().map(|e| e.chunk.len()))
    }
}

/// What an upload pass would do, without reserving ids or reading files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Preview {
    pub files: usize,
    pub chunks: usize,
    pub batches: usize,
    pub plaintext_bytes: u64,
    /// An upper bound: compression makes the real size smaller.
    pub wire_bytes: u64,
}

/// Plan the pending files without side effects.
///
/// # Errors
/// On an index error or invalid options.
pub fn preview(index: &Index, opts: &UploadOptions) -> Result<Preview> {
    let pending = pending_files(index)?;
    let sizes: Vec<u64> = pending.iter().map(|(_, s)| s.size).collect();
    let record_extra: Vec<usize> = pending
        .iter()
        .map(|(path, _)| native::RECORD_FIXED_MAX + path.len())
        .collect();
    let plan = plan_batches(&sizes, &record_extra, opts)?;
    Ok(Preview {
        files: pending.len(),
        chunks: plan.iter().map(|b| b.chunks.len()).sum(),
        batches: plan.len(),
        plaintext_bytes: sizes.iter().sum(),
        wire_bytes: plan.iter().map(|b| b.encoded_len as u64).sum(),
    })
}

fn pending_files(index: &Index) -> Result<Vec<(String, Stat)>> {
    let mut raw = index.pending()?;
    if raw.len() <= 1 {
        return Ok(raw);
    }
    // Sort smallest-first, breaking ties by path.
    raw.sort_by(|(pa, sa), (pb, sb)| sa.size.cmp(&sb.size).then_with(|| pa.cmp(pb)));

    // Follow bztransmit's queue discipline (docs/protocol/spec.md §4): promote the smallest
    // pending file from each distinct drive so every attached volume immediately records backup
    // activity, then keep the remaining files in (size ASC, path ASC) order. The official client
    // also runs unfinished large files first; a resuming file here keeps its size position
    // instead (ASSUMED harmless: order is not on the wire).
    let mut drives = DriveCache::default();
    let mut seen_drives = HashSet::new();

    let mut drive_leads = Vec::new();
    let mut rest = Vec::new();

    for (path, stat) in raw {
        let drive_id = drives
            .drive_of_file(Path::new(&path))
            .map(|d| d.id)
            .unwrap_or_default();
        if seen_drives.insert(drive_id) {
            drive_leads.push((path, stat));
        } else {
            rest.push((path, stat));
        }
    }

    let mut ordered = Vec::with_capacity(drive_leads.len() + rest.len());
    ordered.extend(drive_leads);
    ordered.extend(rest);
    Ok(ordered)
}

/// Chunks are compressed, so batches are planned against the writer's worst-case size.
fn plan_batches(
    sizes: &[u64],
    record_extra: &[usize],
    opts: &UploadOptions,
) -> Result<Vec<BatchPlan>> {
    Ok(pack::plan_official_records(sizes, record_extra, opts)?)
}

/// The cvt a job seals its records with when nobody gave it upload targets (previews and
/// tests). A real upload always does: [`UploadJob::set_targets`].
pub const PLACEHOLDER_CVT: &str = "c000_v0000000_t0000";

/// Issues the timestamp of each batch (`YYYYMMDDHHMMSS`, UTC), as the official client does: its
/// batch fguid and chunk headers carry the time the batch was put together, so every batch has
/// its own `m<time>` (CONFIRMED, docs/protocol/spec.md §upload timestamps). Stamps are unique and
/// strictly increasing: a stamp is the job's clock (the time it was planned plus the seconds
/// since), or one second past the last one issued when that is later. A pod refuses a batch
/// whose fguid it already accepted (`500 interrupted`), and the fguid is the time plus the
/// target's cvt, so two batches to one target must never share a time.
struct StampClock {
    /// The next second a stamp may carry.
    floor: i64,
    /// Unix seconds when the job was planned (the first stamp, or later), and its instant.
    start: i64,
    began: std::time::Instant,
}

impl StampClock {
    /// `first`: the pass's first stamp, from [`Index::next_upload_stamp`], which is already past
    /// every stamp of earlier passes.
    fn start(first: String) -> Result<Self> {
        let at = livewire::stamp_time(&first)
            .ok_or_else(|| Error::Other("upload stamp is not a time".into()))?
            .timestamp();
        Ok(Self {
            floor: at,
            start: at,
            began: std::time::Instant::now(),
        })
    }

    /// The stamp of the next batch.
    fn issue(&mut self) -> String {
        let elapsed = i64::try_from(self.began.elapsed().as_secs()).unwrap_or(0);
        let at = (self.start + elapsed).max(self.floor);
        self.floor = at + 1;
        chrono::DateTime::from_timestamp(at, 0)
            .unwrap_or_default()
            .format("%Y%m%d%H%M%S")
            .to_string()
    }
}

pub struct UploadJob {
    files: Vec<PendingFile>,
    plan: Vec<BatchPlan>,
    n_chunks: Vec<u64>,
    /// Each file's own fileId (slot 0), for the `bz_done` lines.
    path_ids: Vec<u64>,
    /// Birth time of each file, read with its first chunk.
    created_ms: HashMap<usize, Option<u64>>,
    public_key: RsaPublicKey,
    /// Whether this job feeds the encrypted catalog (self-hosted destination) rather than
    /// Backblaze. An index belongs to one destination, so the profile's destination decides.
    catalog: bool,
    keys: Vec<[u8; AES_BLOCK]>,
    /// Opaque random tags, one per file version. They name the version in the index.
    version_keys: Vec<Vec<u8>>,
    hguid: String,
    /// Where chunk-header timestamps start: the pass's first stamp, and when the job was planned.
    stamps: StampClock,
    hashers: HashMap<usize, Sha1>,
    changed: HashSet<usize>,
    reader: Option<(usize, std::fs::File)>,
    /// Large files continuing an earlier upload, until their skipped prefix is verified.
    resuming: HashMap<usize, Resumable>,
    /// Plaintext bytes per part of a large file.
    part_bytes: usize,
    /// The cvt of each upload target; batch `b` goes to target `b % len`. Its record names it.
    cvts: Vec<String>,
    dedup: Option<DedupLookup>,
}

impl UploadJob {
    /// Let sealing find files whose bytes are already uploaded (see [`Dedup`]). Without it every
    /// file is uploaded.
    pub fn set_dedup(&mut self, lookup: DedupLookup) {
        self.dedup = Some(lookup);
    }

    /// Say which upload targets the job's batches go to: batch `b` is sealed for, and must be
    /// uploaded to, target `b % cvts.len()` (see [`SealedBatch::target`]). The official client's
    /// chunks hold their own `bz_done` line, whose fguid carries the target's cvt, so a chunk
    /// is tied to the target it was sealed for. The round-robin order is ASSUMED: the capture
    /// shows parts of one file going to different targets, not the rule.
    pub fn set_targets(&mut self, cvts: Vec<String>) {
        self.cvts = cvts;
    }

    /// Plan an upload of every pending file. Returns `None` when nothing is pending.
    ///
    /// # Errors
    /// On an index error, invalid options, or a key-sealing failure.
    pub fn plan(
        index: &Index,
        hguid: &str,
        public_key: &RsaPublicKey,
        opts: &UploadOptions,
    ) -> Result<Option<Self>> {
        Self::plan_at(
            index,
            hguid,
            public_key,
            opts,
            chrono::Utc::now().timestamp(),
        )
    }

    /// [`UploadJob::plan`] with the clock given: chunk headers are stamped `now` (Unix seconds),
    /// or one second past the last stamp issued if that is later.
    ///
    /// # Errors
    /// As [`UploadJob::plan`].
    pub fn plan_at(
        index: &Index,
        hguid: &str,
        public_key: &RsaPublicKey,
        opts: &UploadOptions,
        now: i64,
    ) -> Result<Option<Self>> {
        Self::plan_format(index, hguid, public_key, opts, false, now)
    }

    /// Plan Backblaze uploads. Same chunking, fileIds and envelope as [`UploadJob::plan`]; the
    /// difference is the destination: nothing is catalogued.
    pub fn plan_backblaze(
        index: &Index,
        hguid: &str,
        public_key: &RsaPublicKey,
        opts: &UploadOptions,
    ) -> Result<Option<Self>> {
        Self::plan_format(
            index,
            hguid,
            public_key,
            opts,
            true,
            chrono::Utc::now().timestamp(),
        )
    }

    fn plan_format(
        index: &Index,
        hguid: &str,
        public_key: &RsaPublicKey,
        opts: &UploadOptions,
        backblaze: bool,
        now: i64,
    ) -> Result<Option<Self>> {
        let files: Vec<PendingFile> = pending_files(index)?
            .into_iter()
            .map(|(path, stat)| PendingFile { path, stat })
            .collect();
        if files.is_empty() {
            return Ok(None);
        }
        let sizes: Vec<u64> = files.iter().map(|f| f.stat.size).collect();
        // Each chunk starts with a record (the file's own bz_done line), so plan for its size.
        let record_extra: Vec<usize> = files
            .iter()
            .map(|f| native::RECORD_FIXED_MAX + f.path.len())
            .collect();
        let mut plan = plan_batches(&sizes, &record_extra, opts)?;
        let n_chunks: Vec<u64> = sizes.iter().map(|&size| opts.chunk_count(size)).collect();
        // One fileId per path for life on both destinations, plus a chunk id per large-file
        // part. Backblaze builds version history from the shared fileId; a self-hosted server
        // keys each stored version by fileId and timestamp (docs/protocol/spec.md §1).
        let wanted: Vec<(&str, u64)> = files
            .iter()
            .zip(&sizes)
            .map(|(f, &size)| (f.path.as_str(), opts.id_slots(size)))
            .collect();
        let ids = index.path_file_ids(&wanted)?;
        for chunk in plan.iter_mut().flat_map(|batch| &mut batch.chunks) {
            chunk.file_id =
                ids[chunk.source][usize::try_from(chunk.id_slot()).unwrap_or(usize::MAX)];
        }
        let path_ids = ids.iter().map(|slots| slots[0]).collect();
        // Large files with an unfinished upload of this very version (same stat) continue it:
        // skip the accepted parts and keep the version tag. Anything else starts over.
        let mut version_keys: Vec<Vec<u8>> = files
            .iter()
            .map(|_| crypto::random_bytes(NATIVE_VERSION_TAG_SIZE))
            .collect();
        let mut resuming = HashMap::new();
        let large: HashSet<usize> = plan
            .iter()
            .flat_map(|b| &b.chunks)
            .filter(|c| c.large)
            .map(|c| c.source)
            .collect();
        for (source, file) in files.iter().enumerate() {
            if !large.contains(&source) {
                continue;
            }
            if let Some(r) = index.resumable(&file.path, &file.stat, n_chunks[source])? {
                version_keys[source].clone_from(&r.version_key);
                resuming.insert(source, r);
            }
        }
        // Staged part lines of any other earlier attempt are dead: that file starts over.
        index.discard_orphan_done_parts()?;
        if !resuming.is_empty() {
            for batch in &mut plan {
                batch.chunks.retain(|c| {
                    resuming
                        .get(&c.source)
                        .is_none_or(|r| (c.chunk_index as usize) >= r.parts.len())
                });
            }
            plan.retain(|b| !b.chunks.is_empty());
        }
        let stamps = StampClock::start(index.next_upload_stamp(now)?)?;
        let keys: Vec<_> = files.iter().map(|_| crypto::random_aes128_key()).collect();
        Ok(Some(UploadJob {
            files,
            plan,
            n_chunks,
            path_ids,
            created_ms: HashMap::new(),
            public_key: public_key.clone(),
            catalog: !backblaze,
            keys,
            version_keys,
            hguid: hguid.to_string(),
            stamps,
            hashers: HashMap::new(),
            changed: HashSet::new(),
            reader: None,
            resuming,
            part_bytes: opts.part_bytes,
            cvts: Vec::new(),
            dedup: None,
        }))
    }

    /// The largest planned batch on the wire (an upper bound). The seal pipeline sizes its queue
    /// from it, to keep memory bounded when a batch is a whole medium file.
    #[must_use]
    pub fn max_batch_wire_len(&self) -> usize {
        self.plan.iter().map(|b| b.encoded_len).max().unwrap_or(0)
    }

    #[must_use]
    pub fn batch_count(&self) -> usize {
        self.plan.len()
    }
    #[must_use]
    pub fn files(&self) -> &[PendingFile] {
        &self.files
    }
    #[must_use]
    pub fn plan_of(&self, batch: usize) -> &BatchPlan {
        &self.plan[batch]
    }

    fn read_chunk(&mut self, spec: &ChunkSpec) -> std::io::Result<Vec<u8>> {
        self.read_range(spec.source, spec.offset, spec.len)
    }

    /// Read `len` bytes at `offset` of file `source`, re-checking its stat before and after.
    fn read_range(&mut self, source: usize, offset: u64, len: usize) -> std::io::Result<Vec<u8>> {
        let file = &self.files[source];
        let meta = std::fs::metadata(&file.path)?;
        if Stat::of(&meta) != file.stat {
            return Err(std::io::Error::other("changed since planning"));
        }
        self.created_ms.entry(source).or_insert_with(|| {
            meta.created()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|d| u64::try_from(d.as_millis()).ok())
        });
        let file = &self.files[source];
        if self.reader.as_ref().map(|(s, _)| *s) != Some(source) {
            self.reader = Some((source, std::fs::File::open(&file.path)?));
        }
        let (_, f) = self.reader.as_mut().expect("reader just set");
        f.seek(SeekFrom::Start(offset))?;
        let mut buf = vec![0u8; len];
        f.read_exact(&mut buf)?;
        // Re-check after the read: a write that landed while we read would give a torn chunk.
        // Treated like a change before the read (the file is dropped and re-planned).
        if Stat::of(&std::fs::metadata(&file.path)?) != file.stat {
            return Err(std::io::Error::other("changed during read"));
        }
        Ok(buf)
    }

    /// Read the parts a resumed file skips: each must still hash to what it did when it was
    /// accepted, and all of them seed the whole-file SHA-1. `Ok(false)` means the file no
    /// longer matches its saved progress.
    fn verify_prefix(&mut self, source: usize, saved: &Resumable) -> std::io::Result<bool> {
        let size = self.files[source].stat.size;
        let mut hasher = Sha1::new();
        for (i, expected) in saved.parts.iter().enumerate() {
            let offset = i as u64 * self.part_bytes as u64;
            let len = usize::try_from(size.saturating_sub(offset))
                .unwrap_or(usize::MAX)
                .min(self.part_bytes);
            let buf = self.read_range(source, offset, len)?;
            if Sha1::digest(&buf)[..] != expected[..] {
                return Ok(false);
            }
            hasher.update(&buf);
        }
        self.hashers.insert(source, hasher);
        Ok(true)
    }

    /// Seal batch `batch` for the job's own targets ([`UploadJob::set_targets`]: batch `b` goes
    /// to target `b % len`), skipping chunks of `skip` sources (files that already failed
    /// upload). This is [`UploadJob::prepare`] followed by [`PreparedBatch::encode`].
    ///
    /// # Errors
    /// If sealing fails (bad header inputs — a programming error, not an I/O condition; read
    /// failures drop the file and are reported in [`SealedBatch::changed`]).
    pub fn seal(&mut self, batch: usize, skip: &HashSet<usize>) -> Result<SealedBatch> {
        let target = if self.cvts.is_empty() {
            0
        } else {
            batch % self.cvts.len()
        };
        let cvt = self
            .cvts
            .get(target)
            .map_or(PLACEHOLDER_CVT, String::as_str)
            .to_string();
        self.prepare(batch, skip)?.encode(target, &cvt)
    }

    /// The first half of sealing batch `batch`: read each chunk, hash it, find the files whose
    /// bytes are already uploaded, and fix everything that does not depend on the upload target.
    /// This is the stateful half (it advances the file readers and the running whole-file
    /// SHA-1s), so it runs once per batch. [`PreparedBatch::encode`] is the other half: it
    /// names a target's cvt in each chunk's `bz_done` line and compresses and encrypts, and it
    /// can run again for another target when the first was replaced or refused.
    ///
    /// # Errors
    /// As [`UploadJob::seal`].
    pub fn prepare(&mut self, batch: usize, skip: &HashSet<usize>) -> Result<PreparedBatch> {
        let specs = self.plan[batch].chunks.clone();
        let mut kept: Vec<(ChunkSpec, Vec<u8>)> = Vec::with_capacity(specs.len());
        let mut changed = Vec::new();
        let mut torn = Vec::new();
        let mut unreadable = Vec::new();
        for spec in specs {
            if self.changed.contains(&spec.source) || skip.contains(&spec.source) {
                continue;
            }
            // First part of a resumed file: check the prefix that is not sent again.
            let prefix = match self.resuming.remove(&spec.source) {
                Some(saved) => self.verify_prefix(spec.source, &saved),
                None => Ok(true),
            };
            let read = match prefix {
                Ok(true) => self.read_chunk(&spec),
                Ok(false) => {
                    torn.push(self.files[spec.source].path.clone());
                    Err(std::io::Error::other(
                        "saved parts no longer match the file",
                    ))
                }
                Err(e) => Err(e),
            };
            match read {
                Ok(buf) => {
                    self.hashers.entry(spec.source).or_default().update(&buf);
                    kept.push((spec, buf));
                }
                Err(e) => {
                    self.changed.insert(spec.source);
                    self.hashers.remove(&spec.source);
                    kept.retain(|(s, _)| s.source != spec.source);
                    let path = self.files[spec.source].path.clone();
                    if is_unreadable(&e) {
                        unreadable.push((path, e.to_string()));
                    } else {
                        changed.push(path);
                    }
                }
            }
        }

        let mut sha1s: Vec<[u8; 20]> = kept
            .par_iter()
            .map(|(_, buf)| Sha1::digest(buf).into())
            .collect();
        // Whole files whose bytes were uploaded before are not uploaded again (CONFIRMED,
        // capture: a copy, a rename, an empty file after the first, a changed mtime).
        let mut dedups = Vec::new();
        if let Some(mut lookup) = self.dedup.take() {
            let mut keep = Vec::with_capacity(kept.len());
            for ((spec, _), sha1) in kept.iter().zip(&sha1s) {
                let file = &self.files[spec.source];
                let hit = if spec.large || self.n_chunks[spec.source] != 1 {
                    None
                } else {
                    lookup(sha1, file.stat.size, &file.path)
                };
                keep.push(hit.is_none());
                if let Some(target) = hit {
                    self.hashers.remove(&spec.source);
                    dedups.push(Dedup {
                        source: spec.source,
                        path: file.path.clone(),
                        stat: file.stat,
                        sha1: *sha1,
                        path_file_id: self.path_ids[spec.source],
                        created_ms: self.created_ms.get(&spec.source).copied().flatten(),
                        mod_ms: u64::try_from(file.stat.mtime_ns.max(0) / 1_000_000).unwrap_or(0),
                        target,
                        version_key: self.version_keys[spec.source].clone(),
                    });
                }
            }
            self.dedup = Some(lookup);
            let mut flags = keep.iter();
            kept.retain(|_| *flags.next().unwrap_or(&true));
            let mut flags = keep.iter();
            sha1s.retain(|_| *flags.next().unwrap_or(&true));
        }
        let vault = self.plan[batch].vault;
        let mut items = Vec::with_capacity(kept.len());
        let mut completed = Vec::new();
        for ((spec, buf), plain_sha1) in kept.into_iter().zip(sha1s) {
            let file = &self.files[spec.source];
            let created_ms = self.created_ms.get(&spec.source).copied().flatten();
            let mod_ms = u64::try_from(file.stat.mtime_ns.max(0) / 1_000_000).unwrap_or(0);
            if u64::from(spec.chunk_index) + 1 == self.n_chunks[spec.source] {
                let sha1 = self
                    .hashers
                    .remove(&spec.source)
                    .unwrap_or_default()
                    .finalize()
                    .into();
                completed.push(CompletedFile {
                    source: spec.source,
                    path: file.path.clone(),
                    stat: file.stat,
                    sha1,
                    sealed_key: self.version_keys[spec.source].clone(),
                    file_id: self.path_ids[spec.source],
                    chunks: self.n_chunks[spec.source],
                    large: spec.large,
                    created_ms,
                });
            }
            items.push(PreparedChunk {
                path: file.path.clone(),
                stat: file.stat,
                path_file_id: self.path_ids[spec.source],
                created_ms,
                mod_ms,
                key: self.keys[spec.source],
                version_key: self.version_keys[spec.source].clone(),
                plain_sha1,
                spec,
                plain: buf,
            });
        }
        Ok(PreparedBatch {
            batch,
            vault,
            stamp: self.stamps.issue(),
            hguid: self.hguid.clone(),
            public_key: self.public_key.clone(),
            catalog: self.catalog,
            planned_len: self.plan[batch].encoded_len,
            items,
            dedups,
            completed,
            changed,
            torn,
            permit: None,
            unreadable,
        })
    }

    /// The planned (worst-case wire) size of batch `batch`, which a memory budget counts.
    #[must_use]
    pub fn planned_len(&self, batch: usize) -> usize {
        self.plan[batch].encoded_len
    }
}

/// A read error that says nothing about the file changing: it can't be opened or read at all
/// (permission denied, Operation not permitted from a privacy prompt, a failing disk). A file
/// that vanished or changed under the reader is `changed` instead.
fn is_unreadable(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::{NotFound, UnexpectedEof};
    e.kind() == std::io::ErrorKind::PermissionDenied
        || (e.raw_os_error().is_some() && !matches!(e.kind(), NotFound | UnexpectedEof))
}

/// One chunk of a [`PreparedBatch`]: its plaintext and what its `bz_done` line and index record
/// need.
struct PreparedChunk {
    spec: ChunkSpec,
    plain: Vec<u8>,
    plain_sha1: [u8; 20],
    path: String,
    stat: Stat,
    path_file_id: u64,
    created_ms: Option<u64>,
    mod_ms: u64,
    key: [u8; AES_BLOCK],
    version_key: Vec<u8>,
}

/// A batch read, hashed and deduplicated, not yet sealed for an upload target. The chunk's
/// plaintext starts with the file's own `bz_done` line (CONFIRMED, official client), whose fguid
/// names the target's cvt, so the sealed bytes depend on the target: [`PreparedBatch::encode`]
/// seals them for one, and can do it again for another. It holds the batch's plaintext, which is
/// what makes re-sealing possible without reading the files a second time.
pub struct PreparedBatch {
    pub batch: usize,
    vault: bool,
    stamp: String,
    hguid: String,
    public_key: RsaPublicKey,
    catalog: bool,
    planned_len: usize,
    items: Vec<PreparedChunk>,
    dedups: Vec<Dedup>,
    completed: Vec<CompletedFile>,
    changed: Vec<String>,
    torn: Vec<String>,
    /// The share of the pass's memory budget this batch holds until it is dropped
    /// ([`crate::flight::Budget`]).
    permit: Option<crate::flight::Permit>,
    unreadable: Vec<(String, String)>,
}

impl PreparedBatch {
    /// Keep `permit` until this batch is dropped (resolved), so the reading thread cannot get
    /// further ahead than the budget allows.
    pub fn hold(&mut self, permit: crate::flight::Permit) {
        self.permit = Some(permit);
    }

    /// Whether anything in it is uploaded (as opposed to only recorded, or empty).
    #[must_use]
    pub fn has_upload(&self) -> bool {
        !self.items.is_empty()
    }

    /// Whether the caller has anything to do with it: upload it, or only commit it (every file
    /// in it was deduplicated).
    #[must_use]
    pub fn has_work(&self) -> bool {
        !self.items.is_empty() || !self.dedups.is_empty()
    }

    /// The batch's own timestamp (`YYYYMMDDHHMMSS`), fixed when it was prepared; its fguid and
    /// chunk headers carry it.
    #[must_use]
    pub fn stamp(&self) -> &str {
        &self.stamp
    }

    /// Paths dropped because they changed on disk since planning; they remain queued.
    #[must_use]
    pub fn changed(&self) -> &[String] {
        &self.changed
    }

    /// Paths among [`PreparedBatch::changed`] whose saved progress no longer matches the file.
    #[must_use]
    pub fn torn(&self) -> &[String] {
        &self.torn
    }

    /// Paths that could not be opened or read, with the system's reason. They remain queued.
    #[must_use]
    pub fn unreadable(&self) -> &[(String, String)] {
        &self.unreadable
    }

    /// Seal the batch for upload target `target`, whose cvt is `cvt`: compress, encrypt and
    /// frame every chunk in parallel (CPU-bound). Pure: the same batch can be sealed again for
    /// another target.
    ///
    /// # Errors
    /// If sealing fails (bad header inputs — a programming error, not an I/O condition).
    pub fn encode(&self, target: usize, cvt: &str) -> Result<SealedBatch> {
        let at = livewire::stamp_time(&self.stamp)
            .ok_or_else(|| Error::Other("upload stamp is not a time".into()))?;
        let batch_fguid = livewire::fguid(&self.hguid, 0, cvt, at)?;
        let mut texts = Vec::with_capacity(self.items.len());
        for c in &self.items {
            // A tab or newline in a path can't be written in a line. How the official client
            // writes one is unknown (ASSUMED rare); the record, which production never reads,
            // carries the path with each such character as a space. The log still counts the
            // file as not written (commit_batch).
            let path = c.path.replace(['\t', '\r', '\n'], " ");
            let facts = bzdone::FileFacts {
                path: &path,
                file_id: c.path_file_id,
                size: if c.spec.large {
                    c.spec.len as u64
                } else {
                    c.stat.size
                },
                create_ms: c.created_ms,
                mod_ms: c.mod_ms,
            };
            let fguid = bzdone::file_fguid(&batch_fguid, c.spec.file_id, &self.stamp);
            let line = if c.spec.large {
                bzdone::added_part(
                    &facts,
                    c.spec.chunk_index,
                    c.spec.file_id,
                    c.plain_sha1,
                    &fguid,
                )
            } else {
                bzdone::added_whole(&facts, c.plain_sha1, &fguid, self.vault)
            };
            texts.push(line.encode()?);
        }
        let entries: Vec<Bzmany2Entry> = self
            .items
            .par_iter()
            .zip(&texts)
            .map(|(c, line)| {
                native::build_official_chunk(
                    &self.hguid,
                    c.spec.file_id,
                    &self.stamp,
                    &c.path,
                    line,
                    &c.plain,
                    &c.key,
                    &self.public_key,
                )
            })
            .collect::<bzkit::Result<_>>()?;

        let mut records = Vec::with_capacity(entries.len());
        let mut parts = Vec::with_capacity(entries.len());
        let mut sources = Vec::with_capacity(entries.len());
        for (c, e) in self.items.iter().zip(&entries) {
            parts.push(PartFacts {
                plain_sha1: c.plain_sha1,
                path_file_id: c.path_file_id,
                large: c.spec.large,
                created_ms: c.created_ms,
                size: c.stat.size,
                mod_ms: c.mod_ms,
                stat: c.stat,
            });
            records.push(ChunkRecord {
                file_id: c.spec.file_id,
                path: c.path.clone(),
                chunk_index: c.spec.chunk_index,
                offset: c.spec.offset,
                len: c.spec.len,
                sealed_key: c.version_key.clone(),
                content_sha1: e.content_sha1.clone(),
                batch_fguid: String::new(),
                cvt: String::new(),
                uploaded_at: 0,
                stamp: self.stamp.clone(),
            });
            sources.push(c.spec.source);
        }
        let sealed = SealedBatch {
            batch: self.batch,
            target,
            cvt: cvt.to_string(),
            vault: self.vault,
            stamp: self.stamp.clone(),
            dedups: self.dedups.clone(),
            catalog: self.catalog,
            entries,
            sources,
            records,
            parts,
            completed: self.completed.clone(),
            changed: self.changed.clone(),
            torn: self.torn.clone(),
            unreadable: self.unreadable.clone(),
        };
        if sealed.wire_len() > self.planned_len {
            return Err(Error::Other(
                "sealed batch exceeded its planned size".into(),
            ));
        }
        Ok(sealed)
    }
}

/// Record an acknowledged batch. For a Backblaze job this records transport acceptance only;
/// a self-hosted job also marks its drives for the encrypted catalog.
/// `failed` holds sources that failed in an earlier batch. Their acknowledged chunks are
/// recorded, and the file remains incomplete.
///
/// # Errors
/// On an index error.
pub fn commit_batch(
    index: &Index,
    b: &SealedBatch,
    fguid: &str,
    cvt: &str,
    failed: &HashSet<usize>,
) -> Result<()> {
    let now = chrono::Utc::now().timestamp();
    let tx = index.begin()?;
    // The bz_done log (src/bzdone.rs) is written in this transaction, so a crash can't leave a
    // file uploaded without its lines or the lines without the file.
    let stamp = b.stamp.as_str();
    index.note_upload_stamp(stamp)?;
    // The day of the chunk header's time (the fguid's date, when there is an fguid).
    let day = stamp.get(..8).map_or_else(
        || bzdone::day_of(&bzdone::file_fguid(fguid, 0, stamp)),
        str::to_string,
    );
    for (i, r) in b.records.iter().enumerate() {
        index.record_chunk(&ChunkRecord {
            batch_fguid: fguid.to_string(),
            cvt: cvt.to_string(),
            uploaded_at: now,
            ..r.clone()
        })?;
        let part = &b.parts[i];
        if part.large && !failed.contains(&b.sources[i]) {
            let facts = bzdone::FileFacts {
                path: &r.path,
                file_id: part.path_file_id,
                // The part's own size, as the official line carries (CONFIRMED, capture).
                size: r.len as u64,
                create_ms: part.created_ms,
                mod_ms: part.mod_ms,
            };
            let part_fguid = bzdone::file_fguid(fguid, r.file_id, &r.stamp);
            let line = bzdone::added_part(
                &facts,
                r.chunk_index,
                r.file_id,
                part.plain_sha1,
                &part_fguid,
            );
            index.stage_done_part(&r.sealed_key, r.chunk_index, &line)?;
            // Kept with the chunk row, so an interrupted upload resumes after this part.
            index.record_partial_part(
                &r.path,
                &part.stat,
                &r.sealed_key,
                r.chunk_index,
                &part.plain_sha1,
            )?;
        }
    }
    let mut cache = DriveCache::default();
    let mut dirty = std::collections::BTreeSet::new();
    let mut unknown = false;
    for d in &b.dedups {
        if d.same_path() {
            // Only the modification time changed: the version stays, the file is current again.
            index.mark_uploaded(&d.path, &d.stat, &d.sha1, &d.target.version_key)?;
        } else {
            // Another path's bytes: this path's new version points at the same chunk (the
            // chunk carries its own key, so nothing is shared but the server's copy).
            index.record_chunk(&ChunkRecord {
                path: d.path.clone(),
                sealed_key: d.version_key.clone(),
                ..d.target.chunk.clone()
            })?;
            index.mark_uploaded(&d.path, &d.stat, &d.sha1, &d.version_key)?;
        }
        let facts = bzdone::FileFacts {
            path: &d.path,
            file_id: d.path_file_id,
            size: d.stat.size,
            create_ms: d.created_ms,
            mod_ms: d.mod_ms,
        };
        let target_fguid = bzdone::file_fguid(
            &d.target.chunk.batch_fguid,
            d.target.chunk.file_id,
            &d.target.chunk.stamp,
        );
        index.log_done(
            &day,
            &[bzdone::deduplicated(
                &facts,
                d.sha1,
                &target_fguid,
                stamp,
                d.same_path(),
            )],
        )?;
        if b.catalog {
            match crate::catalog::drive_for(&mut cache, std::path::Path::new(&d.path)) {
                Ok(dr) => {
                    index.set_file_drive(&d.path, &dr.id)?;
                    dirty.insert(dr.id);
                }
                Err(_) => unknown = true,
            }
        }
    }
    // Drives that gained a catalogued version; `unknown` when one's drive can't be told, which
    // falls back to republishing every drive.
    for c in b.completed.iter().filter(|c| !failed.contains(&c.source)) {
        index.mark_uploaded(&c.path, &c.stat, &c.sha1, &c.sealed_key)?;
        let facts = bzdone::FileFacts {
            path: &c.path,
            file_id: c.file_id,
            size: c.stat.size,
            create_ms: c.created_ms,
            mod_ms: u64::try_from(c.stat.mtime_ns.max(0) / 1_000_000).unwrap_or(0),
        };
        let file_fguid = bzdone::file_fguid(fguid, c.file_id, stamp);
        if c.large {
            // All parts are in: release them, then the reassembly record, into the log of the
            // day the file's first part was logged (CONFIRMED, capture).
            let file_day = index
                .release_done_parts(&c.path, &c.sealed_key)?
                .unwrap_or_else(|| day.clone());
            index.finish_partial(&c.path, &c.sealed_key, now)?;
            let parts = u32::try_from(c.chunks).unwrap_or(u32::MAX);
            index.log_done(
                &file_day,
                &[bzdone::reassembled(&facts, parts, &file_fguid)],
            )?;
        } else {
            index.log_done(
                &day,
                &[bzdone::added_whole(&facts, c.sha1, &file_fguid, b.vault)],
            )?;
        }
        if b.catalog {
            match crate::catalog::drive_for(&mut cache, std::path::Path::new(&c.path)) {
                Ok(d) => {
                    index.set_file_drive(&c.path, &d.id)?;
                    dirty.insert(d.id);
                }
                Err(_) => unknown = true,
            }
        }
    }
    if unknown {
        index.request_catalog_publication()?;
    } else if !dirty.is_empty() {
        index.mark_catalog_dirty(&dirty.into_iter().collect::<Vec<_>>())?;
    }
    crate::failpoint::hit("commit.before");
    tx.commit()?;
    Ok(())
}

/// Record a refused batch: every file with a chunk in it is marked rejected with `reason`.
/// Returns the sources involved (add them to the caller's `failed` set).
///
/// # Errors
/// On an index error.
pub fn reject_batch(index: &Index, b: &SealedBatch, reason: &str) -> Result<HashSet<usize>> {
    let tx = index.begin()?;
    // The pod saw this stamp, accepted or not: the next pass starts past it.
    index.note_upload_stamp(&b.stamp)?;
    let mut seen = HashSet::new();
    for (s, r) in b.sources.iter().zip(&b.records) {
        if seen.insert(*s) {
            // A large file keeps the parts already accepted: the next pass resumes after them,
            // and their staged `bz_done` lines wait for the `!` record.
            index.mark_rejected(&r.path, reason)?;
        }
    }
    tx.commit()?;
    Ok(seen)
}

/// Restore the last completed version of `path`: `fetch` returns a chunk's stored bzff32x bytes
/// (from wherever they are held). Every chunk's whole-chunk SHA-1 and JAMCRC trailer, and the
/// reassembled file's SHA-1, are verified. Returns the number of bytes written.
///
/// # Errors
/// If no completed version exists, a chunk fails verification, or none of `keys` unseals it.
/// `keys` are tried in order (current data key first, then keys retired by a rotation).
pub fn restore_file(
    index: &Index,
    path: &str,
    keys: &[RsaPrivateKey],
    fetch: impl FnMut(&ChunkRecord) -> Result<Vec<u8>>,
    out: &mut impl Write,
) -> Result<u64> {
    let row = index
        .get(path)?
        .ok_or_else(|| Error::Other(format!("{path}: not in this backup's index")))?;
    let chunks = index.latest_version(path)?;
    if chunks.is_empty() {
        return Err(Error::Other(format!(
            "{path}: no completed upload to restore"
        )));
    }
    restore_chunks(path, &chunks, row.sha1.as_deref(), keys, fetch, out)
}

/// Restore one specific earlier (or the current) version of `path`, as listed by
/// [`Index::versions`]. Verified like [`restore_file`], against that version's own whole-file
/// SHA-1.
///
/// # Errors
/// If the version's chunks are missing, a chunk fails verification, or no key unseals it.
pub fn restore_file_version(
    index: &Index,
    path: &str,
    version: &crate::index::VersionInfo,
    keys: &[RsaPrivateKey],
    fetch: impl FnMut(&ChunkRecord) -> Result<Vec<u8>>,
    out: &mut impl Write,
) -> Result<u64> {
    let chunks = index.chunks_of_version(path, &version.key)?;
    if chunks.is_empty() {
        return Err(Error::Other(format!(
            "{path}: the chunks of that version are not in the index"
        )));
    }
    restore_chunks(path, &chunks, version.sha1.as_deref(), keys, fetch, out)
}

fn restore_chunks(
    path: &str,
    chunks: &[ChunkRecord],
    expected_sha1: Option<&[u8]>,
    keys: &[RsaPrivateKey],
    mut fetch: impl FnMut(&ChunkRecord) -> Result<Vec<u8>>,
    out: &mut impl Write,
) -> Result<u64> {
    let mut h = Sha1::new();
    let mut written = 0u64;
    for c in chunks {
        let bytes = fetch(c)?;
        if bzkit::livewire::sha1(&bytes)[..] != c.content_sha1[..] {
            return Err(Error::Other(format!(
                "chunk {:x}: content SHA-1 mismatch",
                c.file_id
            )));
        }
        let plain = native::open_bzff_chunk(&bytes, keys, c.len + native::RECORD_FIXED_MAX + 8192)
            .map_err(|e| Error::Other(format!("{path}: chunk {:x}: {e}", c.file_id)))?;
        if plain.len() != c.len {
            return Err(Error::Other(format!(
                "chunk {:x}: length {} != {}",
                c.file_id,
                plain.len(),
                c.len
            )));
        }
        h.update(&plain);
        out.write_all(&plain)?;
        written += plain.len() as u64;
    }
    let got: [u8; 20] = h.finalize().into();
    if expected_sha1 != Some(&got[..]) {
        return Err(Error::Other(format!(
            "{path}: restored content SHA-1 does not match the index"
        )));
    }
    Ok(written)
}
