// bzmany2-verify.ts — prove the bz_many_files_2 codec is byte-exact.
//
//   node src/bzmany2-verify.ts                      synthetic encode→decode→encode round-trip
//   BZMANY2_SAMPLE=/path/to/batch.bin node src/bzmany2-verify.ts
//                                                   also round-trips a real captured batch
//                                                   and checks it reproduces the bytes exactly
//
// The real sample is NOT committed (it holds encrypted bytes from a live account); point
// BZMANY2_SAMPLE at a locally-captured upload_batch_of_files body to self-check.

import { readFileSync } from 'node:fs';
import { createHash, randomBytes } from 'node:crypto';
import {
  encodeBzffChunk, encodeBzmany2, decodeBzmany2, decodeBzffChunk, planChunks,
  buildBzffChunk, verifyBzffTrailer, jamcrc32, BZFF_FLAG,
  AES_BLOCK, STD_CHUNK_CIPHERTEXT, type Bzmany2Entry,
} from './bzmany2.ts';
import { makeProdFguid } from './bzformat.ts';

function assert(c: unknown, m: string): void { if (!c) throw new Error('FAIL: ' + m); }

function synthetic(): void {
  // jamcrc known-answer (CRC-32/JAMCRC of "123456789" == 0x340BC6D9)
  assert(jamcrc32(Buffer.from('123456789')) === 0x340bc6d9, 'jamcrc32 known-answer');

  const hguid = randomBytes(12).toString('hex');
  const fguid = makeProdFguid({ hguid, fileId: 0, cluster: '000', vault: '0001418', target: '0012' });
  const ts = '20261207225836';
  // Build via the high-level builder (flag + auto JAMCRC trailer + whole-chunk contentSha1).
  const entries: Bzmany2Entry[] = [0, 1].map((i) => {
    const payload = Buffer.concat([Buffer.from([BZFF_FLAG]), randomBytes(16 + 16 * (1 + i))]); // flag + IV + ct
    return buildBzffChunk({
      typeDigit: (i === 0 ? 0 : 1), hguid, fileId: BigInt(0xe + i), timestamp: ts, payload,
    });
  });
  for (const e of entries) {
    assert(verifyBzffTrailer(e.chunk), 'built trailer is a valid JAMCRC');
    assert(createHash('sha1').update(e.chunk).digest().equals(e.contentSha1), 'contentSha1 covers whole chunk');
  }
  const batch = encodeBzmany2(fguid, entries);
  const dec = decodeBzmany2(batch);
  assert(dec.indexSha1Valid, 'index sha1 valid');
  assert(dec.fguid === fguid, 'fguid round-trips');
  assert(dec.entries.length === 2, 'entry count');
  const re = encodeBzmany2(dec.fguid, dec.entries);
  assert(re.equals(batch), 'synthetic re-encode is byte-identical');
  console.log(`synthetic: OK (${batch.length} bytes, ${dec.entries.length} chunks, indexSha1 valid)`);
}

function realSample(path: string): void {
  const orig = readFileSync(path);
  const dec = decodeBzmany2(orig);
  assert(dec.totalSize === orig.length, `totalSize ${dec.totalSize} == file length ${orig.length}`);
  assert(dec.indexSha1Valid, 'captured index sha1 valid');
  const re = encodeBzmany2(dec.fguid, dec.entries);
  assert(re.equals(orig), 'captured batch re-encode is byte-identical');
  console.log(`real sample ${path}: OK`);
  console.log(`  ${orig.length} bytes · fguid=${dec.fguid}`);
  console.log(`  ${dec.entries.length} chunks, ids: ${dec.entries.map((e) => e.fileId.toString(16)).join(',')}`);

  // chunking model: every bzff payload is 1 flag byte + whole AES blocks; large-file
  // chunks share the standard ciphertext length.
  let std = 0;
  for (const e of dec.entries) {
    const c = decodeBzffChunk(e.chunk);
    assert((c.payload.length - 1) % AES_BLOCK === 0, `chunk ${c.fileId} payload is 1 + n*16`);
    assert(c.payload[0] === BZFF_FLAG, `chunk ${c.fileId} flag byte is 0x7d`);
    assert(verifyBzffTrailer(e.chunk), `chunk ${c.fileId} trailer is a valid JAMCRC`);
    assert(createHash('sha1').update(e.chunk).digest().equals(e.contentSha1), `chunk ${c.fileId} contentSha1 covers whole chunk`);
    // the high-level builder reproduces the captured chunk byte-for-byte
    const re = buildBzffChunk({ typeDigit: c.typeDigit, hguid: c.hguid, fileId: c.fileId, timestamp: c.timestamp, flags: c.flags, payload: c.payload });
    assert(re.chunk.equals(e.chunk), `chunk ${c.fileId} rebuilds byte-identically`);
    if (c.payload.length - 1 === STD_CHUNK_CIPHERTEXT) std++;
  }
  assert(std >= 1, 'at least one standard-size large-file chunk present');
  const n = dec.entries.length;
  const cp = STD_CHUNK_CIPHERTEXT - AES_BLOCK;
  assert(planChunks(cp * 3, cp).length === 3 && planChunks(cp * 3 + 10, cp).length === 4, 'planChunks splits by fixed size');
  console.log(`  chunking: ${std}/${n} chunks at the standard ${STD_CHUNK_CIPHERTEXT}-byte ciphertext; all payloads = 1 + n·16`);
  console.log(`  framing: all flags 0x7d, all JAMCRC trailers valid, all chunks rebuild byte-identically`);
}

try {
  synthetic();
  const s = process.env.BZMANY2_SAMPLE;
  if (s) realSample(s);
  else console.log('(set BZMANY2_SAMPLE=/path/to/batch.bin to also verify a real capture)');
  console.log('bzmany2 codec verified.');
} catch (e) {
  console.error(e instanceof Error ? e.message : e);
  process.exit(1);
}
