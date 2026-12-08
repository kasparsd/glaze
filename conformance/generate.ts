// Generate the shared conformance vectors from the CANONICAL TypeScript codec
// (packages/protocol-ts). Every implementation (TS, Rust, Swift) has a test that must reproduce
// these bytes exactly. Regenerate only when the protocol itself changes:
//   node conformance/generate.ts
import { writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import {
  buildBzffChunk, encodeBzmany2, framePayload, jamcrc32, BZFF_FLAG, BZFF_PAYLOAD_TERMINATOR,
} from '../packages/protocol-ts/src/bzmany2.ts';
import { BZFTP_PRELUDE, encodeBzftp } from '../packages/protocol-ts/src/bzftp.ts';
import { makeProdFguid } from '../packages/protocol-ts/src/bzformat.ts';

const hguid = 'b'.repeat(24);
const unix = 1796684316; // 2026-12-07 22:58:36 UTC
const timestamp = '20261207225836';
const cvt = { cluster: '000', vault: '0001418', target: '0012' };
const fguid = makeProdFguid({ hguid, fileId: 0, when: new Date(unix * 1000), ...cvt });

// Upload-shaped payloads: flag + (IV + ciphertext stand-in, block aligned) + 0x71 terminator.
const upload = (body: Buffer) => Buffer.concat([framePayload(BZFF_FLAG, body), Buffer.from([BZFF_PAYLOAD_TERMINATOR])]);
const specs = [
  { typeDigit: 0 as const, fileId: 0x1234n, payload: upload(Buffer.alloc(32)) },
  { typeDigit: 1 as const, fileId: 0x1235n, payload: upload(Buffer.from(Array.from({ length: 48 }, (_, i) => i & 0xff))) },
];
const entries = specs.map((s) => buildBzffChunk({ typeDigit: s.typeDigit, hguid, fileId: s.fileId, timestamp, payload: s.payload }));
const batch = encodeBzmany2(fguid, entries);

const changed = (bytes: Buffer, offset: number, value: number) => {
  const copy = Buffer.from(bytes);
  copy[offset] = value;
  return copy.toString('hex');
};
const countOffset = 16 + fguid.length;
const indexHashOffset = countOffset + 12 + entries.length * 44;
const firstChunk = entries[0].chunk;
const ftpBody = Buffer.from('00017f80ff', 'hex');
const ftpFrame = encodeBzftp(ftpBody);

const vector = {
  name: 'bzmany2-basic',
  description: 'Two-chunk bz_many_files_2 batch with upload-shaped payloads (flag + body + 0x71). ' +
    'Covers fguid layout, bzff32x header, lead-entry type digit, JAMCRC trailer, whole-chunk and index SHA-1.',
  generator: 'conformance/generate.ts (canonical: packages/protocol-ts)',
  inputs: {
    hguid, fguid_unix_seconds: unix, cvt: `c${cvt.cluster}_v${cvt.vault}_t${cvt.target}`, timestamp,
    entries: specs.map((s) => ({ type_digit: s.typeDigit, file_id_hex: s.fileId.toString(16), payload_hex: s.payload.toString('hex') })),
  },
  expected: {
    fguid,
    chunks: entries.map((e) => ({ chunk_hex: e.chunk.toString('hex'), content_sha1_hex: e.contentSha1.toString('hex') })),
    batch_hex: batch.toString('hex'),
    batch_sha256: createHash('sha256').update(batch).digest('hex'),
  },
  bzftp: {
    body_hex: ftpBody.toString('hex'),
    frame_hex: ftpFrame.toString('hex'),
    invalid: {
      tampered: changed(ftpFrame, BZFTP_PRELUDE.length, 0xff),
      truncated: ftpFrame.subarray(0, -1).toString('hex'),
    },
  },
  invalid_batches: {
    truncated: batch.subarray(0, -1).toString('hex'),
    short_header: batch.subarray(0, countOffset + 12).toString('hex'),
    wrong_magic: changed(batch, 0, 0),
    total_size: changed(batch, countOffset + 12 - 1, batch[countOffset + 11] === 0x30 ? 0x31 : 0x30),
    index_sha1: changed(batch, indexHashOffset, batch[indexHashOffset] ^ 1),
    oversized_count: Buffer.concat([batch.subarray(0, countOffset), Buffer.from('ffff'), batch.subarray(countOffset + 4)]).toString('hex'),
  },
  invalid_chunks: {
    wrong_magic: changed(firstChunk, 1, 0),
    jamcrc: changed(firstChunk, firstChunk.length - 1, firstChunk.at(-1)! ^ 1),
    missing_terminator: buildBzffChunk({ ...specs[0], hguid, timestamp, payload: specs[0].payload.subarray(0, -1) }).chunk.toString('hex'),
  },
  primitives: {
    jamcrc32_123456789: jamcrc32(Buffer.from('123456789')).toString(16),
    jamcrc32_empty: jamcrc32(Buffer.alloc(0)).toString(16),
  },
};
writeFileSync(new URL('./vectors/bzmany2-basic.json', import.meta.url), JSON.stringify(vector, null, 2) + '\n');
console.log(`wrote vectors/bzmany2-basic.json (${batch.length}-byte batch, sha256 ${vector.expected.batch_sha256.slice(0, 16)}…)`);
