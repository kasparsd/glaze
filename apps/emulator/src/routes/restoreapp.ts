// restoreapp.ts — what the official Restore App calls (CONFIRMED, bzrestore 10.0.4.1081 capture,
// docs/protocol/spec.md section 6):
//
//   POST /api2/list_b1_computers                 → [host objects]
//   POST /api2/user_b1_build_file_tree           → browse, tick, build the candidate list (JSON sent
//                                                  as x-www-form-urlencoded, sic)
//   GET  /file/b2-restoreCandidateList-003/…     → the bzhnk hunk file (auth in the ?Authorization= query)
//   POST /api/download_b1_files_from_vault       → zip of <fguid>.dat + response.json
//   POST /api2/upload_restore_stats              → {"successful":true}
//
// MODELLED: the file tree and the files come from what Glaze (or any client) uploaded. The server
// opens each stored chunk with the host's registered private key, as production decrypts for a
// host without a private encryption key. Chunks sealed to another key (a glaze-protocol backup on
// a self-hosted server) cannot be opened and are not listed. A large file is listed as production
// listed one (captured 2026-12-12): a header `!--` `k1_n<count>` with no fguid or SHA-1 and the
// whole file's size, then `c--` `k5_n<part>` lines with the path's fileId, each with its part's size.
// MODELLED, from a production symptom and not a capture: `load_tree` with `reload: true` drops the
// session's selection (a run naming two paths restored only the last one).
// The selection lives in a JSESSIONID server session, as on the real tree host (CONFIRMED).

import { Router } from 'express';
import type { Request, Response } from 'express';
import { createDecipheriv, createHash, createPrivateKey, privateDecrypt, randomBytes, constants as cryptoConstants } from 'node:crypto';
import { crc32, deflateRawSync, inflateSync } from 'node:zlib';
import { decodeBzffChunk } from '@glaze/protocol-ts/src/bzmany2.ts';
import * as live from '../lib/livestore.ts';
import { accountForInstall } from '../auth/sessions.ts';
import { b2Error, publicUrl } from '../lib/http.ts';

const r: Router = Router();
const sha1hex = (b: Buffer): string => createHash('sha1').update(b).digest('hex');
const hex16 = (n: number): string => Math.max(0, Math.trunc(n)).toString(16).padStart(16, '0');

/** `treeId`: the path's fileId (the tree row and the tick); `fileId` is the chunk's own (a part has its own). `chunk`: `k0_n00000` or `k5_n<part>`. */
interface Entry { treeId: string; chunk: string; fileId: string; stamp: string; fguid: string; sha1: string; size: number; path: string; createMs: number; modMs: number; data: Buffer }

/** Open one stored whole-file chunk with the host key; null when it is not an openable, official-form chunk. */
function openEntry(h: live.LiveHost, rec: live.ChunkRecord): Entry | null {
  const bytes = live.readChunk(rec.hguid, rec.fileId, rec.stamp);
  if (!bytes) return null;
  try {
    const c = decodeBzffChunk(bytes);
    const kv = privateDecrypt({ key: createPrivateKey(h.privateKey), padding: cryptoConstants.RSA_PKCS1_PADDING }, c.payload.subarray(0, 256));
    if (kv.length !== 32) return null;
    const d = createDecipheriv('aes-128-cbc', kv.subarray(0, 16), kv.subarray(16));
    const body = Buffer.concat([d.update(c.payload.subarray(256, c.payload.length - 1)), d.final()]);
    const inner = c.typeDigit === 1 ? inflateSync(body) : body;
    if (!/^[0-9a-f]{8}_5\t/.test(inner.subarray(0, 11).toString('latin1'))) return null;
    const n = parseInt(inner.subarray(0, 8).toString('latin1'), 16);
    const cols = inner.subarray(9, 8 + n).toString('utf8').split('\t');
    const line = ['5', ...cols.slice(1)];
    if (line.length !== 14 || line[1] !== '+' || !/^k[05]_/.test(line[7] ?? '')) return null;
    return {
      treeId: line[6]!, chunk: line[7]!, fileId: rec.fileId, stamp: rec.stamp, fguid: line[4]!, sha1: line[8]!, size: Number(line[12]), path: line[13]!,
      createMs: parseInt(line[9]!, 16), modMs: parseInt(line[10]!, 16), data: inner.subarray(8 + n + 1),
    };
  } catch { return null; }
}

/** The newest openable version of every path of a host; every part of a large file (one version only is modelled). */
function restorable(hguid: string): Entry[] {
  const h = live.host(hguid);
  if (!h) return [];
  const byPath = new Map<string, Entry>();
  const parts: Entry[] = [];
  for (const rec of live.chunksForHost(hguid)) {
    const e = openEntry(h, rec);
    if (!e) continue;
    if (e.chunk.startsWith('k5_')) { parts.push(e); continue; }
    const old = byPath.get(e.path);
    if (!old || e.stamp > old.stamp) byPath.set(e.path, e);
  }
  parts.sort((a, b) => a.chunk.localeCompare(b.chunk));
  return [...byPath.values(), ...parts];
}

/** One row per path: a large file's parts are one tree row with the summed size. */
function rows(entries: Entry[]): Entry[] {
  const seen = new Map<string, Entry>();
  for (const e of entries) {
    const r = seen.get(e.treeId);
    if (!r) seen.set(e.treeId, { ...e });
    else r.size += e.size;
  }
  return [...seen.values()];
}

const segs = (p: string): string[] => p.split(/[\\/]/).filter((s) => s.length > 0);

// ---- folder ids: stable per (host, folder path), `fd<N>` like the real tree ----
const folderIds = new Map<string, string>();
let nextFolder = 1;
const folderKey = (hguid: string, parts: string[]): string => `${hguid}\u0000${parts.join('\u0000')}`;
function folderId(hguid: string, parts: string[]): string {
  const k = folderKey(hguid, parts);
  let id = folderIds.get(k);
  if (!id) { id = `fd${nextFolder++}`; folderIds.set(k, id); }
  return id;
}
function folderParts(hguid: string, id: string): string[] | null {
  if (id === '0') return [];
  for (const [k, v] of folderIds) if (v === id && k.startsWith(`${hguid}\u0000`)) return k.split('\u0000').slice(1).filter((s) => s.length > 0);
  return null;
}

// ---- sessions: JSESSIONID → selection; restoreId → candidate list ----
interface Sel { files: Set<string> }
const sessions = new Map<string, Sel>();
interface Pending { hguid: string; entries: Entry[]; polls: number; token: string; accountId: string }
const lists = new Map<string, Pending>();

function session(req: Request, res: Response): Sel {
  const m = /(?:^|;\s*)JSESSIONID=([^;]+)/.exec(req.get('cookie') ?? '');
  let s = m ? sessions.get(m[1]!) : undefined;
  if (!s) {
    const id = randomBytes(16).toString('hex').toUpperCase();
    s = { files: new Set() };
    sessions.set(id, s);
    res.append('Set-Cookie', `JSESSIONID=${id}; Path=/; Secure; HttpOnly`);
  }
  return s;
}

function accountOf(req: Request, res: Response): string | null {
  const acct = accountForInstall(req.get('authorization'));
  if (!acct || req.get('account-id') && req.get('account-id') !== acct) { b2Error(res, 401, 'unauthorized', 'sign in first'); return null; }
  return acct;
}

function jsonBody(req: Request): Record<string, unknown> {
  try { return (typeof req.body === 'string' ? JSON.parse(req.body) : req.body ?? {}) as Record<string, unknown>; } catch { return {}; }
}

r.post('/api2/list_b1_computers', (req: Request, res: Response) => {
  const acct = accountOf(req, res);
  if (!acct) return;
  const day = new Date().toISOString().slice(0, 10).replaceAll('-', '_');
  res.json(live.hostsForAccount(acct).map((h) => {
    const es = restorable(h.hguid);
    return {
      display_name: `${h.nqhost || 'host'}_${day}`, mime_type: 'application/x-bz-computer', volume_id: '', fully_qualified_file_name: '',
      volatile_file_id: '', dot: false, dot_dot: false, size_in_bytes: 0, last_backup_date_milllis: h.lastSync ?? 0, hguid: h.hguid,
      num_files_backed_up: rows(es).length, num_bytes_backed_up: es.reduce((a, e) => a + e.size, 0),
      num_files_selected_for_backup: rows(es).length, num_bytes_selected_for_backup: es.reduce((a, e) => a + e.size, 0),
      num_files_remaining: 0, num_bytes_remaining: 0, host_os: 'mac', license_state: h.license, has_private_encryption: 0,
      oldest_deleted_file_date: 0,
    };
  }));
});

function folderResponse(hguid: string, entries: Entry[], parts: string[]): Record<string, unknown> {
  const names = new Set<string>();
  for (const e of entries) {
    const s = segs(e.path);
    if (s.length > parts.length + 1 && parts.every((p, i) => s[i] === p)) names.add(s[parts.length]!);
  }
  const list = [...names].sort().map((n) => ({ folderId: folderId(hguid, [...parts, n]), folderName: n, isHidden: false }));
  return { clusterNum: '003', displayLimit: list.length, folderList: list, hguid, nextFolderId: list.length === 1 ? list[0]!.folderId : '', overLimit: false };
}

function filesUnder(entries: Entry[], parts: string[], recursive: boolean): Entry[] {
  return entries.filter((e) => {
    const s = segs(e.path);
    return parts.every((p, i) => s[i] === p) && (recursive ? s.length > parts.length : s.length === parts.length + 1);
  });
}

r.post('/api2/user_b1_build_file_tree', (req: Request, res: Response) => {
  const acct = accountOf(req, res);
  if (!acct) return;
  const sel = session(req, res);
  const b = jsonBody(req);
  const hguid = String(b.hguid ?? '');
  const h = live.host(hguid);
  if (!h || h.accountId !== acct) return b2Error(res, 403, 'unauthorized', 'unknown host');
  const entries = restorable(hguid);
  const action = String(b.action ?? '');
  const fid = String(b.folderId ?? '0');

  if (action === 'load_tree') {
    if (b.reload === true) sel.files.clear(); // MODELLED, see the header
    return void res.json(folderResponse(hguid, entries, folderParts(hguid, fid) ?? []));
  }
  if (action === 'folders_and_files') {
    const parts = folderParts(hguid, fid) ?? [];
    const files = rows(filesUnder(entries, parts, false));
    const list = files.map((e) => ({
      canDownload: true, canPreview: false, canShare: false, contentType: '', displayPath: e.path, fid: e.treeId, filename: segs(e.path).at(-1)!,
      isHidden: false, modTimeMs: e.modMs, msg: '', parentId: fid, path: e.path, rawFilename: segs(e.path).at(-1)!, readyToStream: false,
      sizeLong: e.size, sizeMBStr: `${(e.size / 1048576).toFixed(2)}&nbsp;MB`, status: sel.files.has(e.treeId) ? 2 : 0, userModTimeStr: '', userTimeZoneOffsetMs: 0,
    }));
    return void res.json({
      b1FileInfoForDisplayTable: { displayLimit: list.length, displayLimitMsg: '', fileList: list.length > 0 ? list : null, lastFileInfo: null, msg: '', overLimit: false },
      userB1FolderResponse: folderResponse(hguid, entries, parts),
    });
  }
  if (action === 'update_folder' || action === 'update_file') {
    const checked = b.checked === true;
    let targets: Entry[];
    if (action === 'update_folder') {
      const parts = folderParts(hguid, fid);
      if (!parts) return b2Error(res, 400, 'bad_request', 'unknown folderId');
      targets = filesUnder(entries, parts, true);
    } else {
      targets = entries.filter((e) => e.treeId === String(b.fileId ?? ''));
    }
    for (const e of targets) { if (checked) sel.files.add(e.treeId); else sel.files.delete(e.treeId); }
    const chosen = rows(entries.filter((e) => sel.files.has(e.treeId)));
    const bytes = chosen.reduce((a, e) => a + e.size, 0);
    return void res.json({
      checkBoxInfoList: [{ id: action === 'update_folder' ? fid : String(b.fileId), status: checked ? (action === 'update_folder' ? 1 : 2) : 0 }],
      msg: '', selectedBytes: bytes, selectedBytesStr: `${(bytes / 1048576).toFixed(2)}&nbsp;MB`, selectedFiles: chosen.length, selectedFilesStr: String(chosen.length),
    });
  }
  if (action === 'assign_restore_id_and_create_candidate_list') {
    const now = new Date();
    const d = now.toISOString().replaceAll('-', '').replaceAll(':', '');
    const restoreId = `v1_c003_h${hguid}_scr_d${d.slice(0, 8)}_m${d.slice(9, 15)}_t${randomBytes(8).toString('hex')}`;
    lists.set(restoreId, { hguid, entries: entries.filter((e) => sel.files.has(e.treeId)), polls: 0, token: randomBytes(24).toString('hex'), accountId: acct });
    return void res.json({ clusterNum: '003', hguid, hunkInfo: { hunks: {}, size: 0 }, lastModifiedDateTime: now.toISOString(), reason: 'initializingCandidateList', restoreId, status: false });
  }
  if (action === 'user_b1_candidate_list_status') {
    const p = lists.get(String(b.restoreId ?? ''));
    if (!p || p.hguid !== hguid) return b2Error(res, 404, 'not_found', 'unknown restoreId');
    // The real server builds the list in the background: the first answer is "still uploading".
    if (++p.polls < 2) return void res.json({ clusterNum: '003', hguid, hunkInfo: { hunks: {}, size: 0 }, reason: 'uploadingHunk', restoreId: b.restoreId, status: false });
    const url = `${publicUrl(req)}/file/b2-restoreCandidateList-003/${hguid}/${String(b.restoreId)}/bzhnk000.dat?Authorization=3_${p.token}_dnld`;
    return void res.json({
      clusterNum: '003', hguid, hunkInfo: { hunks: { '001': { id: '001', sizeBytes: hunk(p).length, url } }, size: 1 },
      reason: 'uploadedHunk', restoreId: b.restoreId, status: true,
    });
  }
  b2Error(res, 400, 'bad_request', `unknown action ${action}`);
});

// ---- the hunk file ----

function zip(entries: Array<[string, Buffer]>): Buffer {
  const local: Buffer[] = [];
  const central: Buffer[] = [];
  let off = 0;
  for (const [name, data] of entries) {
    const packed = deflateRawSync(data);
    const nb = Buffer.from(name);
    const lh = Buffer.alloc(30);
    lh.writeUInt32LE(0x04034b50, 0); lh.writeUInt16LE(20, 4); lh.writeUInt16LE(8, 8); lh.writeUInt16LE(0x21, 12); // 1980-01-01
    lh.writeUInt32LE(crc32(data), 14); lh.writeUInt32LE(packed.length, 18); lh.writeUInt32LE(data.length, 22); lh.writeUInt16LE(nb.length, 26);
    const ch = Buffer.alloc(46);
    ch.writeUInt32LE(0x02014b50, 0); ch.writeUInt16LE(20, 4); ch.writeUInt16LE(20, 6); ch.writeUInt16LE(8, 10); ch.writeUInt16LE(0x21, 14);
    ch.writeUInt32LE(crc32(data), 16); ch.writeUInt32LE(packed.length, 20); ch.writeUInt32LE(data.length, 24); ch.writeUInt16LE(nb.length, 28); ch.writeUInt32LE(off, 42);
    local.push(lh, nb, packed);
    central.push(ch, nb);
    off += 30 + nb.length + packed.length;
  }
  const cd = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(entries.length, 8); end.writeUInt16LE(entries.length, 10); end.writeUInt32LE(cd.length, 12); end.writeUInt32LE(off, 16);
  return Buffer.concat([...local, cd, end]);
}

/** `bzhnk001t_aaaaaa`, `bzhnkZZA`+total, `bzhnk001`+zip length, `bzhnkZZB`, zip, `bzhnksha`+SHA-1 of the zip, `bzhnkend` (CONFIRMED). */
function hunk(p: Pending): Buffer {
  const line = (flags: string, id: string, chunk: string, fguid: string, sha1: string, e: Entry, size: number): string =>
    ['1', '5', flags, id, chunk, fguid, sha1, hex16(e.createMs), hex16(e.modMs), String(size), e.path].join('\t') + '\n';
  const isPart = (e: Entry): boolean => e.chunk.startsWith('k5_');
  let text = '';
  for (const e of p.entries.filter((x) => !isPart(x))) text += line('s--', e.fileId, e.chunk, e.fguid, e.sha1, e, e.size);
  for (const file of rows(p.entries.filter(isPart))) {
    const parts = p.entries.filter((e) => isPart(e) && e.treeId === file.treeId);
    text += line('!--', file.treeId, `k1_n${parts.length.toString(16).padStart(5, '0')}`, '', '', file, file.size);
    for (const e of parts) text += line('c--', e.treeId, e.chunk, e.fguid, e.sha1, e, e.size);
  }
  const z = zip([['candidate_list.txt', Buffer.from(text)]]);
  const total = 16 + 8 + 16 + 8 + 16 + 8 + z.length + 8 + 40 + 8;
  const num = (n: number): string => String(n).padStart(16, '0');
  return Buffer.concat([
    Buffer.from(`bzhnk001t_aaaaaabzhnkZZA${num(total)}bzhnk001${num(z.length)}bzhnkZZB`), z, Buffer.from(`bzhnksha${sha1hex(z)}bzhnkend`),
  ]);
}

r.get('/file/b2-restoreCandidateList-003/:hguid/:restoreId/bzhnk000.dat', (req: Request, res: Response) => {
  const p = lists.get(String(req.params.restoreId));
  if (!p || p.hguid !== req.params.hguid || req.query.Authorization !== `3_${p.token}_dnld`) return b2Error(res, 401, 'unauthorized', 'bad download authorization');
  res.type('application/octet-stream').send(hunk(p));
});

// ---- the vault download and the statistics ----

r.post('/api/download_b1_files_from_vault', (req: Request, res: Response) => {
  const acct = accountOf(req, res);
  if (!acct) return;
  const b = jsonBody(req);
  const hguid = String(b.hguid ?? '');
  const h = live.host(hguid);
  if (!h || h.accountId !== acct || b.accountId !== acct) return b2Error(res, 403, 'unauthorized', 'unknown host');
  const want = (Array.isArray(b.listOfFileIdsToRestore) ? b.listOfFileIdsToRestore : []) as Array<{ fguid?: string; sha1?: string }>;
  const have = restorable(hguid);
  const files = want.map((w) => ({ w, e: have.find((e) => e.fguid === w.fguid && e.sha1 === w.sha1) }));
  const rj = { listOfFileIdsToRestore: files.map(({ w, e }) => ({ aesIv: null, aesKey: null, code: e ? 'ok' : 'not_found', fguid: w.fguid, reason: e ? 'ok' : 'not_found', result: e !== undefined })) };
  const parts: Array<[string, Buffer]> = [];
  for (const { w, e } of files) if (e) parts.push([`${w.fguid}.dat`, e.data]);
  parts.push(['response.json', Buffer.from(JSON.stringify(rj))]);
  res.type('application/zip').send(zip(parts));
});

export const restoreStats: unknown[] = [];
r.post('/api2/upload_restore_stats', (req: Request, res: Response) => {
  if (!accountForInstall(req.get('authorization'))) return b2Error(res, 401, 'unauthorized', 'sign in first');
  restoreStats.push(jsonBody(req));
  res.json({ successful: true });
});

/** Test aid (BZ_DEBUG): the statistics the app-style clients reported. */
export const debugRestoreStats = (): unknown[] => restoreStats;

export default r;
