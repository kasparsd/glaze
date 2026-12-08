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

const fc1 = await j(`${B2}/api/filecheck`, { sha1: fileSha1 }, H);
assert(String(fc1.body).includes('file_check_is_clean="FALSE"'), 'filecheck FALSE before upload');

const up = await fetch(`${B2}/api/upload_to_vault`, { method: 'POST', headers: { 'content-type': 'application/octet-stream', ...H }, body: comb });
const upBody = await up.json() as { result: string; numStored: number };
assert(upBody.result === 'success' && upBody.numStored === 1, 'upload_to_vault stored 1 bzff');

const inv = await j(`${B2}/api/bz_comb_inventory`, { hostGuid }, H);
const invBody = inv.body as { inventory?: Array<{ fguid: string }> };
assert(invBody.inventory?.length === 1, 'bz_comb_inventory lists the file');
const storedFguid = invBody.inventory![0]!.fguid;

const dl = await fetch(`${B2}/api/myrestore_download`, { method: 'POST', headers: { 'content-type': 'application/json', ...H }, body: JSON.stringify({ fguid: storedFguid }) });
const back = Buffer.from(await dl.arrayBuffer());
assert(back.subarray(0, 8).toString() === 'bzff0001', 'restore returned a bzff object');

console.log('\nALL SMOKE CHECKS PASSED');
