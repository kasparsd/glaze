import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { inflateSync, crc32 } from 'node:zlib';
import { DatabaseSync } from 'node:sqlite';
import * as H from '../lib/harness.ts';
import { BIN, ROOT, OWNER_PASSWORD, OWNER_TOTP_SECRET, URL_, check, bz, fetch, state, tmp, tree, photos, dataDir, nextTotp, identity, writeToken, chunkRows, chunkIds, sameBytes, statusJson, waitFor, defaultBackup, startServer, stopServer, makeFixtures, seedSignin, type Scenario, type TestIdentity, type StatusJson } from '../lib/harness.ts';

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
  check(upload.ok && upload.out.includes('0 refused'), 'Rust CLI uploads native envelopes to the local pod', upload.out);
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

  // A pass with nothing new sends no new comb, but a completed pass still moves `lastbackup`
  // with its sync (R24: the official client syncs on every pass). Completion is kept to the
  // second, so wait one out.
  await new Promise((resolve) => setTimeout(resolve, 1100));
  const again = bz(['push', source], {}, nativeData);
  const idle = await catalogView(hguid);
  check(again.ok && idle.combs.length === 1 && idle.combs[0]!.sha1 === first.combs[0]!.sha1 && idle.requests.filter((r) => r === 'upload_bzcomb').length === 1,
    'an idle pass sends no new comb', again.out);
  check(idle.lastBackupMs > first.lastBackupMs && idle.requests.filter((r) => r === 'sync_host_info').length > first.requests.filter((r) => r === 'sync_host_info').length,
    'a completed pass that uploaded nothing still moves lastbackup, carried by its sync (R24)', `${first.lastBackupMs} -> ${idle.lastBackupMs}`);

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


const scenario: Scenario = {
  platforms: ['darwin'], // macOS volumes in the testimony: a Linux client reports none and the emulator refuses its testimony (400)
  name: 'native-upload',
  about: 'a production-encoder upload to the loopback pod, and the catalog the client publishes after a pass',
  source: 'wine-20261210 and wine-machine3 flows (sync, testimony, comb, extras, inventory, filecheck order); spec section 9',
  async run() {
    await seedSignin();
    await checkNativeUpload();
  },
};
export default scenario;
