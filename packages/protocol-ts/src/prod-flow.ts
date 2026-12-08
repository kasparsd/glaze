// prod-flow.ts — demonstrate the real captured flow end-to-end.
//
//   DRY RUN (default, no network):   node src/prod-flow.ts
//     verifies the identity/fguid/batch encoders against the shapes in docs/protocol/capture-log.md.
//
//   LIVE (hits production, consumes a license):
//     BZ_LIVE=1 BZ_EMAIL=you@example.com BZ_PASSWORD=... node src/prod-flow.ts
//     prompts on stdin for the SMS/TOTP code when challenged. Registers this host and
//     opens a backup session; it does NOT upload unless BZ_UPLOAD=1 is also set.

import { createInterface } from 'node:readline/promises';
import { createHash } from 'node:crypto';
import {
  signIn, atInstallTimeAddHost, syncHostInfo, getB1UploadUrls,
  makeHguid, makeNqhost, hexEncode,
  BZMANY2_MAGIC, encodeBzffChunk, encodeBzmany2, decodeBzmany2,
} from './production.ts';
import { makeProdFguid } from './bzformat.ts';

function assert(cond: unknown, msg: string): void { if (!cond) throw new Error('FAIL: ' + msg); }

function dryRun(): void {
  console.log('# dry run — verifying encoders against docs/protocol/capture-log.md shapes\n');

  const hguid = makeHguid();
  assert(/^[0-9a-f]{24}$/.test(hguid), 'hguid is 24 hex');
  console.log('hguid        ', hguid);

  const nqhost = makeNqhost('6fec21d12740', new Date(Date.UTC(2026, 11, 7)));
  assert(nqhost === '6fec21d12740_2026_12_07', 'nqhost format');
  const nqhex = hexEncode(nqhost);
  assert(Buffer.from(nqhex, 'hex').toString() === nqhost, 'nqhostHex round-trips');
  console.log('nqhost       ', nqhost);
  console.log('nqhostHex    ', nqhex);

  const fguid = makeProdFguid({
    hguid, fileId: 0, when: new Date(Date.UTC(2026, 11, 7, 22, 58, 36)),
    cluster: '000', vault: '0001418', target: '0012',
  });
  assert(fguid.length === 83, 'fguid is 83 chars');
  assert(fguid.startsWith(`4_h${hguid}_f0000000000000000_d20261207_m225836_c000_v0001418_t0012`), 'fguid layout');
  console.log('fguid        ', fguid);

  const payload = Buffer.from('ENCRYPTED-CHUNK-BYTES-GO-HERE');
  const chunk = encodeBzffChunk({
    typeDigit: 0, hguid, fileId: 0x0en, timestamp: '20261207225836',
    payload, trailer: Buffer.alloc(4),
  });
  const batch = encodeBzmany2(fguid, [{ fileId: 0x0en, contentSha1: createHash('sha1').update(payload).digest(), chunk }]);
  assert(batch.subarray(0, BZMANY2_MAGIC.length).equals(BZMANY2_MAGIC), 'batch magic');
  const dec = decodeBzmany2(batch);
  assert(dec.fguid === fguid && dec.indexSha1Valid && dec.entries.length === 1, 'batch round-trips with valid index hash');
  console.log('batch        ', `${batch.length} bytes, 1 chunk, indexSha1 valid`);
  console.log('chunk hdr    ', JSON.stringify(chunk.subarray(0, 80).toString('latin1')));

  console.log('\nOK — all shape checks passed (batch codec is byte-exact: npm run bzmany2:verify).');
  console.log('Set BZ_LIVE=1 (+ creds) for the production flow.');
}

async function live(): Promise<void> {
  const email = process.env.BZ_EMAIL, password = process.env.BZ_PASSWORD;
  if (!email || !password) throw new Error('BZ_LIVE needs BZ_EMAIL and BZ_PASSWORD');
  const rl = createInterface({ input: process.stdin, output: process.stdout });
  const getCode = (kind: string) => rl.question(`enter ${kind} code: `);

  try {
    console.log('# signing in …');
    const acct = await signIn(email, password, getCode);
    console.log(`  accountId=${acct.accountId} cluster=${acct.clusterNum} authenticated`);

    console.log('# registering host …');
    const reg = await atInstallTimeAddHost(acct.session, acct.accountId, acct.clusterNum);
    console.log(`  hguid=${reg.hguid} nqhost=${reg.nqhost} license=${reg.license.license} (${reg.license.billingStatus})`);

    console.log('# opening backup session (sync_host_info) …');
    const hs = await syncHostInfo(acct.clusterNum, reg.hguid, reg.nqhost);
    console.log(`  bzUploadUrl=${hs.bzUploadUrl} bzCvt=${hs.bzCvt} bzAuthToken=${hs.bzAuthToken.slice(0, 8)}…`);

    console.log('# requesting upload targets …');
    const targets = await getB1UploadUrls(acct.clusterNum, reg.hguid, hs.bzAuthToken, 4);
    for (const t of targets) console.log(`  target cvt=${t.cvt} url=${t.url}`);

    if (process.env.BZ_UPLOAD === '1') {
      console.log('# NOTE: the bz_many_files_2 batch framing is byte-exact (encodeBzmany2),');
      console.log('  but a real upload also needs the correct chunk-payload encryption and the');
      console.log('  4-byte per-chunk trailer checksum (algorithm not yet pinned); skipping POST.');
    }
    console.log('\nDone. Host registered and backup session established against production.');
  } finally {
    rl.close();
  }
}

if (process.env.BZ_LIVE === '1') {
  live().catch((e) => { console.error(e instanceof Error ? e.message : e); process.exit(1); });
} else {
  try { dryRun(); } catch (e) { console.error(e instanceof Error ? e.message : e); process.exit(1); }
}
