// index-store.ts — the dirty-gate index, same design as the Swift client:
// an indexed SQLite DB (via Node 24's built-in node:sqlite) keyed on
// (inode,size,mtime,ctime) so unchanged files are answered without hashing.
// Replaces the real client's unbounded flat bzfileids.dat.

import { DatabaseSync } from 'node:sqlite';

export interface FileRow {
  path: string; inode: number; size: number; mtimeNs: number; ctimeNs: number;
  contentSha1: string | null; fguid: string | null; state: string; updatedAt: number;
}

export class IndexStore {
  private db: DatabaseSync;

  constructor(path: string) {
    this.db = new DatabaseSync(path);
    this.db.exec('PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;');
    this.db.exec(`
      CREATE TABLE IF NOT EXISTS files(
        path TEXT PRIMARY KEY, inode INTEGER, size INTEGER,
        mtime_ns INTEGER, ctime_ns INTEGER,
        content_sha1 TEXT, fguid TEXT,
        state TEXT NOT NULL DEFAULT 'pending', updated_at INTEGER NOT NULL);
      CREATE INDEX IF NOT EXISTS idx_files_state ON files(state);
      CREATE INDEX IF NOT EXISTS idx_files_sha1 ON files(content_sha1);
    `);
  }

  getFile(path: string): FileRow | null {
    const row = this.db.prepare('SELECT * FROM files WHERE path=?').get(path) as Record<string, unknown> | undefined;
    if (!row) return null;
    return {
      path: row.path as string, inode: Number(row.inode), size: Number(row.size),
      mtimeNs: Number(row.mtime_ns), ctimeNs: Number(row.ctime_ns),
      contentSha1: (row.content_sha1 as string) ?? null, fguid: (row.fguid as string) ?? null,
      state: row.state as string, updatedAt: Number(row.updated_at)
    };
  }

  /** The heart of the low-CPU design: decide "changed?" with no file read. */
  isDirty(path: string, inode: number, size: number, mtimeNs: number, ctimeNs: number): boolean {
    const row = this.getFile(path);
    if (!row) return true;
    if (row.state !== 'uploaded') return true;
    return !(row.inode === inode && row.size === size && row.mtimeNs === mtimeNs && row.ctimeNs === ctimeNs);
  }

  upsertStat(path: string, inode: number, size: number, mtimeNs: number, ctimeNs: number, state: string): void {
    this.db.prepare(`
      INSERT INTO files(path,inode,size,mtime_ns,ctime_ns,state,updated_at) VALUES(?,?,?,?,?,?,?)
      ON CONFLICT(path) DO UPDATE SET inode=excluded.inode,size=excluded.size,
        mtime_ns=excluded.mtime_ns,ctime_ns=excluded.ctime_ns,state=excluded.state,updated_at=excluded.updated_at
    `).run(path, inode, size, mtimeNs, ctimeNs, state, Date.now());
  }

  setHashed(path: string, contentSha1: string, fguid: string): void {
    this.db.prepare("UPDATE files SET content_sha1=?,fguid=?,state='hashed',updated_at=? WHERE path=?")
      .run(contentSha1, fguid, Date.now(), path);
  }
  setUploaded(path: string): void {
    this.db.prepare("UPDATE files SET state='uploaded',updated_at=? WHERE path=?").run(Date.now(), path);
  }
  /** An uploaded row with this content, if any (client-side dedup within this backup). */
  uploadedBySha1(contentSha1: string): FileRow | null {
    const row = this.db.prepare("SELECT path FROM files WHERE content_sha1=? AND state='uploaded' LIMIT 1")
      .get(contentSha1) as { path: string } | undefined;
    return row ? this.getFile(row.path) : null;
  }
  remove(path: string): void { this.db.prepare('DELETE FROM files WHERE path=?').run(path); }

  pending(limit: number): FileRow[] {
    const rows = this.db.prepare("SELECT * FROM files WHERE state!='uploaded' LIMIT ?").all(limit) as Record<string, unknown>[];
    return rows.map(row => ({
      path: row.path as string, inode: Number(row.inode), size: Number(row.size),
      mtimeNs: Number(row.mtime_ns), ctimeNs: Number(row.ctime_ns),
      contentSha1: (row.content_sha1 as string) ?? null, fguid: (row.fguid as string) ?? null,
      state: row.state as string, updatedAt: Number(row.updated_at)
    }));
  }

  counts(): { total: number; uploaded: number; pending: number } {
    const total = (this.db.prepare('SELECT COUNT(*) c FROM files').get() as { c: number }).c;
    const up = (this.db.prepare("SELECT COUNT(*) c FROM files WHERE state='uploaded'").get() as { c: number }).c;
    return { total, uploaded: up, pending: total - up };
  }
}
