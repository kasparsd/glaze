// glaze-check.ts — HTTP-level test of the glaze server extension (docs/approach/recovery.md §3):
// per-host blobs, the account's host list, and exact chunk retrieval after live uploads.
// Spawns the emulator (BZ_TIER=all, free port, temp
// BZ_DATA_DIR) and signs in through the real protocol.
// Usage: node scripts/glaze-check.ts   (exit code 1 on any failure)

import { spawn } from 'node:child_process';
import type { ChildProcess } from 'node:child_process';
import { createServer } from 'node:net';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  buildBzffChunk, buildNativeBzffChunk, BZFF_FLAG, BZFF_PAYLOAD_TERMINATOR,
  encodeBzmany2, framePayload, type Bzmany2Entry,
} from '@glaze/protocol-ts/src/bzmany2.ts';
import { makeProdFguid } from '@glaze/protocol-ts/src/bzformat.ts';
import { aesEncrypt } from '@glaze/protocol-ts/src/crypto.ts';

const ROOT = path.resolve(import.meta.dirname, '..');
type J = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

let failures = 0;
function check(cond: unknown, msg: string, detail = ''): void {
  if (cond) { console.log('ok   ' + msg); return; }
  failures++;
  console.log('FAIL ' + msg + (detail ? '\n' + detail.replace(/^/gm, '     | ') : ''));
}
const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));
const sha256 = (b: Uint8Array): string => crypto.createHash('sha256').update(b).digest('hex');

interface Srv { url: string; stop: () => Promise<void> }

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
  const p: ChildProcess = spawn(process.execPath, ['src/server.ts'], {
    cwd: ROOT,
    env: { ...clean, BZ_TIER: 'all', BZ_AUTH_MODE: 'owner', BZ_OWNER_PASSWORD: 'glaze-check-pw', PORT: String(port), BZ_DATA_DIR: dir, LOG_FORMAT: 'tiny' },
    stdio: ['ignore', 'ignore', 'inherit'],
  });
  const url = `http://127.0.0.1:${port}`;
  for (let i = 0; i < 100; i++) {
    try { if ((await fetch(`${url}/healthz`)).ok) break; } catch { /* not up yet */ }
    await sleep(100);
  }
  return { url, stop: () => new Promise<void>((resolve) => { p.once('exit', () => resolve()); p.kill(); }) };
}

async function post(url: string, p: string, body: unknown): Promise<J> {
  const res = await fetch(url + p, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
  return (await res.json()) as J;
}

async function signIn(url: string): Promise<{ session: string; accountId: string }> {
  const c = await post(url, '/b2api/v1/b2_create_session', {
    identity: { identityType: 'accountEmail', email: 'owner@example.test' },
    clientInfo: { deviceName: 'glaze-check', clientType: 'com/backblaze/backup/win' },
  });
  const r = await post(url, '/b2api/v1/b2_present_credentials', {
    credentials: { credentialsType: 'password', password: 'glaze-check-pw' }, infoRequested: ['accountProfile'], authToken: c.authToken,
  });
  return { session: r.authToken as string, accountId: r.info.accountProfile.accountId as string };
}

/** Register a host on the account and return its write token (bz_auth_token). */
async function addHost(url: string, s: { session: string; accountId: string }, hguid: string, privateKey: string): Promise<string> {
  const a = await fetch(`${url}/api2/at_install_time_add_host`, {
    method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded', authorization: s.session },
    body: JSON.stringify({ accountId: s.accountId, hguid, nqhostHex: Buffer.from('host-' + hguid.slice(0, 4)).toString('hex'), privateKey, version: '10.0.4.1082' }),
  });
  if (a.status !== 200) throw new Error('add_host failed: ' + a.status);
  const form = new FormData(); form.set('hguid', hguid); form.set('bzchk', '1234');
  const y = await fetch(`${url}/api/sync_host_info`, { method: 'POST', headers: { authorization: s.session }, body: form });
  const m = /bz_auth_token="([^"]+)"/.exec(await y.text());
  if (!m) throw new Error('no bz_auth_token');
  return m[1]!;
}

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'glaze-blobs-'));
let srv: Srv | null = null;
try {
  srv = await start(dir);
  let url = srv.url;
  const sess = await signIn(url);
  const hA = 'a'.repeat(24), hB = 'b'.repeat(24);
  const registrationKeys = crypto.generateKeyPairSync('rsa', { modulusLength: 2048 });
  const tA = await addHost(url, sess, hA, registrationKeys.privateKey.export({ type: 'pkcs1', format: 'pem' }).toString());
  const tB = await addHost(url, sess, hB, '-----BEGIN RSA PRIVATE KEY-----\nMIIB\n-----END RSA PRIVATE KEY-----\n');

  const B = (name: string): string => `${url}/glaze/v1/blobs/${name}`;
  const put = (name: string, tok: string | undefined, body: Uint8Array, ct = 'application/octet-stream') =>
    fetch(B(name), { method: 'PUT', headers: { ...(tok ? { authorization: tok } : {}), 'content-type': ct }, body });
  const get = (name: string, tok: string | undefined) => fetch(B(name), { headers: tok ? { authorization: tok } : {} });
  const list = (tok: string | undefined) => fetch(`${url}/glaze/v1/blobs`, { headers: tok ? { authorization: tok } : {} });
  const del = (name: string, tok: string | undefined) => fetch(B(name), { method: 'DELETE', headers: tok ? { authorization: tok } : {} });
  const bytesOf = async (r: Response): Promise<Buffer> => Buffer.from(await r.arrayBuffer());
  const hosts = (h: string | undefined) => fetch(`${url}/glaze/v1/hosts`, { headers: h ? { authorization: h } : {} });

  // Both chunk modes travel through the same authenticated pod upload and retrieval routes.
  const targets = await post(url, '/api2/get_b1_upload_urls', { hguid: hA, authToken: tA });
  const cvt = /^c(\d+)_v(\d+)_t(\d+)$/.exec(targets.uploadTargets?.[0]?.cvt ?? '');
  if (!cvt) throw new Error('upload target did not supply a cvt');
  const fguid = makeProdFguid({ hguid: hA, fileId: 0, cluster: cvt[1]!, vault: cvt[2]!, target: cvt[3]! });
  const upload = (entries: Bzmany2Entry[]) => fetch(`${url}/api/upload_batch_of_files`, {
    method: 'POST', headers: { authorization: tA, 'content-type': 'text/xml' }, body: encodeBzmany2(fguid, entries),
  });
  const timestamp = '20261207225836';
  // A stored chunk is keyed by its fileId and the upload's timestamp (the header's 14 digits).
  const getChunk = (entry: Bzmany2Entry, stamp: string | null = timestamp) => fetch(`${url}/glaze/v1/get_chunk`, {
    method: 'POST', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ hguid: hA, fileId: entry.fileId.toString(16).padStart(16, '0'), timestamp: stamp ?? undefined, authToken: tA }),
  });
  const inner = Buffer.from('emulator chunk fixture\0qbzend');
  const native = buildNativeBzffChunk({ typeDigit: 0, hguid: hA, fileId: 1n, timestamp }, inner, registrationKeys.publicKey);
  const iv = crypto.randomBytes(16);
  const opaque = framePayload(BZFF_FLAG, Buffer.concat([iv, aesEncrypt(inner, crypto.randomBytes(16), iv)]));
  const glaze = buildBzffChunk({
    typeDigit: 1, hguid: hA, fileId: 2n, timestamp,
    payload: Buffer.concat([opaque, Buffer.from([BZFF_PAYLOAD_TERMINATOR])]),
  });
  const uploadResult = await upload([native, glaze]);
  check(uploadResult.status === 200 && /result="true"/.test(await uploadResult.text()), 'pod accepts native and Glaze chunks in the same batch');
  for (const [label, entry] of [['native', native], ['Glaze', glaze]] as const) {
    const restored = await getChunk(entry);
    check(restored.status === 200 && (await bytesOf(restored)).equals(entry.chunk), `${label} get_chunk returns the exact uploaded bytes`);
  }
  const missingTerminator = buildBzffChunk({
    typeDigit: 0, hguid: hA, fileId: 3n, timestamp, payload: Buffer.from('unterminated test payload'),
  });
  const refused = await upload([missingTerminator]);
  check(refused.status === 400 && /payload missing the 0x71 terminator/.test(await refused.text()), 'pod rejects a correctly hashed chunk without the shared terminator');
  check((await getChunk(missingTerminator)).status === 404, 'rejected chunk is absent');

  let r: Response;
  let j: J;
  // idempotent re-upload, conflicting overwrite, max-file-id
  const maxFileId = (hguid: string, tok: string | undefined) =>
    fetch(`${url}/glaze/v1/hosts/${hguid}/max-file-id`, { headers: tok ? { authorization: tok } : {} });
  const again = await upload([native, glaze]);
  check(again.status === 200 && /result="true"/.test(await again.text()), 're-uploading identical chunks stays accepted (idempotent)');
  const conflicting = buildBzffChunk({
    typeDigit: 0, hguid: hA, fileId: 2n, timestamp, payload: Buffer.concat([opaque, Buffer.from('different'), Buffer.from([BZFF_PAYLOAD_TERMINATOR])]),
  });
  const fresh4 = buildBzffChunk({
    typeDigit: 1, hguid: hA, fileId: 4n, timestamp, payload: Buffer.concat([opaque, Buffer.from([BZFF_PAYLOAD_TERMINATOR])]),
  });
  const clash = await upload([conflicting, fresh4]);
  const clashText = await clash.text();
  check(clash.status === 409 && /reason="conflict"/.test(clashText) && /glaze_detail="[^"]*chunk 0000000000000002/.test(clashText), 'a chunk id reused with different content is refused (409 conflict, names the fileId)', `${clash.status} ${clashText}`);
  check((await getChunk(glaze)).status === 200 && (await bytesOf(await getChunk(glaze))).equals(glaze.chunk), 'the conflicting upload did not overwrite the stored chunk');
  check((await getChunk(fresh4)).status === 404, 'a conflict refuses the whole batch: its other chunk was not stored either');
  r = await maxFileId(hA, sess.session);
  j = (await r.json()) as J;
  check(r.status === 200 && j.hguid === hA && j.maxFileId === '0000000000000002' && j.chunks === 2, 'max-file-id (session token) returns the highest stored fileId', JSON.stringify(j));
  r = await maxFileId(hA, tA);
  check(r.status === 200 && ((await r.json()) as J).maxFileId === '0000000000000002', 'max-file-id (the host’s own write token)');

  // A fileId belongs to a path for life, so a later version reuses it under a new timestamp.
  const laterStamp = '20261208090000';
  const v2 = buildBzffChunk({
    typeDigit: 0, hguid: hA, fileId: 2n, timestamp: laterStamp, payload: Buffer.concat([opaque, Buffer.from('second version'), Buffer.from([BZFF_PAYLOAD_TERMINATOR])]),
  });
  const reused = await upload([v2]);
  check(reused.status === 200 && /result="true"/.test(await reused.text()), 'the same fileId under a new timestamp is a new chunk, accepted');
  check((await bytesOf(await getChunk(v2, laterStamp))).equals(v2.chunk), 'get_chunk by fileId and the new timestamp returns the new version');
  check((await bytesOf(await getChunk(glaze))).equals(glaze.chunk), 'get_chunk by fileId and the old timestamp still returns the old version');
  const sameStamp = buildBzffChunk({
    typeDigit: 0, hguid: hA, fileId: 2n, timestamp: laterStamp, payload: Buffer.concat([opaque, Buffer.from('another'), Buffer.from([BZFF_PAYLOAD_TERMINATOR])]),
  });
  const clash2 = await upload([sameStamp]);
  check(clash2.status === 409 && /chunk 0000000000000002 at 20261208090000/.test(await clash2.text()), 'the same fileId and timestamp with other content is still a conflict');
  check((await upload([v2])).status === 200, 'repeating the new version is idempotent');

  // upload_bzcomb (MODELLED: stored opaque, the name checked; docs/approach/protocol-parity.md).
  const combBody = Buffer.concat([Buffer.from('bzcf_vr1'), crypto.randomBytes(40)]);
  const multipart = (fields: Array<[string, Buffer | string]>): { body: Buffer; type: string } => {
    const boundary = '----glazecheck' + crypto.randomBytes(6).toString('hex');
    const chunks: Buffer[] = [];
    for (const [name, value] of fields) {
      chunks.push(Buffer.from(`--${boundary}\r\nContent-Disposition: form-data; name="${name}"${name === 'bzdata' ? '; filename="bzdataz.zip"' : ''}\r\n\r\n`), Buffer.isBuffer(value) ? value : Buffer.from(value), Buffer.from('\r\n'));
    }
    chunks.push(Buffer.from(`--${boundary}--\r\n`));
    return { body: Buffer.concat(chunks), type: `multipart/form-data; boundary=${boundary}` };
  };
  const comb = (tok: string | undefined, fields: Array<[string, Buffer | string]>) => {
    const m = multipart(fields);
    return fetch(`${url}/api/upload_bzcomb`, { method: 'POST', headers: { ...(tok ? { authorization: tok } : {}), 'content-type': m.type }, body: m.body });
  };
  let r2 = await comb(tA, [['dstfilename', 'bz_comb_20261207_1.bzcf'], ['bzdata', combBody]]);
  check(r2.status === 200 && /result="true"/.test(await r2.text()), 'upload_bzcomb stores a combined log');
  r2 = await fetch(`${url}/glaze/v1/blobs/bzcomb/bz_comb_20261207_1.bzcf`, { headers: { authorization: tA } });
  check(r2.status === 200 && (await bytesOf(r2)).equals(combBody), 'the stored combined log is the exact bytes sent');
  // The blob listing below is asserted exactly, so remove it (the combined log is not a Glaze blob).
  await del('bzcomb/bz_comb_20261207_1.bzcf', tA);
  check((await comb(undefined, [['dstfilename', 'bz_comb_20261207_1.bzcf'], ['bzdata', combBody]])).status === 401, 'upload_bzcomb without a token is refused');
  check((await comb(tA, [['dstfilename', '../etc/passwd'], ['bzdata', combBody]])).status === 400, 'upload_bzcomb refuses a name that is not bz_comb_YYYYMMDD_N.bzcf');
  check((await comb(tA, [['dstfilename', 'bz_comb_20261207_1.bzcf']])).status === 400, 'upload_bzcomb refuses a request with no bzdata');
  check((await getChunk(glaze, null)).status === 404, 'a request without a timestamp finds no chunk stored under one');
  check((await getChunk(glaze, '20250101000000')).status === 404, 'an unknown timestamp finds nothing');
  check((await getChunk(glaze, 'yesterday')).status === 400, 'a malformed timestamp is a bad request');
  r = await maxFileId(hA, sess.session);
  j = (await r.json()) as J;
  check(j.maxFileId === '0000000000000002' && j.chunks === 3, 'max-file-id is unchanged by a reused fileId; chunks counts every stored version', JSON.stringify(j));
  r = await maxFileId(hB, sess.session);
  j = (await r.json()) as J;
  check(r.status === 200 && j.maxFileId === null && j.chunks === 0, 'max-file-id for a host without chunks is null', JSON.stringify(j));
  r = await maxFileId(hA, tB);
  check(r.status === 404, 'max-file-id: another host’s write token cannot ask about this host (404)', String(r.status));
  r = await maxFileId('c'.repeat(24), sess.session);
  check(r.status === 404, 'max-file-id: unknown host → 404', String(r.status));
  r = await maxFileId('not-a-guid', sess.session);
  check(r.status === 404, 'max-file-id: malformed hguid → 404', String(r.status));
  r = await maxFileId(hA, undefined);
  check(r.status === 401, 'max-file-id without a token → 401', String(r.status));
  r = await maxFileId(hA, 'garbage');
  check(r.status === 401, 'max-file-id with a garbage token → 401', String(r.status));

  // round trip
  const data = crypto.randomBytes(5000);
  r = await put('envelope', tA, data);
  j = (await r.json()) as J;
  check(r.status === 200 && j.name === 'envelope' && j.size === 5000 && j.sha256 === sha256(data), 'PUT returns {name,size,sha256}', JSON.stringify(j));
  r = await get('envelope', tA);
  const got = await bytesOf(r);
  check(r.status === 200 && /octet-stream/.test(r.headers.get('content-type') ?? '') && got.equals(data), 'GET returns identical bytes as octet-stream');
  const data2 = crypto.randomBytes(300);
  r = await put('envelope', tA, data2, 'application/json');
  j = (await r.json()) as J;
  check(r.status === 200 && j.size === 300 && j.sha256 === sha256(data2), 'PUT replaces (even with a JSON content-type, body stays raw)', JSON.stringify(j));
  check((await bytesOf(await get('envelope', tA))).equals(data2), 'GET returns the replacement');

  // nested name
  const seg = crypto.randomBytes(700);
  r = await put('catalog/uuid-abc', tA, seg);
  j = (await r.json()) as J;
  check(r.status === 200 && j.name === 'catalog/uuid-abc', 'nested name catalog/uuid-abc: PUT', JSON.stringify(j));
  check((await bytesOf(await get('catalog/uuid-abc', tA))).equals(seg), 'nested name: GET');
  r = await list(tA);
  j = (await r.json()) as J;
  check(r.status === 200 && JSON.stringify(j.blobs.map((b: J) => b.name)) === '["catalog/uuid-abc","envelope"]'
    && j.blobs.every((b: J) => typeof b.updatedAt === 'number' && /^[0-9a-f]{64}$/.test(b.sha256) && typeof b.size === 'number'), 'list is sorted by name with size/sha256/updatedAt', JSON.stringify(j));

  // invalid names
  for (const [label, name] of [['../x', '..%2Fx'], ['A', 'A'], ['a/b/c', 'a/b/c'], ['a..b', 'a..b']] as const) {
    r = await put(name, tA, Buffer.from('x'));
    const rj = (await r.json().catch(() => ({}))) as J;
    check(r.status === 400 && rj.code === 'bad_request', `invalid name ${JSON.stringify(label)} → 400`, `${r.status} ${JSON.stringify(rj)}`);
  }
  r = await put('', tA, Buffer.from('x'));
  check(r.status === 400 || r.status === 404, 'empty name rejected', String(r.status));
  r = await get('A', tA);
  check(r.status === 400, 'GET invalid name → 400', String(r.status));
  check(((await (await list(tA)).json()) as J).blobs.length === 2, 'invalid names stored nothing');

  // auth
  for (const [label, tok] of [['no token', undefined], ['garbage token', 'garbage']] as const) {
    r = await get('envelope', tok); check(r.status === 401, `GET with ${label} → 401`, String(r.status));
    r = await put('envelope', tok, Buffer.from('x')); check(r.status === 401, `PUT with ${label} → 401`, String(r.status));
    r = await list(tok); check(r.status === 401, `list with ${label} → 401`, String(r.status));
    r = await del('envelope', tok); check(r.status === 401, `DELETE with ${label} → 401`, String(r.status));
  }
  check((await bytesOf(await get('envelope', tA))).equals(data2), 'unauthenticated attempts left the blob untouched');

  // isolation: B cannot reach A's blobs
  r = await get('envelope', tB);
  check(r.status === 404, 'host B cannot read host A’s blob (404)', String(r.status));
  j = (await (await list(tB)).json()) as J;
  check(j.blobs.length === 0, 'host B lists none of host A’s blobs', JSON.stringify(j));
  r = await del('envelope', tB);
  check(r.status === 404, 'host B cannot delete host A’s blob (404)', String(r.status));
  check((await bytesOf(await get('envelope', tA))).equals(data2), 'host A’s blob untouched after B’s delete');
  const bEnv = crypto.randomBytes(64);
  await put('envelope', tB, bEnv);
  check((await bytesOf(await get('envelope', tA))).equals(data2) && (await bytesOf(await get('envelope', tB))).equals(bEnv), 'same name on A and B stays separate');

  // hosts
  const meta = { name: 'laptop', created: 1 };
  await put('meta', tB, Buffer.from(JSON.stringify(meta)));
  await put('meta', tA, Buffer.from('not json'));
  r = await hosts(sess.session);
  j = (await r.json()) as J;
  const find = (g: string): J | undefined => (j.hosts as J[]).find((x) => x.hguid === g);
  check(r.status === 200 && j.hosts.length === 2, 'GET /hosts lists both hosts of the account', JSON.stringify(j));
  check(find(hA)?.hasEnvelope === true && find(hA)?.meta === null, 'host A: hasEnvelope, non-JSON meta → null', JSON.stringify(find(hA)));
  check(find(hB)?.hasEnvelope === true && JSON.stringify(find(hB)?.meta) === JSON.stringify(meta), 'host B: hasEnvelope, meta parsed', JSON.stringify(find(hB)));
  check(typeof find(hA)?.registeredAt === 'number' && typeof find(hA)?.nqhost === 'string' && 'lastSync' in (find(hA) ?? {}), 'host entries carry nqhost, registeredAt, lastSync', JSON.stringify(find(hA)));
  await put('meta', tA, Buffer.from('[1,2]'));
  await del('envelope', tB);
  j = (await (await hosts(sess.session)).json()) as J;
  check(find(hA)?.meta === null && find(hB)?.hasEnvelope === false, 'array meta → null; deleting the envelope clears hasEnvelope', JSON.stringify(j));
  await put('envelope', tB, bEnv);
  r = await hosts('garbage'); check(r.status === 401, 'GET /hosts with a garbage token → 401', String(r.status));
  r = await hosts(undefined); check(r.status === 401, 'GET /hosts without a token → 401', String(r.status));
  r = await hosts(tA); check(r.status === 401, 'GET /hosts with a write token → 401', String(r.status));

  // delete
  r = await del('catalog/uuid-abc', tA);
  check(r.status === 204, 'DELETE → 204', String(r.status));
  r = await get('catalog/uuid-abc', tA);
  check(r.status === 404 && ((await r.json()) as J).code === 'not_found', 'GET after delete → 404 JSON');
  r = await del('catalog/uuid-abc', tA);
  check(r.status === 404, 'second DELETE → 404', String(r.status));

  // 1 MiB
  const big = crypto.randomBytes(1024 * 1024);
  r = await put('catalog/big', tA, big);
  j = (await r.json()) as J;
  check(r.status === 200 && j.size === big.length && j.sha256 === sha256(big), '1 MiB PUT', JSON.stringify(j));
  check((await bytesOf(await get('catalog/big', tA))).equals(big), '1 MiB GET round trips');
  check(fs.existsSync(path.join(dir, 'live-vault', hA, 'blobs', 'catalog__big')), 'bytes stored under live-vault/<hguid>/blobs/<name with / → __>');

  // restart durability
  await srv.stop();
  srv = await start(dir);
  url = srv.url;
  for (const [label, entry] of [['native', native], ['Glaze', glaze]] as const) {
    const restored = await getChunk(entry);
    check(restored.status === 200 && (await bytesOf(restored)).equals(entry.chunk), `${label} chunk survives a server restart byte-exact`);
  }
  r = await get('catalog/big', tA);
  check(r.status === 200 && (await bytesOf(r)).equals(big), 'blob survives a server restart (same token)');
  j = (await (await list(tA)).json()) as J;
  check(JSON.stringify(j.blobs.map((b: J) => b.name)) === '["catalog/big","envelope","meta"]', 'list survives a restart', JSON.stringify(j));
  j = (await (await hosts(sess.session)).json()) as J;
  check(find(hB)?.hasEnvelope === true, 'hosts view survives a restart', JSON.stringify(j));
} catch (e) {
  failures++;
  console.log('FAIL exception: ' + (e instanceof Error ? e.stack : String(e)));
} finally {
  if (srv) await srv.stop();
  if (failures === 0) fs.rmSync(dir, { recursive: true, force: true });
  else console.log(`\nstate kept: ${dir}`);
}

console.log(failures === 0 ? '\nGLAZE CHECK PASSED' : `\nGLAZE CHECK FAILED (${failures})`);
process.exit(failures === 0 ? 0 : 1);
