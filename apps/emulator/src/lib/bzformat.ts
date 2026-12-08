// bzformat.ts — codec for the reconstructed on-the-wire container formats.
//
// IMPORTANT: The REAL Backblaze bzff / bzcomb byte layouts are not published and
// were not recovered by static analysis (that needs a dynamic capture of the
// real client — see §8 of the architecture map). The layout below is a CLEAN,
// DOCUMENTED stand-in that the emulator and the Swift client BOTH agree on, so
// the pair is fully functional end-to-end. Swap these two codecs (here and in
// BackblazeKit/Format/*) for the real captured layout; nothing else changes.
//
// bzff v1:    magic "bzff0001" | flags u32 | origSize u64 | encSize u64
//             | ivLen u16 | iv | fekLen u16 | sealedFEK | cipher | sha1(20)
// bzcomb:     magic "bz_many_files_2\n" | count u32
//             | repeated: fguid[83 ascii, space-padded] + len u64 + bzff
//             | sha1(20)

import { createHash } from 'node:crypto';

export const BZFF_MAGIC: Buffer = Buffer.from('bzff0001', 'ascii');
export const BZCOMB_MAGIC: Buffer = Buffer.from('bz_many_files_2\n', 'ascii');
export const FGUID_LEN = 83;

export interface BzffParts {
  origSize: number;
  iv: Buffer;
  sealedFEK: Buffer;
  cipher: Buffer;
  encrypted?: boolean;
}

export interface DecodedBzff {
  flags: number;
  encrypted: boolean;
  origSize: number;
  iv: Buffer;
  sealedFEK: Buffer;
  cipher: Buffer;
  sha1: string;
}

export interface BzcombEntry {
  fguid: string;
  bzff: Buffer;
}

// ---- bzff ----

export function encodeBzff({ origSize, iv, sealedFEK, cipher, encrypted = true }: BzffParts): Buffer {
  const head = Buffer.alloc(8 + 4 + 8 + 8 + 2);
  let o = 0;
  BZFF_MAGIC.copy(head, o); o += 8;
  head.writeUInt32LE(encrypted ? 1 : 0, o); o += 4;
  head.writeBigUInt64LE(BigInt(origSize), o); o += 8;
  head.writeBigUInt64LE(BigInt(cipher.length), o); o += 8;
  head.writeUInt16LE(iv.length, o); o += 2;

  const fekHdr = Buffer.alloc(2);
  fekHdr.writeUInt16LE(sealedFEK.length, 0);

  const body = Buffer.concat([head, iv, fekHdr, sealedFEK, cipher]);
  const sha1 = createHash('sha1').update(body).digest();
  return Buffer.concat([body, sha1]);
}

export function decodeBzff(buf: Buffer): DecodedBzff {
  if (buf.length < 8 + 4 + 8 + 8 + 2 + 20) throw new Error('bzff too small');
  if (!buf.subarray(0, 8).equals(BZFF_MAGIC)) throw new Error('bad bzff magic');
  const body = buf.subarray(0, buf.length - 20);
  const sha1 = buf.subarray(buf.length - 20);
  if (!createHash('sha1').update(body).digest().equals(sha1)) throw new Error('bzff SHA-1 mismatch');

  let o = 8;
  const flags = buf.readUInt32LE(o); o += 4;
  const origSize = Number(buf.readBigUInt64LE(o)); o += 8;
  const encSize = Number(buf.readBigUInt64LE(o)); o += 8;
  const ivLen = buf.readUInt16LE(o); o += 2;
  const iv = buf.subarray(o, o + ivLen); o += ivLen;
  const fekLen = buf.readUInt16LE(o); o += 2;
  const sealedFEK = buf.subarray(o, o + fekLen); o += fekLen;
  const cipher = buf.subarray(o, o + encSize); o += encSize;
  return { flags, encrypted: (flags & 1) === 1, origSize, iv, sealedFEK, cipher, sha1: sha1.toString('hex') };
}

export function bzffSha1(buf: Buffer): string {
  return createHash('sha1').update(buf).digest('hex');
}

// ---- bzcomb ----

export function encodeBzcomb(entries: BzcombEntry[]): Buffer {
  const parts: Buffer[] = [BZCOMB_MAGIC];
  const count = Buffer.alloc(4);
  count.writeUInt32LE(entries.length, 0);
  parts.push(count);
  for (const e of entries) {
    const fg = Buffer.alloc(FGUID_LEN, 0x20);
    Buffer.from(e.fguid, 'ascii').copy(fg, 0, 0, FGUID_LEN);
    const len = Buffer.alloc(8);
    len.writeBigUInt64LE(BigInt(e.bzff.length), 0);
    parts.push(fg, len, e.bzff);
  }
  const body = Buffer.concat(parts);
  const sha1 = createHash('sha1').update(body).digest();
  return Buffer.concat([body, sha1]);
}

export function decodeBzcomb(buf: Buffer): { count: number; entries: BzcombEntry[] } {
  if (!buf.subarray(0, BZCOMB_MAGIC.length).equals(BZCOMB_MAGIC)) {
    throw new Error('bzcomb magic missing (expected bz_many_files_2)');
  }
  const body = buf.subarray(0, buf.length - 20);
  const sha1 = buf.subarray(buf.length - 20);
  if (!createHash('sha1').update(body).digest().equals(sha1)) throw new Error('bzcomb SHA-1 mismatch');

  let o = BZCOMB_MAGIC.length;
  const count = buf.readUInt32LE(o); o += 4;
  const entries: BzcombEntry[] = [];
  for (let i = 0; i < count; i++) {
    const fguid = buf.subarray(o, o + FGUID_LEN).toString('ascii').trimEnd(); o += FGUID_LEN;
    const len = Number(buf.readBigUInt64LE(o)); o += 8;
    const bzff = buf.subarray(o, o + len); o += len;
    entries.push({ fguid, bzff });
  }
  return { count, entries };
}

export function makeFguid(hostHex40: string, fileSha1Hex40: string): string {
  const s = ('f' + hostHex40 + fileSha1Hex40 + '00').slice(0, FGUID_LEN);
  return s.padEnd(FGUID_LEN, '0');
}
