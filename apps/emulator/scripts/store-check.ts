// store-check.ts — the SQLite metadata store: migration from the old live.json and from the schema
// that keyed chunks by fileId alone, crash durability, the refusal of a corrupt legacy file, and
// the server backup command (scripts/backup.ts).
// Spawns the emulator (BZ_TIER=all, free port, temp BZ_DATA_DIR) like glaze-check.ts.
// Usage: node scripts/store-check.ts   (exit code 1 on any failure)

import { spawn, spawnSync } from 'node:child_process';
import type { ChildProcess } from 'node:child_process';
import { createServer } from 'node:net';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { buildBzffChunk, BZFF_PAYLOAD_TERMINATOR, encodeBzmany2, framePayload, BZFF_FLAG, type Bzmany2Entry } from '@glaze/protocol-ts/src/bzmany2.ts';
import { makeProdFguid } from '@glaze/protocol-ts/src/bzformat.ts';

const ROOT = path.resolve(import.meta.dirname, '..');
type J = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

let failures = 0;
function check(cond: unknown, msg: string, detail = ''): void {
  if (cond) { console.log('ok   ' + msg); return; }
  failures++;
  console.log('FAIL ' + msg + (detail ? '\n' + detail.replace(/^/gm, '     | ') : ''));
}
const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));
const sha1 = (b: Uint8Array): string => crypto.createHash('sha1').update(b).digest('hex');
const sha256 = (b: Uint8Array): string => crypto.createHash('sha256').update(b).digest('hex');

interface Srv { url: string; proc: ChildProcess; stop: () => Promise<void>; kill9: () => Promise<void>; exited: Promise<number | null> }

async function freePort(): Promise<number> {
  return new Promise((resolve) => {
    const s = createServer().listen(0, '127.0.0.1', () => {
      const p = (s.address() as { port: number }).port;
      s.close(() => resolve(p));
    });
  });
}

async function start(dir: string): Promise<Srv> {
  const port = await freePort();
  const clean = { ...process.env };
  for (const k of Object.keys(clean)) if (k.startsWith('BZ_')) delete clean[k];
  const proc = spawn(process.execPath, ['--disable-warning=ExperimentalWarning', 'src/server.ts'], {
    cwd: ROOT,
    env: { ...clean, BZ_TIER: 'all', BZ_AUTH_MODE: 'owner', BZ_OWNER_PASSWORD: 'store-check-pw', PORT: String(port), BZ_DATA_DIR: dir, LOG_FORMAT: 'tiny' },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  let out = '';
  proc.stdout?.on('data', (d) => { out += String(d); });
  proc.stderr?.on('data', (d) => { out += String(d); });
  const exited = new Promise<number | null>((resolve) => proc.once('exit', (c) => resolve(c)));
  const url = `http://127.0.0.1:${port}`;
  let up = false;
  for (let i = 0; i < 100 && proc.exitCode === null; i++) {
    try { if ((await fetch(`${url}/healthz`)).ok) { up = true; break; } } catch { /* not up yet */ }
    await sleep(100);
  }
  if (!up) { await exited; throw Object.assign(new Error('server did not start'), { output: out }); }
  const srv: Srv = {
    url, proc, exited,
    stop: async () => { proc.kill('SIGTERM'); await exited; },
    kill9: async () => { proc.kill('SIGKILL'); await exited; },
  };
  return Object.assign(srv, { output: () => out });
}

async function post(url: string, p: string, body: unknown): Promise<J> {
  const res = await fetch(url + p, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
  return (await res.json()) as J;
}

async function signIn(url: string): Promise<{ session: string; accountId: string }> {
  const c = await post(url, '/b2api/v1/b2_create_session', {
    identity: { identityType: 'accountEmail', email: 'owner@example.test' },
    clientInfo: { deviceName: 'store-check', clientType: 'com/backblaze/backup/win' },
  });
  const r = await post(url, '/b2api/v1/b2_present_credentials', {
    credentials: { credentialsType: 'password', password: 'store-check-pw' }, infoRequested: ['accountProfile'], authToken: c.authToken,
  });
  return { session: r.authToken as string, accountId: r.info.accountProfile.accountId as string };
}

async function addHost(url: string, s: { session: string; accountId: string }, hguid: string): Promise<string> {
  const a = await fetch(`${url}/api2/at_install_time_add_host`, {
    method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded', authorization: s.session },
    body: JSON.stringify({ accountId: s.accountId, hguid, nqhostHex: Buffer.from('h').toString('hex'), privateKey: '-----BEGIN RSA PRIVATE KEY-----\nMIIB\n-----END RSA PRIVATE KEY-----\n', version: '10.0.4.1082' }),
  });
  if (a.status !== 200) throw new Error('add_host failed: ' + a.status);
  return syncToken(url, s.session, hguid);
}

async function syncToken(url: string, session: string, hguid: string): Promise<string> {
  const form = new FormData(); form.set('hguid', hguid); form.set('bzchk', '1234');
  const y = await fetch(`${url}/api/sync_host_info`, { method: 'POST', headers: { authorization: session }, body: form });
  const m = /bz_auth_token="([^"]+)"/.exec(await y.text());
  if (!m) throw new Error('no bz_auth_token');
  return m[1]!;
}

/** Chunks are keyed by fileId and the header timestamp; `stamp` null asks for a chunk stored before that keying. */
const STAMP = '20261208120000';
async function getChunk(url: string, hguid: string, fileId: string, tok: string, stamp: string | null = STAMP): Promise<{ status: number; bytes: Buffer }> {
  const r = await fetch(`${url}/glaze/v1/get_chunk`, {
    method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ hguid, fileId, timestamp: stamp ?? undefined, authToken: tok }),
  });
  return { status: r.status, bytes: Buffer.from(await r.arrayBuffer()) };
}

const hex16 = (n: bigint): string => n.toString(16).padStart(16, '0');

function chunk(hguid: string, fileId: bigint, pos: number, size: number, timestamp = STAMP): Bzmany2Entry {
  const body = Buffer.concat([framePayload(BZFF_FLAG, crypto.randomBytes(Math.ceil(size / 16) * 16)), Buffer.from([BZFF_PAYLOAD_TERMINATOR])]);
  return buildBzffChunk({ typeDigit: pos === 0 ? 0 : 1, hguid, fileId, timestamp, payload: body });
}

async function uploadBatch(url: string, hguid: string, tok: string, entries: Bzmany2Entry[]): Promise<Response> {
  const targets = await post(url, '/api2/get_b1_upload_urls', { hguid, authToken: tok });
  const m = /^c(\d+)_v(\d+)_t(\d+)$/.exec(targets.uploadTargets?.[0]?.cvt ?? '');
  if (!m) throw new Error('no cvt');
  const fguid = makeProdFguid({ hguid, fileId: 0, cluster: m[1]!, vault: m[2]!, target: m[3]! });
  return fetch(`${url}/api/upload_batch_of_files`, {
    method: 'POST', headers: { authorization: tok, 'content-type': 'text/xml' }, body: encodeBzmany2(fguid, entries),
  });
}

const base = fs.mkdtempSync(path.join(os.tmpdir(), 'glaze-store-'));
let srv: Srv | null = null;
try {
  // ---------------------------------------------------------------- migration
  const dirM = path.join(base, 'migrate');
  fs.mkdirSync(dirM);
  srv = await start(dirM);
  const sess = await signIn(srv.url); // creates the owner account whose id the fixture references
  await srv.stop(); srv = null;
  for (const x of ['', '-wal', '-shm']) fs.rmSync(path.join(dirM, 'live.db' + x), { force: true });

  const hOld = '1'.repeat(24), hOther = '2'.repeat(24);
  const chunkBytes = Buffer.concat([Buffer.from('old store chunk '), crypto.randomBytes(300)]);
  const blobEnvelope = crypto.randomBytes(200);
  const blobMeta = Buffer.from(JSON.stringify({ name: 'old laptop' }));
  const now = Date.now();
  const fixture = {
    cvtVersion: 3,
    hosts: {
      [hOld]: { hguid: hOld, accountId: sess.accountId, nqhost: 'oldhost', license: 'lic_fixture', privateKey: '-----BEGIN RSA PRIVATE KEY-----\nFIXTURE\n-----END RSA PRIVATE KEY-----\n', version: '10.0.4.1082', registeredAt: now - 5000, lastSync: now - 1000 },
      [hOther]: { hguid: hOther, accountId: 'someone-else', nqhost: 'x', license: 'lic_x', privateKey: 'k', version: '', registeredAt: now - 5000, lastSync: null },
    },
    writeTokens: {
      live: { token: '1_fixture_live', hguid: hOld, accountId: sess.accountId, cvt: 'c000_v0000003_t0001', expiresAt: now + 3_600_000 },
      dead: { token: '1_fixture_dead', hguid: hOld, accountId: sess.accountId, cvt: 'c000_v0000003_t0001', expiresAt: now - 1000 },
    },
    chunks: {
      [`${hOld}:${hex16(7n)}`]: { hguid: hOld, fileId: hex16(7n), size: chunkBytes.length, sha1: sha1(chunkBytes), batchFguid: 'fg', storedAt: now - 4000 },
      [`${hOld}:${hex16(300n)}`]: { hguid: hOld, fileId: hex16(300n), size: 5, sha1: sha1(Buffer.from('hello')), batchFguid: 'fg', storedAt: now - 4000 },
    },
    blobs: {
      [`${hOld}:envelope`]: { hguid: hOld, name: 'envelope', size: blobEnvelope.length, sha256: sha256(blobEnvelope), updatedAt: now - 3000 },
      [`${hOld}:meta`]: { hguid: hOld, name: 'meta', size: blobMeta.length, sha256: sha256(blobMeta), updatedAt: now - 3000 },
    },
  };
  const vault = path.join(dirM, 'live-vault', hOld);
  fs.mkdirSync(path.join(vault, 'blobs'), { recursive: true });
  fs.writeFileSync(path.join(vault, `${hex16(7n)}.bzff`), chunkBytes);
  fs.writeFileSync(path.join(vault, `${hex16(300n)}.bzff`), 'hello');
  fs.writeFileSync(path.join(vault, 'blobs', 'envelope'), blobEnvelope);
  fs.writeFileSync(path.join(vault, 'blobs', 'meta'), blobMeta);
  fs.writeFileSync(path.join(dirM, 'live.json'), JSON.stringify(fixture, null, 2));

  srv = await start(dirM);
  check(!fs.existsSync(path.join(dirM, 'live.json')) && fs.existsSync(path.join(dirM, 'live.json.migrated')), 'migration: live.json renamed to live.json.migrated');
  check(fs.existsSync(path.join(dirM, 'live.db')), 'migration: live.db created');
  check(JSON.parse(fs.readFileSync(path.join(dirM, 'live.json.migrated'), 'utf8')).cvtVersion === 3, 'migration: the old file is kept intact');
  const out = (srv as unknown as { output: () => string }).output();
  check(/migrated live\.json → live\.db: 2 host\(s\), 2 chunk\(s\), 2 blob\(s\), 1 live token\(s\)/.test(out), 'migration: logged with counts (expired tokens dropped)', out);

  let r = await fetch(`${srv.url}/glaze/v1/hosts`, { headers: { authorization: sess.session } });
  let j = (await r.json()) as J;
  const mine = (j.hosts as J[]).find((h) => h.hguid === hOld);
  check(r.status === 200 && j.hosts.length === 1 && mine?.hasEnvelope === true && mine?.meta?.name === 'old laptop' && mine?.nqhost === 'oldhost' && mine?.lastSync === fixture.hosts[hOld]?.lastSync,
    'migration: hosts, envelope and meta blobs carried over (other accounts’ hosts stay theirs)', JSON.stringify(j));
  const tok = await syncToken(srv.url, sess.session, hOld);
  let c = await getChunk(srv.url, hOld, hex16(7n), tok, null);
  check(c.status === 200 && c.bytes.equals(chunkBytes), 'migration: migrated chunk is served byte-exact (a request without a timestamp)');
  check((await getChunk(srv.url, hOld, hex16(7n), tok)).status === 404, 'migration: the migrated chunk has no timestamp, so one is not found by a timestamp');
  check((await getChunk(srv.url, hOld, hex16(8n), tok, null)).status === 404, 'migration: unknown chunk id is still 404');
  r = await fetch(`${srv.url}/glaze/v1/hosts/${hOld}/max-file-id`, { headers: { authorization: sess.session } });
  j = (await r.json()) as J;
  check(r.status === 200 && j.maxFileId === hex16(300n) && j.chunks === 2, 'migration: max-file-id sees the migrated chunks (300 > 7 numerically)', JSON.stringify(j));
  r = await fetch(`${srv.url}/glaze/v1/blobs/envelope`, { headers: { authorization: tok } });
  check(r.status === 200 && Buffer.from(await r.arrayBuffer()).equals(blobEnvelope), 'migration: blob served byte-exact');
  r = await fetch(`${srv.url}/api/sync_host_info`, { method: 'POST', headers: { authorization: sess.session }, body: (() => { const f = new FormData(); f.set('hguid', hOld); f.set('bzchk', '1234'); return f; })() });
  check(/bz_cvt="c000_v0000003_t0001"/.test(await r.text()), 'migration: cvt version carried over');
  // the unexpired old token still works, the expired one does not
  r = await fetch(`${srv.url}/glaze/v1/blobs`, { headers: { authorization: '1_fixture_live' } });
  check(r.status === 200, 'migration: an unexpired write token survives');
  r = await fetch(`${srv.url}/glaze/v1/blobs`, { headers: { authorization: '1_fixture_dead' } });
  check(r.status === 401, 'migration: an expired write token is dropped');

  // a new upload under a migrated fileId lands next to it, keyed by its own timestamp
  const next = chunk(hOld, 7n, 0, 100);
  r = await uploadBatch(srv.url, hOld, tok, [next]);
  check(r.status === 200, 'a migrated fileId may be reused under a timestamp', `${r.status}`);
  c = await getChunk(srv.url, hOld, hex16(7n), tok, null);
  check(c.status === 200 && c.bytes.equals(chunkBytes), 'migration: the migrated chunk is unchanged by the new version');
  c = await getChunk(srv.url, hOld, hex16(7n), tok);
  check(c.status === 200 && c.bytes.equals(next.chunk), 'migration: the new version is served by its timestamp');

  await srv.stop(); srv = await start(dirM);
  c = await getChunk(srv.url, hOld, hex16(7n), await syncToken(srv.url, sess.session, hOld), null);
  check(c.status === 200 && c.bytes.equals(chunkBytes) && !fs.existsSync(path.join(dirM, 'live.json')), 'migration: a second start keeps everything and does not migrate again');
  await srv.stop(); srv = null;

  // ---------------------------------------------------------------- migration: schema 1 (chunks keyed by fileId alone)
  const dirS = path.join(base, 'schema1');
  fs.mkdirSync(dirS);
  srv = await start(dirS);
  const sS = await signIn(srv.url);
  const hS = 'a'.repeat(24);
  let tS = await addHost(srv.url, sS, hS);
  const before = [chunk(hS, 5n, 0, 3000), chunk(hS, 6n, 1, 700)];
  r = await uploadBatch(srv.url, hS, tS, before);
  check(r.status === 200, 'schema 1: upload acknowledged');
  await srv.stop(); srv = null;
  {
    // Put the database back into the schema-1 shape: no stamp column, key (hguid, file_id).
    const old = new DatabaseSync(path.join(dirS, 'live.db'));
    old.exec(`ALTER TABLE chunks RENAME TO chunks_new;
      CREATE TABLE chunks (hguid TEXT NOT NULL, file_id TEXT NOT NULL, size INTEGER NOT NULL, sha1 TEXT NOT NULL,
        batch_fguid TEXT NOT NULL, stored_at INTEGER NOT NULL, pack TEXT, off INTEGER, PRIMARY KEY (hguid, file_id)) WITHOUT ROWID;
      INSERT INTO chunks SELECT hguid, file_id, size, sha1, batch_fguid, stored_at, pack, off FROM chunks_new;
      DROP TABLE chunks_new;
      UPDATE meta SET value = '1' WHERE key = 'schema_version';`);
    old.close();
  }
  srv = await start(dirS);
  tS = await syncToken(srv.url, sS.session, hS);
  const cols = (() => { const d = new DatabaseSync(path.join(dirS, 'live.db')); try { return (d.prepare('PRAGMA table_info(chunks)').all() as J[]).map((x) => x.name as string); } finally { d.close(); } })();
  check(cols.includes('stamp'), 'schema 1: the chunks table is rebuilt with a stamp column', cols.join(','));
  const ver = (() => { const d = new DatabaseSync(path.join(dirS, 'live.db')); try { return (d.prepare("SELECT value FROM meta WHERE key = 'schema_version'").get() as J).value; } finally { d.close(); } })();
  check(ver === '2', 'schema 1: schema_version is now 2', String(ver));
  for (const e of before) {
    const got = await getChunk(srv.url, hS, hex16(e.fileId), tS, null);
    check(got.status === 200 && got.bytes.equals(e.chunk), `schema 1: chunk ${e.fileId} is still served byte-exact without a timestamp`);
    check((await getChunk(srv.url, hS, hex16(e.fileId), tS)).status === 404, `schema 1: chunk ${e.fileId} is not found under a timestamp it never had`);
  }
  r = await fetch(`${srv.url}/glaze/v1/hosts/${hS}/max-file-id`, { headers: { authorization: sS.session } });
  j = (await r.json()) as J;
  check(r.status === 200 && j.maxFileId === hex16(6n) && j.chunks === 2, 'schema 1: max-file-id still works', JSON.stringify(j));
  r = await uploadBatch(srv.url, hS, tS, before); // same ids and bytes, now under a timestamp
  check(r.status === 200 && (await getChunk(srv.url, hS, hex16(5n), tS)).status === 200 && (await getChunk(srv.url, hS, hex16(5n), tS, null)).status === 200,
    'schema 1: the same fileId is stored again under a timestamp, next to the migrated row');
  await srv.stop(); srv = await start(dirS); // a second start leaves the migrated database alone
  check((await getChunk(srv.url, hS, hex16(5n), await syncToken(srv.url, sS.session, hS), null)).status === 200, 'schema 1: a second start keeps the migrated rows');
  await srv.stop(); srv = null;

  // a legacy file that is not JSON stops the server rather than starting empty
  fs.writeFileSync(path.join(dirM, 'live.json'), '{ truncated');
  let refused = false, why = '';
  try { srv = await start(dirM); } catch (e) { refused = true; why = (e as { output?: string }).output ?? ''; }
  check(refused && /not valid JSON/.test(why) && fs.existsSync(path.join(dirM, 'live.json')), 'a corrupt legacy live.json stops the server and is left in place', why.slice(0, 300));
  if (srv) { await srv.stop(); srv = null; }
  fs.rmSync(path.join(dirM, 'live.json'));

  // ---------------------------------------------------------------- durability: kill -9 after the ack
  const dirD = path.join(base, 'durable');
  fs.mkdirSync(dirD);
  srv = await start(dirD);
  const sD = await signIn(srv.url);
  const hD = 'd'.repeat(24);
  const tD = await addHost(srv.url, sD, hD);
  const sent = [chunk(hD, 1n, 0, 4000), chunk(hD, 2n, 1, 9000), chunk(hD, 3n, 1, 100)];
  r = await uploadBatch(srv.url, hD, tD, sent);
  check(r.status === 200, 'upload acknowledged');
  const envelope = crypto.randomBytes(777);
  await fetch(`${srv.url}/glaze/v1/blobs/envelope`, { method: 'PUT', headers: { authorization: tD }, body: envelope });
  await srv.kill9(); srv = null;
  srv = await start(dirD);
  const tD2 = await syncToken(srv.url, sD.session, hD);
  let allThere = true;
  for (const e of sent) {
    const got = await getChunk(srv.url, hD, hex16(e.fileId), tD2);
    if (got.status !== 200 || !got.bytes.equals(e.chunk)) allThere = false;
  }
  check(allThere, 'after kill -9 every acknowledged chunk is present byte-exact');
  r = await fetch(`${srv.url}/glaze/v1/blobs/envelope`, { headers: { authorization: tD2 } });
  check(r.status === 200 && Buffer.from(await r.arrayBuffer()).equals(envelope), 'after kill -9 the acknowledged blob is present');
  const packDir = path.join(dirD, 'live-vault', hD, 'packs');
  check(fs.readdirSync(packDir).length === 1 && fs.readdirSync(packDir).every((f) => f.endsWith('.pack')) && !fs.readdirSync(path.join(dirD, 'live-vault', hD)).some((f) => f.endsWith('.bzff')),
    'a batch of three chunks is stored as one pack file, no temp files left');
  // a lost pack is repaired by re-uploading the same chunks (identical content is accepted and re-stored)
  const lostPack = path.join(packDir, fs.readdirSync(packDir)[0]!);
  const packBytes = fs.readFileSync(lostPack);
  fs.rmSync(lostPack);
  check((await getChunk(srv.url, hD, hex16(sent[0]!.fileId), tD2)).status === 404, 'a chunk whose pack file is gone is reported missing');
  r = await uploadBatch(srv.url, hD, tD2, sent);
  let repaired = r.status === 200;
  for (const e of sent) { const got = await getChunk(srv.url, hD, hex16(e.fileId), tD2); if (got.status !== 200 || !got.bytes.equals(e.chunk)) repaired = false; }
  check(repaired, 're-uploading identical chunks repairs a lost pack');
  fs.rmSync(path.join(packDir, fs.readdirSync(packDir).find((f) => f.endsWith('.pack') && fs.readFileSync(path.join(packDir, f)).length === packBytes.length)!));
  r = await uploadBatch(srv.url, hD, tD2, sent);
  check(r.status === 200 && fs.readdirSync(packDir).length === 1, 'the repair left exactly one pack');
  const sqlite = new DatabaseSync(path.join(dirD, 'live.db'));
  const jm = (sqlite.prepare('PRAGMA journal_mode').get() as J).journal_mode;
  sqlite.close();
  check(jm === 'wal', 'database is in WAL mode', String(jm));

  // ---------------------------------------------------------------- backup
  const dest = path.join(base, 'offsite');
  const bk = (extra: string[] = [], data = dirD, to = dest) => spawnSync(process.execPath, ['--disable-warning=ExperimentalWarning', 'scripts/backup.ts', to, ...extra], {
    cwd: ROOT, encoding: 'utf8', env: { ...process.env, BZ_DATA_DIR: data },
  });
  // back up while the server is up and serving
  let b = bk();
  check(b.status === 0 && /3 chunk\(s\), 1 blob\(s\)/.test(b.stdout) && /2 file\(s\) copied/.test(b.stdout), 'backup (server running) succeeds and counts rows and files', b.stdout + b.stderr);
  check(fs.existsSync(path.join(dest, 'live.db')) && fs.existsSync(path.join(dest, 'auth.json')) && fs.existsSync(path.join(dest, 'BACKUP.json')), 'backup has live.db, auth.json and a manifest');
  check(!fs.readdirSync(dest).some((f) => f.endsWith('.tmp') || f.endsWith('-wal') || f.endsWith('-shm')), 'backup leaves no temp or WAL files');
  b = bk();
  check(b.status === 0 && /0 file\(s\) copied/.test(b.stdout) && /unchanged/.test(b.stdout), 'a second backup copies nothing (rsync-style)', b.stdout + b.stderr);
  // more data lands, then an incremental pass copies just that
  const more = [chunk(hD, 10n, 0, 2000)];
  r = await uploadBatch(srv.url, hD, tD2, more);
  b = bk();
  check(r.status === 200 && b.status === 0 && /1 file\(s\) copied/.test(b.stdout) && /4 chunk\(s\)/.test(b.stdout), 'incremental backup copies only the new chunk', b.stdout + b.stderr);
  // a damaged copy: missing file is repaired, same-size corruption needs --checksum
  const copyChunk = path.join(dest, 'live-vault', hD, 'packs', fs.readdirSync(path.join(dest, 'live-vault', hD, 'packs')).sort()[0]!);
  fs.rmSync(copyChunk);
  b = bk();
  check(b.status === 0 && /1 file\(s\) copied/.test(b.stdout) && fs.existsSync(copyChunk), 'a file missing from the copy is restored');
  const good = fs.readFileSync(copyChunk);
  const bad = Buffer.from(good); bad[100] = (bad[100] ?? 0) ^ 0xff;
  fs.writeFileSync(copyChunk, bad); // same size, newer mtime: invisible to the quick check
  b = bk();
  check(b.status === 0 && fs.readFileSync(copyChunk).equals(bad), 'quick check trusts size and mtime (as rsync does)');
  b = bk(['--checksum']);
  check(b.status === 0 && fs.readFileSync(copyChunk).equals(good), '--checksum finds and repairs same-size corruption', b.stdout + b.stderr);
  // prune removes what the server no longer has
  await fetch(`${srv.url}/glaze/v1/blobs/extra`, { method: 'PUT', headers: { authorization: tD2 }, body: Buffer.from('x') });
  bk();
  await fetch(`${srv.url}/glaze/v1/blobs/extra`, { method: 'DELETE', headers: { authorization: tD2 } });
  b = bk();
  check(fs.existsSync(path.join(dest, 'live-vault', hD, 'blobs', 'extra')), 'a deleted blob stays in the copy by default');
  b = bk(['--prune']);
  check(b.status === 0 && !fs.existsSync(path.join(dest, 'live-vault', hD, 'blobs', 'extra')), '--prune removes files the server no longer has', b.stdout + b.stderr);
  // refuses nesting
  b = bk([], dirD, path.join(dirD, 'inside'));
  check(b.status === 64, 'backup refuses a destination inside the data directory', String(b.status));
  await srv.stop(); srv = null;

  // restore: a server started on the copy serves the same data
  const restored = path.join(base, 'restored');
  fs.cpSync(dest, restored, { recursive: true });
  srv = await start(restored);
  const tR = await syncToken(srv.url, sD.session, hD);
  let same = true;
  for (const e of [...sent, ...more]) {
    const got = await getChunk(srv.url, hD, hex16(e.fileId), tR);
    if (got.status !== 200 || !got.bytes.equals(e.chunk)) same = false;
  }
  check(same, 'a server started on the offsite copy serves every chunk byte-exact (and the same sign-in)');
  r = await fetch(`${srv.url}/glaze/v1/blobs/envelope`, { headers: { authorization: tR } });
  check(r.status === 200 && Buffer.from(await r.arrayBuffer()).equals(envelope), 'the restored server serves the blob');
} catch (e) {
  failures++;
  console.log('FAIL exception: ' + (e instanceof Error ? e.stack : String(e)));
} finally {
  if (srv) await srv.stop();
  if (failures === 0) fs.rmSync(base, { recursive: true, force: true });
  else console.log(`\nstate kept: ${base}`);
}

console.log(failures === 0 ? '\nSTORE CHECK PASSED' : `\nSTORE CHECK FAILED (${failures})`);
process.exit(failures === 0 ? 0 : 1);
