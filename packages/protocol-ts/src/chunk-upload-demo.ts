// chunk-upload-demo.ts — drive the real chunk-upload pipeline end-to-end against
// the 1:1 emulator (ca-cluster:8081 control, b2-api:8082 storage).
// Run: node --experimental-strip-types chunk-upload-demo.ts
import * as C from './crypto.ts';
import * as F from './bzformat.ts';
import { EMULATOR } from './client.ts';

let TOKEN = 'bz_v5_' + C.randomBytes(16).toString('hex'); // replaced by a CA-minted token in bootstrap
let AUTH: Record<string, string> = { 'x-bz-auth': TOKEN };
const HOST_HEX40 = C.sha1Hex(Buffer.from('recon-test-mac')); // 40-hex host id for fguid composition
let HOST_GUID = '';

// Bootstrap: register on the CA control tier to get a token the B2 tier will accept
// (the B2 tier introspects tokens against CA — the two tiers share no disk, as in prod).
async function bootstrap(): Promise<void> {
  const r = await fetch(`${EMULATOR.caBaseURL}/api/create_account_in_group_and_add_backup_client`, {
    method: 'POST', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ emailAddress: 'recon-test@example.com', hostname: 'recon-test-mac' }),
  });
  const j = await r.json() as { bz_v5_auth_token?: string; hostGuid?: string };
  if (!j.bz_v5_auth_token) throw new Error('CA did not mint a token: ' + JSON.stringify(j));
  TOKEN = j.bz_v5_auth_token;
  AUTH = { 'x-bz-auth': TOKEN };
  HOST_GUID = j.hostGuid ?? '';
  console.log('CA bootstrap: token minted + host registered (hostGuid=' + j.hostGuid + ')');
}

function hr(n: number) { return n >= 1 << 20 ? (n / (1 << 20)).toFixed(2) + ' MiB' : n + ' B'; }

// filecheck is a backup-state health check, not dedup (docs/protocol/spec.md §5): the client
// reports its catalog size and the server says whether the state is clean.
async function filecheck(numbytesbzcf: number): Promise<string> {
  const r = await fetch(`${EMULATOR.b2BaseURL}/api/filecheck`, {
    method: 'POST', headers: { 'content-type': 'application/json', ...AUTH },
    body: JSON.stringify({ hguid: HOST_GUID, numbytesbzcf: String(numbytesbzcf) }),
  });
  return r.text();
}

async function getUploadUrl(): Promise<{ uploadUrl: string; vault: string }> {
  const r = await fetch(`${EMULATOR.b2BaseURL}/b2api/v3/b2_get_upload_url`, {
    method: 'POST', headers: { 'content-type': 'application/json', ...AUTH }, body: '{}',
  });
  return r.json() as Promise<{ uploadUrl: string; vault: string }>;
}

async function uploadBzcomb(bzcomb: Buffer): Promise<any> {
  const r = await fetch(`${EMULATOR.b2BaseURL}/api/upload_to_vault`, {
    method: 'POST', headers: { 'content-type': 'application/octet-stream', 'x-bz-host': HOST_HEX40, ...AUTH },
    body: bzcomb,
  });
  return r.json();
}

async function main() {
  console.log('= Backblaze chunk-upload pipeline (client → 1:1 emulator) =\n');
  await bootstrap();
  console.log('token      :', TOKEN.slice(0, 14) + '…  (CA-minted, B2 introspects it)');
  console.log('host id    :', HOST_HEX40);

  // Account PEK: a fresh client generates an RSA-2048 keypair; the public half
  // seals each per-file key (FEK). (On prod this is registered via set_pek.)
  const { publicKey, privateKey } = C.generateRSAKeyPair(2048);
  console.log('PEK        : RSA-2048 generated (public seals FEKs, private stays on client)\n');

  // Source "file": 25 MiB, split into 10 MiB chunks → 3 chunks (10,10,5).
  const CHUNK = 10 << 20;
  const file = C.randomBytes(25 << 20);
  console.log(`source file: ${hr(file.length)} → ${Math.ceil(file.length / CHUNK)} chunks of ${hr(CHUNK)}\n`);

  const entries: F.BzcombEntry[] = [];
  const sha1s: string[] = [];
  for (let off = 0, i = 0; off < file.length; off += CHUNK, i++) {
    const chunk = file.subarray(off, Math.min(off + CHUNK, file.length));
    const plainSha1 = C.sha1Hex(chunk);               // dedup key (plaintext sha1)
    const fek = C.randomBytes(16);                    // per-file AES-128 key
    const iv = C.randomBytes(16);
    const cipher = C.aesEncrypt(chunk, fek, iv);       // AES-128-CBC
    const sealedFEK = C.sealFEK(fek, publicKey);       // RSA-OAEP(sha1) seal
    const bzff = F.encodeBzff({ origSize: chunk.length, iv, sealedFEK, cipher });
    const fguid = F.makeFguid(HOST_HEX40, plainSha1);  // 83-char fguid, content sha1 at [41..80]
    entries.push({ fguid, bzff });
    sha1s.push(plainSha1);
    console.log(`  chunk ${i}: plain=${hr(chunk.length)} sha1=${plainSha1.slice(0, 12)}… ` +
      `→ bzff=${hr(bzff.length)} fguid=${fguid.slice(0, 10)}…${fguid.slice(-6)}`);
  }

  console.log('\n-- step 2: get upload URL + build bzcomb batch --');
  const { uploadUrl, vault } = await getUploadUrl();
  const bzcomb = F.encodeBzcomb(entries);
  console.log(`  vault=${vault} uploadUrl=${uploadUrl}`);
  console.log(`  bzcomb (bz_many_files_2): ${entries.length} files, ${hr(bzcomb.length)}`);

  console.log('\n-- step 3: UPLOAD chunks --');
  const res = await uploadBzcomb(bzcomb);
  console.log(`  server: result=${res.result} vault=${res.vault} numStored=${res.numStored}`);
  for (const s of res.stored) console.log(`    stored fguid=${String(s.fguid).slice(0, 10)}… bytes=${hr(s.bytes)} origSize=${hr(s.origSize)} encrypted=${s.encrypted}`);

  const storedBytes = entries.reduce((n, e) => n + e.bzff.length, 0);
  console.log('\n-- step 4: filecheck state check (client reports its catalog size) --');
  console.log(`  matching size  → ${(await filecheck(storedBytes)).match(/file_check_is_clean="\w+"/)?.[0]}`);
  console.log(`  shrunk catalog → ${(await filecheck(0)).match(/failure_reason="\w*"/)?.[0]}`);

  console.log('\n-- step 5: re-upload identical batch --');
  const res2 = await uploadBzcomb(bzcomb);
  console.log(`  server: result=${res2.result} numStored=${res2.numStored} (re-ingest is idempotent by fguid)`);

  // round-trip proof: decode one stored bzff and decrypt with the private key
  console.log('\n-- step 6: crypto round-trip proof (decrypt chunk 0) --');
  const dec = F.decodeBzff(entries[0]!.bzff);
  const fek = C.unsealFEK(dec.sealedFEK, privateKey);
  const plain = C.aesDecrypt(dec.cipher, fek, dec.iv);
  console.log(`  decoded origSize=${hr(dec.origSize)} → decrypted ${hr(plain.length)} ` +
    `sha1=${C.sha1Hex(plain).slice(0, 12)}… matches=${C.sha1Hex(plain) === sha1s[0]}`);

  console.log('\n✓ chunks encrypted, batched, uploaded, and stored end-to-end; filecheck state check answered.');
}
main().catch((e) => { console.error('FAILED:', e); process.exit(1); });
