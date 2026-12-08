// livestore.ts — durable state for the LIVE protocol surface (the flow real clients speak:
// b2_create_session → present_credentials → at_install_time_add_host → sync_host_info →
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

export interface User { email: string; accountId: string; salt: string; passwordHash: string; createdAt: number }
export type Stage = 'password' | 'totp' | 'done';
export interface Session { token: string; email: string; accountId: string | null; stage: Stage; createdAt: number }
export interface LiveHost {
  hguid: string; accountId: string; nqhost: string; license: string;
  /** PKCS#1 PEM escrowed inline at registration, exactly as the protocol sends it. */
  privateKey: string; version: string; registeredAt: number; lastSync: number | null;
}
export interface WriteToken { token: string; hguid: string; accountId: string; cvt: string; expiresAt: number }
export interface ChunkRecord { hguid: string; fileId: string; size: number; sha1: string; batchFguid: string; storedAt: number }

interface DB {
  users: Record<string, User>;              // by email
  sessions: Record<string, Session>;        // by token
  hosts: Record<string, LiveHost>;          // by hguid
  writeTokens: Record<string, WriteToken>;  // by token
  chunks: Record<string, ChunkRecord>;      // by `${hguid}:${fileId}`
  cvtVersion: number;
}

const empty = (): DB => ({ users: {}, sessions: {}, hosts: {}, writeTokens: {}, chunks: {}, cvtVersion: 1 });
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
const hashPassword = (password: string, salt: string): string =>
  crypto.scryptSync(password, salt, 32).toString('hex');

// ---- users / sessions ----

export function user(email: string): User | null { return db.users[email.toLowerCase()] ?? null; }

export function createUser(email: string, password: string): User {
  const salt = rand(16);
  const u: User = { email: email.toLowerCase(), accountId: rand(6), salt, passwordHash: hashPassword(password, salt), createdAt: Date.now() };
  db.users[u.email] = u;
  persist();
  return u;
}

export function checkPassword(u: User, password: string): boolean {
  const want = Buffer.from(u.passwordHash, 'hex');
  const got = Buffer.from(hashPassword(password, u.salt), 'hex');
  return want.length === got.length && crypto.timingSafeEqual(want, got);
}

export function createSession(email: string): Session {
  const s: Session = { token: 'sess_' + rand(24), email: email.toLowerCase(), accountId: null, stage: 'password', createdAt: Date.now() };
  db.sessions[s.token] = s;
  persist();
  return s;
}
export function session(token: string | undefined): Session | null { return (token && db.sessions[token]) || null; }
export function advanceSession(s: Session, stage: Stage, accountId: string | null): void {
  s.stage = stage; s.accountId = accountId; persist();
}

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

/** Debug view without secrets (no password hashes, tokens or escrowed keys). */
export function snapshot(): unknown {
  return {
    users: Object.values(db.users).map(u => ({ email: u.email, accountId: u.accountId })),
    hosts: Object.values(db.hosts).map(h => ({ hguid: h.hguid, accountId: h.accountId, lastSync: h.lastSync })),
    chunks: Object.values(db.chunks),
  };
}
