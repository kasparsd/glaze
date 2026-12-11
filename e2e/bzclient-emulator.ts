// End-to-end: the real Rust client against our own server (apps/emulator), real wire format
// both ways. Nothing here talks to Backblaze. This is the definition of "works":
//
//   signin (password + real RFC 6238 TOTP challenge loop) → backup → restore (byte-compare) → change → backup
//   → restore new version → second profile on the same account → isolation + refusal checks
//   → server restart (durability) → restore again → recover onto a fresh machine with the recovery
//   key (wrong key refused) → restore there → keep backing up from it → rotate a recovery key.
//   The production encoder also sends native envelopes to this loopback server for offline verification.
//   A last backup covers every size tier (small batched, medium whole by vault, large in 10 MiB parts) and a
//   second version of a file, which reuses its fileId under a new timestamp.
//   Then `bzclient daemon` against the server: an event-driven pass uploads a new file (watched
//   through `status --all --json`), `pause` holds the next one back, `resume` uploads it, SIGTERM stops it.
//
// Usage: cargo build -p bzclient && node e2e/bzclient-emulator.ts
//   BZCLIENT_BIN  path to the bzclient binary (default target/debug/bzclient[.exe])

import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import { createServer } from 'node:net';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { crc32, inflateSync } from 'node:zlib';
import { DatabaseSync } from 'node:sqlite';

const ROOT = path.resolve(import.meta.dirname, '..');

// The client runs through spawnSync, which blocks this event loop. A pooled keep-alive socket can
// sit idle past the server's timeout meanwhile, and the next request then lands on a socket the
// server already closed ("other side closed", ECONNRESET, EPIPE). Retry such a request once, on a
// fresh connection. Every request this test repeats is safe to send twice.
const fetch: typeof globalThis.fetch = async (input, init) => {
  try {
    return await globalThis.fetch(input, init);
  } catch (e) {
    const code = (e as { cause?: { code?: string } }).cause?.code;
    if (code !== 'ECONNRESET' && code !== 'EPIPE' && code !== 'UND_ERR_SOCKET') throw e;
    return globalThis.fetch(input, init);
  }
};
const BIN = process.env.BZCLIENT_BIN
  || path.join(ROOT, 'target', 'debug', process.platform === 'win32' ? 'bzclient.exe' : 'bzclient');
// The probe asks the OS, which depends on the terminal that launched this run; pin it.
process.env.BZCLIENT_FULL_DISK_ACCESS = 'granted';
const OWNER_PASSWORD = 'pw-1';
const OWNER_TOTP_SECRET = 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP'; // base32

// RFC 6238 (HMAC-SHA1, 6 digits, 30 s). The server refuses a step it has already accepted, so
// each signin takes a code for a later step than the last one used: the current step, or the next
// one (inside the server's ±1 window) — waiting for the clock only if neither is free.
function b32decode(s: string): Buffer {
  const A = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
  let bits = 0, v = 0;
  const out: number[] = [];
  for (const ch of s) { v = (v << 5) | A.indexOf(ch); bits += 5; if (bits >= 8) { out.push((v >>> (bits - 8)) & 255); bits -= 8; } }
  return Buffer.from(out);
}
function totpAt(step: number): string {
  const ctr = Buffer.alloc(8);
  ctr.writeBigUInt64BE(BigInt(step));
  const h = crypto.createHmac('sha1', b32decode(OWNER_TOTP_SECRET)).update(ctr).digest();
  const o = h[h.length - 1]! & 15;
  return String((h.readUInt32BE(o) & 0x7fffffff) % 1_000_000).padStart(6, '0');
}
let lastStep = 0;
async function nextTotp(): Promise<string> {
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
function check(cond: unknown, msg: string, detail = ''): void {
  if (cond) { console.log('ok   ' + msg); return; }
  failures++;
  console.log('FAIL ' + msg + (detail ? '\n' + detail.replace(/^/gm, '     | ') : ''));
}

// Not the system temp directory: on macOS and Windows that is a folder backups always skip.
fs.mkdirSync(path.join(ROOT, 'target', 'tmp'), { recursive: true });
const tmp = fs.mkdtempSync(path.join(ROOT, 'target', 'tmp', 'glaze-e2e-'));
const dataDir = path.join(tmp, 'server');
const state = path.join(tmp, 'client');
const tree = path.join(tmp, 'tree');
const photos = path.join(tmp, 'photos');
for (const d of [tree, photos]) fs.mkdirSync(d, { recursive: true });

const port: number = await new Promise((resolve) => {
  const s = createServer().listen(0, '127.0.0.1', () => {
    const p = (s.address() as { port: number }).port;
    s.close(() => resolve(p));
  });
});
const URL_ = `http://127.0.0.1:${port}`;

let server: ChildProcess | null = null;
async function startServer(): Promise<void> {
  server = spawn(process.execPath, ['src/server.ts'], {
    cwd: path.join(ROOT, 'apps', 'emulator'),
    env: { ...process.env, BZ_TIER: 'all', BZ_DEBUG: '1', PORT: String(port), BZ_DATA_DIR: dataDir, BZ_PUBLIC_URL: URL_, BZ_AUTH_MODE: 'owner', BZ_OWNER_PASSWORD: OWNER_PASSWORD, BZ_OWNER_TOTP_SECRET: OWNER_TOTP_SECRET, LOG_FORMAT: 'tiny' },
    stdio: ['ignore', 'ignore', 'inherit'],
  });
  for (let i = 0; i < 100; i++) {
    try { if ((await fetch(`${URL_}/healthz`)).ok) return; } catch { /* not up yet */ }
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error('emulator did not start');
}
async function stopServer(): Promise<void> {
  if (!server) return;
  const s = server;
  server = null;
  await new Promise<void>((resolve) => { s.once('exit', () => resolve()); s.kill(); });
}

function bz(args: string[], env: Record<string, string> = {}, data = state): { ok: boolean; out: string } {
  const r = spawnSync(BIN, ['--data', data, ...args], {
    encoding: 'utf8',
    env: { ...process.env, BZ_PASSWORD: '', BZ_CODE: '', BZCLIENT_SERVER: '', BZ_RECOVERY_KEY: '', ...env },
    timeout: 120_000,
  });
  return { ok: r.status === 0, out: (r.stdout ?? '') + (r.stderr ?? '') };
}

const sameBytes = (a: string, b: string): boolean => fs.readFileSync(a).equals(fs.readFileSync(b));
interface TestIdentity {
  hguid: string;
  account_id: string;
  auth_token: string;
  endpoints: { b2_session_url: string; ca_base_url: string; b2_api_url: string; cluster_hosts: boolean };
}
const identity = (prefix: string) =>
  JSON.parse(fs.readFileSync(path.join(state, 'profiles', prefix, 'live-identity.json'), 'utf8')) as TestIdentity;

/** Mint a write token for a profile's host directly (as the client does): multipart sync_host_info. */
async function writeToken(id: TestIdentity): Promise<string> {
  const form = new FormData();
  form.set('hguid', id.hguid);
  form.set('bzchk', '1234');
  const res = await fetch(`${URL_}/api/sync_host_info`, { method: 'POST', headers: { authorization: id.auth_token }, body: form });
  return /bz_auth_token="([^"]+)"/.exec(await res.text())?.[1] ?? '';
}

/** The chunks the server holds for a host, from its metadata database (chunks live in pack files). */
function chunkRows(hguid: string): Array<{ file_id: string; stamp: string; size: number }> {
  const db = new DatabaseSync(path.join(dataDir, 'live.db'), { readOnly: true });
  try {
    return db.prepare('SELECT file_id, stamp, size FROM chunks WHERE hguid=? ORDER BY file_id, stamp').all(hguid) as Array<{ file_id: string; stamp: string; size: number }>;
  } finally { db.close(); }
}

/** The distinct fileIds the server holds for a host. */
function chunkIds(hguid: string): string[] {
  const db = new DatabaseSync(path.join(dataDir, 'live.db'), { readOnly: true });
  try {
    return (db.prepare('SELECT DISTINCT file_id FROM chunks WHERE hguid=? ORDER BY file_id').all(hguid) as Array<{ file_id: string }>).map((r) => r.file_id);
  } finally { db.close(); }
}

async function checkNativeUpload(): Promise<void> {
  const current = identity('default');
  const hguid = crypto.randomBytes(12).toString('hex');
  const { privateKey } = crypto.generateKeyPairSync('rsa', { modulusLength: 2048 });
  const registered = await fetch(`${URL_}/api2/at_install_time_add_host`, {
    method: 'POST',
    headers: { authorization: current.auth_token, 'content-type': 'application/x-www-form-urlencoded' },
    body: JSON.stringify({
      accountId: current.account_id, hguid, version: '10.0.4.1081',
      privateKey: privateKey.export({ format: 'pem', type: 'pkcs1' }),
    }),
  });
  check(registered.ok, 'register an isolated host for the native upload');
  if (!registered.ok) return;

  const nativeData = path.join(tmp, 'native-client');
  const prefix = path.join(nativeData, 'profiles', 'default');
  fs.mkdirSync(path.join(prefix, 'keys'), { recursive: true, mode: 0o700 });
  fs.writeFileSync(path.join(prefix, 'keys', 'pek_private.der'), privateKey.export({ format: 'der', type: 'pkcs1' }), { mode: 0o600 });
  // Select the production encoder while keeping every endpoint on loopback.
  // As on production, the registered host key is the data key; sync_host_info proves it with the
  // public half (`bzpostp`), so the identity carries it.
  const hostPublicKey = crypto.createPublicKey(privateKey).export({ format: 'pem', type: 'spki' }).toString();
  const id = { ...current, hguid, host_public_key_pem: hostPublicKey, endpoints: { ...current.endpoints, cluster_hosts: true } };
  fs.writeFileSync(path.join(prefix, 'live-identity.json'), JSON.stringify(id), { mode: 0o600 });
  const source = path.join(tmp, 'native-multichunk.bin');
  // 3 MiB is one chunk in one batch (a file joins a batch up to 15,000,000 bytes, and is split above 100 MiB).
  const input = crypto.randomBytes(3 * 1024 * 1024);
  fs.writeFileSync(source, input);
  const upload = bz(['push', source], {}, nativeData);
  check(upload.ok && upload.out.includes('experimental') && upload.out.includes('0 refused'), 'Rust CLI uploads native envelopes to the local pod', upload.out);
  if (!upload.ok) return;

  const fileIds = chunkIds(hguid);
  check(fileIds.length === 1, 'native upload sent the medium file whole, as one chunk');
  const token = await writeToken(id);
  const slices: Buffer[] = [];
  const keys = new Set<string>();
  const ivs = new Set<string>();
  for (const fileId of fileIds) {
    const [{ stamp }] = chunkRows(hguid).filter((c) => c.file_id === fileId) as [{ stamp: string }];
    const response = await fetch(`${URL_}/glaze/v1/get_chunk`, {
      method: 'POST', headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ hguid, fileId, timestamp: stamp, authToken: token }),
    });
    check(response.ok, 'native chunk is available from the local pod by fileId and timestamp', `HTTP ${response.status}`);
    const noStamp = await fetch(`${URL_}/glaze/v1/get_chunk`, {
      method: 'POST', headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ hguid, fileId, authToken: token }),
    });
    check(noStamp.status === 404, 'a request without the timestamp finds no chunk stored under one', `HTTP ${noStamp.status}`);
    if (!response.ok) return;
    const chunk = Buffer.from(await response.arrayBuffer());
    check(chunk.subarray(-10, -4).toString('ascii') === 'qbzend'
      && chunk.readUInt32LE(chunk.length - 4) === ((~crc32(chunk.subarray(0, -4))) >>> 0), 'native chunk marker and JAMCRC match');
    const keyAndIv = crypto.privateDecrypt(
      { key: privateKey, padding: crypto.constants.RSA_PKCS1_PADDING }, chunk.subarray(80, 336),
    );
    const key = keyAndIv.subarray(0, 16);
    const iv = keyAndIv.subarray(16);
    keys.add(key.toString('hex'));
    ivs.add(iv.toString('hex'));
    const decipher = crypto.createDecipheriv('aes-128-cbc', key, iv);
    const body = Buffer.concat([decipher.update(chunk.subarray(336, -10)), decipher.final()]);
    // Official form: type digit 1 is zlib, 0 stored; the inner bytes are the file's own bz_done
    // line (8 hex length, '_', 14 tab columns), a NUL, then the file bytes.
    const inner = chunk.subarray(6, 7).toString('ascii') === '1' ? inflateSync(body) : body;
    const n = parseInt(inner.subarray(0, 8).toString('latin1'), 16);
    check(inner[8] === 0x5f && inner[8 + n] === 0, 'native chunk starts with the length-prefixed bz_done record and a NUL');
    const line = inner.subarray(9, 8 + n).toString('utf8').split('\t');
    const data = inner.subarray(8 + n + 1);
    check(line.length === 14 && line[1] === '+' && line[8] === crypto.createHash('sha1').update(data).digest('hex') && line[12] === String(data.length),
      'the record is the file\'s own + line with its SHA-1 and size');
    slices.push(Buffer.from(data));
  }
  check(keys.size === 1 && ivs.size === 1 && Buffer.concat(slices).equals(input),
    'Node decrypts the Rust chunk byte-exact');
  await checkCatalogPublication(hguid, nativeData, source);
}

interface CatalogView {
  requests: string[];
  combs: Array<{ day: string; size: number; sha1: string; valid: boolean; problem: string | null; bzDoneBytes: number | null; bzDone: string | null }>;
  testimonies: number;
  lastTestimony: Record<string, string> | null;
  lastVolumes: Array<Record<string, string>>;
  lastBackupMs: number;
  stage: string;
  extras: { count: number; names: string[]; expected: string[]; opened: boolean };
  filechecks: Array<{ clean: boolean; verifies: number }>;
  inheritable: boolean;
}
const catalogView = async (hguid: string): Promise<CatalogView> =>
  (await (await fetch(`${URL_}/debug/catalog/${hguid}`)).json()) as CatalogView;

/**
 * After a Backblaze-mode pass the client publishes what the official one does (docs/protocol/spec.md
 * section 9): the day's combined log, the state extras, the testimony and the file check, around a
 * sync that carries the real progress. The emulator checks every request's fields, framing,
 * SHA-1s and, with the host key, the contents (the index against the bz_done file).
 */
async function checkCatalogPublication(hguid: string, nativeData: string, source: string): Promise<void> {
  const first = await catalogView(hguid);
  check(first.combs.length === 1 && first.combs[0]!.valid, 'the pass sent one valid bz_comb (container, trailer, dashed chunk, index = bz_done)', JSON.stringify(first.combs.map((c) => c.problem)));
  check(first.extras.count === 1 && first.extras.opened && first.extras.names.join() === first.extras.expected.join(),
    'the pass pushed the backup-state extras: ten files in the official order');
  check(first.testimonies >= 1 && first.lastTestimony?.backup_stage === 'steady_state' && first.lastTestimony?.bzchk === '0123456789',
    'the pass sent a host testimony with its SHA-1 trailer');
  // The boot volume as the official client reports it: guid v000 + an hguid-style id, its own name
  // and filesystem, and the same name as top_level_drive_name_hex (the emulator refuses a
  // testimony whose volumes are not in that shape).
  const boot = first.lastVolumes.find((v) => v.bzVolumeGuid?.startsWith('v000'));
  check(boot !== undefined && boot.bzVolumeGuid!.length === 28 && boot.mp_boot_drive === 'true' && (process.platform !== 'darwin' || (boot.mp_filesystem !== '' && boot.mp_type === 'Internal'
    && first.lastTestimony?.top_level_drive_name_hex === Buffer.from(boot.mp_user_readable_name ?? '').toString('hex'))),
  'the testimony reports the boot volume with its own guid, name, filesystem and type', JSON.stringify(first.lastVolumes));
  check(first.filechecks.length === 1 && first.filechecks[0]!.clean && first.filechecks[0]!.verifies === 1,
    'the file check named the sent comb and the server found it clean');
  check(first.lastBackupMs > 0 && first.stage === 'steady_state', 'the sync carries lastbackup and steady_state (the last-backup date)', `${first.lastBackupMs} ${first.stage}`);
  const order = first.requests;
  const at = (n: string): number => order.indexOf(n);
  check(at('host_testimony') > at('sync_host_info') && at('upload_bzcomb') > at('host_testimony') && at('upload_backup_state_extras') > at('upload_bzcomb')
    && at('filecheck') > at('bz_comb_inventory') && order.lastIndexOf('sync_host_info') > at('filecheck'),
    'the requests follow the official order (sync, testimony, comb, extras, inventory, filecheck, sync)', order.join(','));
  const done = Buffer.from(first.combs[0]!.bzDone ?? '', 'base64').toString('utf8');
  const lines = done.split('\n').filter((l) => l.length > 0 && !l.startsWith('#'));
  check(lines.length >= 1 && lines.every((l) => l.split('\t').length === 14) && done.includes(source), 'the comb carries the bz_done lines of the upload');
  check(first.inheritable, 'the server can build the inherit download: extras and a valid comb');

  // A pass with nothing new sends nothing about the log.
  const again = bz(['push', source], {}, nativeData);
  const idle = await catalogView(hguid);
  check(again.ok && idle.combs.length === 1 && idle.combs[0]!.sha1 === first.combs[0]!.sha1 && idle.requests.filter((r) => r === 'upload_bzcomb').length === 1,
    'an idle pass sends no new comb', again.out);

  // A new file changes the day's log: a new comb, never smaller than the last one.
  const second = path.join(tmp, 'native-second.bin');
  fs.writeFileSync(second, crypto.randomBytes(4096));
  const more = bz(['push', second], {}, nativeData);
  const after = await catalogView(hguid);
  check(more.ok && after.combs.length >= 1 && after.combs[0]!.valid && after.combs[0]!.size >= first.combs[0]!.size && after.combs[0]!.sha1 !== first.combs[0]!.sha1,
    'a new file sends a new comb for the day, no smaller than the last', more.out);
  check(after.extras.count === 1, 'the extras are not pushed again within 24 hours');
  check(after.filechecks.at(-1)?.clean === true && after.filechecks.at(-1)!.verifies === after.combs.length, 'the next file check names every comb');
}

/**
 * `bzclient inherit`: an "official" install's local state is made (synthetic, in the layout of
 * docs/protocol/spec.md "The official client's local state"), its host is registered on the
 * emulator with the key pair behind its `userPub.pem`, and Glaze takes it over. A following
 * `backup` must upload only the new and the changed file, under the official id counter.
 */
async function checkInherit(): Promise<void> {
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
  if (!registered.ok) return;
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
  fs.writeFileSync(path.join(install, 'bzinstall.xml'),
    `<bzinstall>\n<bzuniqueid hguid="${hguid}"/>\n<bzcluster bzcaurl="https://ca${cluster}.backblaze.com" cluster_num="${cluster}"/>\n</bzinstall>\n`);
  fs.writeFileSync(path.join(install, 'userPub.pem'), publicPem);

  const inhData = path.join(tmp, 'inherit-client');
  const common = ['--from', bzdata, '--install-dir', install, '--server', URL_];
  let r = bz(['--profile', 'inh', 'inherit', '--dry-run', '--from', bzdata], {}, inhData);
  check(r.ok && !fs.existsSync(path.join(inhData, 'profiles')), 'inherit --dry-run reads and creates nothing', r.out);
  r = bz(['--profile', 'inh', 'inherit', ...common, '--json'], {}, inhData);
  let rep: { hguid?: string; ids?: { next_file_id?: number }; files?: Record<string, number> } = {};
  try { rep = JSON.parse(r.out); } catch { /* reported below */ }
  check(r.ok && rep.hguid === hguid && rep.ids?.next_file_id === 16, 'inherit takes the official hguid and continues the counter after id 15', r.out);
  check(rep.files?.unchanged_on_disk === 1 && rep.files?.changed_on_disk === 2, 'inherit tells unchanged from changed files on disk', r.out);
  const inhProfile = path.join(inhData, 'profiles', 'inh');
  const logDir = path.join(inhProfile, 'bzdata', 'bzbackup', 'bzdatacenter');
  check(fs.readFileSync(path.join(logDir, 'bz_done_20260101_0.dat'), 'utf8') === log, 'the official log is copied byte for byte');
  const inhId = JSON.parse(fs.readFileSync(path.join(inhProfile, 'live-identity.json'), 'utf8')) as TestIdentity & { host_public_key_pem?: string; nqhost?: string; ibs_code?: string };
  check(inhId.ibs_code === 'ibs_0123456789abcdef01234567', "the host's ibs_code is kept (the official client sends it in every sync_host_info)");
  check(inhId.hguid === hguid && inhId.host_public_key_pem === publicPem && inhId.endpoints.cluster_hosts && inhId.nqhost === 'e2e-official-host', 'the identity is the official one (hguid, host public key, host name)');
  check(!fs.existsSync(path.join(inhProfile, 'keys', 'pek_private.der')), 'no private key is invented or copied');
  r = bz(['--profile', 'inh', 'inherit', ...common], {}, inhData);
  check(!r.ok && r.out.includes('already registered'), 'inheriting into an existing backup is refused', r.out);

  // The next backup: only edit.txt (changed) and new.txt (new) go up.
  const added = put('new.txt', 'a new file\n', 1_700_000_300);
  check(chunkIds(hguid).length === 0, 'nothing is on the server for the host before the first Glaze backup');
  r = bz(['--profile', 'inh', 'backup', files], {}, inhData);
  check(r.ok && /2 new\/changed/.test(r.out) && /0 refused/.test(r.out), 'backup after inherit uploads only the new and the changed file', r.out);
  const ids = chunkIds(hguid).map((i) => parseInt(i, 16)).sort((a, b) => a - b);
  check(JSON.stringify(ids) === JSON.stringify([2, 16]), `the changed file reuses its official fileId and the new one continues the counter (got ${ids.join(',')})`);
  r = bz(['--profile', 'inh', 'backup', files], {}, inhData);
  check(r.ok && r.out.includes('nothing to do'), 'a second backup has nothing to do', r.out);

  // The official key authenticates the host, and what Glaze uploaded opens with the official private key.
  const form = new FormData();
  form.set('hguid', hguid);
  form.set('bzchk', '1234');
  form.set('bzauthenticatemethod', 'actualkey');
  form.set('bzpostp', new Blob([publicPem], { type: 'binary' }), 'bzdatap.zip');
  const sync = await (await fetch(`${URL_}/api/sync_host_info`, { method: 'POST', body: form })).text();
  const token = /bz_auth_token="([^"]+)"/.exec(sync)?.[1] ?? '';
  const row = chunkRows(hguid).find((c) => parseInt(c.file_id, 16) === 16);
  const res = await fetch(`${URL_}/glaze/v1/get_chunk`, {
    method: 'POST', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ hguid, fileId: row?.file_id, timestamp: row?.stamp, authToken: token }),
  });
  check(res.ok, 'the uploaded chunk is served to the official host key');
  if (res.ok) {
    const chunk = Buffer.from(await res.arrayBuffer());
    const keyAndIv = crypto.privateDecrypt({ key: privateKey, padding: crypto.constants.RSA_PKCS1_PADDING }, chunk.subarray(80, 336));
    const decipher = crypto.createDecipheriv('aes-128-cbc', keyAndIv.subarray(0, 16), keyAndIv.subarray(16));
    const body = Buffer.concat([decipher.update(chunk.subarray(336, -10)), decipher.final()]);
    const inner = chunk.subarray(6, 7).toString('ascii') === '1' ? inflateSync(body) : body;
    const n = parseInt(inner.subarray(0, 8).toString('latin1'), 16);
    check(inner.subarray(8 + n + 1).toString() === fs.readFileSync(added, 'utf8'), "the official private key opens Glaze's upload");
  }
  // The Restore App's flow (spec section 6): sign in as `restoreclient`, pick the computer, tick the
  // folder in the server-side tree, build the candidate list, download each file from the vault,
  // check its SHA-1, write it. The emulator opens the stored chunks with the host's key, so what
  // comes back must be the bytes Glaze uploaded.
  const restored = path.join(tmp, 'restored-from-account');
  const stored = fs.realpathSync(files); // the paths the index (and so the server) holds are canonical
  r = bz(['restore-account', '--server', URL_, '--email', 'e2e@example.test', '--computer', hguid, '--to', restored, stored],
    { BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
  check(r.ok && /SHA-1 verified/.test(r.out), 'restore-account restores the folder from the account', r.out);
  const restoredAt = (name: string): string => path.join(restored, ...stored.split(path.sep).filter(Boolean), name);
  check(fs.existsSync(restoredAt('new.txt')) && fs.readFileSync(restoredAt('new.txt'), 'utf8') === fs.readFileSync(added, 'utf8'), 'the restored new.txt has the uploaded bytes');
  check(fs.existsSync(restoredAt('edit.txt')) && fs.readFileSync(restoredAt('edit.txt'), 'utf8') === fs.readFileSync(edit, 'utf8'), 'the restored edit.txt has the uploaded bytes');
  const stats = (await (await fetch(`${URL_}/debug/restore-stats`)).json()) as Array<{ filesSuccessfullyRestored: number; filesFailedToRestore: number; hguid: string }>;
  check(stats.length === 1 && stats[0]!.hguid === hguid && stats[0]!.filesSuccessfullyRestored === 2 && stats[0]!.filesFailedToRestore === 0, 'the restore reported its statistics', JSON.stringify(stats));
  r = bz(['restore-account', '--server', URL_, '--email', 'e2e@example.test', '--computer', hguid, '--to', restored, stored],
    { BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
  check(!r.ok && r.out.includes('already exists'), 'restore-account never overwrites a file', r.out);
  // The log continues the official one: its lines first, byte for byte, then Glaze's.
  check(fs.readFileSync(path.join(logDir, 'bz_done_20260101_0.dat'), 'utf8') === log, 'the official day file is never rewritten');
  const newer = fs.readdirSync(logDir).filter((f) => /^bz_done_\d{8}_0\.dat$/.test(f) && f !== 'bz_done_20260101_0.dat').sort()
    .map((d) => fs.readFileSync(path.join(logDir, d), 'utf8')).join('');
  const nl = newer.split('\n').filter(Boolean).map((l) => l.split('\t'));
  const plus = nl.filter((c) => c[1] === '+');
  const equals = nl.filter((c) => c[1] === '=');
  check(plus.length === 2 && plus.every((c) => c[4].startsWith(`4_h${hguid}_`)) && new Set(plus.map((c) => parseInt(c[6], 16))).size === 2, "Glaze's own '+' lines follow, under the official hguid", newer);
  // The mtime-only change is a `=` line (`dp-`) against the old line: same fileId, old fguid, nothing uploaded.
  const oldFguid = `4_h${hguid}_f${hex16(3)}_d20260101_m000000_c${cluster}_v0312050_t0050`;
  check(equals.length === 1 && equals[0][2] === 'dp-' && equals[0][4] === oldFguid && parseInt(equals[0][6], 16) === 3 && equals[0][13] === touched, "an mtime-only change logs `= dp-` with the old fguid and fileId", newer);
  // Every path is in the index once: a second spelling of a path would re-upload the whole backup under new ids.
  const inhDb = new DatabaseSync(path.join(inhProfile, 'index.sqlite'), { readOnly: true });
  const paths = (inhDb.prepare('SELECT path FROM files ORDER BY path').all() as Array<{ path: string }>).map((r) => r.path);
  const idRows = inhDb.prepare('SELECT path, file_id FROM file_ids WHERE part = 0 ORDER BY file_id').all() as Array<{ path: string; file_id: number }>;
  inhDb.close();
  check(paths.length === 4 && new Set(paths).size === 4 && paths.every((p) => p === path.join(files, path.basename(p))), `the index holds each path once, as the official log spells it (${paths.length} rows)`);
  check(idRows.length === 5 && idRows.every((r) => paths.includes(r.path) || r.file_id === 4), 'every fileId belongs to an indexed path (or is the one never uploaded)');
}

type SigninEvent = { event: string; [k: string]: unknown };

/** Run `signin --json`, answering each challenge line from `answer` (called with the challenge type). */
async function signinJson(global: string[], args: string[], answer: (type: string) => Promise<string>): Promise<{ code: number | null; events: SigninEvent[] }> {
  const child = spawn(BIN, ['--data', state, ...global, 'signin', '--json', ...args], {
    env: { ...process.env, BZ_PASSWORD: '', BZ_CODE: '', BZCLIENT_SERVER: '' },
    stdio: ['pipe', 'pipe', 'pipe'],
  });
  const events: SigninEvent[] = [];
  const exited = new Promise<number | null>((resolve) => child.once('exit', (code) => resolve(code)));
  const timer = setTimeout(() => child.kill('SIGKILL'), 60_000);
  let buf = '';
  let chain = Promise.resolve();
  child.stdout.setEncoding('utf8');
  child.stdout.on('data', (d: string) => {
    buf += d;
    for (let i = buf.indexOf('\n'); i >= 0; i = buf.indexOf('\n')) {
      const ev = JSON.parse(buf.slice(0, i)) as SigninEvent;
      buf = buf.slice(i + 1);
      events.push(ev);
      if (ev.event === 'challenge') {
        chain = chain.then(async () => { child.stdin.write(`${await answer(String(ev.type))}\n`); });
      }
    }
  });
  const code = await exited;
  clearTimeout(timer);
  await chain;
  return { code, events };
}

async function checkSigninJson(): Promise<void> {
  const rawServer = URL_;
  let passwordAsks = 0;
  const { code, events } = await signinJson(['--profile', 'app'], ['--server', rawServer, '--email', 'e2e@example.test', '--host', 'app-box'], async (type) => {
    if (type === 'password') return ++passwordAsks === 1 ? 'wrong' : OWNER_PASSWORD;
    if (type === 'totp') return nextTotp();
    throw new Error(`unexpected challenge ${type}`);
  });
  const dump = JSON.stringify(events);
  check(code === 0, 'signin --json exits 0', dump);
  const kinds = events.map((e) => (e.event === 'challenge' ? `challenge:${String(e.type)}` : e.event === 'error' ? `error:${String(e.retryable)}` : e.event));
  check(kinds.join(' ') === 'challenge:password error:true challenge:password challenge:totp registered',
    'signin --json: wrong password is a retryable error, the password is asked again, then TOTP, then registered', dump);
  check(String(events[1]?.message).includes('bad_password'), 'signin --json: the error event names the credential problem', dump);
  const reg = events[events.length - 1];
  check(reg?.event === 'registered' && reg.backup === 'app' && reg.server === rawServer && reg.destination === 'glaze'
    && /^[0-9a-f]{24}$/.test(String(reg.hguid)) && typeof reg.account_id === 'string' && reg.recovery === 'ready',
    'signin --json: registered event carries backup, server, hguid, account_id, destination, recovery', dump);
  check(/^[A-Z2-7]{4}(?:-[A-Z2-7]{4}){7}$/.test(String(reg?.recovery_key)), 'signin --json: recovery key is 8 groups of 4 base32 characters', dump);
  const app = (statusJson() as unknown as { backups: Array<{ name: string; registered: boolean; recovery: string }> }).backups.find((b) => b.name === 'app');
  check(app?.registered === true && app.recovery === 'ready', 'status --all --json lists the new backup as registered with recovery ready', JSON.stringify(app));
}

interface StatusJson {
  v: number;
  daemon: { running: boolean; pid: number | null; state: string; paused: boolean; backups?: Array<{ name: string; last_pass_at: number | null }> };
  backups: Array<{ name: string; files: number; uploaded: number; pending: number; last_backup_at: number | null }>;
}
function statusJson(): StatusJson {
  const r = bz(['status', '--all', '--json']);
  if (!r.ok) throw new Error('status --all --json failed: ' + r.out);
  return JSON.parse(r.out) as StatusJson;
}
const defaultBackup = (j: StatusJson) => j.backups.find((b) => b.name === 'default')!;
async function waitFor<T>(what: string, probe: () => T | false, timeoutMs = 60_000): Promise<T | false> {
  const end = Date.now() + timeoutMs;
  while (Date.now() < end) {
    const v = probe();
    if (v) return v;
    await new Promise((r) => setTimeout(r, 300));
  }
  console.log(`     (timed out waiting for ${what})`);
  return false;
}

let daemon: ChildProcess | null = null;
async function checkDaemon(): Promise<void> {
  const logPath = path.join(tmp, 'daemon.log');
  const log = fs.openSync(logPath, 'w');
  daemon = spawn(BIN, ['--data', state, 'daemon'], {
    env: { ...process.env, BZ_PASSWORD: '', BZ_CODE: '', BZCLIENT_SERVER: '', BZ_RECOVERY_KEY: '' },
    stdio: ['ignore', log, log],
  });
  const exited = new Promise<number | null>((resolve) => daemon!.once('exit', (code) => resolve(code)));
  const dump = () => fs.readFileSync(logPath, 'utf8');

  const settled = await waitFor('daemon idle after its first passes', () => {
    const j = statusJson();
    return j.daemon.running && j.daemon.state === 'idle'
      && (j.daemon.backups ?? []).length >= 2 && (j.daemon.backups ?? []).every((b) => b.last_pass_at !== null) && j;
  });
  check(settled !== false, 'daemon: status --json shows running, idle, every backup has had a pass', dump());
  if (!settled) return;
  check(settled.v === 1 && settled.daemon.pid === daemon.pid && !settled.daemon.paused, 'daemon: pid and paused flag in the JSON');

  let r = bz(['daemon']);
  check(!r.ok && r.out.includes('already running'), 'a second daemon on the same data dir is refused', r.out);

  // An event-driven pass: no backup command, just a new file in the watched tree.
  const before = defaultBackup(settled);
  const added = path.join(tree, 'added-while-running.txt');
  fs.writeFileSync(added, 'created while the daemon watches\n' + crypto.randomBytes(2000).toString('hex'));
  const uploaded = await waitFor('the daemon to upload the new file', () => {
    const j = statusJson();
    const b = defaultBackup(j);
    return b.uploaded > before.uploaded && b.pending === 0 && j.daemon.state === 'idle'
      && (b.last_backup_at ?? 0) > (before.last_backup_at ?? 0) && b;
  });
  check(uploaded !== false, 'daemon: new file uploaded by an event-driven pass (pending 0, last_backup_at advanced)', JSON.stringify(statusJson().backups) + '\n' + dump());
  // The daemon throttles catalog publication (default: once per 15 min), so the upload leaves
  // it pending; that is reported but is not a health condition yet.
  const throttled = defaultBackup(statusJson()) as unknown as { catalog_pending?: boolean; health: Array<{ condition: string }> };
  check(throttled.catalog_pending === true && !throttled.health.some((h) => h.condition === 'catalog'),
    'daemon: the catalog is held back by the throttle (pending, not a health condition)', JSON.stringify(throttled));
  const restoredAdded = path.join(tmp, 'restored-added.txt');
  // FSEvents reports canonical paths (/private/var/... for a /var/... tmpdir); restore canonicalizes
  // the plain tree path the same way.
  r = bz(['restore', added, '--to', restoredAdded]);
  check(r.ok && sameBytes(restoredAdded, added), 'daemon-uploaded file restores byte-exact', r.out);
  if (!uploaded) return;

  // Pause: the change is noticed (pending) but no pass starts.
  r = bz(['pause']);
  check(r.ok && r.out.includes('paused'), 'pause prints the new state', r.out);
  const paused = await waitFor('the daemon to report paused', () => {
    const j = statusJson();
    return j.daemon.paused && j.daemon.state === 'paused' && j;
  }, 15_000);
  check(paused !== false, 'daemon: state paused while D/paused exists', JSON.stringify(statusJson().daemon));
  const held = path.join(tree, 'added-while-paused.txt');
  fs.writeFileSync(held, 'created while paused\n' + crypto.randomBytes(2000).toString('hex'));
  const queued = await waitFor('the paused daemon to notice the change', () => {
    const b = defaultBackup(statusJson());
    return b.pending === 1 && b;
  }, 20_000);
  check(queued !== false, 'daemon: paused, the new file is queued as pending');
  await new Promise((resolve) => setTimeout(resolve, 6000));
  const stillHeld = defaultBackup(statusJson());
  check(stillHeld.pending === 1 && stillHeld.uploaded === uploaded.uploaded, 'daemon: stays pending while paused', JSON.stringify(stillHeld));

  r = bz(['resume']);
  check(r.ok && r.out.includes('resumed'), 'resume prints the new state', r.out);
  const resumed = await waitFor('the daemon to upload after resume', () => {
    const j = statusJson();
    const b = defaultBackup(j);
    return b.pending === 0 && b.uploaded > uploaded.uploaded && j.daemon.state === 'idle' && !j.daemon.paused && b;
  });
  check(resumed !== false, 'daemon: uploads the held file after resume', JSON.stringify(statusJson().backups) + '\n' + dump());
  const restoredHeld = path.join(tmp, 'restored-held.txt');
  r = bz(['restore', held, '--to', restoredHeld]);
  check(r.ok && sameBytes(restoredHeld, held), 'file held by pause restores byte-exact', r.out);

  // Clean stop on SIGTERM.
  daemon.kill('SIGTERM');
  const code = await Promise.race([exited, new Promise<string>((resolve) => setTimeout(() => resolve('timeout'), 20_000))]);
  check(code === 0, 'daemon exits 0 on SIGTERM', `exit: ${String(code)}\n${dump()}`);
  const stopped = statusJson();
  check(!stopped.daemon.running && stopped.daemon.state === 'stopped' && stopped.daemon.pid === null, 'daemon: status shows running false after SIGTERM', JSON.stringify(stopped.daemon));
  daemon = null;
  const flushed = defaultBackup(stopped) as unknown as { catalog_pending?: boolean };
  check(flushed.catalog_pending === false, 'daemon: a clean shutdown publishes the pending catalog', JSON.stringify(flushed));
}

/** Named backups, version history, refusal of a second signin, and recovery that ignores a stale segment. */
async function checkRestoreAndRecovery(recoveryKey: string): Promise<void> {
  // restore --profile names the backup explicitly.
  let r = bz(['restore', '--profile', 'photos', path.join(photos, 'cat.jpg'), '--to', path.join(tmp, 'named-cat.jpg')]);
  check(r.ok && sameBytes(path.join(tmp, 'named-cat.jpg'), path.join(photos, 'cat.jpg')), 'restore --profile photos restores from the named backup', r.out);
  r = bz(['restore', '--profile', 'nope', path.join(photos, 'cat.jpg'), '--to', path.join(tmp, 'never.jpg')]);
  check(!r.ok && r.out.includes('no such backup') && !fs.existsSync(path.join(state, 'profiles', 'nope')), 'restore on a missing backup names it and creates nothing', r.out);

  // Two versions, then delete: ls --json still lists it, restore brings either version back.
  const gone = path.join(photos, 'gone.txt');
  fs.writeFileSync(gone, 'first version\n');
  r = bz(['--profile', 'photos', 'backup', photos]);
  check(r.ok, 'photos: first version of gone.txt uploads', r.out);
  await new Promise((resolve) => setTimeout(resolve, 1100));
  fs.writeFileSync(gone, 'second version, longer\n');
  r = bz(['--profile', 'photos', 'backup', photos]);
  check(r.ok, 'photos: second version of gone.txt uploads', r.out);
  fs.rmSync(gone);
  // `ls` reads the index, so a scan has to notice the deletion first (the daemon's watcher does).
  r = bz(['--profile', 'photos', 'scan', photos]);
  check(r.ok && r.out.includes('1 file(s) deleted locally'), 'scan notices the deleted file', r.out);
  r = bz(['ls', '--profile', 'photos', '--json']);
  interface LsFile { path: string; size: number; exists_locally: boolean; deleted_at: number | null; uploaded_at: number; versions: Array<{ uploaded_at: number; size: number }> }
  let ls: { v: number; files: LsFile[] } = { v: 0, files: [] };
  try { ls = JSON.parse(r.out) as typeof ls; } catch { /* reported below */ }
  const entry = ls.files.find((f) => f.path.endsWith('/gone.txt'));
  check(r.ok && ls.v === 1 && entry !== undefined && entry.exists_locally === false && entry.versions.length === 2,
    'ls --json lists the deleted file as not local with both versions', r.out);
  check(typeof entry?.deleted_at === 'number', 'ls --json gives the deleted file a deleted_at', r.out);
  const cat = ls.files.find((f) => f.path.endsWith('/cat.jpg'));
  check(cat?.exists_locally === true && cat.deleted_at === null, 'ls --json marks a present file as local', r.out);
  if (entry) {
    const back = path.join(tmp, 'gone-back.txt');
    r = bz(['restore', '--profile', 'photos', entry.path, '--to', back]);
    check(r.ok && fs.readFileSync(back, 'utf8') === 'second version, longer\n', 'a deleted file restores (newest version)', r.out);
    const older = path.join(tmp, 'gone-old.txt');
    const oldest = entry.versions[entry.versions.length - 1]!;
    r = bz(['restore', '--profile', 'photos', '--version', String(oldest.uploaded_at), entry.path, '--to', older]);
    check(r.ok && fs.readFileSync(older, 'utf8') === 'first version\n', 'restore --version returns the older version', r.out);
  }

  // A registered backup is not silently replaced by another signin.
  r = bz(['--profile', 'photos', 'signin', '--server', URL_, '--email', 'e2e@example.test'], { BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
  check(!r.ok && r.out.includes('--force'), 'signin over a registered backup is refused and mentions --force', r.out);

  // recover ignores a stale segment, and a full publish deletes it.
  const id = identity('default');
  const wt = await writeToken(id);
  const staleName = 'catalog/mnt-stale0000';
  const put = await fetch(`${URL_}/glaze/v1/blobs/${staleName}`, { method: 'PUT', headers: { authorization: wt, 'content-type': 'application/octet-stream' }, body: crypto.randomBytes(64) });
  check(put.status === 200, 'planted a stale catalog segment on the host', `HTTP ${put.status}`);
  const fresh2 = path.join(tmp, 'fresh-machine-2');
  const signinEnv = async () => ({ BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp(), BZ_RECOVERY_KEY: recoveryKey.toLowerCase() });
  r = bz(['recover', '--server', URL_, '--email', 'e2e@example.test', '--backup', 'default'], await signinEnv(), fresh2);
  check(r.ok && r.out.includes('ignored stale catalog segment') && r.out.includes('mnt-stale0000'), 'recover ignores a segment the meta does not list', r.out);
  const out2 = path.join(tmp, 'fresh2-note.txt');
  r = bz(['restore', path.join(tree, 'note.txt'), '--to', out2], {}, fresh2);
  check(r.ok && sameBytes(out2, path.join(tree, 'note.txt')), 'recovery with a stale segment around still restores', r.out);
  r = bz(['--profile', 'default', 'recovery', 'setup']);
  check(r.ok, 'recovery setup republishes the catalog in full', r.out);
  const list = await fetch(`${URL_}/glaze/v1/blobs`, { headers: { authorization: wt } });
  const names = ((await list.json()) as { blobs: Array<{ name: string }> }).blobs.map((b) => b.name);
  check(!names.includes(staleName) && names.some((n) => n.startsWith('catalog/')), 'a full publish deletes segments the meta no longer lists', names.join(', '));
}

/** A daemon with one source missing still backs up the present one and reports the absent one. */
async function checkMissingSource(): Promise<void> {
  const ssd = path.join(tmp, 'ssd');
  fs.mkdirSync(ssd, { recursive: true });
  fs.writeFileSync(path.join(ssd, 'x.txt'), 'on the drive\n');
  let r = bz(['--profile', 'photos', 'backup', photos, ssd]);
  check(r.ok, 'photos: a second source is recorded and backed up', r.out);
  fs.rmSync(ssd, { recursive: true });
  const logPath = path.join(tmp, 'daemon-missing.log');
  const log = fs.openSync(logPath, 'w');
  daemon = spawn(BIN, ['--data', state, 'daemon'], {
    env: { ...process.env, BZ_PASSWORD: '', BZ_CODE: '', BZCLIENT_SERVER: '', BZ_RECOVERY_KEY: '' },
    stdio: ['ignore', log, log],
  });
  const exited = new Promise<number | null>((resolve) => daemon!.once('exit', (code) => resolve(code)));
  const photosOf = (j: StatusJson) => j.backups.find((b) => b.name === 'photos') as unknown as { uploaded: number; pending: number; absent_sources: Array<{ path: string; label: string }>; health: Array<{ condition: string; kind: string }> };
  const ready = await waitFor('the daemon to settle with a source missing', () => {
    const j = statusJson();
    return j.daemon.running && j.daemon.state === 'idle' && photosOf(j).absent_sources.length === 1 && j;
  });
  check(ready !== false, 'daemon: starts with one source missing and reports it in absent_sources', fs.readFileSync(logPath, 'utf8'));
  // Only edit once the watcher is armed: a file written between the startup scan and the watch is
  // left to the next scheduled rescan, by design.
  const armed = ready && await waitFor('the photos watcher to start', () => /\[photos\] watching /.test(fs.readFileSync(logPath, 'utf8')), 20_000);
  if (ready && armed) {
    const before = photosOf(ready).uploaded;
    fs.writeFileSync(path.join(photos, 'while-ssd-away.txt'), 'present source keeps backing up\n' + crypto.randomBytes(500).toString('hex'));
    const up = await waitFor('the present source to upload', () => {
      const b = photosOf(statusJson());
      return b.uploaded > before && b.pending === 0 && b;
    });
    check(up !== false, 'daemon: the present source uploads while the other is missing', fs.readFileSync(logPath, 'utf8'));
    const h = photosOf(statusJson()).health.find((c) => c.condition === 'drive_absent');
    check(h?.kind === 'info', 'an absent source within the grace period is an info condition', JSON.stringify(photosOf(statusJson()).health));
  }
  daemon.kill('SIGTERM');
  await Promise.race([exited, new Promise((resolve) => setTimeout(resolve, 20_000))]);
  daemon = null;
}

/** Every size tier through a self-hosted backup, then a second version that reuses its fileId. */
async function checkSizes(): Promise<void> {
  const dir = path.join(tmp, 'sizes');
  fs.mkdirSync(dir, { recursive: true });
  const small = path.join(dir, 'small.txt');
  const medium = path.join(dir, 'medium.bin');
  const large = path.join(dir, 'large.bin');
  fs.writeFileSync(small, 'a small file, batched\n');
  // Above 15,000,000 bytes and up to 100 MiB: whole, alone, by upload_to_vault (a file up to
  // 15,000,000 bytes would be batched with the small file instead).
  fs.writeFileSync(medium, crypto.randomBytes(25 * 1024 * 1024)); // the size production refused as a batch
  // Just over 100 MiB, so it is large: eleven parts of 10 MiB (the last is 1 MiB + 1 byte).
  // A repeating block keeps it quick to compress.
  fs.writeFileSync(large, Buffer.alloc(100 * 1024 * 1024 + 1).fill(crypto.randomBytes(4096)));
  let r = bz(['--profile', 'sizes', 'signin', '--server', URL_, '--email', 'e2e@example.test'], { BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
  check(r.ok, 'sizes: backup registers', r.out);
  r = bz(['--profile', 'sizes', 'backup', dir]);
  // One batch for the small file, one for the medium file, one per large-file part.
  check(r.ok && /13 batch\(es\) accepted .* 0 refused/.test(r.out), 'sizes: small, medium and 11 large parts go up as 13 batches', r.out);
  const hguid = identity('sizes').hguid;
  // The official-format backup log: a line per whole file, per large-file part, and the reassembly
  // record, in bzdata/bzbackup/bzdatacenter inside the profile.
  const logDir = path.join(state, 'profiles', 'sizes', 'bzdata', 'bzbackup', 'bzdatacenter');
  const doneLines = (): string[][] => fs.readdirSync(logDir).filter((n) => /^bz_done_\d{8}_0\.dat$/.test(n)).sort()
    .flatMap((n) => fs.readFileSync(path.join(logDir, n), 'utf8').split('\n').filter(Boolean).map((l) => l.split('\t')));
  let done = doneLines();
  check(done.length === 14 && done.every((c) => c.length === 14 && c[0] === '5' && c[1] !== undefined && '+!'.includes(c[1])),
    'sizes: bz_done holds 14 v5 lines (small, medium, 11 parts, reassembly)', JSON.stringify(done.map((c) => c.slice(0, 8))));
  const parts = done.filter((c) => c[7]!.startsWith('k5_n'));
  check(parts.length === 11 && new Set(parts.map((c) => c[6])).size === 1 && new Set(parts.map((c) => c[11])).size === 11
    && done.at(-1)![1] === '!' && done.at(-1)![7] === 'k1_n0000b' && done.at(-1)![6] === parts[0]![6],
  'sizes: bz_done parts share the file’s fileId, carry their own cf ids, and end with the ! record', JSON.stringify(parts.map((c) => c[11])));
  let rows = chunkRows(hguid);
  check(rows.length === 13 && new Set(rows.map((c) => c.file_id)).size === 13, 'sizes: the server holds 13 chunks under 13 fileIds', JSON.stringify(rows.map((c) => c.size)));
  check(rows.filter((c) => c.size > 3 * 1024 * 1024).length === 1, 'sizes: the medium file is one chunk, whole');
  for (const [f, name] of [[small, 'small'], [medium, 'medium'], [large, 'large']] as const) {
    const out = path.join(tmp, `sizes-restored-${name}`);
    r = bz(['--profile', 'sizes', 'restore', f, '--to', out]);
    check(r.ok && sameBytes(out, f), `sizes: ${name} file restores byte-exact`, r.out);
  }

  // A second version of the medium file reuses its fileId under a new timestamp.
  const v1 = fs.readFileSync(medium);
  fs.writeFileSync(medium, crypto.randomBytes(25 * 1024 * 1024)); // the size production refused as a batch
  r = bz(['--profile', 'sizes', 'backup', dir]);
  check(r.ok && /1 batch\(es\) accepted/.test(r.out), 'sizes: only the changed file uploads again', r.out);
  rows = chunkRows(hguid);
  const ids = new Set(rows.map((c) => c.file_id));
  const reused = [...ids].filter((id) => rows.filter((c) => c.file_id === id).length === 2);
  check(rows.length === 14 && ids.size === 13 && reused.length === 1
    && new Set(rows.filter((c) => c.file_id === reused[0]).map((c) => c.stamp)).size === 2,
  'sizes: the new version reuses the file’s fileId under a new timestamp', JSON.stringify(rows));
  done = doneLines();
  const mediumLines = done.filter((c) => c[13]!.endsWith('/medium.bin'));
  check(done.length === 15 && mediumLines.length === 2 && mediumLines[0]![6] === mediumLines[1]![6] && mediumLines[0]![8] !== mediumLines[1]![8],
    'sizes: bz_done adds a second + line for the changed file, with the same fileId and a new SHA-1');
  const out2 = path.join(tmp, 'sizes-restored-medium-v2');
  r = bz(['--profile', 'sizes', 'restore', medium, '--to', out2]);
  check(r.ok && sameBytes(out2, medium), 'sizes: the new version restores', r.out);
  r = bz(['ls', '--profile', 'sizes', '--json']);
  interface LsFile { path: string; versions: Array<{ uploaded_at: number }> }
  const entry = (JSON.parse(r.out) as { files: LsFile[] }).files.find((f) => f.path.endsWith('/medium.bin'));
  check(r.ok && entry?.versions.length === 2, 'sizes: ls lists both versions of the file', r.out);
  if (entry) {
    const outOld = path.join(tmp, 'sizes-restored-medium-v1');
    r = bz(['--profile', 'sizes', 'restore', '--version', String(entry.versions[entry.versions.length - 1]!.uploaded_at), medium, '--to', outOld]);
    check(r.ok && fs.readFileSync(outOld).equals(v1), 'sizes: the old version still restores, from the same fileId', r.out);
  }

  // A medium file the pod refused once is retried by vault on the next pass, not as a batch
  // (production: a retried 25 MiB file went out as upload_batch_of_files and was refused again).
  const retried = path.join(dir, 'retried.bin');
  fs.writeFileSync(retried, crypto.randomBytes(25 * 1024 * 1024));
  await fetch(`${URL_}/debug/refuse-vault/1`, { method: 'POST' });
  r = bz(['--profile', 'sizes', 'backup', dir]);
  check(!r.ok || /[1-9]\d* refused/.test(r.out), 'sizes: the pod refuses the medium file once', r.out);
  await fetch(`${URL_}/debug/refuse-vault/0`, { method: 'POST' });
  r = bz(['--profile', 'sizes', 'backup', dir]);
  check(r.ok && /1 batch\(es\) accepted .* 0 refused/.test(r.out), 'sizes: the refused medium file is retried and goes by vault', r.out);
  const outRetried = path.join(tmp, 'sizes-restored-retried');
  r = bz(['--profile', 'sizes', 'restore', retried, '--to', outRetried]);
  check(r.ok && sameBytes(outRetried, retried), 'sizes: the retried medium file restores byte-exact', r.out);

  // A copy at a new path uploads nothing: one `=` line (flags d--, its own fileId, the original's
  // fguid), and it restores byte-exact from the original's chunk.
  const copy = path.join(dir, 'small-copy.txt');
  fs.copyFileSync(small, copy);
  r = bz(['--profile', 'sizes', 'backup', dir]);
  check(r.ok && !/[1-9]\d* refused/.test(r.out), 'sizes: the copy is backed up without a refusal', r.out);
  check(chunkRows(hguid).length === 15, 'sizes: the copy uploads no chunk');
  done = doneLines();
  const original = done.find((c) => c[1] === '+' && c[13]!.endsWith('/small.txt'))!;
  const eq = done.filter((c) => c[1] === '=');
  check(eq.length === 1 && eq[0]![2] === 'd--' && eq[0]![5] === 'u--' && eq[0]![13]!.endsWith('/small-copy.txt')
    && eq[0]![4] === original[4] && eq[0]![6] !== original[6] && eq[0]![8] === original[8],
  'sizes: bz_done holds one = line against the original’s fguid with the copy’s own fileId', JSON.stringify(eq));
  const outCopy = path.join(tmp, 'sizes-restored-copy');
  r = bz(['--profile', 'sizes', 'restore', copy, '--to', outCopy]);
  check(r.ok && sameBytes(outCopy, copy), 'sizes: the deduplicated copy restores byte-exact', r.out);
}

try {
  await startServer();

  // Fixture: a small file, an empty file, and a multi-chunk random file.
  fs.writeFileSync(path.join(tree, 'note.txt'), 'hello, own server\n');
  fs.writeFileSync(path.join(tree, 'empty.txt'), '');
  fs.writeFileSync(path.join(tree, 'big.bin'), crypto.randomBytes(300_000));
  fs.writeFileSync(path.join(photos, 'cat.jpg'), crypto.randomBytes(70_000));

  // --- signin ---------------------------------------------------------------
  let r = bz(['signin', '--email', 'e2e@example.test']);
  check(!r.ok && r.out.includes('no destination'), 'signin without --server asks for a destination', r.out);

  r = bz(['signin', '--server', URL_, '--email', 'e2e@example.test', '--host', 'e2e-box'], { BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
  check(r.ok && r.out.includes(`registered with ${URL_}`), 'signin: password + TOTP challenge loop, host registered', r.out);
  const RK_RE = /^ {4}([A-Z2-7]{4}(?:-[A-Z2-7]{4}){7})$/m;
  const recoveryKey = RK_RE.exec(r.out)?.[1] ?? '';
  check(recoveryKey !== '', 'signin prints a recovery key once', r.out);

  // --- backup + restore -----------------------------------------------------
  r = bz(['backup', tree]);
  check(r.ok && /upload: 1 batch\(es\) accepted .* 0 refused/.test(r.out), 'backup: batch accepted by the server pod', r.out);
  check(/index: 3 uploaded, 0 pending, 0 rejected/.test(r.out), 'backup: every file uploaded', r.out);
  check(/catalog: \d+ file\(s\) recoverable/.test(r.out), 'backup: encrypted catalog uploaded', r.out);

  for (const f of ['note.txt', 'big.bin']) {
    const out = path.join(tmp, `restored-${f}`);
    r = bz(['restore', path.join(tree, f), '--to', out]);
    check(r.ok && fs.existsSync(out) && sameBytes(out, path.join(tree, f)), `restore ${f}: bytes match`, r.out);
  }

  // --- change → bare backup replays recorded paths → restore new version -----
  const backupVault = path.join(dataDir, 'live-vault', identity('default').hguid);
  const blobDir = path.join(backupVault, 'blobs');
  const catalogBlob = fs.readdirSync(blobDir).find((name) => name.startsWith('catalog__'));
  if (!catalogBlob) throw new Error('initial catalog segment missing');
  const catalogPath = path.join(blobDir, catalogBlob);
  const originalCatalog = path.join(tmp, 'catalog-before-failure');
  fs.renameSync(catalogPath, originalCatalog);
  fs.mkdirSync(catalogPath); // Force the server's atomic blob rename to fail.
  fs.writeFileSync(path.join(tree, 'note.txt'), 'hello again, version two\n');
  r = bz(['backup']);
  check(r.ok && /1 new\/changed/.test(r.out) && /1 batch\(es\) accepted/.test(r.out), 'second backup uploads only the change', r.out);
  check(r.out.includes('catalog upload failed'), 'catalog failure survives accepted file upload', r.out);
  // Pending is reported either way; it is a health condition only past 2x the (default 15 min)
  // publication interval, or at once when publication is unthrottled.
  r = bz(['status', '--check']);
  check(r.ok && !r.out.includes('CATALOG:'), 'a freshly pending catalog is not yet a health condition', r.out);
  r = bz(['status', '--all', '--json']);
  const pendingBackup = JSON.parse(r.out).backups.find((b: { name: string }) => b.name === 'default');
  check(pendingBackup?.catalog_pending === true && typeof pendingBackup.catalog_pending_since === 'number'
    && !pendingBackup.health.some((h: { condition: string }) => h.condition === 'catalog'),
  'status --json reports the pending catalog without a catalog condition', r.out);
  r = bz(['status', '--check'], { BZCLIENT_CATALOG_INTERVAL_MIN: '0' });
  check(!r.ok && r.out.includes('CATALOG:'), 'unthrottled, status flags outstanding catalog publication', r.out);
  fs.rmdirSync(catalogPath);
  fs.renameSync(originalCatalog, catalogPath);

  const chunkNames = () => chunkIds(path.basename(backupVault)).join('\n');
  const chunksBeforeRetry = chunkNames();
  r = bz(['backup']);
  check(r.ok && /catalog: 3 file\(s\) recoverable/.test(r.out) && chunkNames() === chunksBeforeRetry,
    'unchanged backup retries only the catalog', r.out);
  r = bz(['status', '--check']);
  check(r.ok && !r.out.includes('CATALOG:'), 'successful retry clears the catalog condition', r.out);
  const v2 = path.join(tmp, 'restored-note-v2.txt');
  r = bz(['restore', path.join(tree, 'note.txt'), '--to', v2]);
  check(r.ok && sameBytes(v2, path.join(tree, 'note.txt')), 'restore returns the new version', r.out);

  // --- a second profile on the same account (destination recorded per profile) --
  r = bz(['--profile', 'photos', 'signin', '--server', URL_, '--email', 'e2e@example.test'], { BZ_PASSWORD: 'wrong', BZ_CODE: '000000' });
  check(!r.ok && /credential problem: .*"type":"bad_password"/.test(r.out), 'wrong password is refused', r.out);
  r = bz(['--profile', 'photos', 'signin', '--server', URL_, '--email', 'e2e@example.test'], { BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
  check(r.ok, 'second profile registers its own host', r.out);
  r = bz(['--profile', 'photos', 'backup', photos]);
  check(r.ok && /1 batch\(es\) accepted/.test(r.out), 'second profile backs up', r.out);
  check(identity('default').hguid !== identity('photos').hguid, 'profiles have distinct hguids');

  r = bz(['backup', '--all']);
  check(r.ok && r.out.includes('[default] upload: nothing to do') && r.out.includes('[photos] upload: nothing to do'), 'backup --all: both prefixes up to date', r.out);

  // --- isolation + refusals -------------------------------------------------
  const tokA = await writeToken(identity('default'));
  check(tokA.startsWith('1_'), 'sync_host_info mints a write token');
  // The official form (capture 2026-12-10): no Authorization header, the host public key as the
  // `bzpostp` file. The client stores that key at registration.
  const officialSync = async (hguid: string, key: string | undefined) => {
    const form = new FormData();
    form.set('hguid', hguid);
    form.set('bzchk', '1234');
    form.set('bzauthenticatemethod', 'actualkey');
    if (key !== undefined) form.set('bzpostp', new Blob([key], { type: 'binary' }), 'bzdatap.zip');
    const res = await fetch(`${URL_}/api/sync_host_info`, { method: 'POST', body: form });
    return { status: res.status, text: await res.text() };
  };
  const keyA = (JSON.parse(fs.readFileSync(path.join(state, 'profiles', 'default', 'live-identity.json'), 'utf8')) as { host_public_key_pem?: string }).host_public_key_pem;
  const keyB = (JSON.parse(fs.readFileSync(path.join(state, 'profiles', 'photos', 'live-identity.json'), 'utf8')) as { host_public_key_pem?: string }).host_public_key_pem;
  check(!!keyA && !!keyB && keyA !== keyB, 'each registered host stores its own host public key');
  const okSync = await officialSync(identity('default').hguid, keyA);
  check(okSync.status === 200 && okSync.text.includes('bz_auth_token='), 'official sync_host_info (no Authorization, bzpostp) mints a write token', okSync.text);
  const wrongKey = await officialSync(identity('default').hguid, keyB);
  check(wrongKey.status === 401 && wrongKey.text.includes('reason="not_authorized"'), "official sync_host_info with another host's key is refused", wrongKey.text);
  const noKey = await officialSync(identity('default').hguid, undefined);
  check(noKey.status === 400 && noKey.text.includes('reason="empty_bzpostp"'), 'official sync_host_info without bzpostp is refused as empty_bzpostp', noKey.text);
  const st = await (await fetch(`${URL_}/debug/state`)).json() as { live: { chunks: Array<{ hguid: string; fileId: string; stamp: string }> } };
  const photoChunk = st.live.chunks.find((c) => c.hguid === identity('photos').hguid)!;
  const cross = await fetch(`${URL_}/glaze/v1/get_chunk`, {
    method: 'POST', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ hguid: photoChunk.hguid, fileId: photoChunk.fileId, timestamp: photoChunk.stamp, authToken: tokA }),
  });
  check(cross.status === 401, "a host's token cannot read another host's chunks", `HTTP ${cross.status}`);

  const bad = await fetch(`${URL_}/api/upload_batch_of_files`, {
    method: 'POST', headers: { authorization: tokA, 'content-type': 'text/xml' }, body: Buffer.from('bz_many_files_2' + '0'.repeat(200)),
  });
  const badText = await bad.text();
  check(bad.status === 400 && badText.includes('reason="interrupted"') && badText.includes('glaze_detail='), 'malformed batch refused as "interrupted" with a reason', badText);

  // --- durability: restart the server, restore again ------------------------
  await stopServer();
  await startServer();
  const again = path.join(tmp, 'restored-after-restart.bin');
  r = bz(['restore', path.join(tree, 'big.bin'), '--to', again]);
  check(r.ok && sameBytes(again, path.join(tree, 'big.bin')), 'after a server restart, restore still works', r.out);
  r = bz(['--profile', 'default', 'status']);
  check(r.ok && r.out.includes('recovery: ready'), 'status: recovery ready', r.out);

  // The server holds the escrowed registration key, never the data key: the escrowed key must
  // not unseal any file key.
  const hostDb = new DatabaseSync(path.join(dataDir, 'live.db'), { readOnly: true });
  const escrowed = (hostDb.prepare('SELECT private_key FROM hosts WHERE hguid=?').get(identity('default').hguid) as { private_key?: string } | undefined)?.private_key ?? '';
  hostDb.close();
  const localDer = fs.readFileSync(path.join(state, 'profiles', 'default', 'keys', 'pek_private.der'));
  const localPem = crypto.createPrivateKey({ key: localDer, format: 'der', type: 'pkcs1' }).export({ format: 'pem', type: 'pkcs1' }).toString();
  check(escrowed.includes('PRIVATE KEY') && escrowed.trim() !== localPem.trim(), 'the server holds an escrowed key, and it is not the data key');

  // --- recover onto a fresh machine ------------------------------------------
  const fresh = path.join(tmp, 'fresh-machine');
  const signinEnv = async () => ({ BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
  r = bz(['recover', '--server', URL_, '--email', 'e2e@example.test'], { ...await signinEnv(), BZ_RECOVERY_KEY: recoveryKey }, fresh);
  check(!r.ok && r.out.includes('several backups match') && r.out.includes('name="photos"'), 'recover lists backups when several match', r.out);
  const wrong = recoveryKey.startsWith('A') ? 'B' + recoveryKey.slice(1) : 'A' + recoveryKey.slice(1);
  r = bz(['recover', '--server', URL_, '--email', 'e2e@example.test', '--backup', 'default'], { ...await signinEnv(), BZ_RECOVERY_KEY: wrong }, fresh);
  check(!r.ok && r.out.includes('wrong recovery key'), 'a wrong recovery key is refused', r.out);
  check(!fs.existsSync(path.join(fresh, 'profiles', 'default', 'live-identity.json')), 'a failed recovery leaves no identity');
  r = bz(['recover', '--server', URL_, '--email', 'e2e@example.test', '--backup', 'default'], { ...await signinEnv(), BZ_RECOVERY_KEY: recoveryKey.toLowerCase() }, fresh);
  check(r.ok && /recovered backup [0-9a-f]{24}/.test(r.out), 'recover with the recovery key rebuilds the backup', r.out);
  for (const f of ['note.txt', 'big.bin']) {
    const out = path.join(tmp, `fresh-restored-${f}`);
    r = bz(['restore', path.join(tree, f), '--to', out], {}, fresh);
    check(r.ok && sameBytes(out, path.join(tree, f)), `fresh machine restores ${f} byte-exact`, r.out);
  }
  fs.writeFileSync(path.join(tree, 'note.txt'), 'version three, from the recovered machine\n');
  r = bz(['backup', tree], {}, fresh);
  check(r.ok && /1 new\/changed/.test(r.out) && /1 batch\(es\) accepted/.test(r.out), 'the recovered machine continues the backup (only the change uploads)', r.out);
  const v3 = path.join(tmp, 'fresh-note-v3.txt');
  r = bz(['restore', path.join(tree, 'note.txt'), '--to', v3], {}, fresh);
  check(r.ok && sameBytes(v3, path.join(tree, 'note.txt')), 'restore returns the version uploaded after recovery', r.out);

  await checkRestoreAndRecovery(recoveryKey);

  // --- rotate: new recovery key + data key; older versions stay restorable ---
  r = bz(['--profile', 'photos', 'recovery', 'setup']);
  const rotated = RK_RE.exec(r.out)?.[1] ?? '';
  check(r.ok && rotated !== '' && r.out.includes('1 earlier key(s) kept'), 'recovery setup rotates keys', r.out);
  const cat = path.join(tmp, 'restored-cat.jpg');
  r = bz(['--profile', 'photos', 'restore', path.join(photos, 'cat.jpg'), '--to', cat]);
  check(r.ok && sameBytes(cat, path.join(photos, 'cat.jpg')), 'after rotation, a version sealed to the old key restores', r.out);
  await checkNativeUpload();
  await checkInherit();
  await checkDaemon();
  await checkMissingSource();
  await checkSigninJson();
  await checkSizes();
} finally {
  daemon?.kill('SIGKILL');
  await stopServer();
  if (failures === 0) fs.rmSync(tmp, { recursive: true, force: true });
  else console.log(`\nstate kept for inspection: ${tmp}`);
}

console.log(failures === 0 ? '\nE2E PASSED' : `\nE2E FAILED (${failures})`);
process.exit(failures === 0 ? 0 : 1);
