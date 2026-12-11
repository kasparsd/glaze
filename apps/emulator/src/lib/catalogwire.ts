// catalogwire.ts — readers and checkers for what the official client publishes after a backup
// pass: `bz_comb` files, the backup-state extras, `host_testimony` bodies and `filecheck`
// requests (docs/protocol/spec.md section 9). Written from the 2026-12-10/11 captures of the
// official 10.0.4.1081 client; every check here holds for every captured request.
// The server side of the real service is not observable: what is rejected is MODELLED.

import { createDecipheriv, createHash, createPrivateKey, privateDecrypt, constants as K } from 'node:crypto';
import { crc32, inflateRawSync, inflateSync } from 'node:zlib';

export const sha1hex = (b: Buffer | string): string => createHash('sha1').update(b).digest('hex');

export interface Part { name: string; filename?: string; data: Buffer }

/** multipart/form-data parts in the order sent. */
export function multipart(body: Buffer, contentType: string): Part[] | null {
  const m = /boundary=(?:"([^"]+)"|([^;]+))/i.exec(contentType);
  const boundary = m?.[1] ?? m?.[2];
  if (!boundary) return null;
  const delim = Buffer.from(`--${boundary}`, 'latin1');
  const parts: Part[] = [];
  let at = body.indexOf(delim);
  while (at >= 0) {
    const next = body.indexOf(delim, at + delim.length);
    if (next < 0) break;
    const raw = body.subarray(at + delim.length + 2, next - 2);
    const sep = raw.indexOf('\r\n\r\n');
    if (sep >= 0) {
      const head = raw.subarray(0, sep).toString('latin1');
      const name = /name="([^"]*)"/.exec(head)?.[1];
      if (name !== undefined) parts.push({ name, filename: /filename="([^"]*)"/.exec(head)?.[1], data: Buffer.from(raw.subarray(sep + 4)) });
    }
    at = next;
  }
  return parts;
}

/** The expected field names, in order, then the file part. Returns why not, or null. */
export function fieldOrderProblem(parts: Part[], names: string[], file: string): string | null {
  const got = parts.map((p) => p.name);
  const want = [...names, file];
  if (got.length !== want.length || got.some((n, i) => n !== want[i])) return `fields are ${got.join(',')}, want ${want.join(',')}`;
  return null;
}

/** characters 1, 3, 5, 7 of the SHA-1 (hex) of the hguid. */
export const bzsanityOf = (hguid: string): string => { const h = sha1hex(hguid); return h[1]! + h[3]! + h[5]! + h[7]!; };

/** JAMCRC (the trailer of a bzff chunk): CRC-32 without the final inversion. */
const jamcrc = (b: Buffer): number => (~crc32(b)) >>> 0;

// ---- catalog chunk ----

export interface CatalogChunk { digit: number; hguid: string; sealed: Buffer; chunkSha1: string; crc: number }

/** Checks the shape of a catalog chunk: dashed header, `qbzend`, JAMCRC. Returns why not, or the parts. */
export function checkCatalogChunk(chunk: Buffer): CatalogChunk | string {
  if (chunk.length < 80 + 256 + 10) return 'chunk too short';
  const head = chunk.subarray(0, 80).toString('latin1');
  const m = /^bzff32([01])_([0-9a-f]{24})-{43}_n___$/.exec(head);
  if (!m) return 'header is not the dashed catalog header';
  if (chunk.subarray(chunk.length - 10, chunk.length - 4).toString('latin1') !== 'qbzend') return 'missing qbzend';
  const crc = chunk.readUInt32LE(chunk.length - 4);
  if (jamcrc(chunk.subarray(0, chunk.length - 4)) !== crc) return 'JAMCRC trailer mismatch';
  return { digit: Number(m[1]), hguid: m[2]!, sealed: chunk.subarray(80, chunk.length - 10), chunkSha1: sha1hex(chunk), crc };
}

export interface Opened { record: string[]; data: Buffer }

/** Opens a catalog chunk with the host's key. Null when the key does not open it (sealed to another key). */
export function openCatalogChunk(c: CatalogChunk, privateKeyPem: string): Opened | string | null {
  let keyIv: Buffer;
  try { keyIv = privateDecrypt({ key: createPrivateKey(privateKeyPem), padding: K.RSA_PKCS1_PADDING }, c.sealed.subarray(0, 256)); }
  catch { return null; }
  if (keyIv.length !== 32) return null;
  let plain: Buffer;
  try {
    const d = createDecipheriv('aes-128-cbc', keyIv.subarray(0, 16), keyIv.subarray(16));
    plain = Buffer.concat([d.update(c.sealed.subarray(256)), d.final()]);
    if (c.digit === 1) plain = inflateSync(plain);
  } catch { return 'payload does not decrypt to a zlib stream'; }
  const n = parseInt(plain.subarray(0, 8).toString('latin1'), 16);
  if (!Number.isFinite(n) || plain[8] !== 0x5f || plain[8 + n] !== 0) return 'record length prefix does not end at a NUL';
  const record = plain.subarray(9, 8 + n).toString('utf8').split('\t');
  return { record, data: Buffer.from(plain.subarray(8 + n + 1)) };
}

/** The record of a catalog item: a `+` line with dashed identity columns and the item's size and path. */
export function recordProblem(record: string[], hguid: string, size: number): string | null {
  if (record.length !== 14) return `record has ${record.length} columns, want 14`;
  if (record[0] !== '5' || record[1] !== '+' || record[2] !== '---') return 'record is not a dashed + line';
  if (!/^[0-9]{14}$/.test(record[3]!)) return 'record time is not 14 digits';
  if (!new RegExp(`^r_h${hguid}_f-{16}_d-{8}_m-{6}_c[0-9]{3}_v-{7}_t-{4}$`).test(record[4]!)) return 'record fguid is not the dashed catalog one';
  if (record[5] !== 'u--' || record[6] !== '-'.repeat(16) || record[7] !== 'k-_n-----') return 'record identity columns are not dashed';
  if (record[8] !== '-'.repeat(40) || record[9] !== '-'.repeat(16) || record[10] !== '-'.repeat(16) || record[11] !== '-') return 'record hash and time columns are not dashed';
  if (record[12] !== String(size)) return 'record size is not the size of what follows';
  return null;
}

// ---- zip ----

export interface ZipEntry { name: string; data: Buffer }

/** Reads a zip's central directory, checking each entry's CRC. */
export function readZip(zip: Buffer): ZipEntry[] | string {
  if (zip.length < 22) return 'zip too short';
  const eocd = zip.length - 22;
  if (zip.readUInt32LE(eocd) !== 0x06054b50) return 'zip has no end record (or carries a comment)';
  const count = zip.readUInt16LE(eocd + 10);
  let at = zip.readUInt32LE(eocd + 16);
  const out: ZipEntry[] = [];
  for (let i = 0; i < count; i++) {
    if (zip.readUInt32LE(at) !== 0x02014b50) return 'bad central directory entry';
    const method = zip.readUInt16LE(at + 10);
    const crc = zip.readUInt32LE(at + 16);
    const csize = zip.readUInt32LE(at + 20);
    const nlen = zip.readUInt16LE(at + 28);
    const xlen = zip.readUInt16LE(at + 30);
    const clen = zip.readUInt16LE(at + 32);
    const local = zip.readUInt32LE(at + 42);
    const name = zip.subarray(at + 46, at + 46 + nlen).toString('utf8');
    if (zip.readUInt32LE(local) !== 0x04034b50) return 'bad local header';
    const start = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
    const packed = zip.subarray(start, start + csize);
    let data: Buffer;
    try { data = method === 8 ? inflateRawSync(packed) : method === 0 ? Buffer.from(packed) : Buffer.alloc(0); } catch { return `entry ${name} does not inflate`; }
    if (method !== 8 && method !== 0) return 'unsupported compression method';
    if (crc32(data) !== crc) return `entry ${name} fails its CRC`;
    out.push({ name, data });
    at += 46 + nlen + xlen + clen;
  }
  return out;
}

// ---- bz_comb ----

export interface Comb { hguid: string; day: string; chunk: Buffer; zip: Buffer; sha1: string; size: number }

/** Splits a `bz_comb` file and checks its layout and trailer SHA-1. */
export function parseComb(b: Buffer): Comb | string {
  const HEAD = 8 + 24 + 8 + 12 + 12 + 8;
  if (b.length < HEAD + 48) return 'comb too short';
  const t = (a: number, z: number): string => b.subarray(a, z).toString('latin1');
  if (t(0, 8) !== 'bzcf_vr1') return 'missing bzcf_vr1';
  const hguid = t(8, 32);
  const day = t(32, 40);
  if (!/^[0-9a-f]{24}$/.test(hguid) || !/^[0-9]{8}$/.test(day)) return 'bad hguid or date';
  const x = /^bzx([0-9a-f]{9})$/.exec(t(40, 52));
  const y = /^bzy([0-9a-f]{9})$/.exec(t(52, 64));
  if (!x || !y || t(64, 72) !== 'bsbsbsbs') return 'bad length fields';
  const xl = parseInt(x[1]!, 16);
  const yl = parseInt(y[1]!, 16);
  if (b.length !== HEAD + xl + yl + 48) return 'lengths do not add up';
  if (t(b.length - 48, b.length - 40) !== 'bzcf_end') return 'missing bzcf_end';
  if (t(b.length - 40, b.length) !== sha1hex(b.subarray(0, b.length - 40))) return 'trailer SHA-1 mismatch';
  return { hguid, day, chunk: b.subarray(HEAD, HEAD + xl), zip: b.subarray(HEAD + xl, HEAD + xl + yl), sha1: sha1hex(b), size: b.length };
}

/** The index a comb's zip must carry for `bzDone`: 12 columns, extension for the path, no `#` lines. */
export function indexBody(bzDone: Buffer): string {
  let out = '';
  for (const line of bzDone.toString('utf8').split('\n')) {
    const c = line.split('\t');
    if (c.length !== 14 || c[0] === '#') continue;
    const name = c[13]!.split(/[\\/]/).pop() ?? '';
    const dot = name.lastIndexOf('.');
    const ext = dot >= 0 ? name.slice(dot + 1) : '.';
    out += [...c.slice(0, 9), c[11]!, c[12]!, ext].join('\t') + '\n';
  }
  return out;
}

export interface CombChecked { comb: Comb; crc: number; chunkSha1: string; indexSha1: string; bzDone: Buffer | null }

/**
 * Everything checkable about a comb. With the host's key: the record, and that the index in the
 * zip is the one this `bz_done` file gives. Without it: the container, the dashed header, the
 * trailer and the zip's own header line.
 */
export function checkComb(file: Buffer, privateKeyPem: string | null): CombChecked | string {
  const comb = parseComb(file);
  if (typeof comb === 'string') return comb;
  const c = checkCatalogChunk(comb.chunk);
  if (typeof c === 'string') return c;
  if (c.hguid !== comb.hguid) return 'chunk hguid differs from the comb hguid';
  const zip = readZip(comb.zip);
  if (typeof zip === 'string') return zip;
  if (zip.length !== 1 || zip[0]!.name !== `bz_index_${comb.day}.dat`) return 'the zip must hold bz_index_<date>.dat alone';
  const idx = zip[0]!.data;
  const nl = idx.indexOf(0x0a);
  const first = idx.subarray(0, nl).toString('latin1');
  const m = /^# bzindex_sha1_([0-9a-f]{40})__bz_done_sha1_([0-9a-f]{40})$/.exec(first);
  if (!m) return 'index header line is malformed';
  const body = idx.subarray(nl + 1);
  if (m[1] !== sha1hex(body)) return 'index header SHA-1 is not the SHA-1 of the index body';
  if (m[2] !== c.chunkSha1) return 'index header names a different bz_done chunk';
  let bzDone: Buffer | null = null;
  if (privateKeyPem) {
    const o = openCatalogChunk(c, privateKeyPem);
    if (typeof o === 'string') return o;
    if (o) {
      const bad = recordProblem(o.record, comb.hguid, o.data.length);
      if (bad) return bad;
      if (body.toString('utf8') !== indexBody(o.data)) return 'the index does not match the bz_done file';
      bzDone = o.data;
    }
  }
  return { comb, crc: c.crc, chunkSha1: c.chunkSha1, indexSha1: m[1]!, bzDone };
}

// ---- backup state extras ----

export const EXTRAS_ENTRIES = [
  'bzinfo.xml', 'bzexcluderules_editable.xml', 'bzvolumes.xml', 'bzlastassignedfileid.dat', 'bzdc_synchostinfo.xml',
  'bzgeo_in_backupstate_extras.dat', 'bzstat_endfirstbackupmillis.txt', 'bzstat_totalbackup.xml',
  'bzstat_lastbackupcompleted.xml', 'bzserv_heartbeat.txt',
];

/** Checks an extras upload; returns the zip bytes when the key opens it, `null` when it cannot be opened. */
export function checkExtras(bzdata: Buffer, hguid: string, privateKeyPem: string | null): { zip: Buffer | null; names: string[] } | string {
  if (bzdata.length < 32 + 80) return 'extras too short';
  const head = bzdata.subarray(0, 32).toString('latin1');
  const m = /^bzx([0-9a-f]{9})bzy000000000bsbsbsbs$/.exec(head);
  if (!m) return 'extras framing is not bzx<9 hex>bzy000000000bsbsbsbs';
  if (bzdata.length !== 32 + parseInt(m[1]!, 16)) return 'extras length does not match bzx';
  const c = checkCatalogChunk(bzdata.subarray(32));
  if (typeof c === 'string') return c;
  if (c.hguid !== hguid) return 'extras chunk hguid differs from the request';
  if (!privateKeyPem) return { zip: null, names: [] };
  const o = openCatalogChunk(c, privateKeyPem);
  if (typeof o === 'string') return o;
  if (!o) return { zip: null, names: [] };
  const bad = recordProblem(o.record, hguid, o.data.length);
  if (bad) return bad;
  const zip = readZip(o.data);
  if (typeof zip === 'string') return zip;
  const names = zip.map((e) => e.name);
  if (names.join('|') !== EXTRAS_ENTRIES.join('|')) return `extras zip holds ${names.join(',')}`;
  const last = zip.find((e) => e.name === 'bzlastassignedfileid.dat')!.data.toString('latin1');
  if (!/^[0-9a-f]+$/.test(last)) return 'bzlastassignedfileid.dat is not lowercase hex';
  return { zip: o.data, names };
}

// ---- host_testimony ----

/** The testimony body ends in the SHA-1 of the XML before it. */
export function testimonyProblem(body: string): string | null {
  const m = /^(.*)_zxqj_end_sha1_([0-9a-f]{40})_zxqk_end_testify_$/s.exec(body);
  if (!m) return 'testimony has no _zxqj_end_sha1_ trailer';
  if (sha1hex(m[1]!) !== m[2]) return 'testimony SHA-1 does not match its XML';
  if (!m[1]!.startsWith('<?xml version="1.0" encoding="UTF-8" ?><content_testify><host_testimony ')) return 'testimony XML is malformed';
  return null;
}

/** Every `<tag .../>` of `xml` as an attribute record. */
export function allAttrs(xml: string, element: string): Array<Record<string, string>> {
  const out: Array<Record<string, string>> = [];
  for (const m of xml.matchAll(new RegExp(`<${element}\\s([^>]*?)/?>`, 'g'))) {
    const a: Record<string, string> = {};
    for (const x of m[1]!.matchAll(/([\w.]+)="([^"]*)"/g)) a[x[1]!] = x[2]!;
    out.push(a);
  }
  return out;
}

/**
 * The volume part of a testimony, against what the official client sends (docs/protocol/spec.md
 * section 10): a guid of `v`, a 3-hex short id and 24 hex; one `<mountpoint>` per `<bzvolume>`;
 * mount paths that end in a separator; a drive name that is not a path. On a Mac the boot volume
 * has short id 000, a real filesystem and a name; `top_level_drive_name_hex` is the hex of a name.
 */
export function volumesProblem(body: string): string | null {
  const t = attrs(body, 'host_testimony');
  const vols = allAttrs(body, 'bzvolume');
  const points = allAttrs(body, 'mountpoint');
  if (vols.length === 0 || vols.length !== points.length) return 'a testimony needs one <mountpoint> for each <bzvolume>';
  const top = t.top_level_drive_name_hex ?? '';
  if (!/^(?:[0-9a-f]{2})+$/.test(top)) return 'top_level_drive_name_hex is not hex';
  const topName = Buffer.from(top, 'hex').toString('utf8');
  if (t.plat === 'mac' && topName === 'none') return 'a Mac reports its boot volume name, not none';
  const shorts = new Set<string>();
  for (const [i, v] of vols.entries()) {
    const g = v.bzVolumeGuid ?? '';
    if (!/^v[0-9a-f]{3}[0-9a-f]{24}$/.test(g)) return `volume guid ${g} is not v + 3 hex + a 24-character id`;
    if (shorts.has(g.slice(1, 4))) return `short id ${g.slice(1, 4)} is used twice`;
    shorts.add(g.slice(1, 4));
    const mount = Buffer.from(v.mountPointNameHex ?? '', 'hex').toString('utf8');
    const p = points[i]!;
    if (!/^(?:[0-9a-f]{2})+$/.test(v.mountPointNameHex ?? '') || !/[/\\]$/.test(mount)) return `mountPointNameHex does not decode to a path ending in a separator (${mount})`;
    if (p.filepath !== mount) return `<mountpoint> ${p.filepath ?? ''} is not the volume's mount path ${mount}`;
    if (!/^[0-9a-z]{2}$/.test(v.typeOfVolumeTwoCharCode ?? '')) return 'typeOfVolumeTwoCharCode is not two characters';
    if (!p.user_readable_name || p.user_readable_name === p.filepath) return 'user_readable_name is empty or a path';
    if (t.plat === 'mac') {
      if (!p.filesystem) return 'a Mac mount point names its filesystem';
      if (!['Internal', 'External', 'Network'].includes(p.type ?? '')) return `mount point type ${p.type ?? ''} is not Internal, External or Network`;
      if ((p.boot_drive === 'true') !== (g.slice(1, 4) === '000')) return 'only the boot volume is 000 and boot_drive';
    }
  }
  if (!vols.some((v) => v.bzVolumeGuid!.slice(1, 4) === '000') && t.plat === 'mac') return 'the boot volume (short id 000) is always listed';
  return null;
}

export function attrs(xml: string, element: string): Record<string, string> {
  const m = new RegExp(`<${element}\\s([^>]*?)/?>`).exec(xml);
  const out: Record<string, string> = {};
  if (m) for (const a of m[1]!.matchAll(/([\w.]+)="([^"]*)"/g)) out[a[1]!] = a[2]!;
  return out;
}

// ---- filecheck ----

export interface VerifyReq { filename: string; day: string; crcbzff: number; sha1_bzff: string; numbytesbzcf: number; sha1_bzcf: string; numbytes_bzindex: number; sha1_bzindex: string; numbytesorig: number }

export function parseFilecheck(xml: string): { hguid: string; version: string; bzlogin: string; verifies: VerifyReq[] } | string {
  if (!xml.startsWith('<?xml version="1.0" encoding="UTF-8" ?>\n<filecheck>\n') || !xml.trimEnd().endsWith('</filecheck>')) return 'filecheck XML is malformed';
  const meta = attrs(xml, 'metainfo');
  if (!meta.hguid || !meta.version || meta.bzlogin === undefined) return 'metainfo needs hguid, version and bzlogin';
  const verifies: VerifyReq[] = [];
  for (const m of xml.matchAll(/<verify\s([^>]*?)\/>/g)) {
    const a: Record<string, string> = {};
    for (const x of m[1]!.matchAll(/([\w.]+)="([^"]*)"/g)) a[x[1]!] = x[2]!;
    const day = /^bz_done_([0-9]{8})_1\.bzff$/.exec(a.filename ?? '')?.[1];
    if (!day) return `verify filename ${a.filename ?? ''} is not bz_done_<date>_1.bzff`;
    verifies.push({
      filename: a.filename!, day, crcbzff: Number(a.crcbzff), sha1_bzff: a.sha1_bzff ?? '', numbytesbzcf: Number(a.numbytesbzcf),
      sha1_bzcf: a.sha1_bzcf ?? '', numbytes_bzindex: Number(a.numbytes_bzindex), sha1_bzindex: a.sha1_bzindex ?? '', numbytesorig: Number(a.numbytesorig),
    });
  }
  return { hguid: meta.hguid, version: meta.version, bzlogin: meta.bzlogin, verifies };
}
