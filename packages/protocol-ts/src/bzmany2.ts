// bzmany2.ts — byte-exact codec for the `bz_many_files_2` upload batch and its
// `bzff32x` chunk container. Decode→encode reproduced the captured 563829-byte Glaze batch
// exactly (see docs/protocol/capture-log.md §4 and npm run bzmany2:verify).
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
//       <contentSha1>                     20  raw — SHA-1 of the WHOLE bzff chunk bytes
//                                              (header..trailer inclusive)
//   <indexSha1>                           20  raw — SHA-1( bytes[0 .. end of index] )
//   chunk[count] (chunkLen bytes each):
//       "bzff32" <typeDigit:'0'|'1'> "_"   8  ASCII — only the batch's lead entry is '0' in the
//                                              capture; all others (incl. whole small files) '1'
//       <hguid>                           24  ASCII hex
//       <fileId>                          16  ASCII hex (matches the index)
//       <timestamp YYYYMMDDHHMMSS>        14  ASCII
//       "000000"                           6  ASCII
//       "-------"                          7  ASCII
//       "_n___"                            5  ASCII flags            (header = 80 bytes)
//       <payload>                   chunkLen-80-9  raw: encrypted body followed by 'q'
//       "bzend"                            5  ASCII
//       <trailer>                          4  raw — JAMCRC (~crc32) of header..bzend, little-endian
//
// Production probes observed pod acceptance of Glaze bodies with valid upload framing.
// Native default-account bodies use the envelope below. Glaze's own-key uploads
// use a separate body containing a flag, IV, and AES-CBC ciphertext.

import { constants, createHash, publicEncrypt, randomBytes } from 'node:crypto';
import type { KeyObject } from 'node:crypto';
import { deflateSync } from 'node:zlib';
import { aesEncrypt } from './crypto.ts';

/**
 * JAMCRC = bitwise-NOT of the standard CRC-32 (same poly/refin/refout, xorout 0x00000000).
 * The 4-byte bzff trailer is jamcrc32(header..bzend) stored little-endian. Verified byte-exact
 * across all 11 chunks of the captured Glaze batch (docs/protocol/capture-log.md §4).
 */
export function jamcrc32(data: Buffer): number {
  // crc32() is available as node:zlib.crc32 on Node 22.2+, but compute inline to avoid the import
  // churn and keep this pure. Standard CRC-32 (reflected) then invert.
  let crc = 0xffffffff;
  for (let i = 0; i < data.length; i++) {
    crc ^= data[i]!;
    for (let b = 0; b < 8; b++) crc = (crc >>> 1) ^ (0xedb88320 & -(crc & 1));
  }
  // standard crc32 = crc ^ 0xffffffff ; jamcrc = ~crc32 = crc (before the final invert)
  return crc >>> 0;
}

/** The flag byte Glaze uses in its own-key payloads. */
export const BZFF_FLAG = 0x7d;

/**
 * The last byte of the upload payload, 0x71 ('q'), joins the following `bzend` marker.
 * Production probes observed acceptance with a Glaze own-key body and rejection when the
 * terminator was missing (docs/protocol/capture-log.md §7). The `qbzend` marker is the same in
 * every macOS client from 8.5.0.686 to 10.0.4.1082 (docs/protocol/client-revisions.md §3).
 */
export const BZFF_PAYLOAD_TERMINATOR = 0x71;
export const AES_BLOCK = 16;
const NATIVE_WRAPPED_KEY_SIZE = 256;

export function hasBzffPayloadTerminator(payload: Buffer): boolean {
  return payload.at(-1) === BZFF_PAYLOAD_TERMINATOR;
}

/**
 * Zlib-compress inner bytes and encrypt them with AES-128-CBC and PKCS#7 padding.
 * RSA-2048 PKCS#1 v1.5 wraps the fresh key followed by the IV. The caller supplies
 * the inner bytes, whose native file and catalog structure remains unverified.
 */
export function encodeNativeBzffPayload(inner: Buffer, registrationPublicKey: KeyObject): Buffer {
  if (registrationPublicKey.type !== 'public' || registrationPublicKey.asymmetricKeyType !== 'rsa'
    || registrationPublicKey.asymmetricKeyDetails?.modulusLength !== NATIVE_WRAPPED_KEY_SIZE * 8) {
    throw new Error('native bzff requires an RSA-2048 registration public key');
  }
  const keyAndIv = randomBytes(2 * AES_BLOCK);
  const wrappedKey = publicEncrypt({ key: registrationPublicKey, padding: constants.RSA_PKCS1_PADDING }, keyAndIv);
  const key = keyAndIv.subarray(0, AES_BLOCK);
  const iv = keyAndIv.subarray(AES_BLOCK);
  const ciphertext = aesEncrypt(deflateSync(inner), key, iv);
  return Buffer.concat([wrappedKey, ciphertext, Buffer.from([BZFF_PAYLOAD_TERMINATOR])]);
}

export interface NativeBzffPayload {
  wrappedKey: Buffer;
  ciphertext: Buffer;
}

/** Parse RSA-2048 wrapped key/IV and AES-CBC blocks for a known native payload. This checks shape only. */
export function decodeNativeBzffPayload(payload: Buffer): NativeBzffPayload {
  if (!hasBzffPayloadTerminator(payload)) throw new Error('bzff payload missing the 0x71 terminator');
  const ciphertextSize = payload.length - NATIVE_WRAPPED_KEY_SIZE - 1;
  if (ciphertextSize < AES_BLOCK || ciphertextSize % AES_BLOCK !== 0) {
    throw new Error('native bzff payload requires a 256-byte wrapped key and whole AES ciphertext blocks');
  }
  return {
    wrappedKey: payload.subarray(0, NATIVE_WRAPPED_KEY_SIZE),
    ciphertext: payload.subarray(NATIVE_WRAPPED_KEY_SIZE, -1),
  };
}

// --- Glaze own-key planning (docs/protocol/capture-log.md §4) ----------------
/** Glaze's nominal large-file ciphertext size. */
export const STD_CHUNK_CIPHERTEXT = 3882 * AES_BLOCK;        // 62112 bytes
/** Per-chunk bzff overhead: 80-byte header + 1 flag byte + "bzend"(5) + trailer(4). */
export const CHUNK_OVERHEAD = 80 + 1 + 5 + 4;               // 90 bytes

/** Frame a Glaze own-key body before appending the shared upload terminator. */
export function framePayload(flag: number, ciphertext: Buffer): Buffer {
  if (ciphertext.length % AES_BLOCK !== 0) throw new Error('ciphertext must be a multiple of 16');
  return Buffer.concat([Buffer.from([flag & 0xff]), ciphertext]);
}

/**
 * Model the chunk boundaries for a large file of `plaintextSize` bytes, given the plaintext
 * chunk size (default ≈ the observed 62112-ct chunk, i.e. 62112 − 16 pad = 62096). Returns
 * the plaintext length of each chunk; the last is the remainder. Reassembly is by order.
 * This is the older Glaze model. Clients now plan as the official one does (small files whole,
 * 10 MiB parts above 100 MiB): see packages/bzkit/src/pack.rs `plan_official`.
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
  payload: Buffer;         // encrypted body + 'q' for an upload
  trailer: Buffer;         // 4 bytes
}

export interface Bzmany2Entry {
  fileId: bigint;
  contentSha1: Buffer;     // 20-byte SHA-1 of the whole chunk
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

/**
 * Build a chunk from metadata and the payload as supplied, compute the JAMCRC trailer,
 * and return the index entry whose contentSha1 covers the whole chunk.
 */
export function buildBzffChunk(meta: Omit<BzffChunk, 'trailer'>): Bzmany2Entry {
  const flags = meta.flags ?? '000000-------_n___';
  const header = `bzff32${meta.typeDigit}_${meta.hguid}${hx(meta.fileId, 16)}${meta.timestamp}${flags}`;
  if (header.length !== BZFF_HDR) throw new Error(`bzff header must be ${BZFF_HDR} bytes, got ${header.length}`);
  const preTrailer = Buffer.concat([Buffer.from(header, 'ascii'), meta.payload, BZEND]);
  const trailer = Buffer.alloc(4);
  trailer.writeUInt32LE(jamcrc32(preTrailer), 0);
  const chunk = Buffer.concat([preTrailer, trailer]);
  return { fileId: meta.fileId, contentSha1: createHash('sha1').update(chunk).digest(), chunk };
}

/** Build the full native chunk and its batch index entry from caller-provided inner bytes. */
export function buildNativeBzffChunk(
  meta: Omit<BzffChunk, 'payload' | 'trailer'>,
  inner: Buffer,
  registrationPublicKey: KeyObject,
): Bzmany2Entry {
  return buildBzffChunk({ ...meta, payload: encodeNativeBzffPayload(inner, registrationPublicKey) });
}

/** Verify a chunk's trailer is a valid JAMCRC over its header..bzend. */
export function verifyBzffTrailer(buf: Buffer): boolean {
  const want = buf.readUInt32LE(buf.length - 4);
  return jamcrc32(buf.subarray(0, buf.length - 4)) === want;
}

export function decodeBzffChunk(buf: Buffer): BzffChunk {
  const header = buf.subarray(0, BZFF_HDR).toString('ascii');
  const m = header.match(/^bzff32([01])_([0-9a-f]{24})([0-9a-f]{16})(\d{14})(.{18})$/);
  if (!m) throw new Error('bad bzff32x header');
  const be = buf.length - BZEND.length - 4;
  if (be < BZFF_HDR || !buf.subarray(be, be + BZEND.length).equals(BZEND)) {
    throw new Error('bzff chunk missing bzend/trailer');
  }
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
  if (buf.length < 16 + FGUID_LEN + 12 + 20) throw new Error('truncated batch header');
  const readHex = (offset: number, length: number): string => {
    const field = buf.subarray(offset, offset + length).toString('latin1');
    if (!/^[0-9a-f]+$/i.test(field)) throw new Error('invalid batch hex field');
    return field;
  };
  let p = 15 + 1; // magic + lead byte
  const fguid = buf.subarray(p, p + FGUID_LEN).toString('ascii'); p += FGUID_LEN;
  const count = parseInt(readHex(p, 4), 16); p += 4;
  const totalSize = parseInt(readHex(p, 8), 16); p += 8;

  if (totalSize !== buf.length) throw new Error('batch totalSize mismatch');
  if (p + count * INDEX_ENTRY + 20 > buf.length) throw new Error('batch index overruns buffer');

  const index: Array<{ fileId: bigint; len: number; sha1: Buffer }> = [];
  for (let i = 0; i < count; i++) {
    const fileId = BigInt('0x' + readHex(p, 16));
    const len = parseInt(readHex(p + 16, 8), 16);
    const sha1 = buf.subarray(p + 24, p + 44);
    index.push({ fileId, len, sha1 }); p += INDEX_ENTRY;
  }
  const indexSha1 = buf.subarray(p, p + 20);
  const indexSha1Valid = createHash('sha1').update(buf.subarray(0, p)).digest().equals(indexSha1);
  p += 20;

  const entries: Bzmany2Entry[] = [];
  for (const e of index) {
    if (p + e.len > buf.length) throw new Error('batch chunk overruns buffer');
    entries.push({ fileId: e.fileId, contentSha1: e.sha1, chunk: buf.subarray(p, p + e.len) });
    p += e.len;
  }
  if (p !== buf.length) throw new Error('trailing batch bytes');
  return { fguid, totalSize, indexSha1Valid, entries };
}
