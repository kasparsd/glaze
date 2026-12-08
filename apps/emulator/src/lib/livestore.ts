// livestore.ts — durable state for the LIVE protocol surface (the flow real clients speak:
// (sign-in state lives in src/auth) at_install_time_add_host → sync_host_info →
// get_b1_upload_urls → upload_batch_of_files). Kept apart from the legacy stand-in store so the
// stand-in surface can be deleted without touching this.
//
// Multi-tenant by construction: every host (hguid) belongs to one account, every write token is
// bound to one host, and stored chunks are keyed by (hguid, fileId) — a token can only ever
// write or read its own host's chunks.

import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';

const DATA_DIR = process.env.BZ_DATA_DIR || '/data';
const DB_FILE = path.join(DATA_DIR, 'live.json');
const VAULT_DIR = path.join(DATA_DIR, 'live-vault');

export interface LiveHost {
  hguid: string; accountId: string; nqhost: string; license: string;
  /** PKCS#1 PEM escrowed inline at registration, exactly as the protocol sends it. */
  privateKey: string; version: string; registeredAt: number; lastSync: number | null;
}
export interface WriteToken { token: string; hguid: string; accountId: string; cvt: string; expiresAt: number }
export interface ChunkRecord { hguid: string; fileId: string; size: number; sha1: string; batchFguid: string; storedAt: number }

export interface BlobRecord { hguid: string; name: string; size: number; sha256: string; updatedAt: number }

interface DB {
  hosts: Record<string, LiveHost>;          // by hguid
  writeTokens: Record<string, WriteToken>;  // by token
  chunks: Record<string, ChunkRecord>;      // by `${hguid}:${fileId}`
  blobs: Record<string, BlobRecord>;        // by `${hguid}:${name}` (glaze extension, recovery.md §3)
  cvtVersion: number;
}

const empty = (): DB => ({ hosts: {}, writeTokens: {}, chunks: {}, blobs: {}, cvtVersion: 1 });
let db: DB = empty();

export function init(): void {
  fs.mkdirSync(VAULT_DIR, { recursive: true });
  if (fs.existsSync(DB_FILE)) {
    try { db = { ...empty(), ...(JSON.parse(fs.readFileSync(DB_FILE, 'utf8')) as Partial<DB>) }; } catch { /* start fresh */ }
  }
  persist();
}

function persist(): void {
  const tmp = DB_FILE + '.tmp';
  fs.writeFileSync(tmp, JSON.stringify(db, null, 2));
  fs.renameSync(tmp, DB_FILE); // atomic: a crash never leaves a half-written state file
}

const rand = (n: number): string => crypto.randomBytes(n).toString('hex');

// ---- hosts ----

export function host(hguid: string): LiveHost | null { return db.hosts[hguid] ?? null; }
export function registerHost(h: Omit<LiveHost, 'license' | 'registeredAt' | 'lastSync'>): LiveHost {
  const existing = db.hosts[h.hguid];
  if (existing && existing.accountId !== h.accountId) throw new Error('hguid belongs to another account');
  const rec: LiveHost = { ...h, license: existing?.license ?? 'lic_' + rand(8), registeredAt: Date.now(), lastSync: null };
  db.hosts[h.hguid] = rec;
  persist();
  return rec;
}
export function touchHost(hguid: string): void { const h = db.hosts[hguid]; if (h) { h.lastSync = Date.now(); persist(); } }

// ---- write tokens (bz_auth_token) ----

const TOKEN_TTL_MS = 24 * 3600 * 1000;

/** cvt = `c<cluster>_v<7-digit vault>_t<4-digit tome>`; one vault/tome on this server. */
export function currentCvt(): string { return `c000_v${String(db.cvtVersion).padStart(7, '0')}_t0001`; }

export function mintWriteToken(h: LiveHost): WriteToken {
  const now = Date.now();
  for (const [k, t] of Object.entries(db.writeTokens)) if (t.expiresAt < now) delete db.writeTokens[k];
  const t: WriteToken = { token: '1_' + rand(24), hguid: h.hguid, accountId: h.accountId, cvt: currentCvt(), expiresAt: now + TOKEN_TTL_MS };
  db.writeTokens[t.token] = t;
  persist();
  return t;
}
export function writeToken(token: string | undefined): WriteToken | null {
  const t = token ? db.writeTokens[token] : undefined;
  return t && t.expiresAt > Date.now() ? t : null;
}

// ---- chunks ----

const chunkPath = (hguid: string, fileId: string): string => path.join(VAULT_DIR, hguid, fileId + '.bzff');

export function storeChunks(hguid: string, batchFguid: string, chunks: Array<{ fileId: string; bytes: Buffer; sha1: string }>): void {
  fs.mkdirSync(path.join(VAULT_DIR, hguid), { recursive: true });
  for (const c of chunks) {
    const p = chunkPath(hguid, c.fileId);
    fs.writeFileSync(p + '.tmp', c.bytes);
    fs.renameSync(p + '.tmp', p);
    db.chunks[`${hguid}:${c.fileId}`] = { hguid, fileId: c.fileId, size: c.bytes.length, sha1: c.sha1, batchFguid, storedAt: Date.now() };
  }
  persist(); // metadata after bytes: a recorded chunk always has its bytes on disk
}

export function readChunk(hguid: string, fileId: string): Buffer | null {
  if (!db.chunks[`${hguid}:${fileId}`]) return null;
  const p = chunkPath(hguid, fileId);
  return fs.existsSync(p) ? fs.readFileSync(p) : null;
}

export function chunksForHost(hguid: string): ChunkRecord[] {
  return Object.values(db.chunks).filter(c => c.hguid === hguid);
}

// ---- blobs (glaze extension: envelope, meta, catalog segments) ----

const blobPath = (hguid: string, name: string): string =>
  path.join(VAULT_DIR, hguid, 'blobs', name.replaceAll('/', '__'));

export function putBlob(hguid: string, name: string, bytes: Buffer): BlobRecord {
  const p = blobPath(hguid, name);
  fs.mkdirSync(path.dirname(p), { recursive: true });
  const tmp = `${p}.${rand(4)}.tmp`;
  fs.writeFileSync(tmp, bytes);
  fs.renameSync(tmp, p); // atomic replace
  const rec: BlobRecord = { hguid, name, size: bytes.length, sha256: crypto.createHash('sha256').update(bytes).digest('hex'), updatedAt: Date.now() };
  db.blobs[`${hguid}:${name}`] = rec;
  persist(); // metadata after bytes
  return rec;
}

export function getBlob(hguid: string, name: string): { rec: BlobRecord; bytes: Buffer } | null {
  const rec = db.blobs[`${hguid}:${name}`];
  if (!rec) return null;
  try { return { rec, bytes: fs.readFileSync(blobPath(hguid, name)) }; } catch { return null; }
}

export function blobMeta(hguid: string, name: string): BlobRecord | null { return db.blobs[`${hguid}:${name}`] ?? null; }

export function listBlobs(hguid: string): BlobRecord[] {
  return Object.values(db.blobs).filter(b => b.hguid === hguid).sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
}

export function deleteBlob(hguid: string, name: string): boolean {
  const key = `${hguid}:${name}`;
  if (!db.blobs[key]) return false;
  delete db.blobs[key];
  persist(); // metadata first on delete: a recorded blob always has its bytes
  fs.rmSync(blobPath(hguid, name), { force: true });
  return true;
}

export function hostsForAccount(accountId: string): LiveHost[] {
  return Object.values(db.hosts).filter(h => h.accountId === accountId);
}

/** Debug view without secrets (no tokens or escrowed keys; accounts are in auth/store.ts). */
export function snapshot(): unknown {
  return {
    hosts: Object.values(db.hosts).map(h => ({ hguid: h.hguid, accountId: h.accountId, lastSync: h.lastSync })),
    chunks: Object.values(db.chunks),
  };
}
