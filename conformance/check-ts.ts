// Verify the TypeScript implementation reproduces every conformance vector byte-for-byte.
//   npm run conformance
import { readFileSync, readdirSync } from 'node:fs';
import { buildBzffChunk, encodeBzmany2, decodeBzmany2, decodeBzffChunk, hasBzffPayloadTerminator, jamcrc32, verifyBzffTrailer } from '../packages/protocol-ts/src/bzmany2.ts';
import { decodeBzftp, encodeBzftp } from '../packages/protocol-ts/src/bzftp.ts';
import { makeProdFguid } from '../packages/protocol-ts/src/bzformat.ts';
import { encodeBzdoneLine, parseBzdoneLine, bzdoneFileName, type BzdoneLine } from '../packages/protocol-ts/src/bzdone.ts';

function rejected(decode: () => boolean): boolean {
  try { return !decode(); } catch { return true; }
}

const dir = new URL('./vectors/', import.meta.url);
let failures = 0;
for (const f of readdirSync(dir).filter((n) => n.endsWith('.json') && n.startsWith('bzmany2-'))) {
  const v = JSON.parse(readFileSync(new URL(f, dir), 'utf8'));
  const [c, vlt, t] = v.inputs.cvt.split('_').map((s: string) => s.slice(1));
  const fguid = makeProdFguid({ hguid: v.inputs.hguid, fileId: 0, when: new Date(v.inputs.fguid_unix_seconds * 1000), cluster: c, vault: vlt, target: t });
  const entries = v.inputs.entries.map((e: any) => buildBzffChunk({
    typeDigit: e.type_digit, hguid: v.inputs.hguid, fileId: BigInt('0x' + e.file_id_hex),
    timestamp: v.inputs.timestamp, payload: Buffer.from(e.payload_hex, 'hex'),
  }));
  const batch = encodeBzmany2(fguid, entries);
  const checks: [string, boolean][] = [
    ['fguid', fguid === v.expected.fguid],
    ['batch bytes', batch.toString('hex') === v.expected.batch_hex],
    ['decode round-trip', decodeBzmany2(batch).indexSha1Valid && decodeBzmany2(batch).entries.every((e) => verifyBzffTrailer(e.chunk))],
    ['jamcrc32 vectors', jamcrc32(Buffer.from('123456789')).toString(16) === v.primitives.jamcrc32_123456789 && jamcrc32(Buffer.alloc(0)).toString(16) === v.primitives.jamcrc32_empty],
  ];
  const ftpBody = Buffer.from(v.bzftp.body_hex, 'hex');
  const ftpFrame = Buffer.from(v.bzftp.frame_hex, 'hex');
  const decoded = decodeBzftp(ftpFrame);
  checks.push(['bzftp round-trip', encodeBzftp(ftpBody).equals(ftpFrame) && decoded.sha1Valid && decoded.body.equals(ftpBody)]);
  for (const [name, hex] of Object.entries<string>(v.bzftp.invalid)) {
    checks.push([`bzftp rejects ${name}`, rejected(() => decodeBzftp(Buffer.from(hex, 'hex')).sha1Valid)]);
  }
  for (const [name, hex] of Object.entries<string>(v.invalid_batches)) {
    checks.push([`batch rejects ${name}`, rejected(() => decodeBzmany2(Buffer.from(hex, 'hex')).indexSha1Valid)]);
  }
  for (const [name, hex] of Object.entries<string>(v.invalid_chunks)) {
    const bytes = Buffer.from(hex, 'hex');
    checks.push([`chunk rejects ${name}`, rejected(() =>
      hasBzffPayloadTerminator(decodeBzffChunk(bytes).payload) && verifyBzffTrailer(bytes))]);
  }
  for (const [name, ok] of checks) {
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${v.name}: ${name}`);
    if (!ok) failures++;
  }
}

// bz_done v5 line vectors
{
  const v = JSON.parse(readFileSync(new URL('bzdone-v5.json', dir), 'utf8'));
  const big = (s: string | null) => (s === null ? null : BigInt(s));
  const bigHex = (s: string | null) => (s === null ? null : BigInt('0x' + s));
  for (const c of v.lines) {
    const x = c.fields;
    const line: BzdoneLine = {
      action: x.action, flags: x.flags, timestamp: x.timestamp, fguid: x.fguid, thread: x.thread,
      fileId: BigInt('0x' + x.file_id_hex),
      chunk: x.chunk.kind === 'part' ? { kind: 'part', index: x.chunk.n }
        : x.chunk.kind === 'reassembly' ? { kind: 'reassembly', count: x.chunk.n } : { kind: x.chunk.kind },
      sha1: x.sha1_hex, createMs: big(x.create_ms), modMs: big(x.mod_ms), chunkFileId: bigHex(x.chunk_file_id_hex),
      size: BigInt(x.size), path: x.path,
    };
    const parsed = parseBzdoneLine(c.line);
    for (const [name, ok] of [
      ['encode', encodeBzdoneLine(line) === c.line],
      ['parse round-trip', encodeBzdoneLine(parsed) === c.line && parsed.path === x.path],
      ['file name', bzdoneFileName(x.timestamp) === c.file_name],
    ] as [string, boolean][]) {
      console.log(`${ok ? 'ok  ' : 'FAIL'} ${v.name}: ${c.label}: ${name}`);
      if (!ok) failures++;
    }
  }
  for (const c of v.invalid) {
    const ok = rejected(() => { parseBzdoneLine(c.line); return true; });
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${v.name}: rejects ${c.label}`);
    if (!ok) failures++;
  }
}
if (failures) { console.error(`${failures} conformance failure(s)`); process.exit(1); }
console.log('typescript: all conformance vectors reproduced');
