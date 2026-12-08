// bzformat.ts — independent client-side codec for bzff / bzcomb.
// Byte-identical to apps/emulator/src/lib/bzformat.ts (same documented stand-in layout),
// so this client and the emulator interoperate. Swap for the real captured layout
// to talk to production. See the architecture map §4.

import { createHash } from 'node:crypto';

export const BZFF_MAGIC = Buffer.from('bzff0001', 'ascii');
export const BZCOMB_MAGIC = Buffer.from('bz_many_files_2\n', 'ascii');
export const FGUID_LEN = 83;

export interface BzffParts { origSize: number; iv: Buffer; sealedFEK: Buffer; cipher: Buffer; encrypted?: boolean; }
export interface DecodedBzff { encrypted: boolean; origSize: number; iv: Buffer; sealedFEK: Buffer; cipher: Buffer; sha1: string; }
export interface BzcombEntry { fguid: string; bzff: Buffer; }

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
  return Buffer.concat([body, createHash('sha1').update(body).digest()]);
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
  const cipher = buf.subarray(o, o + encSize);
  return { encrypted: (flags & 1) === 1, origSize, iv, sealedFEK, cipher, sha1: sha1.toString('hex') };
}

export function bzffSha1(buf: Buffer): string { return createHash('sha1').update(buf).digest('hex'); }

export function encodeBzcomb(entries: BzcombEntry[]): Buffer {
  const parts: Buffer[] = [BZCOMB_MAGIC];
  const count = Buffer.alloc(4); count.writeUInt32LE(entries.length, 0); parts.push(count);
  for (const e of entries) {
    const fg = Buffer.alloc(FGUID_LEN, 0x20);
    Buffer.from(e.fguid, 'ascii').copy(fg, 0, 0, FGUID_LEN);
    const len = Buffer.alloc(8); len.writeBigUInt64LE(BigInt(e.bzff.length), 0);
    parts.push(fg, len, e.bzff);
  }
  const body = Buffer.concat(parts);
  return Buffer.concat([body, createHash('sha1').update(body).digest()]);
}

export function decodeBzcomb(buf: Buffer): { count: number; entries: BzcombEntry[] } {
  if (!buf.subarray(0, BZCOMB_MAGIC.length).equals(BZCOMB_MAGIC)) throw new Error('bzcomb magic missing');
  const body = buf.subarray(0, buf.length - 20);
  const sha1 = buf.subarray(buf.length - 20);
  if (!createHash('sha1').update(body).digest().equals(sha1)) throw new Error('bzcomb SHA-1 mismatch');
  let o = BZCOMB_MAGIC.length;
  const count = buf.readUInt32LE(o); o += 4;
  const entries: BzcombEntry[] = [];
  for (let i = 0; i < count; i++) {
    const fguid = buf.subarray(o, o + FGUID_LEN).toString('ascii').trimEnd(); o += FGUID_LEN;
    const len = Number(buf.readBigUInt64LE(o)); o += 8;
    entries.push({ fguid, bzff: buf.subarray(o, o + len) }); o += len;
  }
  return { count, entries };
}

export function makeFguid(hostHex40: string, fileSha1Hex40: string): string {
  return ('f' + hostHex40 + fileSha1Hex40 + '00').slice(0, FGUID_LEN).padEnd(FGUID_LEN, '0');
}

/**
 * Production fguid (83 chars), confirmed against the live capture (docs/protocol/capture-log.md §4):
 *   <ver>_h<hguid:24hex>_f<fileId:16hex>_d<YYYYMMDD>_m<HHMMSS>_c<cluster:3>_v<vault:7>_t<target:4>
 * e.g. 4_h11d4…0212_f0000000000000000_d20261207_m225836_c000_v0001418_t0012
 */
export function makeProdFguid(opts: {
  ver?: number; hguid: string; fileId: number | bigint; when?: Date;
  cluster: string; vault: string; target: string;
}): string {
  const d = opts.when ?? new Date();
  const p2 = (n: number) => String(n).padStart(2, '0');
  const ymd = `${d.getUTCFullYear()}${p2(d.getUTCMonth() + 1)}${p2(d.getUTCDate())}`;
  const hms = `${p2(d.getUTCHours())}${p2(d.getUTCMinutes())}${p2(d.getUTCSeconds())}`;
  const fileId = BigInt(opts.fileId).toString(16).padStart(16, '0');
  const fguid =
    `${opts.ver ?? 4}_h${opts.hguid}_f${fileId}_d${ymd}_m${hms}` +
    `_c${opts.cluster.padStart(3, '0')}_v${opts.vault.padStart(7, '0')}_t${opts.target.padStart(4, '0')}`;
  if (fguid.length !== FGUID_LEN) throw new Error(`prod fguid wrong length ${fguid.length}: ${fguid}`);
  return fguid;
}
