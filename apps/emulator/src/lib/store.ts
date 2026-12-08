// store.ts — tiny persistent state for the emulator.
// Accounts / hosts / PEKs in a JSON file; vault objects (bzff) as files on disk.

import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';

const DATA_DIR = process.env.BZ_DATA_DIR || '/data';
const DB_FILE = path.join(DATA_DIR, 'state.json');
const VAULT_DIR = path.join(DATA_DIR, 'vault');
const LOG_DIR = path.join(DATA_DIR, 'clientlogs');

export interface Account {
  accountId: string;
  email: string;
  groupId: string | null;
  region: string;
  token: string;
  pek: string | null;
  createdAt: number;
  synthetic?: boolean;
}
export interface Host {
  hostGuid: string;
  accountId: string;
  name: string;
  os: string;
  lastSync: number | null;
  extras: unknown;
  // 10.0.0+ PEK change (api/set_pek / api/set_pek_group): the client's opaque `data` blob.
  // The emulator cannot (and does not try to) decrypt it; it records the latest one per host.
  pekData?: { data: string; clusterNum: string; version: string; groupId?: string; at: number } | null;
  // Surfaced as sync_host_info's safety_frozen attribute (10.0.2+ clients read it via XPath).
  safetyFrozen?: boolean;
}
export interface StoredFile {
  fguid: string;
  hostGuid?: string;
  sha1: string;        // plaintext content SHA-1 (from the emulator's stand-in fguid)
  bodySha1?: string;   // SHA-1 of the encoded bzff object (integrity)
  size: number;
  name: string;
  vault: string;
  storedAt: number;
}
interface DB {
  accounts: Record<string, Account>;
  hosts: Record<string, Host>;
  files: Record<string, StoredFile>;
  counters: { fileId: number; hguid: number; fguid: number };
}

function ensureDirs(): void {
  for (const d of [DATA_DIR, VAULT_DIR, LOG_DIR]) fs.mkdirSync(d, { recursive: true });
}

let db: DB = {
  accounts: {},
  hosts: {},
  files: {},
  counters: { fileId: 1, hguid: 1, fguid: 1 }
};

export function init(): void {
  ensureDirs();
  if (fs.existsSync(DB_FILE)) {
    try { db = JSON.parse(fs.readFileSync(DB_FILE, 'utf8')) as DB; } catch { /* start fresh */ }
  }
  persist();
}

function persist(): void {
  fs.writeFileSync(DB_FILE, JSON.stringify(db, null, 2));
}

export const rand = (n = 16): string => crypto.randomBytes(n).toString('hex');

// ---- accounts ----
export function createAccount({ email, groupId, region }: { email: string; groupId?: string; region?: string }): Account {
  const accountId = rand(8);
  const token = 'bz_v5_' + rand(24);
  const acct: Account = { accountId, email, groupId: groupId ?? null, region: region ?? 'us-west', token, pek: null, createdAt: Date.now() };
  db.accounts[accountId] = acct;
  persist();
  return acct;
}
export function accountByToken(token: string | undefined | null): Account | null {
  if (!token) return null;
  return Object.values(db.accounts).find(a => a.token === token) ?? null;
}
export function accountById(accountId: string): Account | null { return db.accounts[accountId] ?? null; }
export function accountByEmail(email: string): Account | null {
  return Object.values(db.accounts).find(a => a.email === email) ?? null;
}
export function setPek(accountId: string, pekPublicKeyPem: string): void {
  const a = db.accounts[accountId];
  if (a) { a.pek = pekPublicKeyPem; persist(); }
}

// ---- hosts ----
export function addHost(accountId: string, { name, os }: { name?: string; os?: string }): Host {
  const hostGuid = 'h' + String(db.counters.hguid++).padStart(39, '0');
  const host: Host = { hostGuid, accountId, name: name ?? 'unnamed', os: os ?? 'mac', lastSync: null, extras: null };
  db.hosts[hostGuid] = host;
  persist();
  return host;
}
export function getHost(hostGuid: string): Host | null { return db.hosts[hostGuid] ?? null; }
export function syncHost(hostGuid: string, info: Partial<Host>): Host | null {
  const h = db.hosts[hostGuid];
  if (h) { Object.assign(h, info, { lastSync: Date.now() }); persist(); }
  return h ?? null;
}

export function setHostPekData(hostGuid: string, rec: NonNullable<Host['pekData']>): Host | null {
  const h = db.hosts[hostGuid];
  if (h) { h.pekData = rec; persist(); }
  return h ?? null;
}

// ---- id allocation ----
export function allocFguids(n: number): string[] {
  const out: string[] = [];
  for (let i = 0; i < n; i++) out.push('f' + String(db.counters.fguid++).padStart(39, '0'));
  persist();
  return out;
}
export function allocHguids(n: number): string[] {
  const out: string[] = [];
  for (let i = 0; i < n; i++) out.push('h' + String(db.counters.hguid++).padStart(39, '0'));
  persist();
  return out;
}
export function nextFileId(): number { const id = db.counters.fileId++; persist(); return id; }

// ---- vault / files ----
/** Total stored catalog bytes for one host (what `filecheck` compares the client's report against). */
export function combBytesForHost(hostGuid: string): number {
  return listFilesForHost(hostGuid).reduce((n, f) => n + f.size, 0);
}
export function storeBzff(fguid: string, buf: Buffer, meta: Partial<StoredFile>): StoredFile {
  fs.writeFileSync(path.join(VAULT_DIR, fguid + '.bzff'), buf);
  const rec: StoredFile = {
    fguid, vault: meta.vault ?? 'vault000', storedAt: Date.now(),
    sha1: meta.sha1 ?? '', bodySha1: meta.bodySha1, size: meta.size ?? buf.length,
    name: meta.name ?? fguid, hostGuid: meta.hostGuid
  };
  db.files[fguid] = rec;
  persist();
  return rec;
}
export function readBzff(fguid: string): Buffer | null {
  const p = path.join(VAULT_DIR, fguid + '.bzff');
  return fs.existsSync(p) ? fs.readFileSync(p) : null;
}
export function listFilesForHost(hostGuid: string | undefined): StoredFile[] {
  return Object.values(db.files).filter(f => f.hostGuid === hostGuid);
}
export function combInventory(hostGuid: string | undefined): Array<Pick<StoredFile, 'fguid' | 'sha1' | 'size' | 'name'>> {
  return listFilesForHost(hostGuid).map(f => ({ fguid: f.fguid, sha1: f.sha1, size: f.size, name: f.name }));
}

// ---- client logs / healing ----
export function writeClientLog(name: string, buf: Buffer): void {
  fs.writeFileSync(path.join(LOG_DIR, Date.now() + '_' + name), buf);
}

export function snapshot(): DB { return structuredClone(db); }
