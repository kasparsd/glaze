// validate.ts — runnable protocol validation.
//
//   npm run validate        full end-to-end against the emulator (ca:8081/b2:8082)
//   npm run validate:prod   + read-only reality checks against production
//
// This is the TS client exercising the ACTUAL protocol: auth → PEK → fguid →
// bzff/bzcomb build → vault upload → filecheck state check → inventory → restore +
// decrypt, asserting round-trip integrity.

import './proxy.ts';   // install proxy dispatcher before any fetch
import os from 'node:os';
import { DatacenterClient, EMULATOR, PRODUCTION } from './client.ts';
import { encodeBzff, encodeBzcomb, decodeBzff, decodeBzcomb, makeFguid } from './bzformat.ts';
import * as C from './crypto.ts';

let pass = 0, fail = 0;
function ok(cond: unknown, msg: string): void {
  if (cond) { pass++; console.log('  ✓', msg); }
  else { fail++; console.log('  ✗ FAIL:', msg); }
}
function section(s: string): void { console.log(`\n== ${s} ==`); }

async function validateEmulator(): Promise<void> {
  section('EMULATOR — full protocol round-trip');
  const ca = process.env.CA_URL ?? EMULATOR.caBaseURL;
  const b2 = process.env.B2_URL ?? EMULATOR.b2BaseURL;
  const client = new DatacenterClient({ caBaseURL: ca, b2BaseURL: b2 });

  // local codec self-check first
  const kp = C.generateRSAKeyPair();
  const plaintext = Buffer.from('validate payload ' + Date.now());
  const sha1 = C.sha1Hex(plaintext);
  const fek = C.randomBytes(16), iv = C.randomBytes(16);
  const bzff = encodeBzff({ origSize: plaintext.length, iv, sealedFEK: C.sealFEK(fek, kp.publicKey), cipher: C.aesEncrypt(plaintext, fek, iv) });
  ok(decodeBzff(bzff).origSize === plaintext.length, 'bzff encode/decode round-trips locally');
  const fguid = makeFguid('a'.repeat(40), sha1);
  ok(fguid.length === 83, 'fguid is 83 chars');
  ok(decodeBzcomb(encodeBzcomb([{ fguid, bzff }])).entries[0]!.fguid === fguid, 'bzcomb encode/decode round-trips locally');

  // handshake
  const v = await client.clientVersionXML();
  ok(v.includes('10.0.4.1082'), 'clientversion.xml advertises mac 10.0.4.1082');
  const id = await client.createAccount(`validate-${Date.now()}@example.test`, 'us-west', os.hostname());
  ok(!!id.authToken && id.authToken.startsWith('bz_v5_'), 'createAccount issued a bz_v5 token');
  await client.setPEK(C.publicKeyPEM(kp.publicKey));
  ok(true, 'set_pek accepted RSA public key');
  const fgs = await client.getFguids(2);
  ok(fgs.length === 2, 'get_fguids allocated 2 ids');

  // upload
  const resp = await client.uploadToVault(encodeBzcomb([{ fguid, bzff }]));
  ok(resp.result === 'success' && resp.numStored === 1, 'upload_to_vault stored 1 bzff');

  // filecheck is a state check, not dedup (docs/protocol/spec.md §5)
  ok((await client.fileCheck({ numBytesBzcf: bzff.length })).clean, 'filecheck clean when the reported catalog size matches');
  const shrunk = await client.fileCheck({ numBytesBzcf: 0 });
  ok(!shrunk.clean && shrunk.bzcombShrunk, 'filecheck flags bzcomb_shrunk when the client reports fewer bytes');

  // inventory + restore + decrypt
  const inv = await client.combInventory();
  ok(inv.some(f => f.fguid === fguid), 'bz_comb_inventory lists the uploaded fguid');
  const back = await client.downloadBzff(fguid);
  const dec = decodeBzff(back);
  const recovered = C.aesDecrypt(dec.cipher, C.unsealFEK(dec.sealedFEK, kp.privateKey), dec.iv);
  ok(recovered.equals(plaintext), 'restore + PEK-decrypt reproduces original bytes');
}

async function validateProduction(): Promise<void> {
  section('PRODUCTION — read-only reality checks (no account created)');
  const client = new DatacenterClient(PRODUCTION);
  const v = await client.clientVersionXML();
  ok(v.includes('mac_version="10.0.4.1082"'), 'prod clientversion.xml matches reconstructed build 10.0.4.1082');
  ok(v.includes('<autoupdate') && v.includes('%DEST_HOST%'), 'prod response uses the richer real schema (autoupdate/%DEST_HOST%)');

  // endpoint existence (GET → status), no payload
  const probes: Array<[string, number[]]> = [
    ['api/create_account_in_group_and_add_backup_client', [400]],
    ['api/set_pek', [400]],
    ['api/hostkey', [200]],
    ['api/sync_host_info', [200]],
    ['api/restoreinfo', [405, 200]]
  ];
  for (const [p, expect] of probes) {
    const res = await fetch(`${PRODUCTION.caBaseURL}/${p}`);
    ok(expect.includes(res.status), `prod GET /${p} → ${res.status} (endpoint exists)`);
  }

  // random-credential rejection (read-only lookup, creates nothing)
  const rtoken = 'bz_v5_' + C.randomBytes(16).toString('hex');
  const r = await fetch(`${PRODUCTION.caBaseURL}/api/sync_host_info`, {
    method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded' },
    body: `bz_v5_auth_token=${rtoken}&hguid=g${C.randomBytes(12).toString('hex')}`
  });
  const body = await r.text();
  ok(body.includes('bzlicense_status="none"') || body.includes('result="false"'),
     'prod rejects a random bz_v5 token (no license) — handshake halts at auth, as expected');
}

async function main() {
  console.log('Backblaze protocol validation (TypeScript client)');
  try {
    await validateEmulator();
    if (process.env.BZ_PROD === '1') await validateProduction();
  } catch (e) {
    fail++; console.log('  ✗ EXCEPTION:', (e as Error).message);
  }
  console.log(`\nresult: ${pass} passed, ${fail} failed`);
  process.exit(fail === 0 ? 0 : 1);
}
main();
