//! The encrypted catalog: one segment per drive (docs/approach/recovery.md §2).
//!
//! A segment lists every uploaded file on one drive at its last completed version, with the chunk
//! records needed to fetch and decrypt it, so a fresh machine can rebuild its index from the
//! server. Segments are deflated JSON sealed with AES-256-GCM under the catalog key; the AAD binds
//! each to its backup and drive, so a segment can't be replayed under another name.
//!
//! **Transitional.** The official catalog is the `bz_done` log, uploaded inside `bz_comb` and read
//! back by "inherit backup state". Recovery can't move onto it yet: `publish` now sends the
//! `bz_comb`, but the official restore of a Glaze-written backup is not yet checked on
//! production and the `inherit_backup_state_*` requests are not yet implemented by Glaze. This catalog stays, and covers data the official log can't (versions
//! written with the older Glaze payload), until both captures land. See
//! docs/approach/protocol-parity.md, "Glaze-only endpoints".

use crate::drives::{Drive, DriveCache};
use crate::error::{Error, Result};
use crate::index::{CatalogDrive, ChunkRecord, FileState, Index, Stat};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use bzkit::crypto;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

/// Environment variable: minutes between catalog publications in daemon/watch mode (0 = every
/// pass).
pub const INTERVAL_ENV: &str = "BZCLIENT_CATALOG_INTERVAL_MIN";
/// Default minutes between catalog publications in daemon/watch mode.
pub const DEFAULT_INTERVAL_MIN: u64 = 15;

/// The catalog publication throttle: `BZCLIENT_CATALOG_INTERVAL_MIN` minutes (default 15).
#[must_use]
pub fn publish_interval() -> std::time::Duration {
    let minutes = std::env::var(INTERVAL_ENV)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_INTERVAL_MIN);
    std::time::Duration::from_secs(minutes.saturating_mul(60))
}

/// Hard cap on an inflated segment, against a hostile or corrupt blob.
const MAX_INFLATED: u64 = 4 << 30;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DriveInfo {
    pub id: String,
    pub label: String,
    pub root: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChunkEntry {
    pub fid: String,
    pub i: u32,
    pub off: u64,
    pub len: usize,
    pub sk: String,
    pub cs: String,
    pub fg: String,
    pub cvt: String,
    pub at: i64,
    /// The chunk header's 14-digit timestamp, which the server keys the chunk by (with the
    /// fileId). Absent in segments published before fileIds were shared across versions: those
    /// chunks are fetched by fileId alone.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ts: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileEntry {
    /// Relative to the drive root with `/` separators, or absolute when the indexed path isn't
    /// lexically under the root (macOS firmlinks: `/Users/…` lives on `/System/Volumes/Data`).
    pub p: String,
    pub size: u64,
    pub mtime_ns: i64,
    pub sha1: String,
    pub chunks: Vec<ChunkEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Segment {
    pub v: u32,
    pub drive: DriveInfo,
    pub next_file_id: u64,
    pub files: Vec<FileEntry>,
}

impl Segment {
    /// The blob name this segment is stored under.
    #[must_use]
    pub fn blob_name(&self) -> String {
        format!("catalog/{}", self.drive.id)
    }

    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// The drive summary the `meta` blob lists.
    #[must_use]
    pub fn summary(&self) -> CatalogDrive {
        CatalogDrive {
            id: self.drive.id.clone(),
            label: self.drive.label.clone(),
            root: self.drive.root.clone(),
            files: self.files.len() as u64,
            bytes: self.bytes(),
        }
    }

    /// The absolute path of `f` on this machine.
    #[must_use]
    pub fn path_of(&self, f: &FileEntry) -> PathBuf {
        let p = Path::new(&f.p);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            f.p.split('/')
                .fold(PathBuf::from(&self.drive.root), |acc, part| acc.join(part))
        }
    }
}

/// The drive of `path`, walking up to the nearest existing ancestor (the file may be gone).
pub(crate) fn drive_for(cache: &mut DriveCache, path: &Path) -> Result<Drive> {
    let mut cur = Some(path);
    while let Some(p) = cur {
        if let Ok(d) = cache.drive_of(p) {
            return Ok(d);
        }
        cur = p.parent();
    }
    Err(Error::Other(format!(
        "{}: no existing ancestor to find its drive",
        path.display()
    )))
}

fn relative(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/"),
        _ => path.to_string_lossy().into_owned(),
    }
}

/// Record the drive of every catalogued file that has none yet (rows uploaded before drives
/// were stored, or imported). One filesystem probe per volume, not per file.
///
/// # Errors
/// On a database error, or a path whose drive can't be determined.
pub fn assign_drives(index: &Index, cache: &mut DriveCache) -> Result<()> {
    for path in index.catalog_paths_without_drive()? {
        let drive = drive_for(cache, Path::new(&path))?;
        index.set_file_drive(&path, &drive.id)?;
    }
    Ok(())
}

/// Describe the drive `id` for a segment: probe a file known to live on it, else fall back to
/// what the index recorded about the volume. The probed drive must carry the same id.
///
/// # Errors
/// If the drive holds no files and isn't recorded.
pub fn drive_info(index: &Index, cache: &mut DriveCache, id: &str) -> Result<DriveInfo> {
    let probed = index
        .drive_sample_path(id)?
        .and_then(|p| drive_for(cache, Path::new(&p)).ok())
        .filter(|d| d.id == id);
    let drive = match probed {
        Some(d) => d,
        None => index
            .recorded_drive(id)?
            .ok_or_else(|| Error::Other(format!("drive {id}: unknown")))?,
    };
    Ok(DriveInfo {
        id: drive.id,
        label: drive.label,
        root: drive.root.to_string_lossy().into_owned(),
    })
}

/// Stream one drive's catalog entries, in path order, to `emit`: one set-based query, one entry
/// in memory at a time.
fn stream_drive(
    index: &Index,
    drive: &DriveInfo,
    mut emit: impl FnMut(FileEntry) -> Result<()>,
) -> Result<()> {
    let root = Path::new(&drive.root);
    let mut current: Option<(String, FileEntry, u64, bool)> = None;
    let mut finish = |cur: Option<(String, FileEntry, u64, bool)>| -> Result<()> {
        if let Some((_, mut entry, end, derive)) = cur {
            if derive {
                // The row's stat describes the changed local file. Keep the last completed
                // bytes, and let the next scan reconcile their stat after recovery.
                entry.size = end;
                entry.mtime_ns = 0;
            }
            emit(entry)?;
        }
        Ok(())
    };
    index.catalog_rows(&drive.id, |row| {
        if current.as_ref().map(|c| c.0.as_str()) != Some(row.path.as_str()) {
            finish(current.take())?;
            let uploaded = row.state == FileState::Uploaded;
            current = Some((
                row.path.clone(),
                FileEntry {
                    p: relative(root, Path::new(&row.path)),
                    size: if uploaded { row.stat.size } else { 0 },
                    mtime_ns: if uploaded { row.stat.mtime_ns } else { 0 },
                    sha1: hex::encode(row.sha1.unwrap_or_default()),
                    chunks: Vec::new(),
                },
                0,
                !uploaded,
            ));
        }
        let c = row.chunk;
        if let Some((_, entry, end, _)) = current.as_mut() {
            *end = (*end).max(c.offset.saturating_add(c.len as u64));
            entry.chunks.push(ChunkEntry {
                fid: format!("{:016x}", c.file_id),
                i: c.chunk_index,
                off: c.offset,
                len: c.len,
                sk: B64.encode(&c.sealed_key),
                cs: hex::encode(&c.content_sha1),
                fg: c.batch_fguid,
                cvt: c.cvt,
                at: c.uploaded_at,
                ts: c.stamp,
            });
        }
        Ok(())
    })?;
    finish(current.take())
}

/// Build one drive's segment in memory.
///
/// # Errors
/// On a database error.
pub fn build_drive(index: &Index, drive: &DriveInfo, next_file_id: u64) -> Result<Segment> {
    let mut files = Vec::new();
    stream_drive(index, drive, |f| {
        files.push(f);
        Ok(())
    })?;
    Ok(Segment {
        v: 1,
        drive: drive.clone(),
        next_file_id,
        files,
    })
}

/// Build one segment per drive from the index's uploaded files (a full rebuild).
///
/// # Errors
/// On a database error, or a path whose drive can't be determined.
pub fn build(index: &Index, cache: &mut DriveCache) -> Result<Vec<Segment>> {
    assign_drives(index, cache)?;
    let next_file_id = index.next_file_id()?.unwrap_or(0);
    let mut segments = Vec::new();
    for id in index.catalog_drive_ids()? {
        let info = drive_info(index, cache, &id)?;
        let seg = build_drive(index, &info, next_file_id)?;
        if !seg.files.is_empty() {
            segments.push(seg);
        }
    }
    Ok(segments)
}

/// Build and seal one drive's segment without holding it in memory: entries are serialized
/// straight into the deflate stream. The bytes open as the same [`Segment`] `build_drive` +
/// [`seal`] would produce. `None` when the drive has no catalogued files.
///
/// # Errors
/// On a database, encoding or crypto failure.
pub fn seal_drive(
    index: &Index,
    key: &[u8],
    hguid: &str,
    drive: &DriveInfo,
    next_file_id: u64,
) -> Result<Option<(Vec<u8>, CatalogDrive)>> {
    let enc = |e: serde_json::Error| Error::Other(format!("catalog: {e}"));
    let mut z = DeflateEncoder::new(Vec::new(), Compression::default());
    z.write_all(b"{\"v\":1,\"drive\":")?;
    serde_json::to_writer(&mut z, drive).map_err(enc)?;
    write!(z, ",\"next_file_id\":{next_file_id},\"files\":[")?;
    let (mut files, mut bytes) = (0_u64, 0_u64);
    let mut line = Vec::with_capacity(4096);
    stream_drive(index, drive, |f| {
        if files > 0 {
            z.write_all(b",")?;
        }
        // One write per entry: serde's many tiny writes are costly through the encoder.
        line.clear();
        serde_json::to_writer(&mut line, &f).map_err(enc)?;
        z.write_all(&line)?;
        files += 1;
        bytes += f.size;
        Ok(())
    })?;
    if files == 0 {
        return Ok(None);
    }
    z.write_all(b"]}")?;
    let (nonce, ct) = crypto::aead_seal(key, &z.finish()?, &aad(hguid, &drive.id))?;
    let mut out = Vec::with_capacity(12 + ct.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(Some((
        out,
        CatalogDrive {
            id: drive.id.clone(),
            label: drive.label.clone(),
            root: drive.root.clone(),
            files,
            bytes,
        },
    )))
}

fn aad(hguid: &str, drive_id: &str) -> Vec<u8> {
    format!("glaze/catalog/v1|{hguid}|{drive_id}").into_bytes()
}

/// Seal a segment: `nonce(12) ‖ AES-256-GCM(key, deflate(json))`.
///
/// # Errors
/// On an encoding or crypto failure.
pub fn seal(key: &[u8], hguid: &str, seg: &Segment) -> Result<Vec<u8>> {
    let mut z = DeflateEncoder::new(Vec::new(), Compression::default());
    serde_json::to_writer(&mut z, seg).map_err(|e| Error::Other(format!("catalog: {e}")))?;
    let (nonce, ct) = crypto::aead_seal(key, &z.finish()?, &aad(hguid, &seg.drive.id))?;
    let mut out = Vec::with_capacity(12 + ct.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// Open a sealed segment stored as `catalog/<drive_id>`.
///
/// # Errors
/// If the key is wrong, the blob was tampered with or renamed, or it doesn't parse.
pub fn open(key: &[u8], hguid: &str, drive_id: &str, blob: &[u8]) -> Result<Segment> {
    if blob.len() < 12 {
        return Err(Error::Other("catalog segment too short".into()));
    }
    let z = crypto::aead_open(key, &blob[..12], &blob[12..], &aad(hguid, drive_id))
        .map_err(|_| Error::Other(format!("catalog/{drive_id}: authentication failed")))?;
    let mut json = Vec::new();
    DeflateDecoder::new(&z[..])
        .take(MAX_INFLATED)
        .read_to_end(&mut json)?;
    let seg: Segment =
        serde_json::from_slice(&json).map_err(|e| Error::Other(format!("catalog: {e}")))?;
    if seg.v != 1 || seg.drive.id != drive_id {
        return Err(Error::Other(format!(
            "catalog/{drive_id}: unexpected contents"
        )));
    }
    Ok(seg)
}

/// Open a segment with the first of `keys` that authenticates: the current catalog key, then the
/// keys a rotation retired (a segment published before the rotation is still sealed under one).
///
/// # Errors
/// If no key opens it, or it doesn't parse (see [`open`]).
pub fn open_any(keys: &[Vec<u8>], hguid: &str, drive_id: &str, blob: &[u8]) -> Result<Segment> {
    let mut last = Error::Other(format!("catalog/{drive_id}: no catalog key"));
    for key in keys {
        match open(key, hguid, drive_id, blob) {
            Ok(seg) => return Ok(seg),
            Err(e) => last = e,
        }
    }
    Err(last)
}

impl Segment {
    /// The largest fileId any chunk of this segment carries.
    #[must_use]
    pub fn max_file_id(&self) -> Option<u64> {
        self.files
            .iter()
            .flat_map(|f| &f.chunks)
            .filter_map(|c| u64::from_str_radix(&c.fid, 16).ok())
            .max()
    }
}

/// Rebuild index rows from a segment. Returns the number of files imported. Rows get no drive:
/// the first publication from this machine assigns them to its own volumes.
///
/// A file whose path already has a different, more recent version in the index is skipped, so
/// importing a stale segment (an older copy of a path, from an abandoned drive) can never
/// replace newer data, in whatever order segments arrive. Skipped files aren't counted.
///
/// # Errors
/// On a malformed entry or a database error.
pub fn import(index: &Index, seg: &Segment) -> Result<usize> {
    let bad = |what: &str| Error::Other(format!("catalog/{}: bad {what}", seg.drive.id));
    let tx = index.begin()?;
    let mut imported = 0;
    for f in &seg.files {
        let path = seg.path_of(f).to_string_lossy().into_owned();
        let chunks = f
            .chunks
            .iter()
            .map(|c| {
                Ok(ChunkRecord {
                    file_id: u64::from_str_radix(&c.fid, 16).map_err(|_| bad("fileId"))?,
                    path: path.clone(),
                    chunk_index: c.i,
                    offset: c.off,
                    len: c.len,
                    sealed_key: B64.decode(&c.sk).map_err(|_| bad("sealed key"))?,
                    content_sha1: hex::decode(&c.cs).map_err(|_| bad("chunk sha1"))?,
                    batch_fguid: c.fg.clone(),
                    cvt: c.cvt.clone(),
                    uploaded_at: c.at,
                    stamp: c.ts.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let stat = Stat {
            size: f.size,
            mtime_ns: f.mtime_ns,
            inode: 0,
            ctime_ns: 0,
        };
        let sha1 = hex::decode(&f.sha1).map_err(|_| bad("file sha1"))?;
        if index.import_uploaded(&path, &stat, &sha1, &chunks)? {
            imported += 1;
        }
    }
    index.raise_next_file_id(seg.next_file_id)?;
    tx.commit()?;
    Ok(imported)
}

/// The plaintext `meta` blob: labels and counts only, never paths.
///
/// # Errors
/// On an encoding failure.
pub fn meta_json(name: &str, drives: &[CatalogDrive]) -> Result<Vec<u8>> {
    let drives: Vec<_> = drives
        .iter()
        .map(|d| {
            serde_json::json!({
                "id": d.id, "label": d.label, "root": d.root,
                "files": d.files, "bytes": d.bytes,
            })
        })
        .collect();
    serde_json::to_vec(&serde_json::json!({
        "v": 1, "name": name, "drives": drives, "updated": chrono::Utc::now().to_rfc3339(),
    }))
    .map_err(|e| Error::Other(format!("meta: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(fid: u64, path: &str, key: &[u8]) -> ChunkRecord {
        ChunkRecord {
            file_id: fid,
            path: path.into(),
            chunk_index: 0,
            offset: 0,
            len: 5,
            sealed_key: key.to_vec(),
            content_sha1: vec![7; 20],
            batch_fguid: "fg".into(),
            cvt: "cvt".into(),
            uploaded_at: 42,
            stamp: "20261208120000".into(),
        }
    }

    #[test]
    fn segments_round_trip_into_a_fresh_index() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a b.txt");
        std::fs::write(&file, b"hello").unwrap();
        let gone = dir.path().join("sub/deleted.txt"); // drive found via an ancestor
        let (fp, gp) = (
            file.to_string_lossy().into_owned(),
            gone.to_string_lossy().into_owned(),
        );

        let src = Index::open_in_memory().unwrap();
        let first = src.allocate_file_ids(10).unwrap();
        let st = Stat {
            size: 5,
            mtime_ns: 9,
            inode: 1,
            ctime_ns: 2,
        };
        src.mark_uploaded(&fp, &st, &[1; 20], b"k1").unwrap();
        src.record_chunk(&chunk(first, &fp, b"k1")).unwrap();
        src.mark_uploaded(&gp, &st, &[2; 20], b"k2").unwrap();
        src.record_chunk(&chunk(first + 1, &gp, b"k2")).unwrap();
        src.mark_pending("/nowhere/pending", &st).unwrap(); // not uploaded: not in the catalog

        let segs = build(&src, &mut DriveCache::default()).unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].files.len(), 2);
        assert_eq!(segs[0].next_file_id, first + 10);

        let key = crypto::random_bytes(32);
        let hguid = "0123456789abcdef01234567";
        let blob = seal(&key, hguid, &segs[0]).unwrap();
        let id = &segs[0].drive.id;
        assert!(open(&crypto::random_bytes(32), hguid, id, &blob).is_err());
        assert!(open(&key, "ffffffffffffffffffffffff", id, &blob).is_err());
        assert!(open(&key, hguid, "mnt-0000000000000000", &blob).is_err());
        let seg = open(&key, hguid, id, &blob).unwrap();
        assert_eq!(seg, segs[0]);

        let dst = Index::open_in_memory().unwrap();
        assert_eq!(import(&dst, &seg).unwrap(), 2);
        assert_eq!(
            dst.latest_version(&fp).unwrap(),
            src.latest_version(&fp).unwrap()
        );
        assert_eq!(
            dst.latest_version(&gp).unwrap(),
            src.latest_version(&gp).unwrap()
        );
        assert_eq!(dst.next_file_id().unwrap(), Some(first + 10));
        assert!(dst.allocate_file_ids(1).unwrap() >= first + 10);
        import(&dst, &seg).unwrap(); // idempotent

        let meta: serde_json::Value =
            serde_json::from_slice(&meta_json("work", &[segs[0].summary()]).unwrap()).unwrap();
        assert_eq!(meta["drives"][0]["files"], 2);
        // A later incomplete replacement must not erase the recoverable version.
        src.mark_pending(&fp, &Stat { size: 99, ..st }).unwrap();
        src.record_chunk(&chunk(first + 2, &fp, b"incomplete"))
            .unwrap();
        let pending = build(&src, &mut DriveCache::default()).unwrap();
        let file = pending[0]
            .files
            .iter()
            .find(|f| f.p.ends_with("a b.txt"))
            .unwrap();
        assert_eq!(file.size, 5);
        assert_eq!(file.sha1, hex::encode([1; 20]));
        assert_eq!(file.chunks[0].fid, format!("{first:016x}"));
        assert_eq!(file.chunks.len(), 1);
        assert!(
            !String::from_utf8(meta_json("work", &[segs[0].summary()]).unwrap())
                .unwrap()
                .contains("a b.txt")
        );
    }
}
