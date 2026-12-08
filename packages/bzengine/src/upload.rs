//! The upload pipeline: plan → seal → (caller uploads) → commit/reject.
//!
//! * **Plan** ([`UploadJob::plan`]): read pending files from the index, reserve consecutive
//!   fileIds, draw one fresh AES-128 key per file version (sealed to the host RSA public key for
//!   the index), and pack chunks into budgeted batches ([`bzkit::pack::plan_upload`]).
//! * **Seal** ([`UploadJob::seal`]): per batch, read each chunk sequentially (I/O), then encrypt
//!   and frame them in parallel (CPU, rayon). Each file's stat is re-checked before every read:
//!   a file that changes mid-job is dropped from the job and stays queued for the next pass,
//!   rather than being uploaded torn. Memory is bounded to one batch (~576 KiB) per sealer.
//! * **Commit / reject** ([`commit_batch`], [`reject_batch`]): record accepted chunks; a file is
//!   marked uploaded only when *all* of its chunks — possibly spread over several batches — were
//!   accepted. A [`SealedBatch`] is self-contained, so sealing can run on a worker thread ahead
//!   of the network while the caller commits on its own thread.
//!
//! The engine never talks to the network: the caller (bzclient) uploads each sealed batch.

use crate::error::{Error, Result};
use crate::index::{ChunkRecord, Index, Stat};
use bzkit::crypto;
use bzkit::livewire::Bzmany2Entry;
use bzkit::pack::{self, BatchPlan, ChunkSpec, CHUNK_PLAINTEXT_DEFAULT, DEFAULT_MAX_BATCH_BYTES};
use rayon::prelude::*;
use rsa::{RsaPrivateKey, RsaPublicKey};
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};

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
    pub sealed_key: Vec<u8>,
}

/// One sealed batch, ready to encode (`bz_many_files_2`) and upload.
#[derive(Clone, Debug)]
pub struct SealedBatch {
    pub batch: usize,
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
    let pending = index.pending()?;
    let sizes: Vec<u64> = pending.iter().map(|(_, s)| s.size).collect();
    let plan = pack::plan_upload(&sizes, 0, opts.chunk_plaintext, opts.max_batch_bytes)?;
    Ok(Preview {
        files: pending.len(),
        chunks: plan.iter().map(|b| b.chunks.len()).sum(),
        batches: plan.len(),
        plaintext_bytes: sizes.iter().sum(),
        wire_bytes: plan.iter().map(|b| b.encoded_len as u64).sum(),
    })
}

pub struct UploadJob {
    files: Vec<PendingFile>,
    plan: Vec<BatchPlan>,
    n_chunks: Vec<u64>,
    keys: Vec<Vec<u8>>,
    sealed_keys: Vec<Vec<u8>>,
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
        let files: Vec<PendingFile> = index
            .pending()?
            .into_iter()
            .map(|(path, stat)| PendingFile { path, stat })
            .collect();
        if files.is_empty() {
            return Ok(None);
        }
        let n_chunks: Vec<u64> = files
            .iter()
            .map(|f| chunk_count(f.stat.size, opts.chunk_plaintext))
            .collect();
        let first = index.allocate_file_ids(n_chunks.iter().sum())?;
        let sizes: Vec<u64> = files.iter().map(|f| f.stat.size).collect();
        let plan = pack::plan_upload(&sizes, first, opts.chunk_plaintext, opts.max_batch_bytes)?;
        let keys: Vec<Vec<u8>> = files.iter().map(|_| crypto::random_bytes(16)).collect();
        let sealed_keys = keys
            .par_iter()
            .map(|k| crypto::seal_fek(k, public_key))
            .collect::<bzkit::Result<_>>()?;
        Ok(Some(UploadJob {
            files,
            plan,
            n_chunks,
            keys,
            sealed_keys,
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
        let (hguid, ts, keys) = (&self.hguid, &self.timestamp, &self.keys);
        let entries: Vec<Bzmany2Entry> = kept
            .par_iter()
            .enumerate()
            .map(|(pos, (spec, buf))| {
                pack::seal_chunk(spec, buf, &keys[spec.source], pos, hguid, ts)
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
                sealed_key: self.sealed_keys[spec.source].clone(),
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
                    sealed_key: self.sealed_keys[spec.source].clone(),
                });
            }
        }
        Ok(SealedBatch {
            batch,
            entries,
            sources,
            records,
            completed,
            changed,
        })
    }
}

/// Record an accepted batch. `failed` holds sources that failed in an earlier batch: their
/// chunks are still recorded (they were stored), but they are not marked uploaded.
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
    for c in b.completed.iter().filter(|c| !failed.contains(&c.source)) {
        index.mark_uploaded(&c.path, &c.stat, &c.sha1, &c.sealed_key)?;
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
/// reassembled file's SHA-1, are verified. Returns the number of bytes written.
///
/// # Errors
/// If no completed version exists, a chunk fails verification, or none of `keys` unseals it.
/// `keys` are tried in order (current data key first, then keys retired by a rotation).
pub fn restore_file(
    index: &Index,
    path: &str,
    keys: &[RsaPrivateKey],
    mut fetch: impl FnMut(&ChunkRecord) -> Result<Vec<u8>>,
    out: &mut impl Write,
) -> Result<u64> {
    let row = index
        .get(path)?
        .ok_or_else(|| Error::Other(format!("{path}: not in index")))?;
    let chunks = index.latest_version(path)?;
    if chunks.is_empty() {
        return Err(Error::Other(format!(
            "{path}: no completed upload to restore"
        )));
    }
    let key = keys
        .iter()
        .find_map(|k| crypto::unseal_fek(&chunks[0].sealed_key, k).ok())
        .ok_or_else(|| Error::Other(format!("{path}: no data key unseals this version")))?;
    let mut h = Sha1::new();
    let mut written = 0u64;
    for c in &chunks {
        let bytes = fetch(c)?;
        if bzkit::livewire::sha1(&bytes)[..] != c.content_sha1[..] {
            return Err(Error::Other(format!(
                "chunk {:x}: content SHA-1 mismatch",
                c.file_id
            )));
        }
        let plain = pack::open_chunk(&bytes, &key)?;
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
    if row.sha1.as_deref() != Some(&got[..]) {
        return Err(Error::Other(format!(
            "{path}: restored content SHA-1 does not match the index"
        )));
    }
    Ok(written)
}
