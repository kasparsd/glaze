//! The local backup index: an indexed SQLite database (WAL), replacing the stock client's flat
//! `bzfileids.dat`, which grows until it fails ("bzfileids.dat is too large").
//!
//! Per file it keeps the cheap dirty-check key (size, mtime, and on Unix inode + ctime), the
//! plaintext SHA-1 of the last uploaded version, and its state. Per uploaded chunk it keeps the
//! fileId, byte range, whole-chunk SHA-1, batch fguid/cvt, and the file version's identifier.
//! New versions, self-hosted and Backblaze, use an opaque random 16-byte tag as the identifier:
//! their AES key travels inside each chunk (the official envelope), so the index keeps none.
//! Self-hosted versions from before that use their RSA-OAEP(SHA-1)-sealed AES key (256 bytes),
//! which restore still reads. Whether a chunk's fileId is shared across versions
//! (Backblaze) or unique (self-hosted) is recorded per chunk, not read from the key's length.

use crate::error::{Error, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The dirty-check key. Comparing it is a single indexed lookup: no file content is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Stat {
    pub size: u64,
    pub mtime_ns: i64,
    /// Unix inode; 0 where unavailable (Windows).
    pub inode: u64,
    /// Unix status-change time; 0 where unavailable (Windows).
    pub ctime_ns: i64,
}

impl Stat {
    #[must_use]
    pub fn of(m: &std::fs::Metadata) -> Self {
        let mtime_ns = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX));
        #[cfg(unix)]
        let (inode, ctime_ns) = {
            use std::os::unix::fs::MetadataExt;
            (
                m.ino(),
                m.ctime()
                    .saturating_mul(1_000_000_000)
                    .saturating_add(m.ctime_nsec()),
            )
        };
        #[cfg(not(unix))]
        let (inode, ctime_ns) = (0, 0);
        Stat {
            size: m.len(),
            mtime_ns,
            inode,
            ctime_ns,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileState {
    Pending = 0,
    Uploaded = 1,
    Rejected = 2,
}

impl FileState {
    fn from_i64(v: i64) -> Self {
        match v {
            1 => FileState::Uploaded,
            2 => FileState::Rejected,
            _ => FileState::Pending,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FileRow {
    pub path: String,
    pub stat: Stat,
    pub sha1: Option<Vec<u8>>,
    pub state: FileState,
    pub reason: Option<String>,
    /// When a scan found the file gone from disk (Unix seconds). `None` while it is present.
    pub deleted_at: Option<i64>,
}

/// One completed, still-restorable version of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionInfo {
    /// The version's sealed-key identifier (see [`ChunkRecord::sealed_key`]).
    pub key: Vec<u8>,
    pub size: u64,
    /// Whole-file SHA-1 of the plaintext, verified on restore.
    pub sha1: Option<Vec<u8>>,
    /// When the version's last chunk was accepted (Unix seconds).
    pub uploaded_at: i64,
}

/// A file with at least one completed version, as `ls` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestorableFile {
    pub path: String,
    /// The indexed stat's size and mtime (the file as last seen, which may be newer than the
    /// backed-up version while it is `Pending`).
    pub size: u64,
    pub mtime_ns: i64,
    pub state: FileState,
    /// When a scan found the file gone from disk (Unix seconds); `None` while it is present.
    pub deleted_at: Option<i64>,
}

/// An earlier upload another file can point at ([`Index::find_dedup`]).
#[derive(Clone, Debug)]
pub struct DedupSource {
    /// The path the bytes were uploaded as.
    pub path: String,
    /// That version's tag.
    pub version_key: Vec<u8>,
    /// Its one chunk.
    pub chunk: ChunkRecord,
}

/// One uploaded chunk, enough to locate and decrypt it on restore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkRecord {
    pub file_id: u64,
    pub path: String,
    pub chunk_index: u32,
    pub offset: u64,
    pub len: usize,
    /// The version key: it names the version this chunk belongs to. A version written in the
    /// official envelope has a random [`NATIVE_VERSION_TAG_SIZE`]-byte tag, because its key
    /// travels inside each chunk. A version from before that has the RSA-OAEP(SHA-1)-sealed
    /// AES key (256 bytes), which only the legacy read path uses.
    pub sealed_key: Vec<u8>,
    pub content_sha1: Vec<u8>,
    pub batch_fguid: String,
    pub cvt: String,
    pub uploaded_at: i64,
    /// The chunk header's 14-digit `YYYYMMDDHHMMSS` timestamp. A self-hosted server stores a
    /// chunk under (fileId, timestamp), as an fguid does, because every version of a path reuses
    /// its fileIds. Empty for a chunk uploaded before that keying: the server holds those under
    /// the fileId alone.
    pub stamp: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub total: u64,
    pub pending: u64,
    pub uploaded: u64,
    pub rejected: u64,
    pub chunks: u64,
    /// Files deleted from disk whose uploaded versions the index keeps. They are counted in
    /// `total` and `uploaded` too; never in `pending` or `rejected`.
    pub deleted: u64,
}

/// One joined catalog row: a file's state plus one chunk of its catalogued version.
pub(crate) struct CatalogRow {
    pub path: String,
    pub stat: Stat,
    pub sha1: Option<Vec<u8>>,
    pub state: FileState,
    pub chunk: ChunkRecord,
}

/// Marker standing for every drive in the dirty set.
pub(crate) const ALL_DRIVES: &str = "*";

/// What a catalog publication has to write, fixed when it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CatalogPlan {
    /// The index revision the publication will record as published.
    pub revision: i64,
    /// Every drive is rebuilt (and the stored drive summaries are replaced).
    pub all: bool,
    pub drives: Vec<String>,
}

/// One drive's published segment, as the `meta` blob lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogDrive {
    pub id: String,
    pub label: String,
    pub root: String,
    pub files: u64,
    pub bytes: u64,
}

/// A publication is due when none ever happened or the last one is at least `min_secs` old.
#[must_use]
pub fn interval_elapsed(last: Option<i64>, min_secs: u64, now: i64) -> bool {
    match last {
        Some(t) if min_secs > 0 => {
            now.saturating_sub(t) >= i64::try_from(min_secs).unwrap_or(i64::MAX)
        }
        _ => true,
    }
}

pub struct Index {
    pub(crate) conn: Connection,
}

/// Versions written in the official envelope (both destinations) are named by a short opaque
/// random tag in the `version_key` BLOB. Their AES key travels inside each chunk, sealed to the
/// account key, so the index keeps no key for them.
///
/// Older self-hosted versions keep a 256-byte RSA-OAEP-sealed file key there (the legacy Glaze
/// payload, read-only now). Restore tells the two apart by this length. The length says nothing
/// about the destination: an index belongs to one destination, and the engine's callers choose
/// what to do with it (the encrypted catalog is self-hosted only).
pub(crate) const NATIVE_VERSION_TAG_SIZE: usize = 16;

// SQLite integers are i64; these are bit-preserving for the u64 values we store.
#[allow(clippy::cast_possible_wrap)]
const fn to_db(v: u64) -> i64 {
    v as i64
}
#[allow(clippy::cast_sign_loss)]
const fn from_db(v: i64) -> u64 {
    v as u64
}

/// A volume observed during a scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredDrive {
    pub drive: crate::drives::Drive,
    pub last_seen: i64,
}

/// How long a connection waits on another connection's lock before giving up.
const BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

impl Index {
    /// Open (creating if needed) the index at `path`. On Unix the file is made owner-only,
    /// since it holds sealed content keys and the file inventory.
    ///
    /// # Errors
    /// If the database cannot be opened or migrated.
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
        Self::init(conn)
    }

    /// An in-memory index (tests, dry runs).
    ///
    /// # Errors
    /// If SQLite cannot initialise.
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA temp_store=MEMORY;
             PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS files(
               path      TEXT PRIMARY KEY,
               size      INTEGER NOT NULL,
               mtime_ns  INTEGER NOT NULL,
               inode     INTEGER NOT NULL,
               ctime_ns  INTEGER NOT NULL,
               sha1      BLOB,
               version_key BLOB,
               state     INTEGER NOT NULL,
               reason    TEXT,
               updated_at INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS files_state ON files(state);
             CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS drives(
               id TEXT PRIMARY KEY, label TEXT NOT NULL, root TEXT NOT NULL,
               stable INTEGER NOT NULL, last_seen INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS unreadable(
               path       TEXT PRIMARY KEY,
               reason     TEXT NOT NULL,
               scanned_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS catalog_dirty(
               drive_id TEXT PRIMARY KEY,
               revision INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS catalog_drives(
               id TEXT PRIMARY KEY, label TEXT NOT NULL, root TEXT NOT NULL,
               files INTEGER NOT NULL, bytes INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS absent_roots(
               path TEXT PRIMARY KEY, since INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS file_versions(
               path TEXT NOT NULL, version_key BLOB NOT NULL, size INTEGER NOT NULL,
               sha1 BLOB, uploaded_at INTEGER NOT NULL,
               PRIMARY KEY(path, version_key)
             );
             CREATE INDEX IF NOT EXISTS file_versions_sha1 ON file_versions(sha1, size);
             CREATE TABLE IF NOT EXISTS file_ids(
               path    TEXT NOT NULL,
               part    INTEGER NOT NULL,
               file_id INTEGER NOT NULL UNIQUE,
               PRIMARY KEY(path, part)
             );
             -- The bz_done log (src/bzdone.rs): the index is its source of truth, the daily
             -- files are written from these rows. Append-only: rows are never updated or deleted.
             CREATE TABLE IF NOT EXISTS done_log(
               seq  INTEGER PRIMARY KEY AUTOINCREMENT,
               day  TEXT NOT NULL,
               line TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS done_log_day ON done_log(day, seq);
             CREATE TABLE IF NOT EXISTS done_parts(
               path TEXT NOT NULL, version_key BLOB NOT NULL, chunk_index INTEGER NOT NULL,
               line TEXT NOT NULL,
               PRIMARY KEY(path, version_key, chunk_index)
             );
             CREATE TABLE IF NOT EXISTS done_files(
               day TEXT PRIMARY KEY, bytes INTEGER NOT NULL, lines INTEGER NOT NULL,
               last_seq INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS done_published(
               day TEXT PRIMARY KEY, bytes INTEGER NOT NULL, sha1 TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS done_deleted(path TEXT PRIMARY KEY);
             CREATE TABLE IF NOT EXISTS done_meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);
             -- Chunk-level resume (src/resume.rs): a large file's unfinished version, the stat it
             -- was read at, and each accepted part's plaintext SHA-1. A row with abandoned_at set
             -- is a version that will never finish; its chunk rows stay (the server still holds
             -- them) for the retention work to find.
             CREATE TABLE IF NOT EXISTS partial_uploads(
               path TEXT NOT NULL, version_key BLOB NOT NULL,
               size INTEGER NOT NULL, mtime_ns INTEGER NOT NULL,
               inode INTEGER NOT NULL, ctime_ns INTEGER NOT NULL,
               started_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
               abandoned_at INTEGER,
               PRIMARY KEY(path, version_key)
             );
             CREATE TABLE IF NOT EXISTS partial_parts(
               path TEXT NOT NULL, version_key BLOB NOT NULL, chunk_index INTEGER NOT NULL,
               plain_sha1 BLOB NOT NULL,
               PRIMARY KEY(path, version_key, chunk_index)
             );",
        )?;
        Self::init_chunks(&conn)?;
        // The drive a completed file belongs to, so the catalog can be built per drive without
        // touching the filesystem. NULL until first uploaded or first catalogued (older indexes).
        let has_drive = conn
            .prepare("SELECT 1 FROM pragma_table_info('files') WHERE name = 'drive'")?
            .exists([])?;
        if !has_drive {
            conn.execute_batch("ALTER TABLE files ADD COLUMN drive TEXT")?;
        }
        conn.execute_batch("CREATE INDEX IF NOT EXISTS files_drive ON files(drive, path);")?;
        // When a scan found the file gone from disk. NULL = present. Existing rows start NULL:
        // nothing is guessed about files that may already be gone.
        let has_deleted = conn
            .prepare("SELECT 1 FROM pragma_table_info('files') WHERE name = 'deleted_at'")?
            .exists([])?;
        if !has_deleted {
            conn.execute_batch("ALTER TABLE files ADD COLUMN deleted_at INTEGER")?;
        }
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS files_deleted ON files(deleted_at)
               WHERE deleted_at IS NOT NULL;",
        )?;
        Ok(Index { conn })
    }

    /// Create or migrate the chunks table.
    ///
    /// A fileId names a file path, not one upload, on both destinations: every version of a path
    /// is uploaded under the same short fileId, and Backblaze builds version history and prunes
    /// old versions from that (docs/protocol/spec.md §1). So a fileId repeats across versions and
    /// a chunk row is unique per (fileId, version), where the version is named by `sealed_key`.
    /// A self-hosted server keys a stored chunk by the fileId plus the upload's timestamp, so the
    /// row also records the chunk header's timestamp (`stamp`) to fetch it back.
    ///
    /// Migration, from any earlier schema:
    /// * chunks keyed by fileId alone (before native fileIds were stable);
    /// * `UNIQUE(file_id, sealed_key)` plus a partial unique index on self-hosted fileIds;
    /// * the `shared_file_id` column that told those two apart.
    ///
    /// All of them are rebuilt into the current table with every row kept and `stamp` empty (the
    /// server holds those chunks under the fileId alone). The unique-fileId rule is dropped:
    /// nothing needs a fileId to be unique across versions any more.
    fn init_chunks(conn: &Connection) -> Result<()> {
        const COLUMNS: &str = "file_id, path, chunk_index, offset, len, sealed_key,
            content_sha1, batch_fguid, cvt, uploaded_at";
        let create = "CREATE TABLE chunks(
               file_id     INTEGER NOT NULL,
               path        TEXT NOT NULL,
               chunk_index INTEGER NOT NULL,
               offset      INTEGER NOT NULL,
               len         INTEGER NOT NULL,
               sealed_key  BLOB NOT NULL,
               content_sha1 BLOB NOT NULL,
               batch_fguid TEXT NOT NULL,
               cvt         TEXT NOT NULL,
               uploaded_at INTEGER NOT NULL,
               stamp       TEXT NOT NULL DEFAULT '',
               UNIQUE(file_id, sealed_key)
             );";
        let columns: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('chunks')")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        if columns.is_empty() {
            conn.execute_batch(create)?;
        } else if !columns.iter().any(|c| c == "stamp")
            || columns.iter().any(|c| c == "shared_file_id")
        {
            let tx = rusqlite::Transaction::new_unchecked(
                conn,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            tx.execute_batch(&format!(
                "DROP INDEX IF EXISTS chunks_path;
                 DROP INDEX IF EXISTS chunks_unique_file_id;
                 DROP INDEX IF EXISTS chunks_self_hosted_file_id;
                 ALTER TABLE chunks RENAME TO chunks_old;
                 {create}
                 INSERT INTO chunks({COLUMNS}) SELECT {COLUMNS} FROM chunks_old;
                 DROP TABLE chunks_old;"
            ))?;
            tx.commit()?;
        }
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS chunks_path ON chunks(path, uploaded_at);
             DROP INDEX IF EXISTS chunks_unique_file_id;
             DROP INDEX IF EXISTS chunks_self_hosted_file_id;",
        )?;
        Ok(())
    }

    /// Open an existing index without changing its schema or file permissions.
    pub fn open_read_only(path: &Path) -> Result<Self> {
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        Ok(Self { conn })
    }

    /// Open an index to read it and leave no trace: like [`Index::open_read_only`], but with
    /// SQLite's `immutable` flag when no write-ahead log is pending, so no `-shm` or `-wal` file
    /// is created next to the index (a plain read-only open of a WAL database creates them and
    /// leaves them behind). If a `-wal` file with content exists (a running or crashed writer),
    /// the committed rows live in it, so this falls back to a plain read-only open, which needs
    /// the shared-memory file. A writer that starts while this reader is open could be read
    /// inconsistently, so use it only for reports that can be re-run.
    ///
    /// # Errors
    /// If the file can't be opened as a SQLite database.
    pub fn open_for_report(path: &Path) -> Result<Self> {
        let mut wal = path.as_os_str().to_owned();
        wal.push("-wal");
        if std::fs::metadata(&wal).is_ok_and(|m| m.len() > 0) {
            return Self::open_read_only(path);
        }
        let abs = std::path::absolute(path)?;
        let text = abs.to_string_lossy().replace('\\', "/");
        let mut uri = String::from("file:");
        if !text.starts_with('/') {
            uri.push('/');
        }
        for b in text.bytes() {
            if b.is_ascii_alphanumeric() || b"/._~-".contains(&b) {
                uri.push(char::from(b));
            } else {
                uri.push_str(&format!("%{b:02X}"));
            }
        }
        uri.push_str("?immutable=1");
        let conn = Connection::open_with_flags(
            uri,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
        )?;
        Ok(Self { conn })
    }

    pub(crate) fn record_drive(&self, drive: &crate::drives::Drive, last_seen: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO drives(id, label, root, stable, last_seen) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET label=excluded.label, root=excluded.root,
                 stable=excluded.stable, last_seen=excluded.last_seen
             WHERE excluded.last_seen >= drives.last_seen",
            rusqlite::params![
                drive.id,
                drive.label,
                drive.root.to_string_lossy(),
                drive.stable,
                last_seen
            ],
        )?;
        Ok(())
    }

    /// Return known drives in mount-point order.
    pub fn drives(&self) -> Result<Vec<StoredDrive>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, label, root, stable, last_seen FROM drives ORDER BY root, id")?;
        let rows = stmt.query_map([], |row| {
            Ok(StoredDrive {
                drive: crate::drives::Drive {
                    id: row.get(0)?,
                    label: row.get(1)?,
                    root: std::path::PathBuf::from(row.get::<_, String>(2)?),
                    stable: row.get(3)?,
                },
                last_seen: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Persist a request to republish the whole catalog (every drive) on a subsequent pass.
    ///
    /// # Errors
    /// On a database error.
    pub fn request_catalog_publication(&self) -> Result<()> {
        self.mark_catalog_dirty(&[ALL_DRIVES])
    }

    /// Record that `drives` have completed versions the published catalog lacks. One revision
    /// bump covers the whole set. [`ALL_DRIVES`] means "every drive".
    ///
    /// # Errors
    /// On a database error.
    pub fn mark_catalog_dirty<S: AsRef<str>>(&self, drives: &[S]) -> Result<()> {
        // No transaction of its own: callers inside one (a batch commit) stay atomic, and
        // outside one a crash between statements leaves a revision with no drive marked, which
        // the next publication treats as "rebuild everything".
        self.conn.execute(
            "INSERT INTO meta(k, v) VALUES ('catalog_revision', 1)
             ON CONFLICT(k) DO UPDATE SET v = v + 1",
            [],
        )?;
        let revision = self.catalog_revision()?;
        for d in drives {
            self.conn.execute(
                "INSERT INTO catalog_dirty(drive_id, revision) VALUES (?1, ?2)
                 ON CONFLICT(drive_id) DO UPDATE SET revision = excluded.revision",
                params![d.as_ref(), revision],
            )?;
        }
        // Remember when the catalog first fell behind (health waits before calling it a problem).
        self.conn.execute(
            "INSERT INTO meta(k, v) VALUES ('catalog_pending_since', ?1)
             ON CONFLICT(k) DO NOTHING",
            [Self::now()],
        )?;
        Ok(())
    }

    pub(crate) fn catalog_revision(&self) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COALESCE((SELECT v FROM meta WHERE k='catalog_revision'), 0)",
            [],
            |row| row.get(0),
        )?)
    }

    /// Check for completed versions that still need to be published.
    ///
    /// # Errors
    /// On a database error.
    pub fn catalog_pending(&self) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(
                (SELECT v FROM meta WHERE k='catalog_revision') >
                COALESCE((SELECT v FROM meta WHERE k='catalog_published'), 0),
                0
            ) OR (
                NOT EXISTS (SELECT 1 FROM meta WHERE k='catalog_published')
                AND EXISTS (SELECT 1 FROM files WHERE sha1 IS NOT NULL AND version_key IS NOT NULL)
            )",
            [],
            |row| row.get(0),
        )?)
    }

    fn meta_value(&self, key: &str) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT v FROM meta WHERE k=?1", [key], |r| r.get(0))
            .optional()?)
    }

    /// Unix time the catalog was last published, if ever.
    ///
    /// # Errors
    /// On a database error.
    pub fn catalog_published_at(&self) -> Result<Option<i64>> {
        self.meta_value("catalog_published_at")
    }

    /// Unix time the catalog first fell behind, while it is pending. `None` when it isn't, or
    /// for a pending state older than this bookkeeping.
    ///
    /// # Errors
    /// On a database error.
    pub fn catalog_pending_since(&self) -> Result<Option<i64>> {
        self.meta_value("catalog_pending_since")
    }

    /// Start the pending-age clock at `now` if none is running (a pending state that predates
    /// the bookkeeping).
    ///
    /// # Errors
    /// On a database error (including a read-only index).
    pub fn note_catalog_pending_since(&self, now: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta(k, v) VALUES ('catalog_pending_since', ?1) ON CONFLICT(k) DO NOTHING",
            [now],
        )?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn conn_for_test(&self, sql: &str) {
        self.conn.execute(sql, []).unwrap();
    }

    /// Whether a publication is owed *and* due: pending, and either `min_interval_secs` is 0,
    /// nothing was ever published, or the last publication is at least that old.
    ///
    /// # Errors
    /// On a database error.
    pub fn catalog_due(&self, min_interval_secs: u64, now: i64) -> Result<bool> {
        if !self.catalog_pending()? {
            return Ok(false);
        }
        Ok(interval_elapsed(
            self.catalog_published_at()?,
            min_interval_secs,
            now,
        ))
    }

    pub(crate) fn set_file_drive(&self, path: &str, drive_id: &str) -> Result<()> {
        self.conn
            .prepare_cached("UPDATE files SET drive=?2 WHERE path=?1 AND drive IS NOT ?2")?
            .execute(params![path, drive_id])?;
        Ok(())
    }

    /// Catalogued files whose drive isn't recorded yet (uploaded before drives were stored).
    pub(crate) fn catalog_paths_without_drive(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare_cached(
            "SELECT path FROM files WHERE drive IS NULL AND sha1 IS NOT NULL
               AND version_key IS NOT NULL",
        )?;
        let rows = st.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Drives that hold catalogued files.
    pub(crate) fn catalog_drive_ids(&self) -> Result<Vec<String>> {
        let mut st = self.conn.prepare_cached(
            "SELECT DISTINCT drive FROM files WHERE drive IS NOT NULL AND sha1 IS NOT NULL
               AND version_key IS NOT NULL
             ORDER BY drive",
        )?;
        let rows = st.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn drive_sample_path(&self, drive_id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT path FROM files WHERE drive = ?1 LIMIT 1",
                [drive_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub(crate) fn recorded_drive(&self, id: &str) -> Result<Option<crate::drives::Drive>> {
        Ok(self
            .conn
            .query_row(
                "SELECT label, root, stable FROM drives WHERE id = ?1",
                [id],
                |row| {
                    Ok(crate::drives::Drive {
                        id: id.to_string(),
                        label: row.get(0)?,
                        root: std::path::PathBuf::from(row.get::<_, String>(1)?),
                        stable: row.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    /// What the next publication has to rebuild: every drive, or just the dirty ones.
    ///
    /// Everything is rebuilt when a full republish was requested, when no per-drive record of
    /// the published catalog exists (first publication, or an index from before drive tracking),
    /// or when the revision is ahead of the published one with no drive marked (old bookkeeping).
    ///
    /// # Errors
    /// On a database error.
    pub(crate) fn catalog_plan(&self) -> Result<CatalogPlan> {
        let revision = self.catalog_revision()?;
        let mut st = self
            .conn
            .prepare_cached("SELECT drive_id FROM catalog_dirty ORDER BY drive_id")?;
        let marked: Vec<String> = st
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let published: bool =
            self.conn
                .query_row("SELECT EXISTS (SELECT 1 FROM catalog_drives)", [], |r| {
                    r.get(0)
                })?;
        let all = marked.is_empty() || !published || marked.iter().any(|d| d == ALL_DRIVES);
        Ok(CatalogPlan {
            revision,
            all,
            drives: if all {
                self.catalog_drive_ids()?
            } else {
                marked
            },
        })
    }

    /// Per-drive summaries recorded by the last publications (labels, roots, counts).
    pub(crate) fn catalog_drive_summaries(&self) -> Result<Vec<CatalogDrive>> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, label, root, files, bytes FROM catalog_drives ORDER BY id",
        )?;
        let rows = st.query_map([], |r| {
            Ok(CatalogDrive {
                id: r.get(0)?,
                label: r.get(1)?,
                root: r.get(2)?,
                files: from_db(r.get(3)?),
                bytes: from_db(r.get(4)?),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Record a completed publication of `plan`: `rebuilt` are the drives just written (a drive
    /// in the plan but absent from `rebuilt` has no catalogued files). The published revision
    /// moves only here, after every write succeeded. Drives marked dirty after the plan's
    /// revision stay dirty.
    pub(crate) fn record_catalog_publication(
        &self,
        plan: &CatalogPlan,
        rebuilt: &[CatalogDrive],
    ) -> Result<()> {
        let tx = self.write_tx()?;
        if plan.all {
            tx.execute("DELETE FROM catalog_drives", [])?;
        } else {
            for d in &plan.drives {
                tx.execute("DELETE FROM catalog_drives WHERE id = ?1", [d])?;
            }
        }
        for d in rebuilt {
            tx.execute(
                "INSERT INTO catalog_drives(id, label, root, files, bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET label=excluded.label, root=excluded.root,
                   files=excluded.files, bytes=excluded.bytes",
                params![d.id, d.label, d.root, to_db(d.files), to_db(d.bytes)],
            )?;
        }
        tx.execute(
            "DELETE FROM catalog_dirty WHERE revision <= ?1",
            [plan.revision],
        )?;
        tx.execute(
            "INSERT INTO meta(k, v) VALUES ('catalog_published', ?1)
             ON CONFLICT(k) DO UPDATE SET v = MAX(v, excluded.v)",
            [plan.revision],
        )?;
        tx.execute(
            "INSERT INTO meta(k, v) VALUES ('catalog_published_at', ?1)
             ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            [Self::now()],
        )?;
        if self.catalog_revision()? <= plan.revision {
            tx.execute("DELETE FROM meta WHERE k='catalog_pending_since'", [])?;
        } else {
            // Changed again while publishing: the new debt starts now.
            tx.execute(
                "INSERT INTO meta(k, v) VALUES ('catalog_pending_since', ?1)
                 ON CONFLICT(k) DO UPDATE SET v = excluded.v",
                [Self::now()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Begin a transaction; statements issued through this `Index` until it is committed are part
    /// of it. Batch writes (a whole scan, a whole batch commit) this way.
    ///
    /// # Errors
    /// If a transaction is already open or SQLite fails.
    pub fn begin(&self) -> Result<rusqlite::Transaction<'_>> {
        self.write_tx()
    }

    /// Start a write transaction with `BEGIN IMMEDIATE`: the write lock is taken up front, so a
    /// read-then-write sequence never fails midway with a stale-snapshot `SQLITE_BUSY` that the
    /// busy timeout can't retry.
    fn write_tx(&self) -> Result<rusqlite::Transaction<'_>> {
        Ok(rusqlite::Transaction::new_unchecked(
            &self.conn,
            rusqlite::TransactionBehavior::Immediate,
        )?)
    }

    /// # Errors
    /// On a database error.
    pub fn get(&self, path: &str) -> Result<Option<FileRow>> {
        let mut st = self.conn.prepare_cached(
            "SELECT size, mtime_ns, inode, ctime_ns, sha1, state, reason, deleted_at FROM files WHERE path = ?1",
        )?;
        Ok(st
            .query_row(params![path], |r| {
                Ok(FileRow {
                    path: path.to_string(),
                    stat: Stat {
                        size: from_db(r.get(0)?),
                        mtime_ns: r.get(1)?,
                        inode: from_db(r.get(2)?),
                        ctime_ns: r.get(3)?,
                    },
                    sha1: r.get(4)?,
                    state: FileState::from_i64(r.get(5)?),
                    reason: r.get(6)?,
                    deleted_at: r.get(7)?,
                })
            })
            .optional()?)
    }

    /// True if `path` with `stat` needs work: unknown, not yet uploaded, or its stat changed.
    /// No file content is read — unchanged files short-circuit here and are never re-hashed.
    ///
    /// # Errors
    /// On a database error.
    pub fn is_dirty(&self, path: &str, stat: &Stat) -> Result<bool> {
        Ok(match self.get(path)? {
            None => true,
            Some(row) => row.state != FileState::Uploaded || row.stat != *stat,
        })
    }

    fn now() -> i64 {
        chrono::Utc::now().timestamp()
    }

    /// Record `path` as needing upload with its current stat (keeps the last uploaded SHA-1).
    /// A file found deleted before is present again, so its tombstone is cleared.
    ///
    /// # Errors
    /// On a database error.
    pub fn mark_pending(&self, path: &str, stat: &Stat) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO files(path, size, mtime_ns, inode, ctime_ns, sha1, state, reason, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL, 0, NULL, ?6)
                 ON CONFLICT(path) DO UPDATE SET size=?2, mtime_ns=?3, inode=?4, ctime_ns=?5,
                   state=0, reason=NULL, deleted_at=NULL, updated_at=?6",
            )?
            .execute(params![path, to_db(stat.size), stat.mtime_ns, to_db(stat.inode), stat.ctime_ns, Self::now()])?;
        Ok(())
    }

    /// The file was touched but its content is unchanged: refresh the stat, stay uploaded.
    ///
    /// # Errors
    /// On a database error.
    pub fn refresh_stat(&self, path: &str, stat: &Stat) -> Result<()> {
        self.conn
            .prepare_cached(
                "UPDATE files SET size=?2, mtime_ns=?3, inode=?4, ctime_ns=?5, updated_at=?6 WHERE path=?1",
            )?
            .execute(params![path, to_db(stat.size), stat.mtime_ns, to_db(stat.inode), stat.ctime_ns, Self::now()])?;
        Ok(())
    }

    /// The file's every chunk was accepted: it is uploaded as of `stat`, with plaintext `sha1`,
    /// as the version whose chunks carry `sealed_key`.
    ///
    /// # Errors
    /// On a database error.
    pub fn mark_uploaded(
        &self,
        path: &str,
        stat: &Stat,
        sha1: &[u8],
        sealed_key: &[u8],
    ) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO files(path, size, mtime_ns, inode, ctime_ns, sha1, version_key, state, reason, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, NULL, ?8)
                 ON CONFLICT(path) DO UPDATE SET size=?2, mtime_ns=?3, inode=?4, ctime_ns=?5,
                   sha1=?6, version_key=?7, state=1, reason=NULL, deleted_at=NULL, updated_at=?8",
            )?
            .execute(params![
                path,
                to_db(stat.size),
                stat.mtime_ns,
                to_db(stat.inode),
                stat.ctime_ns,
                sha1,
                sealed_key,
                Self::now()
            ])?;
        // Remember this version (its size and whole-file SHA-1) so earlier ones stay listable
        // and restorable after the file changes again.
        self.record_version(path, sealed_key, stat.size, sha1, Self::now())
    }

    /// Remember a completed version of `path`: `sealed_key` identifies it, `uploaded_at` is when
    /// its last chunk was accepted.
    pub(crate) fn record_version(
        &self,
        path: &str,
        sealed_key: &[u8],
        size: u64,
        sha1: &[u8],
        uploaded_at: i64,
    ) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO file_versions(path, version_key, size, sha1, uploaded_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(path, version_key) DO UPDATE SET size=excluded.size,
                   sha1=excluded.sha1, uploaded_at=excluded.uploaded_at",
            )?
            .execute(params![path, sealed_key, to_db(size), sha1, uploaded_at])?;
        Ok(())
    }

    /// The server refused the file (e.g. production's `interrupted` for unregistered content).
    ///
    /// # Errors
    /// On a database error.
    pub fn mark_rejected(&self, path: &str, reason: &str) -> Result<()> {
        self.conn
            .prepare_cached("UPDATE files SET state=2, reason=?2, updated_at=?3 WHERE path=?1")?
            .execute(params![path, reason, Self::now()])?;
        Ok(())
    }

    /// Files needing upload (pending, or previously rejected — retried each pass), smallest first.
    ///
    /// # Errors
    /// On a database error.
    pub fn pending(&self) -> Result<Vec<(String, Stat)>> {
        self.pending_with_query(
            "SELECT path, size, mtime_ns, inode, ctime_ns FROM files WHERE state != 1 AND deleted_at IS NULL ORDER BY size ASC, path ASC",
            [],
        )
    }

    /// Include legacy Backblaze submissions in the next native pass without changing stored state.
    pub(crate) fn pending_backblaze(&self) -> Result<Vec<(String, Stat)>> {
        self.pending_with_query(
            "SELECT path, size, mtime_ns, inode, ctime_ns FROM files
             WHERE (state != 1 OR COALESCE(LENGTH(version_key), 0) != ?1) AND deleted_at IS NULL
             ORDER BY size ASC, path ASC",
            [NATIVE_VERSION_TAG_SIZE],
        )
    }

    fn pending_with_query(
        &self,
        sql: &str,
        args: impl rusqlite::Params,
    ) -> Result<Vec<(String, Stat)>> {
        let mut st = self.conn.prepare_cached(sql)?;
        let rows = st.query_map(args, |r| {
            Ok((
                r.get::<_, String>(0)?,
                Stat {
                    size: from_db(r.get(1)?),
                    mtime_ns: r.get(2)?,
                    inode: from_db(r.get(3)?),
                    ctime_ns: r.get(4)?,
                },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Reserve `n` consecutive fileIds and return the first. Ids are persisted *before* use and
    /// never reused, even if the upload that needed them fails. The counter starts at
    /// `unix_ms * 1000` on first use, so a lost index cannot collide with earlier uploads.
    ///
    /// # Errors
    /// On a database error or counter overflow.
    pub fn allocate_file_ids(&self, n: u64) -> Result<u64> {
        let tx = self.write_tx()?;
        let first = reserve_file_ids(&tx, n)?;
        tx.commit()?;
        Ok(first)
    }

    /// Record that `path`'s id slot `part` is `file_id` (read back from an uploaded `bz_done`
    /// log), unless the slot or the id is already taken, and keep the counter above it.
    ///
    /// # Errors
    /// On a database error.
    pub fn claim_file_id(&self, path: &str, part: u64, file_id: u64) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO file_ids(path, part, file_id) VALUES (?1, ?2, ?3)",
            params![path, to_db(part), to_db(file_id)],
        )?;
        self.raise_next_file_id(file_id.saturating_add(1))
    }

    /// The lifetime ids of each `(path, slots)`: slot 0 is the path's fileId, the way the stock
    /// client's `bzfileids.dat` maps a path to one short fileId for life, and slots `1..slots`
    /// are the chunk-specific ids of a large file's parts (see
    /// `bzkit::pack::ChunkSpec::id_slot`). A path keeps its ids across versions, deletion and
    /// re-creation, on both destinations, so Backblaze can tie every upload of it into one
    /// version history and a self-hosted server keys each version by timestamp. A slot with no
    /// id yet draws a fresh one from the counter.
    ///
    /// An index with no mapping for a path (from before the mapping, a self-hosted index from
    /// before ids were shared, a recovered index) seeds slot 0 from the first chunk of the
    /// path's current version, so the path keeps the id it already uploaded under. Only slot 0:
    /// chunk positions of older 62 KB uploads aren't parts of a large file.
    ///
    /// Existing Backblaze indexes mapped chunk positions to slots 0, 1, 2, ... Those ids stay
    /// valid as the path's fileId and its first part ids, and nothing needs migrating.
    ///
    /// # Errors
    /// On a database error or counter overflow.
    pub fn path_file_ids(&self, files: &[(&str, u64)]) -> Result<Vec<Vec<u64>>> {
        let tx = self.write_tx()?;
        let mut known: Vec<HashMap<u64, u64>> = Vec::with_capacity(files.len());
        {
            let mut mapped =
                tx.prepare_cached("SELECT part, file_id FROM file_ids WHERE path = ?1")?;
            let mut uploaded = tx.prepare_cached(
                "SELECT c.file_id FROM chunks c JOIN files f ON f.path = c.path
                 WHERE c.path = ?1 AND c.sealed_key = f.version_key AND c.chunk_index = 0
                   AND NOT EXISTS (SELECT 1 FROM file_ids WHERE file_id = c.file_id)",
            )?;
            let mut insert = tx.prepare_cached(
                "INSERT OR IGNORE INTO file_ids(path, part, file_id) VALUES (?1, ?2, ?3)",
            )?;
            for &(path, slots) in files {
                let mut ids: HashMap<u64, u64> = mapped
                    .query_map([path], |r| Ok((from_db(r.get(0)?), from_db(r.get(1)?))))?
                    .collect::<rusqlite::Result<_>>()?;
                if slots > 0 && !ids.contains_key(&0) {
                    let seed: Option<i64> = uploaded.query_row([path], |r| r.get(0)).optional()?;
                    if let Some(id) = seed.map(from_db) {
                        if insert.execute(params![path, 0, to_db(id)])? == 1 {
                            ids.insert(0, id);
                        }
                    }
                }
                known.push(ids);
            }
            let missing: u64 = files
                .iter()
                .zip(&known)
                .map(|(&(_, slots), ids)| {
                    (0..slots).filter(|p| !ids.contains_key(p)).count() as u64
                })
                .sum();
            let mut next = reserve_file_ids(&tx, missing)?;
            for (&(path, slots), ids) in files.iter().zip(&mut known) {
                for slot in 0..slots {
                    if let std::collections::hash_map::Entry::Vacant(e) = ids.entry(slot) {
                        insert.execute(params![path, to_db(slot), to_db(next)])?;
                        e.insert(next);
                        next += 1;
                    }
                }
            }
        }
        tx.commit()?;
        Ok(files
            .iter()
            .zip(known)
            .map(|(&(_, slots), ids)| (0..slots).map(|p| ids[&p]).collect())
            .collect())
    }

    /// Read-only: the fileId [`Index::path_file_ids`] would give `path`'s slot 0 (the path's own
    /// fileId), without allocating or writing anything. `None` if the path has none yet. Follows
    /// the same seed rule: a path with no mapping uses the first chunk of its current version.
    ///
    /// # Errors
    /// On a database error.
    pub fn file_id_of(&self, path: &str) -> Result<Option<u64>> {
        let mapped: Option<i64> = self
            .conn
            .prepare_cached("SELECT file_id FROM file_ids WHERE path = ?1 AND part = 0")?
            .query_row([path], |r| r.get(0))
            .optional()?;
        if mapped.is_some() {
            return Ok(mapped.map(from_db));
        }
        let seed: Option<i64> = self
            .conn
            .prepare_cached(
                "SELECT c.file_id FROM chunks c JOIN files f ON f.path = c.path
                 WHERE c.path = ?1 AND c.sealed_key = f.version_key AND c.chunk_index = 0
                   AND NOT EXISTS (SELECT 1 FROM file_ids WHERE file_id = c.file_id)",
            )?
            .query_row([path], |r| r.get(0))
            .optional()?;
        Ok(seed.map(from_db))
    }

    /// Read-only: the path `file_id` was given to (any slot), or failing that the path whose
    /// current version's first chunk carries it. `None` if Glaze never used the id.
    ///
    /// # Errors
    /// On a database error.
    pub fn path_of_file_id(&self, file_id: u64) -> Result<Option<String>> {
        let id = to_db(file_id);
        let mapped: Option<String> = self
            .conn
            .prepare_cached("SELECT path FROM file_ids WHERE file_id = ?1")?
            .query_row([id], |r| r.get(0))
            .optional()?;
        if mapped.is_some() {
            return Ok(mapped);
        }
        Ok(self
            .conn
            .prepare_cached(
                "SELECT c.path FROM chunks c JOIN files f ON f.path = c.path
                 WHERE c.file_id = ?1 AND c.sealed_key = f.version_key AND c.chunk_index = 0",
            )?
            .query_row([id], |r| r.get(0))
            .optional()?)
    }

    /// The timestamp (`YYYYMMDDHHMMSS`, UTC) for the next upload pass. It is the current time,
    /// raised to one second past the previous pass's stamp when needed. A self-hosted server
    /// keys a chunk by fileId and timestamp, and every version of a path reuses its fileId, so
    /// two passes must never share a stamp, even within one second or across a clock step
    /// backwards.
    ///
    /// # Errors
    /// On a database error.
    pub fn next_upload_stamp(&self, now: i64) -> Result<String> {
        let tx = self.write_tx()?;
        let last: Option<i64> = tx
            .query_row("SELECT v FROM meta WHERE k='last_upload_stamp'", [], |r| {
                r.get(0)
            })
            .optional()?;
        let at = last.map_or(now, |l| now.max(l + 1));
        tx.execute(
            "INSERT INTO meta(k, v) VALUES ('last_upload_stamp', ?1)
             ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            [at],
        )?;
        tx.commit()?;
        Ok(chrono::DateTime::from_timestamp(at, 0)
            .ok_or_else(|| Error::Other("upload stamp out of range".into()))?
            .format("%Y%m%d%H%M%S")
            .to_string())
    }

    /// Note that a batch went out stamped `stamp` (`YYYYMMDDHHMMSS`): later passes start past it,
    /// so a batch stamped ahead of the clock (a burst of small batches, one stamp per second)
    /// is never matched by the next pass's first stamp. Never lowers the mark.
    ///
    /// # Errors
    /// On a database error, or when `stamp` is not a time.
    pub fn note_upload_stamp(&self, stamp: &str) -> Result<()> {
        let at = chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%d%H%M%S")
            .map_err(|_| Error::Other("upload stamp is not a time".into()))?
            .and_utc()
            .timestamp();
        self.conn.execute(
            "INSERT INTO meta(k, v) VALUES ('last_upload_stamp', ?1)
             ON CONFLICT(k) DO UPDATE SET v = MAX(v, excluded.v)",
            [at],
        )?;
        Ok(())
    }

    /// Record an accepted chunk.
    ///
    /// # Errors
    /// On a database error (e.g. a chunk already recorded for this fileId and version).
    pub fn record_chunk(&self, c: &ChunkRecord) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO chunks(file_id, path, chunk_index, offset, len, sealed_key, content_sha1,
                   batch_fguid, cvt, uploaded_at, stamp)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?
            .execute(params![
                to_db(c.file_id),
                c.path,
                c.chunk_index,
                to_db(c.offset),
                to_db(c.len as u64),
                c.sealed_key,
                c.content_sha1,
                c.batch_fguid,
                c.cvt,
                c.uploaded_at,
                c.stamp
            ])?;
        Ok(())
    }

    /// The chunks of the last *completed* upload of `path`, in reassembly order. A version is
    /// identified by its sealed key (each upload draws a fresh file key); a later upload that
    /// failed part-way never replaces it.
    ///
    /// # Errors
    /// On a database error.
    pub fn latest_version(&self, path: &str) -> Result<Vec<ChunkRecord>> {
        self.version_chunks(path)
    }

    /// An earlier upload of exactly these bytes that a new file can point at instead of
    /// uploading (the official client's `=` line, CONFIRMED in the capture): a completed
    /// version, in the official envelope, of one chunk, with this whole-file SHA-1 and size.
    /// The path's own version is preferred (a changed modification time only), then the most
    /// recent. Versions from the older Glaze payload and versions without a recorded fguid
    /// never qualify.
    ///
    /// # Errors
    /// On a database error.
    pub fn find_dedup(&self, sha1: &[u8], size: u64, path: &str) -> Result<Option<DedupSource>> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT v.path, c.file_id, c.chunk_index, c.offset, c.len, c.sealed_key,
                        c.content_sha1, c.batch_fguid, c.cvt, c.uploaded_at, c.stamp
                 FROM file_versions v JOIN chunks c ON c.path = v.path AND c.sealed_key = v.version_key
                 WHERE v.sha1 = ?1 AND v.size = ?2 AND LENGTH(v.version_key) = ?4
                   AND c.chunk_index = 0 AND c.batch_fguid != '' AND LENGTH(c.stamp) = 14
                   AND (SELECT COUNT(*) FROM chunks x
                         WHERE x.path = v.path AND x.sealed_key = v.version_key) = 1
                 ORDER BY (v.path = ?3) DESC, v.uploaded_at DESC, v.rowid DESC LIMIT 1",
            )?
            .query_row(params![sha1, to_db(size), path, NATIVE_VERSION_TAG_SIZE], |r| {
                let source: String = r.get(0)?;
                let chunk = ChunkRecord {
                    file_id: from_db(r.get(1)?),
                    path: source.clone(),
                    chunk_index: r.get(2)?,
                    offset: from_db(r.get(3)?),
                    len: usize::try_from(from_db(r.get(4)?)).unwrap_or(usize::MAX),
                    sealed_key: r.get(5)?,
                    content_sha1: r.get(6)?,
                    batch_fguid: r.get(7)?,
                    cvt: r.get(8)?,
                    uploaded_at: r.get(9)?,
                    stamp: r.get(10)?,
                };
                Ok(DedupSource {
                    path: source,
                    version_key: chunk.sealed_key.clone(),
                    chunk,
                })
            })
            .optional()?)
    }

    /// The database file, for a second read-only handle on another thread. `None` for an
    /// in-memory index.
    #[must_use]
    pub fn db_path(&self) -> Option<PathBuf> {
        self.conn
            .path()
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
    }

    /// One query for a drive's whole catalog: every file with a completed (or, while a newer
    /// upload is incomplete, the last completed) version joined to that version's chunks, by
    /// path then chunk order. Rows stream to `each` without being collected.
    pub(crate) fn catalog_rows(
        &self,
        drive_id: &str,
        mut each: impl FnMut(CatalogRow) -> Result<()>,
    ) -> Result<()> {
        let mut st = self.conn.prepare_cached(
            "SELECT f.path, f.size, f.mtime_ns, f.sha1, f.state,
                    c.file_id, c.chunk_index, c.offset, c.len, c.sealed_key, c.content_sha1,
                    c.batch_fguid, c.cvt, c.uploaded_at, c.stamp
             FROM files f JOIN chunks c ON c.path = f.path AND c.sealed_key = f.version_key
             WHERE f.drive = ?1 AND f.sha1 IS NOT NULL
             ORDER BY f.path, c.chunk_index",
        )?;
        let mut rows = st.query(params![drive_id])?;
        while let Some(r) = rows.next()? {
            let path: String = r.get(0)?;
            each(CatalogRow {
                stat: Stat {
                    size: from_db(r.get(1)?),
                    mtime_ns: r.get(2)?,
                    inode: 0,
                    ctime_ns: 0,
                },
                sha1: r.get(3)?,
                state: FileState::from_i64(r.get(4)?),
                chunk: ChunkRecord {
                    file_id: from_db(r.get(5)?),
                    path: String::new(),
                    chunk_index: r.get(6)?,
                    offset: from_db(r.get(7)?),
                    len: usize::try_from(from_db(r.get(8)?)).unwrap_or(usize::MAX),
                    sealed_key: r.get(9)?,
                    content_sha1: r.get(10)?,
                    batch_fguid: r.get(11)?,
                    cvt: r.get(12)?,
                    uploaded_at: r.get(13)?,
                    stamp: r.get(14)?,
                },
                path,
            })?;
        }
        Ok(())
    }

    fn version_chunks(&self, path: &str) -> Result<Vec<ChunkRecord>> {
        let mut st = self.conn.prepare_cached(
            "SELECT file_id, chunk_index, offset, len, sealed_key, content_sha1, batch_fguid, cvt, uploaded_at, stamp
             FROM chunks WHERE path = ?1 AND sealed_key = (
               SELECT version_key FROM files WHERE path = ?1 AND state = 1)
             ORDER BY chunk_index",
        )?;
        let rows = st.query_map(params![path], |r| {
            Ok(ChunkRecord {
                file_id: from_db(r.get(0)?),
                path: path.to_string(),
                chunk_index: r.get(1)?,
                offset: from_db(r.get(2)?),
                len: usize::try_from(from_db(r.get(3)?)).unwrap_or(usize::MAX),
                sealed_key: r.get(4)?,
                content_sha1: r.get(5)?,
                batch_fguid: r.get(6)?,
                cvt: r.get(7)?,
                uploaded_at: r.get(8)?,
                stamp: r.get(9)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// # Errors
    /// On a database error.
    pub fn counts(&self) -> Result<Counts> {
        self.counts_with_query(
            "SELECT COUNT(*), COALESCE(SUM(state=0 AND deleted_at IS NULL),0), COALESCE(SUM(state=1),0),
                    COALESCE(SUM(state=2 AND deleted_at IS NULL),0), COALESCE(SUM(deleted_at IS NOT NULL),0)
             FROM files",
            [],
        )
    }

    /// Count legacy accepted files as pending in a native Backblaze profile.
    pub fn counts_backblaze(&self) -> Result<Counts> {
        self.counts_with_query(
            "WITH effective_states AS (
                SELECT CASE WHEN state = 1 AND COALESCE(LENGTH(version_key), 0) != ?1
                            THEN 0 ELSE state END AS state, deleted_at FROM files
             )
             SELECT COUNT(*), COALESCE(SUM(state=0 AND deleted_at IS NULL),0), COALESCE(SUM(state=1),0),
                    COALESCE(SUM(state=2 AND deleted_at IS NULL),0), COALESCE(SUM(deleted_at IS NOT NULL),0)
             FROM effective_states",
            [NATIVE_VERSION_TAG_SIZE],
        )
    }

    fn counts_with_query(&self, sql: &str, args: impl rusqlite::Params) -> Result<Counts> {
        let (total, pending, uploaded, rejected, deleted) =
            self.conn.query_row(sql, args, |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })?;
        let chunks: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM chunks", [], |r| r.get(0))?;
        Ok(Counts {
            total: from_db(total),
            pending: from_db(pending),
            uploaded: from_db(uploaded),
            rejected: from_db(rejected),
            chunks: from_db(chunks),
            deleted: from_db(deleted),
        })
    }

    /// Every uploaded file (path, stat, plaintext SHA-1), by path — the catalog's input.
    ///
    /// # Errors
    /// On a database error.
    pub fn uploaded(&self) -> Result<Vec<FileRow>> {
        self.completed_files()
    }

    fn completed_files(&self) -> Result<Vec<FileRow>> {
        let mut st = self.conn.prepare_cached(
            "SELECT path, size, mtime_ns, inode, ctime_ns, sha1, state, deleted_at FROM files
             WHERE state = 1 ORDER BY path",
        )?;
        let rows = st.query_map([], |r| {
            Ok(FileRow {
                path: r.get(0)?,
                stat: Stat {
                    size: from_db(r.get(1)?),
                    mtime_ns: r.get(2)?,
                    inode: from_db(r.get(3)?),
                    ctime_ns: r.get(4)?,
                },
                sha1: r.get(5)?,
                state: FileState::from_i64(r.get(6)?),
                reason: None,
                deleted_at: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The next fileId [`Index::allocate_file_ids`] would hand out, if any was ever allocated.
    ///
    /// # Errors
    /// On a database error.
    pub fn next_file_id(&self) -> Result<Option<u64>> {
        Ok(self
            .conn
            .query_row("SELECT v FROM meta WHERE k='next_file_id'", [], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
            .map(from_db))
    }

    /// Raise the fileId counter to at least `min` (never lowers it), so a recovered backup never
    /// reuses an id the server already holds.
    ///
    /// # Errors
    /// On a database error.
    pub fn raise_next_file_id(&self, min: u64) -> Result<()> {
        if self.next_file_id()?.is_some_and(|cur| cur >= min) {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO meta(k, v) VALUES ('next_file_id', ?1) ON CONFLICT(k) DO UPDATE SET v=?1",
            params![to_db(min)],
        )?;
        Ok(())
    }

    /// Import a file as uploaded at the version its `chunks` carry (recovery, takeover). Chunks
    /// already present (same fileId and version) are kept.
    ///
    /// A stale import never replaces a newer version: when the path already has a completed
    /// version with a different key whose newest chunk is at least as recent as the incoming
    /// one, the import is skipped and `false` is returned. The same version re-imports
    /// idempotently.
    ///
    /// # Errors
    /// If `chunks` is empty or mixes versions, or on a database error.
    pub fn import_uploaded(
        &self,
        path: &str,
        stat: &Stat,
        sha1: &[u8],
        chunks: &[ChunkRecord],
    ) -> Result<bool> {
        let key = &chunks
            .first()
            .ok_or_else(|| Error::Other(format!("{path}: no chunks to import")))?
            .sealed_key;
        if chunks
            .iter()
            .any(|c| &c.sealed_key != key || c.path != path)
        {
            return Err(Error::Other(format!("{path}: chunks of mixed versions")));
        }
        let incoming_at = chunks.iter().map(|c| c.uploaded_at).max().unwrap_or(0);
        let existing: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT version_key FROM files WHERE path = ?1 AND sha1 IS NOT NULL",
                [path],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        if let Some(cur) = existing.filter(|cur| cur != key) {
            let cur_at: Option<i64> = self.conn.query_row(
                "SELECT MAX(uploaded_at) FROM chunks WHERE path = ?1 AND sealed_key = ?2",
                params![path, cur],
                |r| r.get(0),
            )?;
            if cur_at.is_some_and(|at| at >= incoming_at) {
                return Ok(false);
            }
        }
        self.mark_uploaded(path, stat, sha1, key)?;
        self.record_version(path, key, stat.size, sha1, incoming_at)?;
        for c in chunks {
            self.conn
                .prepare_cached(
                    "INSERT OR IGNORE INTO chunks(file_id, path, chunk_index, offset, len, sealed_key,
                       content_sha1, batch_fguid, cvt, uploaded_at, stamp)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                )?
                .execute(params![
                    to_db(c.file_id),
                    c.path,
                    c.chunk_index,
                    to_db(c.offset),
                    to_db(c.len as u64),
                    c.sealed_key,
                    c.content_sha1,
                    c.batch_fguid,
                    c.cvt,
                    c.uploaded_at,
                    c.stamp
                ])?;
        }
        Ok(true)
    }

    /// Record `path` as already uploaded by the official client (`inherit`): the file counts as
    /// backed up as of `stat`, with the plaintext `sha1` its log line carries (none for a large
    /// file: the official log has no whole-file hash for one). `tag` is a native-length version
    /// key, so the file is not treated as a legacy submission. No chunk is recorded: Glaze does
    /// not hold the official chunks' keys or locations, so the version is not restorable through
    /// this index (restore from Backblaze's own tools).
    ///
    /// # Errors
    /// On a database error.
    pub(crate) fn import_inherited(
        &self,
        path: &str,
        stat: &Stat,
        sha1: Option<&[u8]>,
        tag: &[u8],
    ) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO files(path, size, mtime_ns, inode, ctime_ns, sha1, version_key, state, reason, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, NULL, ?8)
                 ON CONFLICT(path) DO UPDATE SET size=?2, mtime_ns=?3, inode=?4, ctime_ns=?5,
                   sha1=?6, version_key=?7, state=1, reason=NULL, deleted_at=NULL, updated_at=?8",
            )?
            .execute(params![
                path,
                to_db(stat.size),
                stat.mtime_ns,
                to_db(stat.inode),
                stat.ctime_ns,
                sha1,
                tag,
                Self::now()
            ])?;
        Ok(())
    }

    /// The largest fileId of any recorded chunk, if there are any.
    ///
    /// # Errors
    /// On a database error.
    pub fn max_chunk_file_id(&self) -> Result<Option<u64>> {
        Ok(self
            .conn
            .query_row("SELECT MAX(file_id) FROM chunks", [], |r| {
                r.get::<_, Option<i64>>(0)
            })?
            .map(from_db))
    }

    /// Record when a scan pass last finished with nothing left to upload.
    ///
    /// # Errors
    /// On a database error.
    pub fn record_complete_pass(&self, now: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta(k, v) VALUES ('last_complete_pass_at', ?1)
             ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            [now],
        )?;
        Ok(())
    }

    /// Unix time a pass last finished with nothing left to upload, if one ever did.
    ///
    /// # Errors
    /// On a database error.
    pub fn last_complete_pass_at(&self) -> Result<Option<i64>> {
        self.meta_value("last_complete_pass_at")
    }

    /// Record the configured sources that are absent right now (their first-missing time is
    /// kept while they stay absent) and forget the ones that are `present` again.
    ///
    /// # Errors
    /// On a database error.
    pub fn note_absent_roots(&self, absent: &[String], present: &[String], now: i64) -> Result<()> {
        let tx = self.write_tx()?;
        for p in absent {
            tx.execute(
                "INSERT INTO absent_roots(path, since) VALUES (?1, ?2) ON CONFLICT(path) DO NOTHING",
                params![p, now],
            )?;
        }
        for p in present {
            tx.execute("DELETE FROM absent_roots WHERE path = ?1", [p])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// When each recorded absent root was first found missing, as `(path, since)`.
    ///
    /// # Errors
    /// On a database error (an index from before this table reads as empty).
    pub fn absent_roots(&self) -> Result<Vec<(String, i64)>> {
        let Ok(mut st) = self
            .conn
            .prepare_cached("SELECT path, since FROM absent_roots ORDER BY path")
        else {
            return Ok(Vec::new());
        };
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The completed versions of `path` that are still restorable, newest first: those whose
    /// chunks are in the index. The file's current version is always listed.
    ///
    /// # Errors
    /// On a database error.
    pub fn versions(&self, path: &str) -> Result<Vec<VersionInfo>> {
        let mut st = self.conn.prepare_cached(
            "SELECT v.version_key, v.size, v.sha1, v.uploaded_at,
                    (SELECT MAX(c.uploaded_at) FROM chunks c
                      WHERE c.path = v.path AND c.sealed_key = v.version_key)
             FROM file_versions v
             WHERE v.path = ?1
               AND EXISTS (SELECT 1 FROM chunks c WHERE c.path = v.path AND c.sealed_key = v.version_key)
             ORDER BY v.uploaded_at DESC, v.rowid DESC",
        )?;
        let rows = st.query_map([path], |r| {
            let recorded: i64 = r.get(3)?;
            Ok(VersionInfo {
                key: r.get(0)?,
                size: from_db(r.get(1)?),
                sha1: r.get(2)?,
                uploaded_at: r.get::<_, Option<i64>>(4)?.unwrap_or(recorded),
            })
        })?;
        let mut out: Vec<VersionInfo> = rows.collect::<rusqlite::Result<_>>()?;
        // The current version of an index from before versions were recorded: derive it from
        // the file row and its chunks.
        let current: Option<(Vec<u8>, Option<Vec<u8>>)> = self
            .conn
            .query_row(
                "SELECT version_key, sha1 FROM files WHERE path = ?1 AND sha1 IS NOT NULL
                   AND version_key IS NOT NULL",
                [path],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((key, sha1)) = current.filter(|(k, _)| !out.iter().any(|v| &v.key == k)) {
            let (size, at): (Option<i64>, Option<i64>) = self.conn.query_row(
                "SELECT MAX(offset + len), MAX(uploaded_at) FROM chunks
                 WHERE path = ?1 AND sealed_key = ?2",
                params![path, key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if let Some(at) = at {
                out.insert(
                    0,
                    VersionInfo {
                        key,
                        size: size.map_or(0, from_db),
                        sha1,
                        uploaded_at: at,
                    },
                );
            }
        }
        Ok(out)
    }

    /// The chunks of one specific completed version of `path`, in reassembly order.
    ///
    /// # Errors
    /// On a database error.
    pub fn chunks_of_version(&self, path: &str, key: &[u8]) -> Result<Vec<ChunkRecord>> {
        let mut st = self.conn.prepare_cached(
            "SELECT file_id, chunk_index, offset, len, sealed_key, content_sha1, batch_fguid, cvt, uploaded_at, stamp
             FROM chunks WHERE path = ?1 AND sealed_key = ?2 ORDER BY chunk_index",
        )?;
        let rows = st.query_map(params![path, key], |r| {
            Ok(ChunkRecord {
                file_id: from_db(r.get(0)?),
                path: path.to_string(),
                chunk_index: r.get(1)?,
                offset: from_db(r.get(2)?),
                len: usize::try_from(from_db(r.get(3)?)).unwrap_or(usize::MAX),
                sealed_key: r.get(4)?,
                content_sha1: r.get(5)?,
                batch_fguid: r.get(6)?,
                cvt: r.get(7)?,
                uploaded_at: r.get(8)?,
                stamp: r.get(9)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every file with a completed version, by path, optionally only those at or under `under`
    /// (a file or directory path). Files deleted locally stay: the index keeps their versions.
    ///
    /// # Errors
    /// On a database error.
    pub fn restorable_files(&self, under: Option<&str>) -> Result<Vec<RestorableFile>> {
        let like = under.map(|u| {
            let u = u.trim_end_matches('/');
            let escaped = u
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            (u.to_string(), format!("{escaped}/%"))
        });
        let mut st = self.conn.prepare_cached(
            "SELECT path, size, mtime_ns, state, deleted_at FROM files
             WHERE sha1 IS NOT NULL AND version_key IS NOT NULL
               AND (?1 IS NULL OR path = ?1 OR path LIKE ?2 ESCAPE '\\')
             ORDER BY path",
        )?;
        let (exact, pattern) = like.map_or((None, None), |(a, b)| (Some(a), Some(b)));
        let rows = st.query_map(params![exact, pattern], |r| {
            Ok(RestorableFile {
                path: r.get(0)?,
                size: from_db(r.get(1)?),
                mtime_ns: r.get(2)?,
                state: FileState::from_i64(r.get(3)?),
                deleted_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Whether `path` has a completed version in this index.
    ///
    /// # Errors
    /// On a database error.
    pub fn has_restorable(&self, path: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM files WHERE path = ?1 AND sha1 IS NOT NULL
                              AND version_key IS NOT NULL)",
            [path],
            |r| r.get(0),
        )?)
    }

    /// Up to `limit` rejected files with their reasons (for `status`).
    ///
    /// # Errors
    /// On a database error.
    pub fn rejected(&self, limit: usize) -> Result<Vec<(String, String)>> {
        let mut st = self.conn.prepare_cached(
            "SELECT path, COALESCE(reason,'') FROM files WHERE state=2 AND deleted_at IS NULL
                 ORDER BY updated_at DESC LIMIT ?1",
        )?;
        let rows = st.query_map(params![to_db(limit as u64)], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Unix timestamp (seconds) of the most recent chunk that belongs to a **completed** file
    /// version, if any. A single acknowledged chunk of an incomplete multi-chunk upload must
    /// not count as a finished backup (`files.state = 1` + matching `version_key` guard).
    ///
    /// # Errors
    /// On a database error.
    pub fn last_backup_at(&self) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT MAX(c.uploaded_at) FROM chunks c
                 JOIN files f ON f.path = c.path
                 WHERE f.state = 1 AND f.version_key = c.sealed_key AND c.uploaded_at > 0",
                [],
                |r| r.get::<_, Option<i64>>(0),
            )?
            .filter(|&ts| ts > 0))
    }

    /// Replace the stored list of unreadable/skipped paths from a full scan.
    ///
    /// # Errors
    /// On a database error.
    pub fn replace_unreadable(&self, entries: &[(String, String)]) -> Result<()> {
        let now = Self::now();
        self.conn.execute("DELETE FROM unreadable", [])?;
        let mut st = self.conn.prepare_cached(
            "INSERT OR REPLACE INTO unreadable(path, reason, scanned_at) VALUES (?1, ?2, ?3)",
        )?;
        for (path, reason) in entries {
            st.execute(params![path, reason, now])?;
        }
        Ok(())
    }

    /// Record or update a single unreadable path (e.g. from an incremental path scan).
    ///
    /// # Errors
    /// On a database error.
    pub fn mark_unreadable(&self, path: &str, reason: &str) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT OR REPLACE INTO unreadable(path, reason, scanned_at) VALUES (?1, ?2, ?3)",
            )?
            .execute(params![path, reason, Self::now()])?;
        Ok(())
    }

    /// Clear a previously unreadable path once it is readable again.
    ///
    /// # Errors
    /// On a database error.
    pub fn clear_unreadable(&self, path: &str) -> Result<()> {
        self.conn
            .prepare_cached("DELETE FROM unreadable WHERE path = ?1")?
            .execute(params![path])?;
        Ok(())
    }

    /// Total count and up to `limit` sample `(path, reason)` entries from the unreadable table.
    ///
    /// # Errors
    /// On a database error.
    pub fn unreadable(&self, limit: usize) -> Result<(u64, Vec<(String, String)>)> {
        let total: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM unreadable", [], |r| r.get(0))?;
        let mut st = self
            .conn
            .prepare_cached("SELECT path, reason FROM unreadable ORDER BY path ASC LIMIT ?1")?;
        let rows = st.query_map(params![to_db(limit as u64)], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok((from_db(total), rows.collect::<rusqlite::Result<_>>()?))
    }
}

impl Index {
    /// Whether `path`, or a directory above it, is recorded as unreadable. Unreadable is not
    /// deleted: such a path is never tombstoned.
    ///
    /// # Errors
    /// On a database error.
    pub fn is_unreadable_under(&self, path: &Path) -> Result<bool> {
        let mut st = self
            .conn
            .prepare_cached("SELECT 1 FROM unreadable WHERE path = ?1")?;
        for a in path.ancestors() {
            if let Some(a) = a.to_str() {
                if st.exists([a])? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// The files at `root` or under it (a file or a directory path) that are not tombstoned and
    /// that `candidate` accepts, as `(path, has a completed version)`. `candidate` sees every
    /// such row, so it filters without the caller holding all of them.
    ///
    /// # Errors
    /// On a database error.
    pub fn live_files_under(
        &self,
        root: &str,
        mut candidate: impl FnMut(&str) -> bool,
    ) -> Result<Vec<(String, bool)>> {
        let sep = std::path::MAIN_SEPARATOR;
        let trimmed = root.trim_end_matches(sep);
        let lo = format!("{trimmed}{sep}");
        // The character after the separator: everything under `root/` sorts below it.
        let hi = format!("{trimmed}{}", char::from(sep as u8 + 1));
        let mut st = self.conn.prepare_cached(
            "SELECT path, sha1 IS NOT NULL AND version_key IS NOT NULL FROM files
             WHERE deleted_at IS NULL AND (path = ?1 OR (path >= ?2 AND path < ?3))",
        )?;
        let mut rows = st.query(params![root, lo, hi])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let path: String = r.get(0)?;
            if candidate(&path) {
                out.push((path, r.get(1)?));
            }
        }
        Ok(out)
    }

    /// Record that `path` is gone from disk, at `now` (Unix seconds). Call it only after the
    /// safety rules passed (see `scan`), inside the caller's transaction.
    ///
    /// - A file with a completed version stays, tombstoned (`deleted_at`), so its versions stay
    ///   listed and restorable. Its `bz_done` `-` line is written later, once per deletion, by
    ///   `log_due_deletions`; restore never depends on it.
    /// - A file with none (it never finished uploading, or was refused) just leaves the index:
    ///   no version means nothing to say in the log.
    ///
    /// Returns whether the file had a completed version.
    ///
    /// # Errors
    /// On a database error.
    pub fn tombstone(&self, path: &str, now: i64) -> Result<bool> {
        let has_version: Option<bool> = self
            .conn
            .query_row(
                "SELECT sha1 IS NOT NULL AND version_key IS NOT NULL FROM files
                 WHERE path = ?1 AND deleted_at IS NULL",
                [path],
                |r| r.get(0),
            )
            .optional()?;
        match has_version {
            None => Ok(false),
            Some(false) => {
                self.conn
                    .execute("DELETE FROM files WHERE path = ?1", [path])?;
                self.conn
                    .execute("DELETE FROM done_parts WHERE path = ?1", [path])?;
                self.abandon_partial(path, now)?;
                Ok(false)
            }
            Some(true) => {
                self.conn.execute(
                    "UPDATE files SET deleted_at = ?2, updated_at = ?2 WHERE path = ?1",
                    params![path, now],
                )?;
                // An unfinished newer version of a deleted file is never finished.
                self.abandon_partial(path, now)?;
                // No `-` line yet: the official client writes none in the pass after a
                // deletion (see `log_due_deletions`).
                Ok(true)
            }
        }
    }
}

/// Advance the fileId counter by `n` inside the caller's transaction and return the first id.
/// The counter starts at `unix_ms * 1000` on first use.
fn reserve_file_ids(conn: &Connection, n: u64) -> Result<u64> {
    let seed = u64::try_from(chrono::Utc::now().timestamp_millis())
        .unwrap_or(0)
        .saturating_mul(1000);
    let cur: u64 = conn
        .query_row("SELECT v FROM meta WHERE k='next_file_id'", [], |r| {
            r.get::<_, i64>(0)
        })
        .optional()?
        .map_or(seed, from_db);
    let next = cur
        .checked_add(n)
        .ok_or_else(|| Error::Other("fileId counter overflow".into()))?;
    conn.execute(
        "INSERT INTO meta(k, v) VALUES ('next_file_id', ?1) ON CONFLICT(k) DO UPDATE SET v=?1",
        params![to_db(next)],
    )?;
    Ok(cur)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn an_index_from_before_drive_tracking_is_migrated_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.sqlite");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE files(path TEXT PRIMARY KEY, size INTEGER NOT NULL,
                   mtime_ns INTEGER NOT NULL, inode INTEGER NOT NULL, ctime_ns INTEGER NOT NULL,
                   sha1 BLOB, version_key BLOB, state INTEGER NOT NULL, reason TEXT,
                   updated_at INTEGER NOT NULL);
                 CREATE TABLE meta(k TEXT PRIMARY KEY, v INTEGER NOT NULL);
                 INSERT INTO files VALUES('/a', 1, 1, 1, 1, x'01', x'6b6579', 1, NULL, 1);
                 INSERT INTO meta VALUES('catalog_revision', 3), ('catalog_published', 2);",
            )
            .unwrap();
        }
        let ix = Index::open(&path).unwrap();
        // Pending from the old bookkeeping, with no drive marked: everything is rebuilt.
        assert!(ix.catalog_pending().unwrap());
        let plan = ix.catalog_plan().unwrap();
        assert!(plan.all && plan.revision == 3);
        assert_eq!(ix.catalog_paths_without_drive().unwrap(), ["/a"]);
        assert!(ix.catalog_pending_since().unwrap().is_none());
        Index::open(&path).unwrap(); // reopening is a no-op
    }

    #[test]
    fn an_index_from_before_deletion_tracking_is_migrated_with_nothing_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.sqlite");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE files(path TEXT PRIMARY KEY, size INTEGER NOT NULL,
                   mtime_ns INTEGER NOT NULL, inode INTEGER NOT NULL, ctime_ns INTEGER NOT NULL,
                   sha1 BLOB, version_key BLOB, state INTEGER NOT NULL, reason TEXT,
                   updated_at INTEGER NOT NULL, drive TEXT);
                 INSERT INTO files VALUES('/gone', 1, 1, 1, 1, x'01', x'6b6579', 1, NULL, 1, NULL),
                   ('/p', 1, 1, 1, 1, NULL, NULL, 0, NULL, 1, NULL);",
            )
            .unwrap();
        }
        let ix = Index::open(&path).unwrap();
        // Rows that may already be gone are not guessed at: all start present.
        assert_eq!(ix.get("/gone").unwrap().unwrap().deleted_at, None);
        let c = ix.counts().unwrap();
        assert_eq!((c.total, c.uploaded, c.pending, c.deleted), (2, 1, 1, 0));
        assert_eq!(ix.pending().unwrap().len(), 1);
        assert_eq!(ix.restorable_files(None).unwrap()[0].deleted_at, None);
        ix.mark_pending("/gone", &Stat::default()).unwrap();
        drop(ix);
        Index::open(&path).unwrap(); // reopening is a no-op
    }

    fn st(size: u64, mtime: i64) -> Stat {
        Stat {
            size,
            mtime_ns: mtime,
            inode: 7,
            ctime_ns: 9,
        }
    }

    #[test]
    fn dirty_gate_lifecycle() {
        let ix = Index::open_in_memory().unwrap();
        assert!(
            ix.is_dirty("/a", &st(1, 1)).unwrap(),
            "unknown file is dirty"
        );
        ix.mark_pending("/a", &st(1, 1)).unwrap();
        assert!(ix.is_dirty("/a", &st(1, 1)).unwrap(), "pending is dirty");
        ix.mark_uploaded("/a", &st(1, 1), &[0xaa; 20], b"k")
            .unwrap();
        assert!(
            !ix.is_dirty("/a", &st(1, 1)).unwrap(),
            "uploaded + same stat is clean"
        );
        assert!(
            ix.is_dirty("/a", &st(1, 2)).unwrap(),
            "mtime change is dirty"
        );
        assert!(
            ix.is_dirty(
                "/a",
                &Stat {
                    inode: 8,
                    ..st(1, 1)
                }
            )
            .unwrap(),
            "inode change is dirty"
        );
        ix.refresh_stat("/a", &st(1, 2)).unwrap();
        assert!(!ix.is_dirty("/a", &st(1, 2)).unwrap());
        assert_eq!(
            ix.get("/a").unwrap().unwrap().sha1.as_deref(),
            Some(&[0xaa; 20][..])
        );

        ix.mark_pending("/b", &st(2, 2)).unwrap();
        ix.mark_rejected("/b", "interrupted").unwrap();
        assert_eq!(ix.pending().unwrap().len(), 1, "rejected files are retried");
        let c = ix.counts().unwrap();
        assert_eq!((c.total, c.pending, c.uploaded, c.rejected), (2, 0, 1, 1));
        assert_eq!(
            ix.rejected(10).unwrap(),
            vec![("/b".to_string(), "interrupted".to_string())]
        );
    }

    #[test]
    fn native_pending_and_counts_treat_only_unaccepted_versions_as_incomplete() {
        let ix = Index::open_in_memory().unwrap();
        let stat = st(1, 1);
        for (path, key) in [
            ("/legacy", &[0xaa; 256][..]),
            ("/missing", &[0xbb; 16][..]),
            ("/native", &[0xcc; NATIVE_VERSION_TAG_SIZE][..]),
            ("/rejected", &[0xdd; NATIVE_VERSION_TAG_SIZE][..]),
        ] {
            ix.mark_uploaded(path, &stat, &[0; 20], key).unwrap();
        }
        ix.conn
            .execute(
                "UPDATE files SET version_key = NULL WHERE path = '/missing'",
                [],
            )
            .unwrap();
        ix.mark_pending("/pending", &stat).unwrap();
        ix.mark_rejected("/rejected", "interrupted").unwrap();

        assert_eq!(
            ix.pending_backblaze().unwrap(),
            ["/legacy", "/missing", "/pending", "/rejected"].map(|p| (p.to_string(), stat)),
        );
        assert_eq!(
            ix.counts_backblaze().unwrap(),
            Counts {
                total: 5,
                pending: 3,
                uploaded: 1,
                rejected: 1,
                chunks: 0,
                deleted: 0
            },
        );
        assert_eq!(
            ix.pending().unwrap(),
            ["/pending", "/rejected"].map(|p| (p.to_string(), stat)),
        );
        assert_eq!(
            ix.counts().unwrap(),
            Counts {
                total: 5,
                pending: 1,
                uploaded: 3,
                rejected: 1,
                chunks: 0,
                deleted: 0
            },
        );
    }

    #[test]
    fn file_ids_are_reserved_monotonically() {
        let ix = Index::open_in_memory().unwrap();
        let a = ix.allocate_file_ids(5).unwrap();
        let b = ix.allocate_file_ids(3).unwrap();
        assert_eq!(b, a + 5);
        assert_eq!(ix.allocate_file_ids(1).unwrap(), b + 3);
        assert!(a > 1_000_000_000_000_000, "seeded from unix ms * 1000");
    }

    #[test]
    fn latest_version_is_the_last_completed_upload() {
        let ix = Index::open_in_memory().unwrap();
        let mk = |id, idx, key: u8| ChunkRecord {
            file_id: id,
            path: "/f".into(),
            chunk_index: idx,
            offset: u64::from(idx) * 10,
            len: 10,
            sealed_key: vec![key; 4],
            content_sha1: vec![0; 20],
            batch_fguid: "g".into(),
            cvt: "c".into(),
            uploaded_at: 0,
            stamp: String::new(),
        };
        for c in [
            mk(1, 0, 1),
            mk(2, 1, 1),
            mk(10, 0, 2),
            mk(11, 1, 2),
            mk(12, 2, 2),
            mk(20, 0, 3),
        ] {
            ix.record_chunk(&c).unwrap();
        }
        assert!(
            ix.latest_version("/f").unwrap().is_empty(),
            "nothing completed yet"
        );
        ix.mark_uploaded("/f", &st(30, 1), &[1; 20], &[2; 4])
            .unwrap();
        // version 3 (fileId 20) was a partial upload that never completed: ignored.
        let v = ix.latest_version("/f").unwrap();
        assert_eq!(
            v.iter().map(|c| c.file_id).collect::<Vec<_>>(),
            vec![10, 11, 12]
        );
        // A fileId repeats across versions, but not within one.
        ix.record_chunk(&mk(10, 0, 3)).unwrap();
        assert!(ix.record_chunk(&mk(10, 0, 2)).is_err());
    }

    fn native_chunk(file_id: u64, path: &str, idx: u32, tag: u8, at: i64) -> ChunkRecord {
        ChunkRecord {
            file_id,
            path: path.into(),
            chunk_index: idx,
            offset: u64::from(idx) * 10,
            len: 10,
            sealed_key: vec![tag; NATIVE_VERSION_TAG_SIZE],
            content_sha1: vec![0; 20],
            batch_fguid: "g".into(),
            cvt: "c".into(),
            uploaded_at: at,
            stamp: format!("{:014}", 20_261_208_120_000_u64 + at.unsigned_abs()),
        }
    }

    #[test]
    fn path_file_ids_stay_with_their_path() {
        let ix = Index::open_in_memory().unwrap();
        let first = ix.path_file_ids(&[("/a", 2), ("/b", 1)]).unwrap();
        assert_eq!(first[0].len(), 2);
        assert_ne!(first[0][0], first[0][1]);
        assert!(!first[0].contains(&first[1][0]));
        // The next version of /a, now a large file with more parts, keeps its ids and adds more.
        let again = ix.path_file_ids(&[("/c", 1), ("/a", 3)]).unwrap();
        assert_eq!(again[1][..2], first[0][..]);
        let all: HashSet<u64> = first.iter().chain(&again).flatten().copied().collect();
        assert_eq!(
            all.len(),
            5,
            "/a×3, /b, /c: ids never shared between paths or slots"
        );
        // Ids handed out here are never reused by the counter.
        assert!(ix.allocate_file_ids(1).unwrap() > *all.iter().max().unwrap());
        // A path that shrinks back to a whole file still has its fileId in slot 0.
        assert_eq!(ix.path_file_ids(&[("/a", 1)]).unwrap()[0][0], first[0][0]);
    }

    #[test]
    fn path_file_ids_carry_over_from_the_current_version() {
        let ix = Index::open_in_memory().unwrap();
        for c in [
            native_chunk(5, "/old", 0, 1, 1),
            native_chunk(6, "/old", 1, 1, 1),
            native_chunk(7, "/old", 0, 2, 2),
        ] {
            ix.record_chunk(&c).unwrap();
        }
        // Version 2 (fileId 7) never completed: the path keeps the id of the completed one.
        ix.mark_uploaded("/old", &st(20, 1), &[1; 20], &[1; NATIVE_VERSION_TAG_SIZE])
            .unwrap();
        let ids = ix.path_file_ids(&[("/old", 3)]).unwrap();
        assert_eq!(
            ids[0][0], 5,
            "slot 0 is the id the path already uploaded under"
        );
        assert!(
            ids[0][1] > 7 && ids[0][2] > 7,
            "chunk positions of old 62 KB uploads aren't parts"
        );
        // A self-hosted legacy version (256-byte sealed key, fresh ids) carries over too.
        let mut hosted = native_chunk(30, "/hosted", 0, 1, 1);
        hosted.sealed_key = vec![1; 256];
        ix.record_chunk(&hosted).unwrap();
        ix.mark_uploaded("/hosted", &st(10, 1), &[1; 20], &[1; 256])
            .unwrap();
        assert_eq!(ix.path_file_ids(&[("/hosted", 1)]).unwrap()[0][0], 30);
    }

    #[test]
    fn versions_share_a_file_id_and_stay_unique_per_version() {
        let ix = Index::open_in_memory().unwrap();
        let id = ix.path_file_ids(&[("/n", 1)]).unwrap()[0][0];
        ix.record_chunk(&native_chunk(id, "/n", 0, 1, 1)).unwrap();
        ix.record_chunk(&native_chunk(id, "/n", 0, 2, 2)).unwrap();
        assert!(ix.record_chunk(&native_chunk(id, "/n", 0, 2, 3)).is_err());
        // The same holds for a self-hosted version with a legacy 256-byte key.
        let mut hosted = native_chunk(id, "/n", 0, 1, 1);
        hosted.sealed_key = vec![1; 256];
        ix.record_chunk(&hosted).unwrap();
        hosted.sealed_key = vec![2; 256];
        ix.record_chunk(&hosted).unwrap();
        assert!(ix.record_chunk(&hosted).is_err());
    }

    #[test]
    fn the_catalog_covers_every_uploaded_file_whatever_its_ids() {
        // Catalog membership no longer reads fileIds: callers publish a catalog only for a
        // self-hosted destination, and an index belongs to one destination.
        let ix = Index::open_in_memory().unwrap();
        let id = ix.path_file_ids(&[("/s", 1)]).unwrap()[0][0];
        ix.record_chunk(&native_chunk(id, "/s", 0, 1, 1)).unwrap();
        ix.mark_uploaded("/s", &st(10, 1), &[1; 20], &[1; NATIVE_VERSION_TAG_SIZE])
            .unwrap();
        assert!(ix.catalog_pending().unwrap());
        assert_eq!(ix.catalog_paths_without_drive().unwrap(), ["/s"]);
    }

    #[test]
    fn upload_stamps_rise_even_within_a_second_or_after_a_clock_step() {
        let ix = Index::open_in_memory().unwrap();
        // 2026-12-08 12:00:00 UTC
        let t = 1_796_731_200;
        assert_eq!(ix.next_upload_stamp(t).unwrap(), "20261208120000");
        assert_eq!(ix.next_upload_stamp(t).unwrap(), "20261208120001");
        assert_eq!(ix.next_upload_stamp(t - 3600).unwrap(), "20261208120002");
        assert_eq!(ix.next_upload_stamp(t + 60).unwrap(), "20261208120100");
    }

    fn chunk_columns(ix: &Index) -> Vec<String> {
        ix.conn
            .prepare("SELECT name FROM pragma_table_info('chunks')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn assert_current_chunk_schema(ix: &Index) {
        let cols = chunk_columns(ix);
        assert!(cols.iter().any(|c| c == "stamp"));
        assert!(!cols.iter().any(|c| c == "shared_file_id"));
        let indexes: Vec<String> = ix
            .conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'chunks'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(
            !indexes
                .iter()
                .any(|i| i == "chunks_unique_file_id" || i == "chunks_self_hosted_file_id"),
            "{indexes:?}"
        );
    }

    #[test]
    fn an_index_with_the_length_keyed_unique_index_is_migrated_in_place() {
        // The schema before `shared_file_id`: chunks unique per (fileId, key), plus a partial
        // unique index on fileId for rows whose key is not a 16-byte tag.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.sqlite");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE chunks(file_id INTEGER NOT NULL, path TEXT NOT NULL,
                   chunk_index INTEGER NOT NULL, offset INTEGER NOT NULL, len INTEGER NOT NULL,
                   sealed_key BLOB NOT NULL, content_sha1 BLOB NOT NULL,
                   batch_fguid TEXT NOT NULL, cvt TEXT NOT NULL, uploaded_at INTEGER NOT NULL,
                   UNIQUE(file_id, sealed_key));
                 CREATE INDEX chunks_path ON chunks(path, uploaded_at);
                 CREATE UNIQUE INDEX chunks_self_hosted_file_id ON chunks(file_id)
                   WHERE length(sealed_key) != 16;",
            )
            .unwrap();
            let legacy = vec![0xaa_u8; 256];
            let tag = vec![0xbb_u8; 16];
            for (id, key) in [(10, &legacy), (20, &tag), (20, &vec![0xcc_u8; 16])] {
                conn.execute(
                    "INSERT INTO chunks VALUES(?1, '/p', 0, 0, 10, ?2, x'00', 'g', 'c', 1)",
                    params![id, key],
                )
                .unwrap();
            }
        }
        let ix = Index::open(&path).unwrap();
        assert_eq!(ix.counts().unwrap().chunks, 3);
        assert_current_chunk_schema(&ix);
        let stamps: Vec<String> = ix
            .conn
            .prepare("SELECT stamp FROM chunks")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            stamps,
            ["", "", ""],
            "old chunks are stored under the fileId alone"
        );
        // Every fileId may repeat across versions now, legacy or not; one version still can't.
        ix.record_chunk(&native_chunk(10, "/p", 0, 1, 2)).unwrap();
        ix.record_chunk(&native_chunk(20, "/p", 0, 3, 2)).unwrap();
        assert!(ix.record_chunk(&native_chunk(20, "/p", 0, 3, 3)).is_err());
        drop(ix);
        // Opening again changes nothing.
        assert_eq!(Index::open(&path).unwrap().counts().unwrap().chunks, 5);
    }

    #[test]
    fn an_index_with_the_shared_file_id_column_is_migrated_in_place() {
        // The schema before fileIds were shared on both destinations.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.sqlite");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE chunks(file_id INTEGER NOT NULL, path TEXT NOT NULL,
                   chunk_index INTEGER NOT NULL, offset INTEGER NOT NULL, len INTEGER NOT NULL,
                   sealed_key BLOB NOT NULL, content_sha1 BLOB NOT NULL,
                   batch_fguid TEXT NOT NULL, cvt TEXT NOT NULL, uploaded_at INTEGER NOT NULL,
                   shared_file_id INTEGER NOT NULL DEFAULT 0, UNIQUE(file_id, sealed_key));
                 CREATE INDEX chunks_path ON chunks(path, uploaded_at);
                 CREATE UNIQUE INDEX chunks_unique_file_id ON chunks(file_id)
                   WHERE shared_file_id = 0;
                 CREATE TABLE file_ids(path TEXT NOT NULL, part INTEGER NOT NULL,
                   file_id INTEGER NOT NULL UNIQUE, PRIMARY KEY(path, part));
                 INSERT INTO file_ids VALUES('/bb', 0, 40), ('/bb', 1, 41);
                 INSERT INTO chunks VALUES(40, '/bb', 0, 0, 10, x'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
                   x'00', 'g', 'c', 1, 1);
                 INSERT INTO chunks VALUES(41, '/bb', 1, 10, 10, x'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
                   x'00', 'g', 'c', 1, 1);
                 INSERT INTO chunks VALUES(50, '/sh', 0, 0, 10, x'cccccccccccccccccccccccccccccccc',
                   x'00', 'g', 'c', 1, 0);",
            )
            .unwrap();
        }
        let ix = Index::open(&path).unwrap();
        assert_current_chunk_schema(&ix);
        assert_eq!(ix.counts().unwrap().chunks, 3);
        // The Backblaze path map is untouched: its ids stay the path's fileId and first part id.
        assert_eq!(ix.path_file_ids(&[("/bb", 2)]).unwrap()[0], [40, 41]);
        // A self-hosted fileId may now repeat in a new version.
        ix.record_chunk(&native_chunk(50, "/sh", 0, 9, 2)).unwrap();
        drop(ix);
        assert_eq!(Index::open(&path).unwrap().counts().unwrap().chunks, 4);
    }

    #[test]
    fn chunks_keyed_by_file_id_alone_are_migrated_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.sqlite");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE chunks(file_id INTEGER PRIMARY KEY, path TEXT NOT NULL,
                   chunk_index INTEGER NOT NULL, offset INTEGER NOT NULL, len INTEGER NOT NULL,
                   sealed_key BLOB NOT NULL, content_sha1 BLOB NOT NULL,
                   batch_fguid TEXT NOT NULL, cvt TEXT NOT NULL, uploaded_at INTEGER NOT NULL);
                 CREATE INDEX chunks_path ON chunks(path, uploaded_at);
                 INSERT INTO chunks VALUES(4, '/n', 0, 0, 10, x'01010101010101010101010101010101',
                   x'00', 'g', 'c', 1);",
            )
            .unwrap();
        }
        let ix = Index::open(&path).unwrap();
        assert_eq!(ix.counts().unwrap().chunks, 1);
        assert_current_chunk_schema(&ix);
        ix.record_chunk(&native_chunk(4, "/n", 0, 2, 2)).unwrap();
        drop(ix);
        assert_eq!(Index::open(&path).unwrap().counts().unwrap().chunks, 2);
    }

    #[cfg(unix)]
    #[test]
    fn index_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("index.sqlite");
        drop(Index::open(&p).unwrap());
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn absent_roots_keep_their_first_missing_time_until_they_return() {
        let ix = Index::open_in_memory().unwrap();
        let (a, b) = ("/Volumes/A".to_string(), "/Volumes/B".to_string());
        ix.note_absent_roots(&[a.clone(), b.clone()], &[], 100)
            .unwrap();
        // Still gone later: the clock keeps its start.
        ix.note_absent_roots(std::slice::from_ref(&a), &[], 500)
            .unwrap();
        assert_eq!(
            ix.absent_roots().unwrap(),
            [(a.clone(), 100), (b.clone(), 100)]
        );
        // B comes back and is forgotten; if it goes again the clock restarts.
        ix.note_absent_roots(std::slice::from_ref(&a), std::slice::from_ref(&b), 600)
            .unwrap();
        assert_eq!(ix.absent_roots().unwrap(), [(a.clone(), 100)]);
        ix.note_absent_roots(&[a.clone(), b.clone()], &[], 900)
            .unwrap();
        assert_eq!(ix.absent_roots().unwrap(), [(a, 100), (b, 900)]);
    }

    #[test]
    fn restorable_files_filter_by_path_boundary_and_keep_deleted_files() {
        let ix = Index::open_in_memory().unwrap();
        let st = st(5, 1);
        for p in ["/d/a.txt", "/d/sub/b.txt", "/d2/c.txt", "/d/100%_odd.txt"] {
            ix.mark_uploaded(p, &st, &[1; 20], b"k").unwrap();
        }
        ix.mark_pending("/d/never-uploaded", &st).unwrap();
        let paths = |under| -> Vec<String> {
            ix.restorable_files(under)
                .unwrap()
                .into_iter()
                .map(|f| f.path)
                .collect()
        };
        assert_eq!(
            paths(None).len(),
            4,
            "a never-uploaded file isn't restorable"
        );
        assert_eq!(
            paths(Some("/d")),
            ["/d/100%_odd.txt", "/d/a.txt", "/d/sub/b.txt"],
            "/d2 is not under /d"
        );
        assert_eq!(paths(Some("/d/")).len(), 3);
        assert_eq!(paths(Some("/d/a.txt")), ["/d/a.txt"]);
        assert_eq!(paths(Some("/d/100%_odd.txt")), ["/d/100%_odd.txt"]);
        assert!(paths(Some("/nowhere")).is_empty());
        assert!(ix.has_restorable("/d/a.txt").unwrap());
        assert!(!ix.has_restorable("/d/never-uploaded").unwrap());
    }

    #[test]
    fn versions_survive_new_uploads_and_a_legacy_current_version_is_derived() {
        let ix = Index::open_in_memory().unwrap();
        let chunk = |key: &[u8], fid: u64, at: i64, len: usize| ChunkRecord {
            file_id: fid,
            path: "/f".into(),
            chunk_index: 0,
            offset: 0,
            len,
            sealed_key: key.to_vec(),
            content_sha1: vec![0; 20],
            batch_fguid: "fg".into(),
            cvt: "cvt".into(),
            uploaded_at: at,
            stamp: String::new(),
        };
        ix.mark_uploaded("/f", &st(3, 1), &[1; 20], b"v1").unwrap();
        ix.record_chunk(&chunk(b"v1", 1, 100, 3)).unwrap();
        ix.mark_uploaded("/f", &st(7, 2), &[2; 20], b"v2").unwrap();
        ix.record_chunk(&chunk(b"v2", 2, 200, 7)).unwrap();
        let v = ix.versions("/f").unwrap();
        assert_eq!(
            v.iter()
                .map(|v| (v.uploaded_at, v.size))
                .collect::<Vec<_>>(),
            [(200, 7), (100, 3)]
        );
        assert_eq!(v[1].sha1.as_deref(), Some(&[1u8; 20][..]));
        // A later incomplete replacement doesn't hide the completed versions.
        ix.mark_pending("/f", &st(9, 3)).unwrap();
        assert_eq!(ix.versions("/f").unwrap().len(), 2);

        // An index from before versions were recorded: the current version is still listed.
        let old = Index::open_in_memory().unwrap();
        old.conn_for_test("INSERT INTO files(path,size,mtime_ns,inode,ctime_ns,sha1,version_key,state,updated_at) VALUES('/g',4,1,1,1,x'0101010101010101010101010101010101010101',x'6b31',1,1)");
        old.record_chunk(&ChunkRecord {
            path: "/g".into(),
            ..chunk(b"k1", 9, 50, 4)
        })
        .unwrap();
        let v = old.versions("/g").unwrap();
        assert_eq!((v.len(), v[0].uploaded_at, v[0].size), (1, 50, 4));
    }

    #[test]
    fn the_complete_pass_is_remembered_and_the_highest_chunk_id_found() {
        let ix = Index::open_in_memory().unwrap();
        assert_eq!(ix.last_complete_pass_at().unwrap(), None);
        assert_eq!(ix.max_chunk_file_id().unwrap(), None);
        ix.record_complete_pass(10).unwrap();
        ix.record_complete_pass(20).unwrap();
        assert_eq!(ix.last_complete_pass_at().unwrap(), Some(20));
    }
}
