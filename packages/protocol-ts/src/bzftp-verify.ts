// bzftp-verify.ts — prove the restore (download) decoders (see docs/protocol/capture-log.md §8).
//
//   node src/bzftp-verify.ts                     synthetic bzftp round-trip + zip-URL parse
//   BZFTP_RESTORE_ZIP=/path/to/restore_raw.bin node src/bzftp-verify.ts
//                                                also opens a REAL restored zip and checks the
//                                                known-plaintext entry (not committed; holds
//                                                account data).
//
// The real restore_raw.bin is NOT committed. Point BZFTP_RESTORE_ZIP at a locally-fetched
// Zip-restore download to self-check end-to-end.

import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { inflateRawSync } from 'node:zlib';
import { decodeBzftp, encodeBzftp, parseRestoreZipUrl, BZFTP_PRELUDE } from './bzftp.ts';

function assert(c: unknown, m: string): void { if (!c) throw new Error('FAIL: ' + m); }

function synthetic(): void {
  // bzftp framing round-trips and verifies its own SHA-1.
  const body = Buffer.from('PK\x03\x04 pretend-zip payload \u0000\u0001\u0002', 'binary');
  const framed = encodeBzftp(body);
  assert(framed.subarray(0, BZFTP_PRELUDE.length).equals(BZFTP_PRELUDE), 'bzftp prelude present');
  const dec = decodeBzftp(framed);
  assert(dec.body.equals(body), 'bzftp body round-trips');
  assert(dec.sha1Valid, 'bzftp postlude SHA-1 valid');
  // Corrupting the body must fail the SHA-1 check.
  const bad = Buffer.from(framed); bad[BZFTP_PRELUDE.length] = (bad[BZFTP_PRELUDE.length] ?? 0) ^ 0xff;
  assert(!decodeBzftp(bad).sha1Valid, 'bzftp detects body tampering');

  // Zip-restore URL parsing (the live §8b shape; token value redacted here).
  const ref = parseRestoreZipUrl(
    'https://f000.backblazeb2.com/file/b2-zipRestoreStorage-000/11d477a0a7315929a5220212/' +
    '1472221258748202612080730586281573/6fec21d12740_2026_12_07.zip?Authorization=3_X_Y_Z_000_W_0100_dnld');
  assert(ref.host === 'f000.backblazeb2.com', 'zip-url host');
  assert(ref.bucket === 'b2-zipRestoreStorage-000', 'zip-url bucket');
  assert(ref.hguid === '11d477a0a7315929a5220212', 'zip-url hguid');
  assert(ref.restoreId === '1472221258748202612080730586281573', 'zip-url restoreId');
  assert(ref.tokenKind === '3', 'zip-url token kind = 3 (B2 download capability)');

  console.log('bzftp-verify (synthetic): OK');
}

function realZip(path: string): void {
  // A real Zip restore is a plain ZIP (server-side decrypted). Verify the known-plaintext entry.
  // The server sets flag bit 3 (data descriptor), so local-header sizes are 0 — read the central
  // directory, which always carries the true sizes.
  const buf = readFileSync(path);
  assert(buf.subarray(0, 2).toString('ascii') === 'PK', 'restore is a ZIP');
  const eocd = buf.lastIndexOf(0x06054b50 & 0xff); // locate EOCD by scanning for its signature
  let e = buf.length - 22;
  while (e >= 0 && buf.readUInt32LE(e) !== 0x06054b50) e--;
  assert(e >= 0, 'EOCD found');
  void eocd;
  const cdOffset = buf.readUInt32LE(e + 16);
  assert(buf.readUInt32LE(cdOffset) === 0x02014b50, 'central directory header magic');
  const method = buf.readUInt16LE(cdOffset + 10);
  const compSize = buf.readUInt32LE(cdOffset + 20);
  const nameLen = buf.readUInt16LE(cdOffset + 28);
  const name = buf.subarray(cdOffset + 46, cdOffset + 46 + nameLen).toString('utf8');
  const lho = buf.readUInt32LE(cdOffset + 42);                       // local header offset
  const lNameLen = buf.readUInt16LE(lho + 26);
  const lExtraLen = buf.readUInt16LE(lho + 28);
  const dataStart = lho + 30 + lNameLen + lExtraLen;
  const comp = buf.subarray(dataStart, dataStart + compSize);
  const plain = method === 8 ? inflateRawSync(comp) : comp;
  const sha1 = createHash('sha1').update(plain).digest('hex');
  console.log(`real restore: entry=${name} bytes=${plain.length} sha1=${sha1}`);
  assert(name === 'glaze_known.txt', 'known entry name');
  assert(sha1 === 'a90cc1378909b8558a7a5ba4a19b72f3b4961933', 'known-plaintext SHA-1 match');
  console.log('bzftp-verify (real zip): OK — known-plaintext round-trip holds');
}

synthetic();
const p = process.env.BZFTP_RESTORE_ZIP;
if (p) realZip(p);
else console.log('(set BZFTP_RESTORE_ZIP=/path/to/restore_raw.bin to also check a real restored zip)');
