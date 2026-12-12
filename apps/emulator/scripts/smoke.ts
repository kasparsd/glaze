// smoke.ts — exercises account→key→upload→inventory→restore against a running tier.
import crypto from 'node:crypto';
import { encodeBzff, encodeBzcomb, makeFguid } from '../src/lib/bzformat.ts';

const CA = process.env.CA_URL || 'http://localhost:8080';
const B2 = process.env.B2_URL || CA;

async function j(url: string, body: unknown, headers: Record<string, string> = {}): Promise<{ status: number; body: unknown }> {
  const res = await fetch(url, { method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: JSON.stringify(body) });
  const txt = await res.text();
  try { return { status: res.status, body: JSON.parse(txt) }; } catch { return { status: res.status, body: txt }; }
}
function assert(cond: unknown, msg: string): void {
  if (!cond) { console.error('FAIL:', msg); process.exit(1); }
  console.log('ok  -', msg);
}

const v = await (await fetch(`${CA}/api/clientversion.xml`)).text();
assert(v.includes('10.0.4.1082'), 'clientversion.xml served');

const acct = await j(`${CA}/api/create_account_in_group_and_add_backup_client`,
  { emailAddress: 'demo@example.test', region: 'us-west', hostname: 'demo-mac' });
const ab = acct.body as Record<string, string>;
assert(acct.status === 200 && ab.bz_v5_auth_token, 'account created + token issued');
const token = ab.bz_v5_auth_token!;
const hostGuid = ab.hostGuid!;
const H = { 'x-bz-auth': token, 'x-bz-host': hostGuid };

const { publicKey } = crypto.generateKeyPairSync('rsa', { modulusLength: 2048 });
const pem = publicKey.export({ type: 'spki', format: 'pem' }).toString();
const pek = await j(`${CA}/api/set_pek`, { pek: pem }, H);
assert(String(pek.body).includes('success'), 'set_pek accepted RSA public key');

// 10.0.0+ set_pek shape: {hguid, cluster_num, version, data}; missing fields → production-style 400.
const pekMissing = await j(`${CA}/api/set_pek`, { hguid: hostGuid, version: '10.0.4.1082', data: 'x' }, H);
assert(pekMissing.status === 400 && (pekMissing.body as { message?: string }).message === 'required field cluster_num is missing',
  'set_pek (10.x shape) rejects missing cluster_num like production');
const pek10 = await j(`${CA}/api/set_pek`,
  { hguid: hostGuid, cluster_num: '000', version: '10.0.4.1082', data: Buffer.from('{"timestamp":"0"}').toString('base64') }, H);
assert(pek10.status === 200 && (pek10.body as { result?: string }).result === 'true', 'set_pek (10.x shape) accepted');
const pekGroup = await j(`${CA}/api/set_pek_group`,
  { hguid: hostGuid, cluster_num: '000', version: '10.0.4.1082', data: 'x' }, H);
assert(pekGroup.status === 400 && String((pekGroup.body as { message?: string }).message).includes('groupId'),
  'set_pek_group requires groupId');

// sync_host_info: real <content><response …/> envelope. The host id alone does not authenticate
// (production P2: the host id and its registered public key travel together).
const shiBody = { hguid: hostGuid, version: '10.0.4.1082', bzchk: '1234', cluster_num: '000' };
const syncHost = (extra: Record<string, string>) => fetch(`${CA}/api/sync_host_info`, { method: 'POST',
  headers: { 'content-type': 'application/json' }, body: JSON.stringify({ ...shiBody, ...extra }) });
assert((await syncHost({})).status === 401, 'sync_host_info refuses the host id alone');
const otherPem = crypto.generateKeyPairSync('rsa', { modulusLength: 2048 }).publicKey.export({ type: 'spki', format: 'pem' }).toString();
assert((await syncHost({ bzpostp: otherPem })).status === 401, 'sync_host_info refuses a key that is not the registered one');
const shi = await syncHost({ bzpostp: pem });
const shiXml = await shi.text();
assert(shi.status === 200 && /<content><response [^>]*result="true"/.test(shiXml), 'sync_host_info returns real envelope for the host id plus its registered key');
for (const a of ['bz_auth_token', 'bz_upload_url', 'bz_cvt', 'hexAccountId', 'nqhost', 'safety_frozen', 'renewal_fail_reason', 'renewal_fail_datetime_gmt'])
  assert(new RegExp(` ${a}="`).test(shiXml), `sync_host_info carries ${a}`);
assert(shiXml.includes(`bz_auth_token="${token}"`), 'sync_host_info mints the account token');

const fg = await j(`${CA}/api/get_fguids`, { count: 1 }, H);
assert((fg.body as { fguids?: string[] }).fguids?.length === 1, 'get_fguids allocated 1');

const plaintext = Buffer.from('hello from the emulator client ' + Date.now());
const fileSha1 = crypto.createHash('sha1').update(plaintext).digest('hex');
const fek = crypto.randomBytes(16);
const iv = crypto.randomBytes(16);
const c = crypto.createCipheriv('aes-128-cbc', fek, iv);
const cipher = Buffer.concat([c.update(plaintext), c.final()]);
const sealedFEK = crypto.publicEncrypt({ key: publicKey, padding: crypto.constants.RSA_PKCS1_OAEP_PADDING, oaepHash: 'sha1' }, fek);
const bzff = encodeBzff({ origSize: plaintext.length, iv, sealedFEK, cipher });
const fguid = makeFguid('a'.repeat(40), fileSha1);
const comb = encodeBzcomb([{ fguid, bzff }]);

// filecheck is a backup-state health check, not dedup (docs/protocol/spec.md §5).
const fcSha = await j(`${B2}/api/filecheck`, { sha1: fileSha1 }, H);
assert(String(fcSha.body).includes('file_check_is_clean="TRUE"'), 'filecheck ignores a content SHA-1 (no dedup probe)');

const up = await fetch(`${B2}/api/upload_to_vault`, { method: 'POST', headers: { 'content-type': 'application/octet-stream', ...H }, body: comb });
const upBody = await up.json() as { result: string; numStored: number };
assert(upBody.result === 'success' && upBody.numStored === 1, 'upload_to_vault stored 1 bzff');

const fcOk = await j(`${B2}/api/filecheck`, { hguid: hostGuid, numbytesbzcf: String(bzff.length) }, H);
assert(String(fcOk.body).includes('file_check_is_clean="TRUE"'), 'filecheck clean when the catalog size matches');
const fcShrunk = await j(`${B2}/api/filecheck`, { hguid: hostGuid, numbytesbzcf: '0' }, H);
assert(String(fcShrunk.body).includes('failure_reason="bzcomb_shrunk"'), 'filecheck flags bzcomb_shrunk when the client reports fewer bytes');

const inv = await j(`${B2}/api/bz_comb_inventory`, { hostGuid }, H);
const invBody = inv.body as { inventory?: Array<{ fguid: string }> };
assert(invBody.inventory?.length === 1, 'bz_comb_inventory lists the file');
const storedFguid = invBody.inventory![0]!.fguid;

const inv10 = await j(`${B2}/api/bz_comb_inventory`, { accountId: ab.hex_account_id, hguid: hostGuid }, { 'x-bz-auth': token });
assert((inv10.body as { inventory?: unknown[] }).inventory?.length === 1, 'bz_comb_inventory accepts real {accountId, hguid} shape');
const invEmpty = await j(`${B2}/api/bz_comb_inventory`, { accountId: '', hguid: hostGuid }, { 'x-bz-auth': token });
assert(invEmpty.status === 500, 'bz_comb_inventory 500s on empty accountId like production');

const heal = await j(`${B2}/api2/upload_healing_report`, {
  accountId: ab.hex_account_id, clientVersion: '10.0.4.1082', clientOs: 'macOS', systemInfo: {},
  failures: [{ filenameId: '13', backupDateTime: '20261206120000', error: { code: 'NOT_FOUND', details: { message: 'The file does not exist for the filenameId.' } } }]
}, H);
assert(heal.status === 200 && (heal.body as { successful?: boolean }).successful === true, 'api2/upload_healing_report accepted');
const stats = await j(`${B2}/api2/upload_restore_stats`, { files: 1 }, H);
assert((stats.body as { successful?: boolean }).successful === true, 'api2/upload_restore_stats accepted');

const dl = await fetch(`${B2}/api/myrestore_download`, { method: 'POST', headers: { 'content-type': 'application/json', ...H }, body: JSON.stringify({ fguid: storedFguid }) });
const back = Buffer.from(await dl.arrayBuffer());
assert(back.subarray(0, 8).toString() === 'bzff0001', 'restore returned a bzff object');

console.log('\nALL SMOKE CHECKS PASSED');
