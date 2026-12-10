//! Chunk-level resume of large-file uploads (issue #2).
//!
//! A large file goes up in 10 MiB parts, one per POST, and every accepted part is recorded in
//! `chunks` when its batch commits. This module keeps what a later pass needs to carry on from
//! the first missing part instead of part 0:
//!
//! * **The version.** The version tag (`chunks.sealed_key`) of the unfinished upload and the
//!   [`Stat`] the file had when it started. A pass resumes only when the file's stat is
//!   identical (size, mtime, inode, ctime). Anything else starts a new version from part 0.
//! * **Each accepted part's plaintext SHA-1**, so the next pass can check that the bytes it
//!   skips are still the bytes it sent, and hash them into the whole-file SHA-1 the index
//!   keeps for restore. Hasher state is not stored: re-reading the skipped prefix is bounded by
//!   the file's size and needs nothing but those hashes.
//!
//! No key is stored. Each chunk carries its own sealed file key (the official envelope), so a
//! resumed part can use a fresh AES key. The fileIds are the path's own, stable for life
//! (`Index::path_file_ids`), so a resumed part reuses the id it would have had. The staged
//! `bz_done` part lines (`done_parts`) are kept with the progress and released with the `!`
//! record when the last part is accepted, so the log gets one `+` per part and one `!` in total.
//!
//! A version that can never finish (the file changed or was deleted) is marked abandoned. Its
//! `chunks` rows stay, because the server holds those chunks; deleting them is retention work
//! (issue #1).

use crate::error::Result;
use crate::index::{Index, Stat};
use rusqlite::{params, OptionalExtension};

/// Saved progress of an unfinished large-file version that a pass can continue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resumable {
    /// The unfinished version's tag; the resumed parts are recorded under it.
    pub version_key: Vec<u8>,
    /// Plaintext SHA-1 of parts `0..parts.len()`, which are accepted and will be skipped.
    pub parts: Vec<[u8; 20]>,
}

/// One unfinished or abandoned version, for status and tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialUpload {
    pub path: String,
    pub version_key: Vec<u8>,
    /// Accepted parts held for it.
    pub parts: u32,
    pub abandoned_at: Option<i64>,
}

fn to_db(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

impl Index {
    /// Remember an accepted part of a large file's unfinished version, as read at `stat`.
    /// Called in the transaction that records the part's chunk row.
    ///
    /// # Errors
    /// On a database error.
    pub fn record_partial_part(
        &self,
        path: &str,
        stat: &Stat,
        version_key: &[u8],
        part: u32,
        plain_sha1: &[u8; 20],
    ) -> Result<()> {
        let now = chrono::Utc::now().timestamp();
        // At most one live version per path: another one can't be finished any more.
        self.conn.execute(
            "UPDATE partial_uploads SET abandoned_at = ?3
             WHERE path = ?1 AND version_key != ?2 AND abandoned_at IS NULL",
            params![path, version_key, now],
        )?;
        self.conn.execute(
            "INSERT INTO partial_uploads(path, version_key, size, mtime_ns, inode, ctime_ns,
                                         started_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
             ON CONFLICT(path, version_key) DO UPDATE SET updated_at = ?7",
            params![
                path,
                version_key,
                to_db(stat.size),
                stat.mtime_ns,
                to_db(stat.inode),
                stat.ctime_ns,
                now
            ],
        )?;
        self.conn.execute(
            "INSERT OR REPLACE INTO partial_parts(path, version_key, chunk_index, plain_sha1)
             VALUES (?1, ?2, ?3, ?4)",
            params![path, version_key, part, &plain_sha1[..]],
        )?;
        Ok(())
    }

    /// The version is complete: its progress rows are no longer needed. Any other unfinished
    /// version of the path is dead now, so it is abandoned.
    ///
    /// # Errors
    /// On a database error.
    pub fn finish_partial(&self, path: &str, version_key: &[u8], now: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM partial_parts WHERE path = ?1 AND version_key = ?2",
            params![path, version_key],
        )?;
        self.conn.execute(
            "DELETE FROM partial_uploads WHERE path = ?1 AND version_key = ?2",
            params![path, version_key],
        )?;
        self.abandon_partial(path, now)
    }

    /// Give up the unfinished version of `path`, if any: its held progress and staged part
    /// lines are dropped and it is marked abandoned. Its chunk rows are kept. A completed
    /// version is never touched.
    ///
    /// # Errors
    /// On a database error.
    pub fn abandon_partial(&self, path: &str, now: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM partial_parts WHERE path = ?1 AND version_key IN
               (SELECT version_key FROM partial_uploads WHERE path = ?1 AND abandoned_at IS NULL)",
            [path],
        )?;
        self.conn.execute(
            "DELETE FROM done_parts WHERE path = ?1 AND version_key IN
               (SELECT version_key FROM partial_uploads WHERE path = ?1 AND abandoned_at IS NULL)",
            [path],
        )?;
        self.conn.execute(
            "UPDATE partial_uploads SET abandoned_at = ?2 WHERE path = ?1 AND abandoned_at IS NULL",
            params![path, now],
        )?;
        Ok(())
    }

    /// What a pass can resume for `path`, whose current stat is `stat` and whose version has
    /// `max_parts` parts: the unfinished version's tag and the SHA-1 of its accepted prefix.
    ///
    /// Nothing is resumable, and the saved progress is abandoned, when the stat differs from the
    /// one the version started at. Only the unbroken run of accepted parts from part 0 counts,
    /// and at least the last part is left to upload so the file completes in the pass that
    /// resumes it; rows past that point (an in-flight part accepted after an earlier one was
    /// refused) are dropped, so the parts can be uploaded again under the same version.
    ///
    /// # Errors
    /// On a database error.
    pub fn resumable(&self, path: &str, stat: &Stat, max_parts: u64) -> Result<Option<Resumable>> {
        let live: Option<(Vec<u8>, i64, i64, i64, i64)> = self
            .conn
            .query_row(
                "SELECT version_key, size, mtime_ns, inode, ctime_ns FROM partial_uploads
                 WHERE path = ?1 AND abandoned_at IS NULL",
                [path],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((key, size, mtime_ns, inode, ctime_ns)) = live else {
            return Ok(None);
        };
        let same = size == to_db(stat.size)
            && mtime_ns == stat.mtime_ns
            && inode == to_db(stat.inode)
            && ctime_ns == stat.ctime_ns;
        if !same {
            self.abandon_partial(path, chrono::Utc::now().timestamp())?;
            return Ok(None);
        }
        // The accepted parts that also have their chunk row, in order from part 0.
        let mut st = self.conn.prepare_cached(
            "SELECT p.chunk_index, p.plain_sha1 FROM partial_parts p
             WHERE p.path = ?1 AND p.version_key = ?2
               AND EXISTS (SELECT 1 FROM chunks c WHERE c.path = p.path
                           AND c.sealed_key = p.version_key AND c.chunk_index = p.chunk_index)
             ORDER BY p.chunk_index",
        )?;
        let rows = st.query_map(params![path, key], |r| {
            Ok((r.get::<_, u32>(0)?, r.get::<_, Vec<u8>>(1)?))
        })?;
        let mut parts: Vec<[u8; 20]> = Vec::new();
        for row in rows {
            let (index, sha1) = row?;
            let Ok(sha1) = <[u8; 20]>::try_from(sha1.as_slice()) else {
                break;
            };
            if usize::try_from(index) != Ok(parts.len()) {
                break;
            }
            parts.push(sha1);
        }
        drop(st);
        let keep = usize::try_from(max_parts.saturating_sub(1)).unwrap_or(usize::MAX);
        parts.truncate(keep);
        if parts.is_empty() {
            self.abandon_partial(path, chrono::Utc::now().timestamp())?;
            return Ok(None);
        }
        let keep = u32::try_from(parts.len()).unwrap_or(u32::MAX);
        for sql in [
            "DELETE FROM chunks WHERE path = ?1 AND sealed_key = ?2 AND chunk_index >= ?3",
            "DELETE FROM partial_parts WHERE path = ?1 AND version_key = ?2 AND chunk_index >= ?3",
            "DELETE FROM done_parts WHERE path = ?1 AND version_key = ?2 AND chunk_index >= ?3",
        ] {
            self.conn.execute(sql, params![path, key, keep])?;
        }
        Ok(Some(Resumable {
            version_key: key,
            parts,
        }))
    }

    /// Drop staged part lines that no live unfinished version owns: an earlier pass's lines for
    /// a file that will start over.
    ///
    /// # Errors
    /// On a database error.
    pub fn discard_orphan_done_parts(&self) -> Result<()> {
        self.conn.execute(
            "DELETE FROM done_parts WHERE NOT EXISTS (
               SELECT 1 FROM partial_uploads p WHERE p.path = done_parts.path
                 AND p.version_key = done_parts.version_key AND p.abandoned_at IS NULL)",
            [],
        )?;
        Ok(())
    }

    /// Unfinished and abandoned versions, by path.
    ///
    /// # Errors
    /// On a database error.
    pub fn partial_uploads(&self) -> Result<Vec<PartialUpload>> {
        let mut st = self.conn.prepare_cached(
            "SELECT u.path, u.version_key, u.abandoned_at,
                    (SELECT COUNT(*) FROM chunks c WHERE c.path = u.path
                       AND c.sealed_key = u.version_key)
             FROM partial_uploads u ORDER BY u.path, u.started_at",
        )?;
        let rows = st.query_map([], |r| {
            Ok(PartialUpload {
                path: r.get(0)?,
                version_key: r.get(1)?,
                abandoned_at: r.get(2)?,
                parts: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
