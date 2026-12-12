// Shared test harness: one emulator, one client state directory and one temp tree per process.
// A scenario runs in its own process (e2e/run.ts), so these module-level values are its own.

import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import { createServer } from 'node:net';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { DatabaseSync } from 'node:sqlite';
import { bestCompare, loadFixtures } from './shapes.ts';

export const ROOT = path.resolve(import.meta.dirname, '..', '..');

// The client runs through spawnSync, which blocks this event loop. A pooled keep-alive socket can
// sit idle past the server's timeout meanwhile, and the next request then lands on a socket the
// server already closed ("other side closed", ECONNRESET, EPIPE). Retry such a request once, on a
// fresh connection. Every request this test repeats is safe to send twice.
export const fetch: typeof globalThis.fetch = async (input, init) => {
  try {
    return await globalThis.fetch(input, init);
  } catch (e) {
    const code = (e as { cause?: { code?: string } }).cause?.code;
    if (code !== 'ECONNRESET' && code !== 'EPIPE' && code !== 'UND_ERR_SOCKET') throw e;
    return globalThis.fetch(input, init);
  }
};
export const BIN = process.env.BZCLIENT_BIN
  || path.join(ROOT, 'target', 'debug', process.platform === 'win32' ? 'bzclient.exe' : 'bzclient');
// The probe asks the OS, which depends on the terminal that launched this run; pin it.
process.env.BZCLIENT_FULL_DISK_ACCESS = 'granted';
export const OWNER_PASSWORD = 'pw-1';
export const OWNER_TOTP_SECRET = 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP'; // base32

// RFC 6238 (HMAC-SHA1, 6 digits, 30 s). The server refuses a step it has already accepted, so
// each signin takes a code for a later step than the last one used: the current step, or the next
// one (inside the server's ±1 window) — waiting for the clock only if neither is free.
export function b32decode(s: string): Buffer {
  const A = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
  let bits = 0, v = 0;
  const out: number[] = [];
  for (const ch of s) { v = (v << 5) | A.indexOf(ch); bits += 5; if (bits >= 8) { out.push((v >>> (bits - 8)) & 255); bits -= 8; } }
  return Buffer.from(out);
}
export function totpAt(step: number): string {
  const ctr = Buffer.alloc(8);
  ctr.writeBigUInt64BE(BigInt(step));
  const h = crypto.createHmac('sha1', b32decode(OWNER_TOTP_SECRET)).update(ctr).digest();
  const o = h[h.length - 1]! & 15;
  return String((h.readUInt32BE(o) & 0x7fffffff) % 1_000_000).padStart(6, '0');
}
let lastStep = 0;
export async function nextTotp(): Promise<string> {
  const now = () => Math.floor(Date.now() / 30_000);
  const step = Math.max(now(), lastStep + 1);
  while (step > now() + 1) await new Promise((r) => setTimeout(r, 500));
  lastStep = step;
  return totpAt(step);
}

if (!fs.existsSync(BIN)) {
  console.error(`bzclient not found at ${BIN} — run \`cargo build -p bzclient\` first`);
  process.exit(1);
}

let failures = 0;
export const getFailures = (): number => failures;
export function check(cond: unknown, msg: string, detail = ''): void {
  if (cond) { console.log('ok   ' + msg); return; }
  failures++;
  console.log('FAIL ' + msg + (detail ? '\n' + detail.replace(/^/gm, '     | ') : ''));
}

// Not the system temp directory: on macOS and Windows that is a folder backups always skip.
fs.mkdirSync(path.join(ROOT, 'target', 'tmp'), { recursive: true });
export const tmp = fs.mkdtempSync(path.join(ROOT, 'target', 'tmp', 'glaze-e2e-'));
export const dataDir = path.join(tmp, 'server');
export const state = path.join(tmp, 'client');
export const tree = path.join(tmp, 'tree');
export const photos = path.join(tmp, 'photos');
for (const d of [tree, photos]) fs.mkdirSync(d, { recursive: true });

export const port: number = await new Promise((resolve) => {
  const s = createServer().listen(0, '127.0.0.1', () => {
    const p = (s.address() as { port: number }).port;
    s.close(() => resolve(p));
  });
});
/**
 * The URL the client uses. With E2E_TOXIPROXY_API set it is a Toxiproxy listener in front of this
 * scenario's emulator (created by startServer), so network faults can be scripted; everything the
 * scenario and the client send goes through it. Otherwise it is the emulator itself.
 */
export let URL_ = `http://127.0.0.1:${port}`;
export const TOXI = process.env.E2E_TOXIPROXY_API;
let proxyName: string | null = null;

async function toxi(method: string, p: string, body?: unknown): Promise<Response> {
  return await fetch(`${TOXI}${p}`, { method, headers: { 'content-type': 'application/json' }, ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
}
async function createProxy(): Promise<void> {
  // The listener's port range is published by e2e/docker-compose.yml; the upstream is this process's host as the proxy sees it.
  const [lo, hi] = (process.env.E2E_PROXY_PORTS ?? '28000-28099').split('-').map(Number) as [number, number];
  proxyName = `glaze-e2e-${port}`;
  for (let i = 0; i < 200; i++) {
    const pp = lo + Math.floor(Math.random() * (hi - lo + 1));
    const r = await toxi('POST', '/proxies', { name: proxyName, listen: `0.0.0.0:${pp}`, upstream: `${process.env.E2E_PROXY_UPSTREAM_HOST ?? 'host.docker.internal'}:${port}`, enabled: true });
    if (r.ok) { URL_ = `http://${process.env.E2E_PROXY_CLIENT_HOST ?? '127.0.0.1'}:${pp}`; return; }
    const why = await r.text();
    if (r.status !== 409 && !/address already in use/.test(why)) throw new Error(`toxiproxy refused the proxy: ${r.status} ${why}`);
    if (r.status === 409) await toxi('DELETE', `/proxies/${proxyName}`); // a name left by an earlier run; a taken port tries the next one
  }
  throw new Error('no free toxiproxy port');
}
/** Add a toxic (latency, bandwidth, limit_data, reset_peer, timeout, slow_close) to this scenario's proxy. */
export async function addToxic(name: string, type: string, attributes: Record<string, number>, stream: 'upstream' | 'downstream' = 'downstream'): Promise<void> {
  if (!proxyName) throw new Error('no proxy: set E2E_TOXIPROXY_API');
  const r = await toxi('POST', `/proxies/${proxyName}/toxics`, { name, type, stream, toxicity: 1, attributes });
  if (!r.ok) throw new Error(`toxic ${name} refused: ${r.status} ${await r.text()}`);
}
export async function removeToxic(name: string): Promise<void> {
  if (proxyName) await toxi('DELETE', `/proxies/${proxyName}/toxics/${name}`);
}

let server: ChildProcess | null = null;
export async function startServer(): Promise<void> {
  if (TOXI && !proxyName) await createProxy(); // kept across a restart: the client has its URL
  server = spawn(process.execPath, ['src/server.ts'], {
    cwd: path.join(ROOT, 'apps', 'emulator'),
    env: { ...process.env, BZ_TIER: 'all', BZ_DEBUG: '1', PORT: String(port), BZ_DATA_DIR: dataDir, BZ_PUBLIC_URL: URL_, BZ_AUTH_MODE: 'owner', BZ_DEBUG_JOURNAL_FILE: path.join(tmp, 'journal.ndjson'), BZ_OWNER_PASSWORD: OWNER_PASSWORD, BZ_OWNER_TOTP_SECRET: OWNER_TOTP_SECRET, LOG_FORMAT: 'tiny' },
    stdio: ['ignore', 'ignore', 'inherit'],
  });
  for (let i = 0; i < 100; i++) {
    try { if ((await fetch(`${URL_}/healthz`)).ok) return; } catch { /* not up yet */ }
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error('emulator did not start');
}
/** Remove this scenario's proxy (the end of the scenario; a server restart keeps it). */
export async function closeProxy(): Promise<void> {
  if (proxyName) { await toxi('DELETE', `/proxies/${proxyName}`).catch(() => {}); proxyName = null; }
}
export async function stopServer(): Promise<void> {
  if (!server) return;
  const s = server;
  server = null;
  await new Promise<void>((resolve) => { s.once('exit', () => resolve()); s.kill(); });
}

export function bz(args: string[], env: Record<string, string> = {}, data = state): { ok: boolean; out: string } {
  const r = spawnSync(BIN, ['--data', data, ...args], {
    encoding: 'utf8',
    env: { ...process.env, BZ_PASSWORD: '', BZ_CODE: '', BZCLIENT_SERVER: '', BZ_RECOVERY_KEY: '', ...env },
    timeout: 120_000,
  });
  return { ok: r.status === 0, out: (r.stdout ?? '') + (r.stderr ?? '') };
}

export const sameBytes = (a: string, b: string): boolean => fs.readFileSync(a).equals(fs.readFileSync(b));
export interface TestIdentity {
  hguid: string;
  account_id: string;
  auth_token: string;
  endpoints: { b2_session_url: string; ca_base_url: string; b2_api_url: string; cluster_hosts: boolean };
}
export const identity = (prefix: string) =>
  JSON.parse(fs.readFileSync(path.join(state, 'profiles', prefix, 'live-identity.json'), 'utf8')) as TestIdentity;

/** Mint a write token for a profile's host directly (as the client does): multipart sync_host_info. */
export async function writeToken(id: TestIdentity): Promise<string> {
  const form = new FormData();
  form.set('hguid', id.hguid);
  form.set('bzchk', '1234');
  const res = await fetch(`${URL_}/api/sync_host_info`, { method: 'POST', headers: { authorization: id.auth_token }, body: form });
  return /bz_auth_token="([^"]+)"/.exec(await res.text())?.[1] ?? '';
}

/** The chunks the server holds for a host, from its metadata database (chunks live in pack files). */
export function chunkRows(hguid: string): Array<{ file_id: string; stamp: string; size: number }> {
  const db = new DatabaseSync(path.join(dataDir, 'live.db'), { readOnly: true });
  try {
    return db.prepare('SELECT file_id, stamp, size FROM chunks WHERE hguid=? ORDER BY file_id, stamp').all(hguid) as Array<{ file_id: string; stamp: string; size: number }>;
  } finally { db.close(); }
}

/** The distinct fileIds the server holds for a host. */
export function chunkIds(hguid: string): string[] {
  const db = new DatabaseSync(path.join(dataDir, 'live.db'), { readOnly: true });
  try {
    return (db.prepare('SELECT DISTINCT file_id FROM chunks WHERE hguid=? ORDER BY file_id').all(hguid) as Array<{ file_id: string }>).map((r) => r.file_id);
  } finally { db.close(); }
}
export interface StatusJson {
  v: number;
  daemon: { running: boolean; pid: number | null; state: string; paused: boolean; backups?: Array<{ name: string; last_pass_at: number | null }> };
  backups: Array<{ name: string; files: number; uploaded: number; pending: number; last_backup_at: number | null }>;
}
export function statusJson(): StatusJson {
  const r = bz(['status', '--all', '--json']);
  if (!r.ok) throw new Error('status --all --json failed: ' + r.out);
  return JSON.parse(r.out) as StatusJson;
}
export const defaultBackup = (j: StatusJson) => j.backups.find((b) => b.name === 'default')!;
export async function waitFor<T>(what: string, probe: () => T | false, timeoutMs = 60_000): Promise<T | false> {
  const end = Date.now() + timeoutMs;
  while (Date.now() < end) {
    const v = probe();
    if (v) return v;
    await new Promise((r) => setTimeout(r, 300));
  }
  console.log(`     (timed out waiting for ${what})`);
  return false;
}


/** The files every scenario that needs a client with something to back up starts from. */
export function makeFixtures(): void {
  fs.writeFileSync(path.join(tree, 'note.txt'), 'hello, own server\n');
  fs.writeFileSync(path.join(tree, 'empty.txt'), '');
  fs.writeFileSync(path.join(tree, 'big.bin'), crypto.randomBytes(300_000));
  fs.writeFileSync(path.join(photos, 'cat.jpg'), crypto.randomBytes(70_000));
}

/** Sign the `default` profile in (password + TOTP), as a seed step. Returns the recovery key. */
export async function seedSignin(profile = 'default', host = 'e2e-box'): Promise<string> {
  const r = bz(['--profile', profile, 'signin', '--server', URL_, '--email', 'e2e@example.test', '--host', host], { BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
  check(r.ok, `seed: signin ${profile}`, r.out);
  return /^ {4}([A-Z2-7]{4}(?:-[A-Z2-7]{4}){7})$/m.exec(r.out)?.[1] ?? '';
}

export interface Scenario {
  name: string;
  /** False when its requests depend on timing (aborted transfers, retries), so no shape snapshot is made. */
  snapshotShapes?: boolean;
  /** Where it can run: its checks need the platform's volumes, watcher or statfs. Default: everywhere. */
  platforms?: Array<'darwin' | 'linux'>;
  /** What the scenario is about, one line. */
  about: string;
  /** The capture the expected request shapes come from, or why none applies. */
  source: string;
  run(): Promise<void>;
  cleanup?(): Promise<void>;
}

/** What the emulator's journal holds (BZ_DEBUG): every request the clients sent, in order. */
export async function journal(): Promise<import('./shapes.ts').Journal[]> {
  return (await (await fetch(`${URL_}/debug/requests`)).json()) as import('./shapes.ts').Journal[];
}
export async function resetDebug(): Promise<void> { await fetch(`${URL_}/debug/reset`, { method: 'POST' }); }
export async function setFaults(body: unknown): Promise<void> {
  const r = await fetch(`${URL_}/debug/faults`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
  if (!r.ok) throw new Error(`faults refused: ${r.status}`);
}

/**
 * A client state directory whose host speaks as it does on production: its own RSA key is both the
 * registered key and the data key, and the identity says `cluster_hosts` (so the pass publishes the
 * catalog the way the official client does), while every endpoint stays on the loopback emulator.
 * The host is registered through the account of the signed-in `default` profile.
 */
export async function officialStyleClient(dir = path.join(tmp, 'official-style')): Promise<{ data: string; hguid: string; privateKey: crypto.KeyObject; identity: TestIdentity }> {
  const current = identity('default');
  const hguid = crypto.randomBytes(12).toString('hex');
  const { privateKey } = crypto.generateKeyPairSync('rsa', { modulusLength: 2048 });
  const registered = await fetch(`${URL_}/api2/at_install_time_add_host`, {
    method: 'POST',
    headers: { authorization: current.auth_token, 'content-type': 'application/x-www-form-urlencoded' },
    body: JSON.stringify({ accountId: current.account_id, hguid, version: '10.0.4.1081', privateKey: privateKey.export({ format: 'pem', type: 'pkcs1' }) }),
  });
  check(registered.ok, 'seed: register an official-style host');
  const prefix = path.join(dir, 'profiles', 'default');
  fs.mkdirSync(path.join(prefix, 'keys'), { recursive: true, mode: 0o700 });
  fs.writeFileSync(path.join(prefix, 'keys', 'pek_private.der'), privateKey.export({ format: 'der', type: 'pkcs1' }), { mode: 0o600 });
  const publicPem = crypto.createPublicKey(privateKey).export({ format: 'pem', type: 'spki' }).toString();
  const id = { ...current, hguid, host_public_key_pem: publicPem, endpoints: { ...current.endpoints, cluster_hosts: true } };
  fs.writeFileSync(path.join(prefix, 'live-identity.json'), JSON.stringify(id), { mode: 0o600 });
  return { data: dir, hguid, privateKey, identity: id };
}

export interface SeededHost { hguid: string; privateKeyPem: string; publicKeyPem: string; chunks: number }
/** `POST /debug/seed` with the signed-in `default` profile's session: hosts with files, license, ibs code. */
export async function seedHosts(hosts: Array<{ hguid?: string; name?: string; license?: string; lastSyncMs?: number; ibsCode?: string; files?: Array<{ path: string; content: string | Buffer; mtimeMs?: number; partSize?: number }> }>): Promise<SeededHost[]> {
  const body = { hosts: hosts.map((h) => ({ ...h, files: h.files?.map((f) => ({ ...f, content: Buffer.from(f.content).toString('base64') })) })) };
  const r = await fetch(`${URL_}/debug/seed`, { method: 'POST', headers: { 'content-type': 'application/json', authorization: identity('default').auth_token }, body: JSON.stringify(body) });
  if (!r.ok) throw new Error(`seed refused: ${r.status} ${await r.text()}`);
  return ((await r.json()) as { hosts: SeededHost[] }).hosts;
}

/**
 * One check per endpoint: every request Glaze sent to it matches the best-fitting official fixture
 * (fields, order, formats, parts, headers). `known` lists substrings of differences that are known
 * gaps, each documented where it is passed.
 */
export function shapeCheck(j: import('./shapes.ts').Journal[], endpoint: string, known: string[] = [], label = ''): void {
  const [method, p] = endpoint.split(' ') as [string, string];
  const mine = j.filter((e) => e.method === method && e.path === p && !e.fault);
  if (mine.length === 0) { check(false, `Glaze sent ${endpoint}`); return; }
  const problems = new Set<string>();
  let from = '';
  for (const e of mine) {
    const best = bestCompare(fixtures(), endpoint, e);
    if (!best) { problems.add('no fixture has this endpoint'); continue; }
    from = best.fixture;
    for (const pr of best.problems) if (!known.some((k) => pr.includes(k))) problems.add(pr);
  }
  check(problems.size === 0, `${endpoint}: ${label || "the request has the official shape"} (${from}, ${mine.length})`, [...problems].join('\n'));
}
let cachedFixtures: import('./shapes.ts').Fixture[] | null = null;
const fixtures = (): import('./shapes.ts').Fixture[] => (cachedFixtures ??= loadFixtures());

/** A client state directory for a seeded host (its key is the data key, as on production), optionally holding an inherit code. */
export function clientForSeeded(h: SeededHost, ibsCode?: string, dir = path.join(tmp, `seeded-${h.hguid.slice(0, 6)}`)): { data: string; identity: TestIdentity } {
  const current = identity('default');
  const prefix = path.join(dir, 'profiles', 'default');
  fs.mkdirSync(path.join(prefix, 'keys'), { recursive: true, mode: 0o700 });
  const key = crypto.createPrivateKey(h.privateKeyPem);
  fs.writeFileSync(path.join(prefix, 'keys', 'pek_private.der'), key.export({ format: 'der', type: 'pkcs1' }), { mode: 0o600 });
  const id = { ...current, hguid: h.hguid, host_public_key_pem: h.publicKeyPem, ibs_code: ibsCode ?? null, endpoints: { ...current.endpoints, cluster_hosts: true } };
  fs.writeFileSync(path.join(prefix, 'live-identity.json'), JSON.stringify(id), { mode: 0o600 });
  return { data: dir, identity: id };
}

/** Restore one file of a computer through the account (`restore-account`), as the Restore App would: signs in again. */
export async function restoreViaAccount(hguid: string, file: string, to: string): Promise<{ ok: boolean; out: string }> {
  return bz(['restore-account', '--server', URL_, '--email', 'e2e@example.test', '--computer', hguid, '--to', to, file], { BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
}

/** True where the check can run; otherwise records a skip (a passing line saying why). */
export function onPlatform(platforms: Array<'darwin' | 'linux'>, what: string): boolean {
  if (platforms.includes(process.platform as 'darwin' | 'linux')) return true;
  check(true, `skipped on ${process.platform}: ${what} (needs ${platforms.join(' or ')})`);
  return false;
}

/**
 * A synthetic official install on disk (the layout of docs/protocol/spec.md "The official client's
 * local state"): the bz_done log, file ids, last id, a testimony and `bzinstall.xml` with
 * `userPub.pem`; its host is registered on the emulator (the `default` profile's account) with
 * the key pair behind that public key. For takeovers (`bzclient inherit`).
 */
export async function writeOfficialInstall() {
  const current = identity('default');
  const hguid = crypto.randomBytes(12).toString('hex');
  const cluster = '003';
  const { privateKey } = crypto.generateKeyPairSync('rsa', { modulusLength: 2048 });
  const registered = await fetch(`${URL_}/api2/at_install_time_add_host`, {
    method: 'POST',
    headers: { authorization: current.auth_token, 'content-type': 'application/x-www-form-urlencoded' },
    body: JSON.stringify({ accountId: current.account_id, hguid, version: '10.0.4.1081', privateKey: privateKey.export({ format: 'pem', type: 'pkcs1' }) }),
  });
  check(registered.ok, 'register the "official" host for inherit');
  if (!registered.ok) return null;
  const publicPem = crypto.createPublicKey(privateKey).export({ format: 'pem', type: 'spki' }).toString();

  // The files the official client backed up, with the ids it gave them.
  const files = path.join(tmp, 'inherit-files');
  fs.mkdirSync(files, { recursive: true });
  const mtimes = { keep: 1_700_000_000, touched: 1_700_000_100, edit: 1_700_000_200 };
  const put = (name: string, body: string, sec: number) => {
    const p = path.join(files, name);
    fs.writeFileSync(p, body);
    fs.utimesSync(p, sec, sec);
    return p;
  };
  const sha1 = (s: string) => crypto.createHash('sha1').update(s).digest('hex');
  const keep = put('keep.txt', 'kept as it was\n', mtimes.keep);
  const touched = put('touched.txt', 'same bytes, newer mtime\n', mtimes.touched + 50); // moved since the log
  const edit = put('edit.txt', 'edited after the official backup\n', mtimes.edit + 7);
  const hex16 = (n: number) => n.toString(16).padStart(16, '0');
  const ms16 = (sec: number) => hex16(sec * 1000);
  const line = (id: number, p: string, size: number, sha: string, sec: number) => [
    '5', '+', 'm--', '20260101000000', `4_h${hguid}_f${hex16(id)}_d20260101_m000000_c${cluster}_v0312050_t0050`,
    'u08', hex16(id), 'k0_n00000', sha, ms16(sec), ms16(sec), '-', String(size), p,
  ].join('\t');
  const official = path.join(tmp, 'official');
  const bzdata = path.join(official, 'bzdata');
  const install = path.join(official, 'install');
  for (const d of ['bzbackup/bzdatacenter', 'bzreports']) fs.mkdirSync(path.join(bzdata, d), { recursive: true });
  fs.mkdirSync(install, { recursive: true });
  const log = [
    line(1, keep, 15, sha1('kept as it was\n'), mtimes.keep),
    line(2, edit, 22, sha1('edited before the official backup\n'), mtimes.edit),
    line(3, touched, 24, sha1('same bytes, newer mtime\n'), mtimes.touched),
  ].join('\n') + '\n';
  const logFile = path.join(bzdata, 'bzbackup', 'bzdatacenter', 'bz_done_20260101_0.dat');
  fs.writeFileSync(logFile, log);
  fs.writeFileSync(path.join(bzdata, 'bzbackup', 'bzfileids.dat'),
    [[1, keep], [2, edit], [3, touched], [4, path.join(files, 'never-uploaded.txt')]].map(([i, p]) => `${hex16(i as number)}\t${p}\n`).join(''));
  fs.writeFileSync(path.join(bzdata, 'bzbackup', 'bzlastassignedfileid.dat'), 'f'); // last assigned id 15, no newline
  fs.writeFileSync(path.join(bzdata, 'bzreports', 'bzhost_testimony_x.xml'),
    `<?xml version="1.0" encoding="UTF-8" ?>\n<content_testify>\n<host_testimony\n hguid="${hguid}"\n cluster_num="${cluster}"\n nqhost_hex="${Buffer.from('e2e-official-host').toString('hex')}"\n ibs_code="ibs_0123456789abcdef01234567"\n plat="win32" />\n</content_testify>\n`);
  // The reply the official client last got from sync_host_info: where a takeover reads the account id.
  fs.writeFileSync(path.join(bzdata, 'bzreports', 'bzdc_synchostinfo.xml'),
    `<?xml version="1.0" encoding="UTF-8" ?><content><response result="true" reason="none" cluster_num="${cluster}" hexAccountId="${current.account_id}" /></content>\n`);
  fs.writeFileSync(path.join(install, 'bzinstall.xml'),
    `<bzinstall>\n<bzuniqueid hguid="${hguid}"/>\n<bzcluster bzcaurl="https://ca${cluster}.backblaze.com" cluster_num="${cluster}"/>\n</bzinstall>\n`);
  fs.writeFileSync(path.join(install, 'userPub.pem'), publicPem);
  return { hguid, cluster, privateKey, publicPem, files, put, keep, touched, edit, hex16, line, official, bzdata, install, log };
}
