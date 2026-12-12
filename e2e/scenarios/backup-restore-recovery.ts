import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { inflateSync, crc32 } from 'node:zlib';
import { DatabaseSync } from 'node:sqlite';
import * as H from '../lib/harness.ts';
import { BIN, ROOT, OWNER_PASSWORD, OWNER_TOTP_SECRET, URL_, check, bz, fetch, state, tmp, tree, photos, dataDir, nextTotp, identity, writeToken, chunkRows, chunkIds, sameBytes, statusJson, waitFor, defaultBackup, startServer, stopServer, makeFixtures, seedSignin, type Scenario, type TestIdentity, type StatusJson } from '../lib/harness.ts';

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
    const sibling = path.join(tmp, 'gone-back.bzclient-partial');
    fs.writeFileSync(sibling, 'already here');
    r = bz(['restore', '--profile', 'photos', entry.path, '--to', back]);
    check(fs.existsSync(sibling) && fs.readFileSync(sibling, 'utf8') === 'already here', 'a restore leaves an existing file beside the destination alone', r.out);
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


const scenario: Scenario = {
  name: 'backup-restore-recovery',
  about: 'sign in, back up, restore, change, second backup, isolation, restart, recovery on a fresh machine, key rotation',
  source: 'wine-20261210 and wine-machine3 flows (sign-in, sync_host_info, upload shapes)',
  async run() {

  makeFixtures();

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
  },
};
export default scenario;
