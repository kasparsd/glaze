import Foundation
import SQLite3

/// The local backup index — an INDEXED SQLite database, not the real client's
/// single flat `bzfileids.dat` that grows unbounded and triggers the
/// "bzfileids.dat is too large" failure users hit on big machines.
///
/// It stores, per file, the cheap dirty-check key `(inode, size, mtime, ctime)`
/// plus the content SHA-1 and assigned fguid, so the engine can answer
/// "did this file change?" in one indexed lookup — without reading or hashing
/// the file. Large files also get per-chunk rows for partial re-upload.
public final class IndexStore {
    private var db: OpaquePointer?
    private static let SQLITE_TRANSIENT = unsafeBitCast(-1, to: sqlite3_destructor_type.self)

    public struct FileRow: Sendable {
        public var path: String
        public var inode: UInt64
        public var size: UInt64
        public var mtimeNs: Int64
        public var ctimeNs: Int64
        public var contentSha1: String?
        public var fguid: String?
        public var state: String            // pending | hashed | uploaded
        public var updatedAt: Int64
    }

    public init(path: URL) throws {
        if sqlite3_open(path.path, &db) != SQLITE_OK {
            throw BZError.io("open index: \(String(cString: sqlite3_errmsg(db)))")
        }
        exec("PRAGMA journal_mode=WAL;")           // concurrent reads during writes
        exec("PRAGMA synchronous=NORMAL;")
        exec("PRAGMA temp_store=MEMORY;")
        try migrate()
    }

    deinit { if db != nil { sqlite3_close(db) } }

    private func migrate() throws {
        exec("""
        CREATE TABLE IF NOT EXISTS files(
          path TEXT PRIMARY KEY,
          inode INTEGER NOT NULL,
          size INTEGER NOT NULL,
          mtime_ns INTEGER NOT NULL,
          ctime_ns INTEGER NOT NULL,
          content_sha1 TEXT,
          fguid TEXT,
          state TEXT NOT NULL DEFAULT 'pending',
          updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_files_state ON files(state);
        CREATE INDEX IF NOT EXISTS idx_files_sha1 ON files(content_sha1);

        CREATE TABLE IF NOT EXISTS chunks(
          path TEXT NOT NULL,
          idx INTEGER NOT NULL,
          sha1 TEXT NOT NULL,
          fguid TEXT,
          size INTEGER NOT NULL,
          uploaded INTEGER NOT NULL DEFAULT 0,
          PRIMARY KEY(path, idx)
        );
        CREATE INDEX IF NOT EXISTS idx_chunks_sha1 ON chunks(sha1);
        """)
    }

    // MARK: dirty-check — the heart of the "don't spin the CPU" design.

    /// Returns true if the file at `path` with these stat values differs from
    /// what we last recorded. No file content is read. Unchanged files short-
    /// circuit here and are never hashed again.
    public func isDirty(path: String, inode: UInt64, size: UInt64, mtimeNs: Int64, ctimeNs: Int64) -> Bool {
        guard let row = getFile(path) else { return true }           // new file
        if row.state != "uploaded" { return true }                   // unfinished work
        return !(row.inode == inode && row.size == size && row.mtimeNs == mtimeNs && row.ctimeNs == ctimeNs)
    }

    public func getFile(_ path: String) -> FileRow? {
        var stmt: OpaquePointer?
        defer { sqlite3_finalize(stmt) }
        guard sqlite3_prepare_v2(db,
            "SELECT path,inode,size,mtime_ns,ctime_ns,content_sha1,fguid,state,updated_at FROM files WHERE path=?",
            -1, &stmt, nil) == SQLITE_OK else { return nil }
        bindText(stmt, 1, path)
        guard sqlite3_step(stmt) == SQLITE_ROW else { return nil }
        return FileRow(
            path: colText(stmt, 0),
            inode: UInt64(sqlite3_column_int64(stmt, 1)),
            size: UInt64(sqlite3_column_int64(stmt, 2)),
            mtimeNs: sqlite3_column_int64(stmt, 3),
            ctimeNs: sqlite3_column_int64(stmt, 4),
            contentSha1: colTextOpt(stmt, 5),
            fguid: colTextOpt(stmt, 6),
            state: colText(stmt, 7),
            updatedAt: sqlite3_column_int64(stmt, 8)
        )
    }

    public func upsertStat(path: String, inode: UInt64, size: UInt64, mtimeNs: Int64, ctimeNs: Int64, state: String) {
        var stmt: OpaquePointer?
        defer { sqlite3_finalize(stmt) }
        sqlite3_prepare_v2(db, """
            INSERT INTO files(path,inode,size,mtime_ns,ctime_ns,state,updated_at)
            VALUES(?,?,?,?,?,?,?)
            ON CONFLICT(path) DO UPDATE SET
              inode=excluded.inode, size=excluded.size, mtime_ns=excluded.mtime_ns,
              ctime_ns=excluded.ctime_ns, state=excluded.state, updated_at=excluded.updated_at
            """, -1, &stmt, nil)
        bindText(stmt, 1, path)
        sqlite3_bind_int64(stmt, 2, Int64(bitPattern: inode))
        sqlite3_bind_int64(stmt, 3, Int64(bitPattern: size))
        sqlite3_bind_int64(stmt, 4, mtimeNs)
        sqlite3_bind_int64(stmt, 5, ctimeNs)
        bindText(stmt, 6, state)
        sqlite3_bind_int64(stmt, 7, Int64(Date().timeIntervalSince1970 * 1000))
        sqlite3_step(stmt)
    }

    public func setHashed(path: String, contentSha1: String, fguid: String) {
        run("UPDATE files SET content_sha1=?, fguid=?, state='hashed', updated_at=? WHERE path=?",
            [.text(contentSha1), .text(fguid), .int(Int64(Date().timeIntervalSince1970 * 1000)), .text(path)])
    }

    public func setUploaded(path: String) {
        run("UPDATE files SET state='uploaded', updated_at=? WHERE path=?",
            [.int(Int64(Date().timeIntervalSince1970 * 1000)), .text(path)])
    }

    public func remove(path: String) {
        run("DELETE FROM files WHERE path=?", [.text(path)])
        run("DELETE FROM chunks WHERE path=?", [.text(path)])
    }

    public func pending(limit: Int) -> [FileRow] {
        var out: [FileRow] = []
        var stmt: OpaquePointer?
        defer { sqlite3_finalize(stmt) }
        sqlite3_prepare_v2(db,
            "SELECT path,inode,size,mtime_ns,ctime_ns,content_sha1,fguid,state,updated_at FROM files WHERE state!='uploaded' LIMIT ?",
            -1, &stmt, nil)
        sqlite3_bind_int(stmt, 1, Int32(limit))
        while sqlite3_step(stmt) == SQLITE_ROW {
            out.append(FileRow(
                path: colText(stmt, 0), inode: UInt64(sqlite3_column_int64(stmt, 1)),
                size: UInt64(sqlite3_column_int64(stmt, 2)), mtimeNs: sqlite3_column_int64(stmt, 3),
                ctimeNs: sqlite3_column_int64(stmt, 4), contentSha1: colTextOpt(stmt, 5),
                fguid: colTextOpt(stmt, 6), state: colText(stmt, 7), updatedAt: sqlite3_column_int64(stmt, 8)))
        }
        return out
    }

    public func counts() -> (total: Int, uploaded: Int, pending: Int) {
        func scalar(_ sql: String) -> Int {
            var stmt: OpaquePointer?; defer { sqlite3_finalize(stmt) }
            sqlite3_prepare_v2(db, sql, -1, &stmt, nil)
            return sqlite3_step(stmt) == SQLITE_ROW ? Int(sqlite3_column_int(stmt, 0)) : 0
        }
        let total = scalar("SELECT COUNT(*) FROM files")
        let up = scalar("SELECT COUNT(*) FROM files WHERE state='uploaded'")
        return (total, up, total - up)
    }

    // MARK: tiny helpers

    private enum Val { case text(String); case int(Int64) }
    private func run(_ sql: String, _ vals: [Val]) {
        var stmt: OpaquePointer?; defer { sqlite3_finalize(stmt) }
        sqlite3_prepare_v2(db, sql, -1, &stmt, nil)
        for (i, v) in vals.enumerated() {
            switch v {
            case .text(let s): bindText(stmt, Int32(i + 1), s)
            case .int(let n): sqlite3_bind_int64(stmt, Int32(i + 1), n)
            }
        }
        sqlite3_step(stmt)
    }
    private func exec(_ sql: String) { sqlite3_exec(db, sql, nil, nil, nil) }
    private func bindText(_ s: OpaquePointer?, _ i: Int32, _ v: String) {
        sqlite3_bind_text(s, i, v, -1, IndexStore.SQLITE_TRANSIENT)
    }
    private func colText(_ s: OpaquePointer?, _ i: Int32) -> String {
        guard let c = sqlite3_column_text(s, i) else { return "" }
        return String(cString: c)
    }
    private func colTextOpt(_ s: OpaquePointer?, _ i: Int32) -> String? {
        guard let c = sqlite3_column_text(s, i) else { return nil }
        return String(cString: c)
    }
}
