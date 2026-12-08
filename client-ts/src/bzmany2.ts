// bzmany2.ts — byte-exact codec for the real `bz_many_files_2` upload batch and its
// `bzff32x` chunk container, fully reverse-engineered from the production capture
// (see ../../LIVE-CAPTURE.md §4). Verified: decode→encode of the captured 563829-byte
// batch reproduces the original bytes exactly (npm run bzmany2:verify).
//
// Layout
//   "bz_many_files_2"                     15  ASCII magic
//   "0"                                    1  constant lead byte
//   <fguid>                               83  ASCII (see makeProdFguid)
//   <count>                                4  ASCII hex — number of chunks
//   <totalSize>                            8  ASCII hex — total batch length (incl. everything)
//   index[count] × 44:
//       <fileId>                          16  ASCII hex
//       <chunkLen>                         8  ASCII hex — full bzff chunk length
//       <contentSha1>                     20  raw — SHA-1 of the plaintext chunk (dedup key)
//   <indexSha1>                           20  raw — SHA-1( bytes[0 .. end of index] )
//   chunk[count] (chunkLen bytes each):
//       "bzff32" <typeDigit:'0'|'1'> "_"   8  ASCII — 0: whole small file, 1: large-file chunk
//       <hguid>                           24  ASCII hex
//       <fileId>                          16  ASCII hex (matches the index)
//       <timestamp YYYYMMDDHHMMSS>        14  ASCII
//       "000000"                           6  ASCII
//       "-------"                          7  ASCII
//       "_n___"                            5  ASCII flags            (header = 80 bytes)
//       <payload>                   chunkLen-80-9  raw encrypted bytes
//       "bzend"                            5  ASCII
//       <trailer>                          4  raw — checksum over plaintext (algorithm TBD)

import { createHash } from 'node:crypto';

// --- Large-file chunking (measured from the capture; LIVE-CAPTURE.md §4) ---------------
export const AES_BLOCK = 16;
/** Standard large-file chunk: 3882 AES-128-CBC blocks of ciphertext. */
export const STD_CHUNK_CIPHERTEXT = 3882 * AES_BLOCK;        // 62112 bytes
/** Per-chunk bzff overhead: 80-byte header + 1 flag byte + "bzend"(5) + trailer(4). */
export const CHUNK_OVERHEAD = 80 + 1 + 5 + 4;               // 90 bytes

/**
 * A bzff payload is `1 flag byte + AES-128-CBC ciphertext (whole 16-byte blocks)` — no
 * per-chunk sealed FEK (the key is Backblaze-escrowed). This frames that structure.
 */
export function framePayload(flag: number, ciphertext: Buffer): Buffer {
  if (ciphertext.length % AES_BLOCK !== 0) throw new Error('ciphertext must be a multiple of 16');
  return Buffer.concat([Buffer.from([flag & 0xff]), ciphertext]);
}

/**
 * Model the chunk boundaries for a large file of `plaintextSize` bytes, given the plaintext
 * chunk size (default ≈ the observed 62112-ct chunk, i.e. 62112 − 16 pad = 62096). Returns
 * the plaintext length of each chunk; the last is the remainder. Reassembly is by order.
 */
export function planChunks(plaintextSize: number, chunkPlaintext = STD_CHUNK_CIPHERTEXT - AES_BLOCK): number[] {
  if (plaintextSize <= chunkPlaintext) return [plaintextSize];
  const out: number[] = [];
  for (let off = 0; off < plaintextSize; off += chunkPlaintext) {
    out.push(Math.min(chunkPlaintext, plaintextSize - off));
  }
  return out;
}

export const BZMANY2_MAGIC = Buffer.from('bz_many_files_2', 'ascii');
export const BZMANY2_LEAD = Buffer.from('0', 'ascii');
const FGUID_LEN = 83;
const INDEX_ENTRY = 44;
const BZFF_HDR = 80;
const BZEND = Buffer.from('bzend', 'ascii');

const hx = (n: number | bigint, width: number) => n.toString(16).padStart(width, '0');

export interface BzffChunk {
  typeDigit: 0 | 1;
  hguid: string;           // 24 hex
  fileId: bigint;          // 16 hex
  timestamp: string;       // 14 chars YYYYMMDDHHMMSS
  flags?: string;          // default "000000-------_n___"
  payload: Buffer;         // encrypted bytes
  trailer: Buffer;         // 4 bytes
}

export interface Bzmany2Entry {
  fileId: bigint;
  contentSha1: Buffer;     // 20 bytes (plaintext hash; dedup key)
  chunk: Buffer;           // the full bzff32x chunk bytes
}

export function encodeBzffChunk(c: BzffChunk): Buffer {
  if (c.hguid.length !== 24) throw new Error('hguid must be 24 hex');
  if (c.timestamp.length !== 14) throw new Error('timestamp must be 14 chars');
  if (c.trailer.length !== 4) throw new Error('trailer must be 4 bytes');
  const flags = c.flags ?? '000000-------_n___';
  const header = `bzff32${c.typeDigit}_${c.hguid}${hx(c.fileId, 16)}${c.timestamp}${flags}`;
  if (header.length !== BZFF_HDR) throw new Error(`bzff header must be ${BZFF_HDR} bytes, got ${header.length}`);
  return Buffer.concat([Buffer.from(header, 'ascii'), c.payload, BZEND, c.trailer]);
}

export function decodeBzffChunk(buf: Buffer): BzffChunk {
  const header = buf.subarray(0, BZFF_HDR).toString('ascii');
  const m = header.match(/^bzff32([01])_([0-9a-f]{24})([0-9a-f]{16})(\d{14})(.{18})$/);
  if (!m) throw new Error('bad bzff32x header');
  const be = buf.lastIndexOf(BZEND);
  if (be < 0 || buf.length - be !== 9) throw new Error('bzff chunk missing bzend/trailer');
  return {
    typeDigit: Number(m[1]) as 0 | 1, hguid: m[2]!, fileId: BigInt('0x' + m[3]!),
    timestamp: m[4]!, flags: m[5]!, payload: buf.subarray(BZFF_HDR, be), trailer: buf.subarray(be + 5),
  };
}

export function encodeBzmany2(fguid: string, entries: Bzmany2Entry[]): Buffer {
  if (fguid.length !== FGUID_LEN) throw new Error(`fguid must be ${FGUID_LEN} chars`);
  for (const e of entries) if (e.contentSha1.length !== 20) throw new Error('contentSha1 must be 20 bytes');

  const head = Buffer.concat([BZMANY2_MAGIC, BZMANY2_LEAD, Buffer.from(fguid, 'ascii')]);
  const count = Buffer.from(hx(entries.length, 4), 'ascii');

  const indexParts: Buffer[] = [];
  for (const e of entries) {
    indexParts.push(Buffer.from(hx(e.fileId, 16) + hx(e.chunk.length, 8), 'ascii'), e.contentSha1);
  }
  const index = Buffer.concat(indexParts);
  const chunks = Buffer.concat(entries.map((e) => e.chunk));

  // totalSize = full length of the whole batch (incl. the 8-byte size field itself).
  const totalSize = head.length + count.length + 8 + index.length + 20 + chunks.length;
  const sizeField = Buffer.from(hx(totalSize, 8), 'ascii');

  const upToIndex = Buffer.concat([head, count, sizeField, index]);
  const indexSha1 = createHash('sha1').update(upToIndex).digest();
  return Buffer.concat([upToIndex, indexSha1, chunks]);
}

export interface DecodedBzmany2 {
  fguid: string;
  totalSize: number;
  indexSha1Valid: boolean;
  entries: Bzmany2Entry[];
}

export function decodeBzmany2(buf: Buffer): DecodedBzmany2 {
  if (!buf.subarray(0, 15).equals(BZMANY2_MAGIC)) throw new Error('bad bz_many_files_2 magic');
  let p = 15 + 1; // magic + lead byte
  const fguid = buf.subarray(p, p + FGUID_LEN).toString('ascii'); p += FGUID_LEN;
  const count = parseInt(buf.subarray(p, p + 4).toString('ascii'), 16); p += 4;
  const totalSize = parseInt(buf.subarray(p, p + 8).toString('ascii'), 16); p += 8;

  const index: Array<{ fileId: bigint; len: number; sha1: Buffer }> = [];
  for (let i = 0; i < count; i++) {
    const fileId = BigInt('0x' + buf.subarray(p, p + 16).toString('ascii'));
    const len = parseInt(buf.subarray(p + 16, p + 24).toString('ascii'), 16);
    const sha1 = buf.subarray(p + 24, p + 44);
    index.push({ fileId, len, sha1 }); p += INDEX_ENTRY;
  }
  const indexSha1 = buf.subarray(p, p + 20);
  const indexSha1Valid = createHash('sha1').update(buf.subarray(0, p)).digest().equals(indexSha1);
  p += 20;

  const entries: Bzmany2Entry[] = [];
  for (const e of index) {
    entries.push({ fileId: e.fileId, contentSha1: e.sha1, chunk: buf.subarray(p, p + e.len) });
    p += e.len;
  }
  return { fguid, totalSize, indexSha1Valid, entries };
}
