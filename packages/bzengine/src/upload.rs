//! The upload pipeline: plan → seal → (caller uploads) → commit/reject.
//!
//! * **Plan** ([`UploadJob::plan`], [`UploadJob::plan_backblaze`]): read pending files from the
//!   index, assign fileIds, and pack chunks into budgeted batches. Self-hosted jobs reserve
//!   fresh consecutive fileIds; Backblaze jobs reuse each path's fileIds, as the stock client
//!   does, so the server can build its version history. Each file version has a fresh AES-128
//!   key and a random opaque version tag for the index.
//! * **Seal** ([`UploadJob::seal`]): per batch, read each chunk sequentially (I/O), then
//!   compress, encrypt and frame them in parallel (CPU, rayon). Both destinations get the
//!   official envelope, `sealed_FEK(256) ‖ AES-128-CBC(zlib(data))` (docs/protocol/spec.md §4),
//!   so the key travels inside each chunk and the index keeps none. The older Glaze payload
//!   (`0x7d ‖ IV ‖ AES-CBC(data)`, file key sealed in the index) is read on restore only.
//!   Each file's stat is re-checked before every read:
//!   a file that changes mid-job is dropped from the job and stays queued for the next pass,
//!   rather than being uploaded torn. Memory is bounded to one batch (~576 KiB) per sealer.
//! * **Commit / reject** ([`commit_batch`], [`reject_batch`]): record accepted chunks; a file is
//!   marked uploaded only when *all* of its chunks — possibly spread over several batches — were
//!   accepted. A [`SealedBatch`] is self-contained, so sealing can run on a worker thread ahead
//!   of the network while the caller commits on its own thread.
//!
//! The engine never talks to the network: the caller (bzclient) uploads each sealed batch.

use crate::drives::DriveCache;
use crate::error::{Error, Result};
use crate::index::{ChunkRecord, Index, Stat, NATIVE_VERSION_TAG_SIZE};
use bzkit::crypto;
use bzkit::livewire::{Bzmany2Entry, AES_BLOCK};
use bzkit::native;
use bzkit::pack::{self, BatchPlan, ChunkSpec, CHUNK_PLAINTEXT_DEFAULT, DEFAULT_MAX_BATCH_BYTES};
use rayon::prelude::*;
use rsa::{RsaPrivateKey, RsaPublicKey};
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

#[derive(Clone, Copy, Debug)]
pub struct UploadOptions {
    pub chunk_plaintext: usize,
    pub max_batch_bytes: usize,
}

impl Default for UploadOptions {
    fn default() -> Self {
        UploadOptions {
            chunk_plaintext: CHUNK_PLAINTEXT_DEFAULT,
            max_batch_bytes: DEFAULT_MAX_BATCH_BYTES,
        }
    }
}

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
}

/// One sealed batch, ready to encode (`bz_many_files_2`) and upload.
#[derive(Clone, Debug)]
pub struct SealedBatch {
    pub batch: usize,
    /// Completed files of this batch belong in the encrypted catalog (self-hosted uploads).
    pub catalog: bool,
    pub entries: Vec<Bzmany2Entry>,
    /// Parallel to `entries`: the source index of each chunk.
    pub sources: Vec<usize>,
    /// Parallel to `entries`: index records (fguid/cvt filled in by [`commit_batch`]).
    pub records: Vec<ChunkRecord>,
    pub completed: Vec<CompletedFile>,
    /// Paths dropped because they changed on disk since planning; they remain queued.
    pub changed: Vec<String>,
}

impl SealedBatch {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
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

fn chunk_count(size: u64, chunk_plaintext: usize) -> u64 {
    if size == 0 {
        1
    } else {
        size.div_ceil(chunk_plaintext as u64)
    }
}

/// Plan the pending files without side effects.
///
/// # Errors
/// On an index error or invalid options.
pub fn preview(index: &Index, opts: &UploadOptions) -> Result<Preview> {
    preview_format(index, opts, false)
}

/// Estimate the Backblaze experiment without reserving IDs or reading files.
pub fn preview_backblaze(index: &Index, opts: &UploadOptions) -> Result<Preview> {
    preview_format(index, opts, true)
}

fn preview_format(index: &Index, opts: &UploadOptions, backblaze: bool) -> Result<Preview> {
    let pending = pending_files(index, backblaze)?;
    let sizes: Vec<u64> = pending.iter().map(|(_, s)| s.size).collect();
    let plan = plan_batches(&sizes, opts)?;
    Ok(Preview {
        files: pending.len(),
        chunks: plan.iter().map(|b| b.chunks.len()).sum(),
        batches: plan.len(),
        plaintext_bytes: sizes.iter().sum(),
        wire_bytes: plan.iter().map(|b| b.encoded_len as u64).sum(),
    })
}

fn pending_files(index: &Index, backblaze: bool) -> Result<Vec<(String, Stat)>> {
    let mut raw = if backblaze {
        index.pending_backblaze()?
    } else {
        index.pending()?
    };
    if raw.len() <= 1 {
        return Ok(raw);
    }
    // Sort smallest-first, breaking ties by path.
    raw.sort_by(|(pa, sa), (pb, sb)| sa.size.cmp(&sb.size).then_with(|| pa.cmp(pb)));

    // Follow bztransmit's queue discipline (docs/protocol/spec.md §4): promote the smallest
    // pending file from each distinct drive so every attached volume immediately records backup
    // activity, then keep the remaining files in (size ASC, path ASC) order. Every pass always
    // starts files at byte 0, so there is no mid-file resumption to schedule.
    let mut drives = DriveCache::default();
    let mut seen_drives = HashSet::new();

    let mut drive_leads = Vec::new();
    let mut rest = Vec::new();

    for (path, stat) in raw {
        let drive_id = drives
            .drive_of(Path::new(&path))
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
fn plan_batches(sizes: &[u64], opts: &UploadOptions) -> Result<Vec<BatchPlan>> {
    Ok(pack::plan_native_upload(
        sizes,
        0,
        opts.chunk_plaintext,
        opts.max_batch_bytes,
    )?)
}

pub struct UploadJob {
    files: Vec<PendingFile>,
    plan: Vec<BatchPlan>,
    n_chunks: Vec<u64>,
    public_key: RsaPublicKey,
    /// Whether this job feeds the encrypted catalog (self-hosted) rather than Backblaze.
    catalog: bool,
    keys: Vec<[u8; AES_BLOCK]>,
    /// Opaque random tags, one per file version. They name the version in the index.
    version_keys: Vec<Vec<u8>>,
    hguid: String,
    timestamp: String,
    hashers: HashMap<usize, Sha1>,
    changed: HashSet<usize>,
    reader: Option<(usize, std::fs::File)>,
}

impl UploadJob {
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
        Self::plan_format(index, hguid, public_key, opts, false)
    }

    /// Plan Backblaze uploads. Same envelope as [`UploadJob::plan`], but each path keeps its
    /// fileIds across versions. A pod acknowledgement records local transport progress only.
    pub fn plan_backblaze(
        index: &Index,
        hguid: &str,
        public_key: &RsaPublicKey,
        opts: &UploadOptions,
    ) -> Result<Option<Self>> {
        Self::plan_format(index, hguid, public_key, opts, true)
    }

    fn plan_format(
        index: &Index,
        hguid: &str,
        public_key: &RsaPublicKey,
        opts: &UploadOptions,
        backblaze: bool,
    ) -> Result<Option<Self>> {
        let files: Vec<PendingFile> = pending_files(index, backblaze)?
            .into_iter()
            .map(|(path, stat)| PendingFile { path, stat })
            .collect();
        if files.is_empty() {
            return Ok(None);
        }
        let sizes: Vec<u64> = files.iter().map(|f| f.stat.size).collect();
        let mut plan = plan_batches(&sizes, opts)?;
        let n_chunks: Vec<u64> = sizes
            .iter()
            .map(|&size| chunk_count(size, opts.chunk_plaintext))
            .collect();
        if backblaze {
            // Backblaze keys version history on the fileId, so every version of a path reuses
            // the path's fileIds (docs/protocol/spec.md §1).
            let wanted: Vec<(&str, u64)> = files
                .iter()
                .zip(&n_chunks)
                .map(|(f, &n)| (f.path.as_str(), n))
                .collect();
            let ids = index.backblaze_file_ids(&wanted)?;
            for chunk in plan.iter_mut().flat_map(|batch| &mut batch.chunks) {
                chunk.file_id = ids[chunk.source][chunk.chunk_index as usize];
            }
        } else {
            // Self-hosted restores fetch chunks by fileId, so each upload takes fresh ones.
            let first = index.allocate_file_ids(n_chunks.iter().sum())?;
            for chunk in plan.iter_mut().flat_map(|batch| &mut batch.chunks) {
                chunk.file_id += first;
            }
        }
        let keys: Vec<_> = files.iter().map(|_| crypto::random_aes128_key()).collect();
        let version_keys = files
            .iter()
            .map(|_| crypto::random_bytes(NATIVE_VERSION_TAG_SIZE))
            .collect();
        Ok(Some(UploadJob {
            files,
            plan,
            n_chunks,
            public_key: public_key.clone(),
            catalog: !backblaze,
            keys,
            version_keys,
            hguid: hguid.to_string(),
            timestamp: chrono::Utc::now().format("%Y%m%d%H%M%S").to_string(),
            hashers: HashMap::new(),
            changed: HashSet::new(),
            reader: None,
        }))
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
        let file = &self.files[spec.source];
        let now = Stat::of(&std::fs::metadata(&file.path)?);
        if now != file.stat {
            return Err(std::io::Error::other("changed since planning"));
        }
        if self.reader.as_ref().map(|(s, _)| *s) != Some(spec.source) {
            self.reader = Some((spec.source, std::fs::File::open(&file.path)?));
        }
        let (_, f) = self.reader.as_mut().expect("reader just set");
        f.seek(SeekFrom::Start(spec.offset))?;
        let mut buf = vec![0u8; spec.len];
        f.read_exact(&mut buf)?;
        Ok(buf)
    }

    /// Seal batch `batch`, skipping chunks of `skip` sources (files that already failed upload).
    ///
    /// # Errors
    /// If sealing fails (bad header inputs — a programming error, not an I/O condition; read
    /// failures drop the file and are reported in [`SealedBatch::changed`]).
    pub fn seal(&mut self, batch: usize, skip: &HashSet<usize>) -> Result<SealedBatch> {
        let specs = self.plan[batch].chunks.clone();
        let mut kept: Vec<(ChunkSpec, Vec<u8>)> = Vec::with_capacity(specs.len());
        let mut changed = Vec::new();
        for spec in specs {
            if self.changed.contains(&spec.source) || skip.contains(&spec.source) {
                continue;
            }
            match self.read_chunk(&spec) {
                Ok(buf) => {
                    self.hashers.entry(spec.source).or_default().update(&buf);
                    kept.push((spec, buf));
                }
                Err(_) => {
                    self.changed.insert(spec.source);
                    self.hashers.remove(&spec.source);
                    kept.retain(|(s, _)| s.source != spec.source);
                    changed.push(self.files[spec.source].path.clone());
                }
            }
        }

        // CPU-bound: encrypt + frame every kept chunk in parallel. Position decides type digit.
        let (hguid, ts, public_key, keys) =
            (&self.hguid, &self.timestamp, &self.public_key, &self.keys);
        let entries: Vec<Bzmany2Entry> = kept
            .par_iter()
            .enumerate()
            .map(|(pos, (spec, buf))| {
                native::build_bzff_chunk_with_key(
                    u8::from(pos != 0),
                    hguid,
                    spec.file_id,
                    ts,
                    buf,
                    &keys[spec.source],
                    public_key,
                )
            })
            .collect::<bzkit::Result<_>>()?;

        let mut records = Vec::with_capacity(kept.len());
        let mut sources = Vec::with_capacity(kept.len());
        let mut completed = Vec::new();
        for ((spec, _), e) in kept.iter().zip(&entries) {
            let file = &self.files[spec.source];
            records.push(ChunkRecord {
                file_id: spec.file_id,
                path: file.path.clone(),
                chunk_index: spec.chunk_index,
                offset: spec.offset,
                len: spec.len,
                sealed_key: self.version_keys[spec.source].clone(),
                content_sha1: e.content_sha1.clone(),
                batch_fguid: String::new(),
                cvt: String::new(),
                uploaded_at: 0,
            });
            sources.push(spec.source);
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
                });
            }
        }
        let sealed = SealedBatch {
            batch,
            catalog: self.catalog,
            entries,
            sources,
            records,
            completed,
            changed,
        };
        if sealed.wire_len() > self.plan[batch].encoded_len {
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
    for r in &b.records {
        index.record_chunk(&ChunkRecord {
            batch_fguid: fguid.to_string(),
            cvt: cvt.to_string(),
            uploaded_at: now,
            ..r.clone()
        })?;
    }
    // Drives that gained a catalogued version; `unknown` when one's drive can't be told, which
    // falls back to republishing every drive.
    let mut cache = DriveCache::default();
    let mut dirty = std::collections::BTreeSet::new();
    let mut unknown = false;
    for c in b.completed.iter().filter(|c| !failed.contains(&c.source)) {
        index.mark_uploaded(&c.path, &c.stat, &c.sha1, &c.sealed_key)?;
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
    let mut seen = HashSet::new();
    for (s, r) in b.sources.iter().zip(&b.records) {
        if seen.insert(*s) {
            index.mark_rejected(&r.path, reason)?;
        }
    }
    tx.commit()?;
    Ok(seen)
}

/// Restore the last completed version of `path`: `fetch` returns a chunk's stored bzff32x bytes
/// (from wherever they are held). Every chunk's whole-chunk SHA-1 and JAMCRC trailer, and the
/// reassembled file's SHA-1, are verified. Reads the official envelope and, for versions written
/// before it, the legacy Glaze payload. Returns the number of bytes written.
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
    // A 16-byte version tag means the official envelope: each chunk carries its own sealed key.
    // Anything else is a version from the legacy Glaze payload, whose file key the index holds
    // sealed to the account key. Nothing writes that payload any more; it is only read here.
    let legacy_key = if chunks[0].sealed_key.len() == NATIVE_VERSION_TAG_SIZE {
        None
    } else {
        Some(
            keys.iter()
                .find_map(|k| crypto::unseal_fek(&chunks[0].sealed_key, k).ok())
                .ok_or_else(|| Error::Other(format!("{path}: no data key unseals this version")))?,
        )
    };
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
        let plain = match &legacy_key {
            Some(key) => pack::open_chunk(&bytes, key)?,
            None => native::open_bzff_chunk(&bytes, keys, c.len)
                .map_err(|e| Error::Other(format!("{path}: chunk {:x}: {e}", c.file_id)))?,
        };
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
