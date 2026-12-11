// livestore.ts — durable state for the LIVE protocol surface (the flow real clients speak:
// (sign-in state lives in src/auth) at_install_time_add_host → sync_host_info →
// get_b1_upload_urls → upload_batch_of_files). Kept apart from the legacy stand-in store so the
// stand-in surface can be deleted without touching this.
//
// Multi-tenant by construction: every host (hguid) belongs to one account, every write token is
// bound to one host, and stored chunks are keyed by (hguid, fileId, stamp) — a token can only
// ever write or read its own host's chunks.
//
// Chunk keys. The official client reuses one fileId per path for life, so every version of a
// file arrives under the same fileId. A stored chunk is therefore keyed by the fileId plus the
// upload's date and time, the way an fguid is: `stamp` is the chunk header's 14-digit
// YYYYMMDDHHMMSS timestamp. Rows stored before that keying have the empty stamp (they were
// keyed by fileId alone) and stay readable by a request that names no timestamp.
//
// Storage: metadata lives in SQLite ($BZ_DATA_DIR/live.db, node:sqlite, WAL), bytes live as
// files under $BZ_DATA_DIR/live-vault. Durability rules (docs/apps/server.md):
//   - a batch is ONE transaction; its cost is proportional to the batch, never to the database;
//   - a batch's chunks go into ONE pack file (temp file, fsync, rename, directory fsync) and
//     only then is the metadata transaction committed, so a committed row always has its bytes
//     on disk; blobs use the same temp-fsync-rename sequence;
//   - synchronous=FULL: once a batch is acknowledged to the client, its rows survive power loss
//     (WAL + NORMAL could lose acknowledged commits, and the client would then believe chunks
//     exist that the server no longer knows about).
// A crash between the rename and the commit leaves an orphan file with no row: harmless, and a
// retry of the same chunk overwrites it.

import fs from 'node:fs';
import path from 'node:path';
import crypto, { createPrivateKey, createPublicKey } from 'node:crypto';
import { DatabaseSync } from 'node:sqlite';
import type { StatementSync } from 'node:sqlite';

const dataDir = (): string => process.env.BZ_DATA_DIR || '/data';
export const dbFile = (): string => path.join(dataDir(), 'live.db');
const legacyJson = (): string => path.join(dataDir(), 'live.json');
const vaultDir = (): string => path.join(dataDir(), 'live-vault');

export interface LiveHost {
  hguid: string; accountId: string; nqhost: string; license: string;
  /** PKCS#1 PEM escrowed inline at registration, exactly as the protocol sends it. */
  privateKey: string; version: string; registeredAt: number; lastSync: number | null;
}
export interface WriteToken { token: string; hguid: string; accountId: string; cvt: string; expiresAt: number }
export interface ChunkRecord { hguid: string; fileId: string; stamp: string; size: number; sha1: string; batchFguid: string; storedAt: number }

export interface BlobRecord { hguid: string; name: string; size: number; sha256: string; updatedAt: number }

const SCHEMA_VERSION = 2;

const SCHEMA = `
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS hosts (
  hguid TEXT PRIMARY KEY, account_id TEXT NOT NULL, nqhost TEXT NOT NULL, license TEXT NOT NULL,
  private_key TEXT NOT NULL, version TEXT NOT NULL, registered_at INTEGER NOT NULL, last_sync INTEGER
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS hosts_by_account ON hosts (account_id);
CREATE TABLE IF NOT EXISTS write_tokens (
  token TEXT PRIMARY KEY, hguid TEXT NOT NULL, account_id TEXT NOT NULL, cvt TEXT NOT NULL, expires_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS write_tokens_by_expiry ON write_tokens (expires_at);
CREATE TABLE IF NOT EXISTS chunks (
  hguid TEXT NOT NULL, file_id TEXT NOT NULL,
  stamp TEXT NOT NULL DEFAULT '',  -- chunk header YYYYMMDDHHMMSS; '' = stored before stamps keyed chunks
  size INTEGER NOT NULL, sha1 TEXT NOT NULL,
  batch_fguid TEXT NOT NULL, stored_at INTEGER NOT NULL,
  pack TEXT, off INTEGER,  -- NULL pack: legacy one-file-per-chunk <fileId>.bzff
  PRIMARY KEY (hguid, file_id, stamp)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS blobs (
  hguid TEXT NOT NULL, name TEXT NOT NULL, size INTEGER NOT NULL, sha256 TEXT NOT NULL, updated_at INTEGER NOT NULL,
  PRIMARY KEY (hguid, name)
) WITHOUT ROWID;
`;

interface Stmts {
  getMeta: StatementSync; setMeta: StatementSync;
  getHost: StatementSync; upsertHost: StatementSync; touchHost: StatementSync; hostsForAccount: StatementSync;
  purgeTokens: StatementSync; insertToken: StatementSync; getToken: StatementSync;
  getChunk: StatementSync; upsertChunk: StatementSync; chunksForHost: StatementSync; maxFileId: StatementSync; countChunks: StatementSync;
  getBlob: StatementSync; upsertBlob: StatementSync; listBlobs: StatementSync; deleteBlob: StatementSync;
}

let db: DatabaseSync | null = null;
let st: Stmts | null = null;
let cvtVersion = 1;

function conn(): { db: DatabaseSync; st: Stmts } {
  if (!db || !st) throw new Error('livestore.init() has not run');
  return { db, st };
}

const rand = (n: number): string => crypto.randomBytes(n).toString('hex');

/** Run `fn` in one transaction: all of its writes commit together or not at all. */
function tx<T>(fn: () => T): T {
  const { db: d } = conn();
  d.exec('BEGIN IMMEDIATE');
  try {
    const out = fn();
    d.exec('COMMIT');
    return out;
  } catch (e) {
    try { d.exec('ROLLBACK'); } catch { /* connection already rolled back */ }
    throw e;
  }
}

export function init(): void {
  fs.mkdirSync(vaultDir(), { recursive: true });
  const d = new DatabaseSync(dbFile());
  db = d;
  d.exec('PRAGMA journal_mode = WAL');
  // FULL: an acknowledged batch survives power loss. BZ_SQLITE_SYNC=normal trades that for
  // speed on a box whose durability is handled elsewhere (see docs/apps/server.md).
  d.exec(`PRAGMA synchronous = ${process.env.BZ_SQLITE_SYNC?.toLowerCase() === 'normal' ? 'NORMAL' : 'FULL'}`);
  d.exec('PRAGMA busy_timeout = 5000');
  d.exec('PRAGMA temp_store = MEMORY');
  d.exec(SCHEMA);
  // Databases created before pack files existed lack the two columns (NULL = legacy file layout).
  const cols = (d.prepare('PRAGMA table_info(chunks)').all() as Array<{ name: string }>).map(c => c.name);
  if (!cols.includes('pack')) d.exec('ALTER TABLE chunks ADD COLUMN pack TEXT');
  if (!cols.includes('off')) d.exec('ALTER TABLE chunks ADD COLUMN off INTEGER');
  migrateChunkKeys(d, cols);
  const p = (sql: string): StatementSync => d.prepare(sql);
  st = {
    getMeta: p('SELECT value FROM meta WHERE key = ?'),
    setMeta: p('INSERT INTO meta (key, value) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value'),
    getHost: p('SELECT * FROM hosts WHERE hguid = ?'),
    upsertHost: p(`INSERT INTO hosts (hguid, account_id, nqhost, license, private_key, version, registered_at, last_sync)
                   VALUES (?, ?, ?, ?, ?, ?, ?, NULL)
                   ON CONFLICT (hguid) DO UPDATE SET nqhost = excluded.nqhost, private_key = excluded.private_key,
                     version = excluded.version, registered_at = excluded.registered_at, last_sync = NULL`),
    touchHost: p('UPDATE hosts SET last_sync = ? WHERE hguid = ?'),
    hostsForAccount: p('SELECT * FROM hosts WHERE account_id = ? ORDER BY registered_at, hguid'),
    purgeTokens: p('DELETE FROM write_tokens WHERE expires_at < ?'),
    insertToken: p('INSERT INTO write_tokens (token, hguid, account_id, cvt, expires_at) VALUES (?, ?, ?, ?, ?)'),
    getToken: p('SELECT * FROM write_tokens WHERE token = ?'),
    getChunk: p('SELECT size, sha1, pack, off FROM chunks WHERE hguid = ? AND file_id = ? AND stamp = ?'),
    upsertChunk: p(`INSERT INTO chunks (hguid, file_id, stamp, size, sha1, batch_fguid, stored_at, pack, off) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                    ON CONFLICT (hguid, file_id, stamp) DO UPDATE SET pack = excluded.pack, off = excluded.off, batch_fguid = excluded.batch_fguid, stored_at = excluded.stored_at`),
    chunksForHost: p('SELECT * FROM chunks WHERE hguid = ? ORDER BY file_id, stamp'),
    // file_id is fixed-width lowercase hex, so text order is numeric order, and the primary key
    // index (hguid, file_id, stamp) answers this without a scan.
    maxFileId: p('SELECT MAX(file_id) AS m FROM chunks WHERE hguid = ?'),
    countChunks: p('SELECT COUNT(*) AS n FROM chunks WHERE hguid = ?'),
    getBlob: p('SELECT * FROM blobs WHERE hguid = ? AND name = ?'),
    upsertBlob: p(`INSERT INTO blobs (hguid, name, size, sha256, updated_at) VALUES (?, ?, ?, ?, ?)
                   ON CONFLICT (hguid, name) DO UPDATE SET size = excluded.size, sha256 = excluded.sha256, updated_at = excluded.updated_at`),
    listBlobs: p('SELECT * FROM blobs WHERE hguid = ? ORDER BY name'),
    deleteBlob: p('DELETE FROM blobs WHERE hguid = ? AND name = ?'),
  };
  const v = st.getMeta.get('schema_version') as { value: string } | undefined;
  if (v && Number(v.value) > SCHEMA_VERSION) throw new Error(`live.db has schema ${v.value}; this server understands ${SCHEMA_VERSION}`);
  st.setMeta.run('schema_version', String(SCHEMA_VERSION));
  const c = st.getMeta.get('cvt_version') as { value: string } | undefined;
  cvtVersion = c ? Number(c.value) : 1;
  if (!c) st.setMeta.run('cvt_version', String(cvtVersion));
  migrateLegacyJson();
}

/**
 * Schema 1 keyed a chunk by (hguid, file_id). Rebuild the table keyed by (hguid, file_id, stamp),
 * with every existing row kept under the empty stamp: those chunks were stored by fileId alone,
 * and a get_chunk request that names no timestamp still finds them. One transaction; the pack
 * and legacy chunk files on disk are untouched.
 */
function migrateChunkKeys(d: DatabaseSync, cols: string[]): void {
  if (cols.includes('stamp')) return;
  d.exec('BEGIN IMMEDIATE');
  try {
    d.exec(`ALTER TABLE chunks RENAME TO chunks_v1;
      CREATE TABLE chunks (
        hguid TEXT NOT NULL, file_id TEXT NOT NULL, stamp TEXT NOT NULL DEFAULT '',
        size INTEGER NOT NULL, sha1 TEXT NOT NULL, batch_fguid TEXT NOT NULL, stored_at INTEGER NOT NULL,
        pack TEXT, off INTEGER,
        PRIMARY KEY (hguid, file_id, stamp)
      ) WITHOUT ROWID;
      INSERT INTO chunks (hguid, file_id, stamp, size, sha1, batch_fguid, stored_at, pack, off)
        SELECT hguid, file_id, '', size, sha1, batch_fguid, stored_at, pack, off FROM chunks_v1;
      DROP TABLE chunks_v1;`);
    d.exec('COMMIT');
  } catch (e) {
    try { d.exec('ROLLBACK'); } catch { /* already rolled back */ }
    throw e;
  }
}

/** Close the database (checkpoints the WAL). The server never needs this; tests and tools do. */
export function close(): void {
  if (db) db.close();
  db = null; st = null;
}

// ---- one-time import of the old live.json ----

interface LegacyDb {
  hosts?: Record<string, LiveHost>;
  writeTokens?: Record<string, WriteToken>;
  chunks?: Record<string, ChunkRecord>;
  blobs?: Record<string, BlobRecord>;
  cvtVersion?: number;
}

function fsyncDir(dir: string): void {
  const fd = fs.openSync(dir, 'r');
  try { fs.fsyncSync(fd); } finally { fs.closeSync(fd); }
}

/**
 * First start after the upgrade: if the old JSON database exists, import it in one transaction
 * (rows already in SQLite win, so a crash after the commit and before the rename is repaired by
 * re-running), then rename it to live.json.migrated. A JSON file that cannot be parsed stops the
 * server: starting empty next to an existing vault would silently orphan every chunk.
 */
function migrateLegacyJson(): void {
  const file = legacyJson();
  if (!fs.existsSync(file)) return;
  let old: LegacyDb;
  try { old = JSON.parse(fs.readFileSync(file, 'utf8')) as LegacyDb; }
  catch (e) { throw new Error(`${file} exists but is not valid JSON (${(e as Error).message}); move it aside to start empty, or repair it to migrate`); }
  const { st: s } = conn();
  const now = Date.now();
  const counts = { hosts: 0, tokens: 0, chunks: 0, blobs: 0 };
  tx(() => {
    for (const h of Object.values(old.hosts ?? {})) {
      const r = conn().db.prepare('INSERT OR IGNORE INTO hosts (hguid, account_id, nqhost, license, private_key, version, registered_at, last_sync) VALUES (?, ?, ?, ?, ?, ?, ?, ?)')
        .run(h.hguid, h.accountId, h.nqhost ?? '', h.license, h.privateKey, h.version ?? '', h.registeredAt, h.lastSync ?? null);
      counts.hosts += Number(r.changes);
    }
    for (const t of Object.values(old.writeTokens ?? {})) {
      if (t.expiresAt < now) continue;
      const r = conn().db.prepare('INSERT OR IGNORE INTO write_tokens (token, hguid, account_id, cvt, expires_at) VALUES (?, ?, ?, ?, ?)')
        .run(t.token, t.hguid, t.accountId, t.cvt, t.expiresAt);
      counts.tokens += Number(r.changes);
    }
    const insChunk = conn().db.prepare('INSERT OR IGNORE INTO chunks (hguid, file_id, size, sha1, batch_fguid, stored_at) VALUES (?, ?, ?, ?, ?, ?)');
    for (const c of Object.values(old.chunks ?? {})) counts.chunks += Number(insChunk.run(c.hguid, c.fileId, c.size, c.sha1, c.batchFguid, c.storedAt).changes);
    const insBlob = conn().db.prepare('INSERT OR IGNORE INTO blobs (hguid, name, size, sha256, updated_at) VALUES (?, ?, ?, ?, ?)');
    for (const b of Object.values(old.blobs ?? {})) counts.blobs += Number(insBlob.run(b.hguid, b.name, b.size, b.sha256, b.updatedAt).changes);
    if (old.cvtVersion && old.cvtVersion > cvtVersion) { cvtVersion = old.cvtVersion; s.setMeta.run('cvt_version', String(cvtVersion)); }
  });
  let target = file + '.migrated';
  if (fs.existsSync(target)) target = `${file}.${Date.now()}.migrated`;
  fs.renameSync(file, target);
  fsyncDir(dataDir());
  console.log(`[bz-emulator] migrated ${path.basename(file)} → ${path.basename(dbFile())}: ${counts.hosts} host(s), ${counts.chunks} chunk(s), ${counts.blobs} blob(s), ${counts.tokens} live token(s); old file kept as ${path.basename(target)}`);
}

// ---- hosts ----

interface HostRow {
  hguid: string; account_id: string; nqhost: string; license: string; private_key: string;
  version: string; registered_at: number; last_sync: number | null;
}
const toHost = (r: HostRow): LiveHost => ({
  hguid: r.hguid, accountId: r.account_id, nqhost: r.nqhost, license: r.license, privateKey: r.private_key,
  version: r.version, registeredAt: Number(r.registered_at), lastSync: r.last_sync === null ? null : Number(r.last_sync),
});

export function host(hguid: string): LiveHost | null {
  const r = conn().st.getHost.get(hguid) as unknown as HostRow | undefined;
  return r ? toHost(r) : null;
}
export function registerHost(h: Omit<LiveHost, 'license' | 'registeredAt' | 'lastSync'>): LiveHost {
  return tx(() => {
    const existing = host(h.hguid);
    if (existing && existing.accountId !== h.accountId) throw new Error('hguid belongs to another account');
    const license = existing?.license ?? 'lic_' + rand(8);
    const registeredAt = Date.now();
    conn().st.upsertHost.run(h.hguid, h.accountId, h.nqhost, license, h.privateKey, h.version, registeredAt);
    return { ...h, license, registeredAt, lastSync: null };
  });
}
/** The public half of a host's registered key as SPKI PEM, or null if the escrowed key is unreadable. */
export function hostPublicKeyPem(privateKey: string): string | null {
  try { return createPublicKey(createPrivateKey(privateKey)).export({ type: 'spki', format: 'pem' }).toString(); }
  catch { return null; }
}
export function touchHost(hguid: string, at = Date.now()): void { conn().st.touchHost.run(at, hguid); }
/** Test aid (seeds): set a host's license state. */
export function setLicense(hguid: string, license: string): void { conn().db.prepare('UPDATE hosts SET license = ? WHERE hguid = ?').run(license, hguid); }

export function hostsForAccount(accountId: string): LiveHost[] {
  return (conn().st.hostsForAccount.all(accountId) as unknown as HostRow[]).map(toHost);
}

// ---- write tokens (bz_auth_token) ----

const TOKEN_TTL_MS = 24 * 3600 * 1000;

/** cvt = `c<cluster>_v<7-digit vault>_t<4-digit tome>`; one vault/tome on this server. */
export function currentCvt(): string { return `c000_v${String(cvtVersion).padStart(7, '0')}_t0001`; }

export function mintWriteToken(h: LiveHost): WriteToken {
  const now = Date.now();
  const t: WriteToken = { token: '1_' + rand(24), hguid: h.hguid, accountId: h.accountId, cvt: currentCvt(), expiresAt: now + TOKEN_TTL_MS };
  tx(() => {
    conn().st.purgeTokens.run(now);
    conn().st.insertToken.run(t.token, t.hguid, t.accountId, t.cvt, t.expiresAt);
  });
  return t;
}
export function writeToken(token: string | undefined): WriteToken | null {
  if (!token) return null;
  const r = conn().st.getToken.get(token) as { token: string; hguid: string; account_id: string; cvt: string; expires_at: number } | undefined;
  if (!r || Number(r.expires_at) <= Date.now()) return null;
  return { token: r.token, hguid: r.hguid, accountId: r.account_id, cvt: r.cvt, expiresAt: Number(r.expires_at) };
}

// ---- durable file writes ----

/** Write `bytes` to `finalPath` so that it is complete and on disk before the name appears. */
function writeDurable(finalPath: string, bytes: Buffer, sync = true): string {
  const tmp = `${finalPath}.${rand(4)}.tmp`;
  const fd = fs.openSync(tmp, 'w', 0o600);
  try {
    fs.writeSync(fd, bytes);
    if (sync) fs.fsyncSync(fd);
  } catch (e) {
    fs.closeSync(fd);
    fs.rmSync(tmp, { force: true });
    throw e;
  }
  fs.closeSync(fd);
  return tmp;
}

// ---- chunks ----
//
// Layout. One file per chunk would cost a file fsync per chunk (about 6 ms each on APFS, no
// faster in parallel), which caps durable ingest near 150 chunks/s. Instead each accepted batch
// is written as ONE pack file, live-vault/<hguid>/packs/<id>.pack (the batch's new chunks
// back to back), and each chunk row records (pack, off, size). A batch therefore costs: one
// write, one file fsync, one rename, one directory fsync, one WAL commit, however many chunks
// it carries. Rows with a NULL pack are the older one-file-per-chunk layout
// (live-vault/<hguid>/<fileId>.bzff) and are still read.
//
// BZ_VAULT_FSYNC=none skips the pack fsync (directory fsync and database commit stay). Only do
// that if power loss is handled some other way (UPS, ZFS).
const PACK_FSYNC = process.env.BZ_VAULT_FSYNC?.toLowerCase() !== 'none';

const legacyChunkPath = (hguid: string, fileId: string): string => path.join(vaultDir(), hguid, fileId + '.bzff');
const packPath = (hguid: string, pack: string): string => path.join(vaultDir(), hguid, 'packs', pack + '.pack');

/** True if the bytes a row points at are on disk (size check only; reads stay cheap). */
function chunkPresent(hguid: string, fileId: string, row: { size: number; pack: string | null; off: number | null }): boolean {
  try {
    if (row.pack === null) return fs.statSync(legacyChunkPath(hguid, fileId)).size === Number(row.size);
    return fs.statSync(packPath(hguid, row.pack)).size >= Number(row.off) + Number(row.size);
  } catch { return false; }
}

/** mkdir -p, and fsync each directory that had to be created (so the path itself is durable). */
function mkdirDurable(dir: string): void {
  const missing: string[] = [];
  for (let d = dir; !fs.existsSync(d); d = path.dirname(d)) missing.push(d);
  if (missing.length === 0) return;
  fs.mkdirSync(dir, { recursive: true });
  for (const d of missing) fsyncDir(path.dirname(d));
}

export type StoreResult =
  | { ok: true; stored: number; duplicates: number }
  | { ok: false; conflicts: Array<{ fileId: string; stamp: string; reason: string }> };

/**
 * The fguids this pod has accepted, with the SHA-1 of the body each arrived in. Production refuses
 * a batch whose fguid (the batch's time plus the target's cvt) it already accepted with HTTP 500
 * `interrupted, version: <v>, fguid: <fguid>`: CONFIRMED on Glaze's own uploads, where every batch
 * of a pass carried one time, so each target took the first batch and refused the rest (machine 2
 * flows, 2026-12-11). A byte-identical resend is accepted again (CONFIRMED once: the official
 * client's same body twice, 3 s apart, both 200), so the refusal is modelled on a different body
 * (INFERRED: the pod may key on the body, not only the fguid). Kept in memory; the fguid carries
 * the cvt, which is the target, so this is "per target".
 */
const acceptedFguids = new Map<string, string>();

/** True when the pod already accepted this fguid with a different body: it answers 500 `interrupted`. */
export function fguidTaken(hguid: string, fguid: string, bodySha1: string): boolean {
  const seen = acceptedFguids.get(`${hguid}|${fguid}`);
  return seen !== undefined && seen !== bodySha1;
}

export function noteAcceptedFguid(hguid: string, fguid: string, bodySha1: string): void {
  acceptedFguids.set(`${hguid}|${fguid}`, bodySha1);
}

export function forgetAcceptedFguids(): void { acceptedFguids.clear(); }

/** One chunk of a batch: its fileId, the header's 14-digit timestamp, its bytes and whole-chunk SHA-1. */
export interface IncomingChunk { fileId: string; stamp: string; bytes: Buffer; sha1: string }

/**
 * Store a validated batch as one unit. A chunk is keyed by (hguid, fileId, stamp): the fileId
 * plus the upload's timestamp, so every version of a path can reuse its fileId. A chunk whose
 * key already exists with the same size and SHA-1 is an idempotent re-upload and is accepted;
 * one that exists with different content is a conflict (two machines sharing an identity, or a
 * client reusing a timestamp), and the WHOLE batch is refused with nothing stored: the protocol's
 * unit of acknowledgement is the batch, so a partial accept would make the client believe the
 * conflicting chunk was stored.
 */
export function storeChunks(hguid: string, batchFguid: string, chunks: IncomingChunk[]): StoreResult {
  const { st: s } = conn();
  const conflicts: Array<{ fileId: string; stamp: string; reason: string }> = [];
  const seen = new Map<string, { size: number; sha1: string }>();
  const fresh: IncomingChunk[] = [];
  let duplicates = 0;
  for (const c of chunks) {
    const key = `${c.fileId}:${c.stamp}`;
    const prior = seen.get(key);
    if (prior) {
      if (prior.size !== c.bytes.length || prior.sha1 !== c.sha1) conflicts.push({ fileId: c.fileId, stamp: c.stamp, reason: 'repeated within the batch with different content' });
      else duplicates++;
      continue;
    }
    seen.set(key, { size: c.bytes.length, sha1: c.sha1 });
    const ex = s.getChunk.get(hguid, c.fileId, c.stamp) as { size: number; sha1: string; pack: string | null; off: number | null } | undefined;
    if (!ex) { fresh.push(c); continue; }
    if (Number(ex.size) !== c.bytes.length || ex.sha1 !== c.sha1) {
      conflicts.push({ fileId: c.fileId, stamp: c.stamp, reason: `already stored with different content (stored ${ex.size} bytes sha1 ${ex.sha1.slice(0, 12)}, sent ${c.bytes.length} bytes sha1 ${c.sha1.slice(0, 12)})` });
      continue;
    }
    duplicates++;
    // Identical re-upload: keep the row, but store the bytes again if they went missing on disk.
    if (!chunkPresent(hguid, c.fileId, ex)) fresh.push(c);
  }
  if (conflicts.length > 0) return { ok: false, conflicts };
  if (fresh.length === 0) return { ok: true, stored: 0, duplicates };

  const packs = path.join(vaultDir(), hguid, 'packs');
  mkdirDurable(packs);
  const pack = `${Date.now().toString(36)}-${rand(6)}`;
  const final = packPath(hguid, pack);
  const tmp = `${final}.tmp`;
  const offsets: number[] = [];
  let total = 0;
  for (const c of fresh) { offsets.push(total); total += c.bytes.length; }
  try {
    const fd = fs.openSync(tmp, 'w', 0o600);
    try {
      fs.writeSync(fd, Buffer.concat(fresh.map(c => c.bytes), total));
      if (PACK_FSYNC) fs.fsyncSync(fd);
    } finally { fs.closeSync(fd); }
    fs.renameSync(tmp, final);
    fsyncDir(packs); // the rename must be durable before a row points at the pack
    const now = Date.now();
    tx(() => {
      for (const [i, c] of fresh.entries()) s.upsertChunk.run(hguid, c.fileId, c.stamp, c.bytes.length, c.sha1, batchFguid, now, pack, offsets[i] ?? 0);
    });
  } catch (e) {
    fs.rmSync(tmp, { force: true });
    throw e;
  }
  return { ok: true, stored: fresh.length, duplicates };
}

/** `stamp` is the chunk header's 14-digit timestamp, or '' for a chunk stored before stamps keyed chunks. */
export function readChunk(hguid: string, fileId: string, stamp = ''): Buffer | null {
  const r = conn().st.getChunk.get(hguid, fileId, stamp) as { size: number; pack: string | null; off: number | null } | undefined;
  if (!r) return null;
  try {
    if (r.pack === null) return fs.readFileSync(legacyChunkPath(hguid, fileId));
    const fd = fs.openSync(packPath(hguid, r.pack), 'r');
    try {
      const buf = Buffer.allocUnsafe(Number(r.size));
      return fs.readSync(fd, buf, 0, buf.length, Number(r.off)) === buf.length ? buf : null;
    } finally { fs.closeSync(fd); }
  } catch { return null; }
}

function toChunk(r: { hguid: string; file_id: string; stamp: string; size: number; sha1: string; batch_fguid: string; stored_at: number }): ChunkRecord {
  return { hguid: r.hguid, fileId: r.file_id, stamp: r.stamp, size: Number(r.size), sha1: r.sha1, batchFguid: r.batch_fguid, storedAt: Number(r.stored_at) };
}

export function chunksForHost(hguid: string): ChunkRecord[] {
  return (conn().st.chunksForHost.all(hguid) as unknown as Parameters<typeof toChunk>[0][]).map(toChunk);
}

/** Highest fileId stored for a host (16-hex), or null if it has none: a taker-over's floor for new ids. */
export function maxFileId(hguid: string): { maxFileId: string | null; chunks: number } {
  const m = conn().st.maxFileId.get(hguid) as { m: string | null };
  const n = conn().st.countChunks.get(hguid) as { n: number };
  return { maxFileId: m.m, chunks: Number(n.n) };
}

// ---- blobs (glaze extension: envelope, meta, catalog segments) ----

const blobPath = (hguid: string, name: string): string =>
  path.join(vaultDir(), hguid, 'blobs', name.replaceAll('/', '__'));

type BlobRow = { hguid: string; name: string; size: number; sha256: string; updated_at: number };
const toBlob = (r: BlobRow): BlobRecord => ({ hguid: r.hguid, name: r.name, size: Number(r.size), sha256: r.sha256, updatedAt: Number(r.updated_at) });

export function putBlob(hguid: string, name: string, bytes: Buffer): BlobRecord {
  const p = blobPath(hguid, name);
  fs.mkdirSync(path.dirname(p), { recursive: true });
  const tmp = writeDurable(p, bytes);
  try { fs.renameSync(tmp, p); } catch (e) { fs.rmSync(tmp, { force: true }); throw e; } // atomic replace
  fsyncDir(path.dirname(p));
  const rec: BlobRecord = { hguid, name, size: bytes.length, sha256: crypto.createHash('sha256').update(bytes).digest('hex'), updatedAt: Date.now() };
  conn().st.upsertBlob.run(hguid, name, rec.size, rec.sha256, rec.updatedAt); // metadata after bytes
  return rec;
}

export function getBlob(hguid: string, name: string): { rec: BlobRecord; bytes: Buffer } | null {
  const rec = blobMeta(hguid, name);
  if (!rec) return null;
  try { return { rec, bytes: fs.readFileSync(blobPath(hguid, name)) }; } catch { return null; }
}

export function blobMeta(hguid: string, name: string): BlobRecord | null {
  const r = conn().st.getBlob.get(hguid, name) as unknown as BlobRow | undefined;
  return r ? toBlob(r) : null;
}

export function listBlobs(hguid: string): BlobRecord[] {
  return (conn().st.listBlobs.all(hguid) as unknown as BlobRow[]).map(toBlob);
}

export function deleteBlob(hguid: string, name: string): boolean {
  const r = conn().st.deleteBlob.run(hguid, name); // metadata first on delete: a recorded blob always has its bytes
  if (Number(r.changes) === 0) return false;
  fs.rmSync(blobPath(hguid, name), { force: true });
  return true;
}

/**
 * Debug view without secrets (no tokens or escrowed keys; accounts are in auth/store.ts).
 * Per-host chunk counts rather than every record: a real server holds hundreds of thousands.
 */
export function snapshot(): unknown {
  const { db: d } = conn();
  const hosts = d.prepare('SELECT hguid, account_id, last_sync FROM hosts').all() as unknown as Array<{ hguid: string; account_id: string; last_sync: number | null }>;
  const chunks = d.prepare('SELECT hguid, file_id, stamp, size, sha1, batch_fguid, stored_at FROM chunks ORDER BY hguid, file_id, stamp LIMIT 1000').all() as unknown as Parameters<typeof toChunk>[0][];
  const total = (d.prepare('SELECT COUNT(*) AS n FROM chunks').get() as { n: number }).n;
  return {
    hosts: hosts.map(h => ({ hguid: h.hguid, accountId: h.account_id, lastSync: h.last_sync === null ? null : Number(h.last_sync) })),
    chunks: chunks.map(toChunk), chunkCount: Number(total),
  };
}
