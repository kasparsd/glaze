// Helpers for the resilience scenarios: a seeded random source, client runs that can be killed
// (at a named failpoint or after a delay), and the invariants a backup must hold after any crash.

import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { DatabaseSync } from 'node:sqlite';
import { BIN, check, chunkRows, dataDir, OWNER_PASSWORD, restoreViaAccount, type TestIdentity } from './harness.ts';

/** mulberry32: a small seeded generator, so a failing run can be repeated with `E2E_SEED`. */
export function rng(seed: number): { next(): number; int(n: number): number; pick<T>(xs: readonly T[]): T; bytes(n: number): Buffer } {
  let a = seed >>> 0;
  const next = (): number => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  return {
    next,
    int: (n) => Math.floor(next() * n),
    pick: (xs) => xs[Math.floor(next() * xs.length)]!,
    bytes: (n) => {
      const b = Buffer.alloc(n);
      for (let i = 0; i < n; i++) b[i] = Math.floor(next() * 256);
      return b;
    },
  };
}

export const SEED = Number(process.env.E2E_SEED ?? 20261212);

export interface Run { status: number | null; signal: string | null; out: string; killed: boolean; ms: number }

const baseEnv = (env: Record<string, string>): NodeJS.ProcessEnv => ({ ...process.env, BZ_PASSWORD: '', BZ_CODE: '', BZCLIENT_SERVER: '', BZ_RECOVERY_KEY: '', ...env });

/** Run the client to the end. A process that dies from a signal has `status === null`. */
export function run(args: string[], data: string, env: Record<string, string> = {}, timeout = 120_000): Run {
  const t = Date.now();
  const r = spawnSync(BIN, ['--data', data, ...args], { encoding: 'utf8', env: baseEnv(env), timeout });
  return { status: r.status, signal: r.signal, out: (r.stdout ?? '') + (r.stderr ?? ''), killed: r.signal === 'SIGKILL', ms: Date.now() - t };
}

/** Run the client and `kill -9` it after `ms` unless it ends first. */
export function runKilledAfter(args: string[], data: string, ms: number, env: Record<string, string> = {}): Promise<Run> {
  return new Promise((resolve) => {
    const t = Date.now();
    const p = spawn(BIN, ['--data', data, ...args], { env: baseEnv(env), stdio: ['ignore', 'pipe', 'pipe'] });
    let out = '';
    p.stdout.on('data', (d: Buffer) => { out += d.toString(); });
    p.stderr.on('data', (d: Buffer) => { out += d.toString(); });
    let killed = false;
    const timer = setTimeout(() => { killed = true; p.kill('SIGKILL'); }, ms);
    p.on('exit', (status, signal) => { clearTimeout(timer); resolve({ status, signal, out, killed: killed && signal === 'SIGKILL', ms: Date.now() - t }); });
  });
}

/** Start the client, wait `afterMs`, run `during` (change a file, expire tokens, pause...), then wait for it to end. */
export async function runDuring(args: string[], data: string, env: Record<string, string>, afterMs: number, during: () => Promise<void> | void, killAfterMs?: number): Promise<Run> {
  const t = Date.now();
  const p = spawn(BIN, ['--data', data, ...args], { env: baseEnv(env), stdio: ['ignore', 'pipe', 'pipe'] });
  let out = '';
  p.stdout.on('data', (d: Buffer) => { out += d.toString(); });
  p.stderr.on('data', (d: Buffer) => { out += d.toString(); });
  const ended = new Promise<{ status: number | null; signal: string | null }>((resolve) => p.on('exit', (status, signal) => resolve({ status, signal })));
  await new Promise((r) => setTimeout(r, afterMs));
  await during();
  let killed = false;
  if (killAfterMs !== undefined) setTimeout(() => { killed = true; p.kill('SIGKILL'); }, killAfterMs);
  const { status, signal } = await ended;
  return { status, signal, out, killed: killed && signal === 'SIGKILL', ms: Date.now() - t };
}

/** Run with a failpoint (see packages/bzengine/src/failpoint.rs) and report whether it fired. */
export function runWithFailpoint(args: string[], data: string, spec: string, env: Record<string, string> = {}): Run & { reached: string[] } {
  const log = path.join(path.dirname(data), `failpoints-${crypto.randomBytes(3).toString('hex')}.log`);
  const r = run(args, data, { ...env, BZCLIENT_FAILPOINTS: spec, BZCLIENT_FAILPOINT_LOG: log });
  const reached = fs.existsSync(log) ? fs.readFileSync(log, 'utf8').split('\n').filter(Boolean) : [];
  return { ...r, reached };
}

const profileRoot = (data: string, profile = 'default'): string => path.join(data, 'profiles', profile);
const indexPath = (data: string): string => path.join(profileRoot(data), 'index.sqlite');

export function clientDb<T>(data: string, f: (db: DatabaseSync) => T): T {
  const db = new DatabaseSync(indexPath(data), { readOnly: true });
  try { return f(db); } finally { db.close(); }
}
type Row = Record<string, string | number | bigint | null | Uint8Array>;
const all = (db: DatabaseSync, sql: string, ...p: Array<string | number>): Row[] => db.prepare(sql).all(...p) as Row[];

/** Server side: the combs it holds, by name, with sizes (blobs `bzcomb/...`). */
export function serverCombs(hguid: string): Map<string, number> {
  const db = new DatabaseSync(path.join(dataDir, 'live.db'), { readOnly: true });
  try {
    const m = new Map<string, number>();
    for (const r of db.prepare("SELECT name, size FROM blobs WHERE hguid=? AND name LIKE 'bzcomb/%'").all(hguid) as Array<{ name: string; size: number }>) m.set(r.name, r.size);
    return m;
  } finally { db.close(); }
}
function serverDup(hguid: string): string[] {
  const db = new DatabaseSync(path.join(dataDir, 'live.db'), { readOnly: true });
  try {
    return (db.prepare('SELECT batch_fguid FROM chunks WHERE hguid=? GROUP BY batch_fguid HAVING COUNT(DISTINCT stamp) > 1').all(hguid) as Array<{ batch_fguid: string }>).map((r) => r.batch_fguid);
  } finally { db.close(); }
}

/** Nothing the index calls uploaded may be missing on the server: the cost of a wrong "uploaded" is a lost file. */
export function claims(data: string, hguid: string): string[] {
  const bad: string[] = [];
  const server = new Set(chunkRows(hguid).map((r) => `${r.file_id}/${r.stamp}`));
  clientDb(data, (db) => {
    for (const f of all(db, 'SELECT path FROM files WHERE state = 1 AND deleted_at IS NULL')) {
      const c = all(db, 'SELECT file_id, stamp FROM chunks WHERE path=? ORDER BY uploaded_at DESC, rowid DESC LIMIT 1', String(f.path))[0];
      if (!c) continue;
      const id = BigInt(c.file_id as number | bigint).toString(16).padStart(16, '0');
      if (!server.has(`${id}/${String(c.stamp)}`)) bad.push(`recorded as uploaded but not on the server: ${String(f.path)}`);
    }
  });
  return bad;
}

export interface Watch { combSizes: Map<string, number> }
export const newWatch = (): Watch => ({ combSizes: new Map() });

/**
 * What must hold after any crash, before the next pass has repaired anything: the index opens and
 * is intact, no fguid names two batches, no comb on the server shrank. Returns the problems.
 */
export function safety(data: string, hguid: string, w: Watch): string[] {
  const bad: string[] = [];
  try {
    clientDb(data, (db) => {
      const ic = all(db, 'PRAGMA integrity_check').map((r) => String(Object.values(r)[0]));
      if (ic.join() !== 'ok') bad.push(`index integrity_check: ${ic.slice(0, 3).join('; ')}`);
      const dup = all(db, 'SELECT batch_fguid FROM chunks GROUP BY batch_fguid HAVING COUNT(DISTINCT stamp) > 1');
      if (dup.length) bad.push(`client index: ${dup.length} fguid(s) shared by batches with different stamps`);
    });
  } catch (e) { bad.push(`index unreadable: ${(e as Error).message}`); }
  try { bad.push(...claims(data, hguid)); } catch { /* an unreadable index is reported above */ }
  const dup = serverDup(hguid);
  if (dup.length) bad.push(`server: ${dup.length} fguid(s) shared by batches with different stamps`);
  for (const [name, size] of serverCombs(hguid)) {
    const before = w.combSizes.get(name);
    if (before !== undefined && size < before) bad.push(`comb ${name} shrank on the server: ${before} -> ${size}`);
    w.combSizes.set(name, Math.max(before ?? 0, size));
  }
  return bad;
}

/**
 * What must hold once a clean pass has run after the crashes: every file on disk is recorded as
 * uploaded and the server holds the chunk of its current version; each day's log was published as
 * a comb of the size the client recorded; the server has no comb the client does not know of.
 */
export function converged(data: string, hguid: string, files: string[], comb: boolean): string[] {
  const bad: string[] = [];
  const server = new Set(chunkRows(hguid).map((r) => `${r.file_id}/${r.stamp}`));
  clientDb(data, (db) => {
    for (const p of files) {
      const f = all(db, 'SELECT state, deleted_at FROM files WHERE path=?', p)[0];
      if (!f) { bad.push(`lost: ${p} is not in the index`); continue; }
      if (f.deleted_at !== null) { bad.push(`${p} is marked deleted but is on disk`); continue; }
      if (f.state !== 1) { bad.push(`${p} is not uploaded (state ${String(f.state)})`); continue; }
      const c = all(db, 'SELECT file_id, stamp FROM chunks WHERE path=? ORDER BY uploaded_at DESC, rowid DESC LIMIT 1', p)[0];
      if (c) {
        const id = BigInt(c.file_id as number | bigint).toString(16).padStart(16, '0');
        if (!server.has(`${id}/${String(c.stamp)}`)) bad.push(`${p}: the server lacks chunk ${id}/${String(c.stamp)}`);
      }
    }
    if (comb) {
      const held = serverCombs(hguid);
      for (const r of all(db, "SELECT k, v FROM done_meta WHERE k LIKE 'comb:%'")) {
        const day = String(r.k).slice(5);
        const sent = JSON.parse(String(r.v)) as { comb_len: number };
        const name = [...held.keys()].filter((n) => n.startsWith(`bzcomb/bz_comb_${day}_`)).sort().at(-1);
        if (!name) { bad.push(`no comb on the server for ${day}`); continue; }
        if (held.get(name) !== sent.comb_len) bad.push(`comb ${name}: server ${String(held.get(name))} bytes, client recorded ${sent.comb_len}`);
      }
      const days = all(db, 'SELECT DISTINCT day FROM done_log').map((r) => String(r.day));
      for (const d of days) if (![...held.keys()].some((n) => n.startsWith(`bzcomb/bz_comb_${d}_`))) bad.push(`log day ${d} has no comb on the server`);
    }
  });
  return bad;
}

/** Restore `from` through the account into a fresh directory and byte-compare every listed file. */
export async function restoreMatches(hguid: string, from: string, files: string[], to: string): Promise<string[]> {
  const r = await restoreViaAccount(hguid, from, to);
  const bad: string[] = [];
  if (!r.ok) { bad.push(`restore-account failed: ${r.out.split('\n').filter((l) => !l.startsWith('restored ')).slice(0, 12).join(' | ').slice(0, 1500)}`); return bad; }
  for (const f of files) {
    const got = path.join(to, ...f.split(path.sep).filter(Boolean));
    if (!fs.existsSync(got)) bad.push(`restore lacks ${f}`);
    else if (!fs.readFileSync(got).equals(fs.readFileSync(f))) bad.push(`restore differs for ${f}`);
  }
  return bad;
}

export function expectNone(problems: string[], what: string): void {
  check(problems.length === 0, what, problems.join('\n'));
}
export { OWNER_PASSWORD, type TestIdentity };

/** The newest stamp (as unix seconds) among the chunks the server holds for a host. */
export function newestServerStamp(hguid: string): number {
  const rows = chunkRows(hguid);
  const top = rows.map((r) => r.stamp).sort().at(-1);
  if (!top) return 0;
  return Date.UTC(+top.slice(0, 4), +top.slice(4, 6) - 1, +top.slice(6, 8), +top.slice(8, 10), +top.slice(10, 12), +top.slice(12, 14)) / 1000;
}
/** The client's `last_upload_stamp` mark, in unix seconds (null before the first upload). */
export function lastUploadStamp(data: string): number | null {
  return clientDb(data, (db) => {
    const r = db.prepare("SELECT v FROM meta WHERE k='last_upload_stamp'").get() as { v: number } | undefined;
    return r ? Number(r.v) : null;
  });
}
/** Set the mark, as a client whose clock ran ahead would have left it. */
export function setLastUploadStamp(data: string, secs: number): void {
  const db = new DatabaseSync(indexPath(data));
  try { db.prepare("INSERT INTO meta(k, v) VALUES ('last_upload_stamp', ?) ON CONFLICT(k) DO UPDATE SET v = excluded.v").run(secs); } finally { db.close(); }
}
/** The health conditions `status --all --json` reports for the default backup. */
export function health(data: string): Array<{ condition: string; detail: string; kind: string }> {
  const r = run(['status', '--all', '--json'], data);
  return (JSON.parse(r.out) as { backups: Array<{ health: Array<{ condition: string; detail: string; kind: string }> }> }).backups[0]!.health;
}
export function counts(data: string): { uploaded: number; pending: number; rejected: number; files: number } {
  const r = run(['status', '--all', '--json'], data);
  return (JSON.parse(r.out) as { backups: Array<{ uploaded: number; pending: number; rejected: number; files: number }> }).backups[0]!;
}
