import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { inflateSync, crc32 } from 'node:zlib';
import { DatabaseSync } from 'node:sqlite';
import * as H from '../lib/harness.ts';
import { BIN, ROOT, OWNER_PASSWORD, OWNER_TOTP_SECRET, URL_, check, bz, fetch, state, tmp, tree, photos, dataDir, nextTotp, identity, writeToken, chunkRows, chunkIds, sameBytes, statusJson, waitFor, defaultBackup, startServer, stopServer, makeFixtures, seedSignin, type Scenario, type TestIdentity, type StatusJson } from '../lib/harness.ts';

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


const scenario: Scenario = {
  name: 'inherit',
  about: 'Glaze takes over a synthetic official install, then restores through the account like the Restore App',
  source: 'wine-machine2 flows (takeover), wine3 flows (restore); spec sections 6 and 8',
  async run() {
    await seedSignin();
    await checkInherit();
  },
};
export default scenario;
