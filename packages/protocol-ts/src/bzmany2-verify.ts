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
import { throws } from 'node:assert/strict';
import { constants, createHash, createDecipheriv, generateKeyPairSync, privateDecrypt, randomBytes } from 'node:crypto';
import { crc32, inflateSync } from 'node:zlib';
import {
  encodeBzmany2, decodeBzmany2, decodeBzffChunk, planChunks,
  buildBzffChunk, verifyBzffTrailer, jamcrc32, BZFF_FLAG, hasBzffPayloadTerminator,
  buildNativeBzffChunk, decodeNativeBzffPayload, encodeNativeBzffPayload,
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
  // Build Glaze own-key fixtures with the shared upload terminator.
  const entries: Bzmany2Entry[] = [0, 1].map((i) => {
    const payload = Buffer.concat([Buffer.from([BZFF_FLAG]), randomBytes(16 + 16 * (1 + i)), Buffer.from('q')]);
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
  const cp = STD_CHUNK_CIPHERTEXT - AES_BLOCK;
  assert(planChunks(cp * 3, cp).length === 3 && planChunks(cp * 3 + 10, cp).length === 4, 'Glaze planChunks splits by fixed size');
  console.log(`synthetic: OK (${batch.length} bytes, ${dec.entries.length} chunks, indexSha1 valid)`);
}

function nativeEnvelope(): void {
  const { publicKey, privateKey } = generateKeyPairSync('rsa', { modulusLength: 2048 });
  const meta = { typeDigit: 0 as const, hguid: '01'.repeat(12), fileId: 7n, timestamp: '20261207225836' };
  for (const inner of [Buffer.alloc(0), Buffer.concat([Buffer.from('inner\0qbzend'), randomBytes(300)])]) {
    const { chunk, contentSha1 } = buildNativeBzffChunk(meta, inner, publicKey);
    assert(chunk.subarray(0, 80).toString('ascii') === `bzff320_${meta.hguid}0000000000000007${meta.timestamp}000000-------_n___`, 'native outer header');
    assert(chunk.subarray(-10, -4).toString('ascii') === 'qbzend', 'native marker before trailer');
    const expectedCrc = (crc32(chunk.subarray(0, -4)) ^ 0xffffffff) >>> 0;
    assert(chunk.readUInt32LE(chunk.length - 4) === expectedCrc, 'native little-endian JAMCRC through qbzend');
    assert(createHash('sha1').update(chunk).digest().equals(contentSha1), 'native SHA-1 covers the whole chunk');

    const { payload } = decodeBzffChunk(chunk);
    const { wrappedKey, ciphertext } = decodeNativeBzffPayload(payload);
    assert(wrappedKey.equals(chunk.subarray(80, 336)), 'RSA envelope starts at byte 80');
    assert(ciphertext.equals(chunk.subarray(336, -10)), 'AES ciphertext follows the RSA envelope');
    const keyAndIv = privateDecrypt({ key: privateKey, padding: constants.RSA_PKCS1_PADDING }, wrappedKey);
    assert(keyAndIv.length === 32, 'RSA unwrap yields a 16-byte key followed by a 16-byte IV');
    const decipher = createDecipheriv('aes-128-cbc', keyAndIv.subarray(0, 16), keyAndIv.subarray(16));
    const compressed = Buffer.concat([decipher.update(ciphertext), decipher.final()]);
    assert(inflateSync(compressed).equals(inner), 'AES-128-CBC with PKCS#7 and zlib recover the exact inner bytes');
    throws(() => decodeNativeBzffPayload(Buffer.concat([payload.subarray(0, -1), Buffer.from('x')])), /terminator/);
    throws(() => decodeNativeBzffPayload(Buffer.concat([payload.subarray(0, -2), Buffer.from('q')])), /whole AES ciphertext blocks/);
    throws(() => decodeNativeBzffPayload(Buffer.concat([wrappedKey, Buffer.from('q')])), /whole AES ciphertext blocks/);
    const damaged = Buffer.from(chunk);
    damaged[80] = damaged[80]! ^ 1;
    assert(!verifyBzffTrailer(damaged), 'changing the encrypted body invalidates the trailer');
  }
  throws(() => encodeNativeBzffPayload(Buffer.alloc(0), privateKey), /RSA-2048 registration public key/);
  console.log('native envelope: OK (generated RSA key, PKCS#1 v1.5, AES-CBC, zlib, marker and JAMCRC)');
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

  for (const e of dec.entries) {
    const c = decodeBzffChunk(e.chunk);
    assert(hasBzffPayloadTerminator(c.payload), `chunk ${c.fileId} ends in the shared payload terminator`);
    assert(verifyBzffTrailer(e.chunk), `chunk ${c.fileId} trailer is a valid JAMCRC`);
    assert(createHash('sha1').update(e.chunk).digest().equals(e.contentSha1), `chunk ${c.fileId} contentSha1 covers whole chunk`);
    // the high-level builder reproduces the captured chunk byte-for-byte
    const re = buildBzffChunk({ typeDigit: c.typeDigit, hguid: c.hguid, fileId: c.fileId, timestamp: c.timestamp, flags: c.flags, payload: c.payload });
    assert(re.chunk.equals(e.chunk), `chunk ${c.fileId} rebuilds byte-identically`);
  }
  console.log('  framing: all payload terminators and JAMCRC trailers valid, all chunks rebuild byte-identically');
}

try {
  synthetic();
  nativeEnvelope();
  const s = process.env.BZMANY2_SAMPLE;
  if (s) realSample(s);
  else console.log('(set BZMANY2_SAMPLE=/path/to/batch.bin to also verify a real capture)');
  console.log('bzmany2 codec verified.');
} catch (e) {
  console.error(e instanceof Error ? e.message : e);
  process.exit(1);
}
