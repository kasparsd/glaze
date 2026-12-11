// catalog.ts — what the official client sends after a backup pass, as the live surface takes it
// (docs/protocol/spec.md section 9; capture-checked against the official 10.0.4.1081 client):
//
//   POST /api/upload_bzcomb                multipart, token in the form: a day's combined bz_done log
//   POST /api/upload_backup_state_extras   multipart: the zip "Inherit Backup State" is built from
//   POST /api/host_testimony               multipart: progress and volumes, SHA-1 trailed
//   POST /api/filecheck                    multipart: the numbers of every sent comb, to compare
//   POST /api/bz_comb_inventory            JSON, token in Authorization: what the server holds
//
// Requests are validated field by field (names, order, constants, framing, SHA-1s, and with the
// host's key the contents). What the real service refuses beyond that is not observable: the
// refusals here are MODELLED and say so in `reason`. Older Glaze forms (token in Authorization,
// opaque comb) fall through to the surfaces that still serve them.

import { Router } from 'express';
import type { NextFunction, Request, Response } from 'express';
import * as live from '../lib/livestore.ts';
import {
  attrs, bzsanityOf, checkComb, checkExtras, fieldOrderProblem, multipart, parseFilecheck,
  sha1hex, testimonyProblem, volumesProblem, allAttrs, EXTRAS_ENTRIES,
} from '../lib/catalogwire.ts';

const r: Router = Router();

const esc = (v: string): string => v.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');
function response(res: Response, status: number, attrsOut: Record<string, string>): void {
  const a = Object.entries(attrsOut).map(([k, v]) => `${k}="${esc(v)}"`).join(' ');
  res.status(status).type('text/xml').send(`<?xml version="1.0" encoding="UTF-8" ?><content><response ${a}/></content>`);
}

/** What the server has seen of one host, for the checks and for `/debug/catalog`. */
interface HostSeen {
  requests: string[];
  testimonies: number;
  lastTestimony: Record<string, string> | null;
  lastVolumes: Array<Record<string, string>>;
  /** `lastbackup` of the latest sync_host_info that sent one (ms), and the stage it reported. */
  lastBackupMs: number;
  stage: string;
  extrasAt: number | null;
  extrasNames: string[];
  extrasZip: Buffer | null;
  extrasCount: number;
  filechecks: Array<{ clean: boolean; verifies: number; at: number }>;
}
const seen = new Map<string, HostSeen>();
function of(hguid: string): HostSeen {
  let s = seen.get(hguid);
  if (!s) {
    s = { requests: [], testimonies: 0, lastTestimony: null, lastVolumes: [], lastBackupMs: 0, stage: '', extrasAt: null, extrasNames: [], extrasZip: null, extrasCount: 0, filechecks: [] };
    seen.set(hguid, s);
  }
  return s;
}

/** Called by the sync route with the progress the client reports. */
export function noteSync(hguid: string, fields: Record<string, string>): void {
  const s = of(hguid);
  s.requests.push('sync_host_info');
  if (fields.lastbackup !== undefined) s.lastBackupMs = Number(fields.lastbackup) || 0;
  if (fields.backup_stage) s.stage = fields.backup_stage;
}

const combName = (day: string, hguid: string): string => `bz_comb_${day}_${hguid}.bzcf`;

function formPart(req: Request): { parts: ReturnType<typeof multipart> & object; token: live.WriteToken; f: (n: string) => string } | { fail: (res: Response) => void } | 'legacy' {
  const ct = req.get('content-type') ?? '';
  if (!ct.startsWith('multipart/form-data') || !Buffer.isBuffer(req.body)) return 'legacy';
  const parts = multipart(req.body, ct);
  if (!parts || !parts.some((p) => p.name === 'bz_auth_token')) return 'legacy';
  const f = (n: string): string => parts.find((p) => p.name === n)?.data.toString('utf8') ?? '';
  const token = live.writeToken(f('bz_auth_token'));
  if (!token) return { fail: (res) => response(res, 401, { result: 'false', reason: 'not_authorized' }) };
  return { parts, token, f };
}

// -- upload_bzcomb --------------------------------------------------------------------------

r.post('/api/upload_bzcomb', (req: Request, res: Response, next: NextFunction) => {
  const p = formPart(req);
  if (p === 'legacy') return next();
  if ('fail' in p) return p.fail(res);
  const bad = (why: string): void => response(res, 400, { result: 'false', reason: 'bad_request', glaze_detail: why });
  const order = fieldOrderProblem(p.parts, ['dstfilename', 'hguid', 'version', 'cluster_num', 'bzsanity', 'bz_auth_token', 'ibs_code'], 'bzdata');
  if (order) return bad(order);
  const hguid = p.f('hguid');
  if (hguid !== p.token.hguid) return bad('hguid does not match the token');
  if (p.f('bzsanity') !== bzsanityOf(hguid)) return bad('bzsanity is not characters 1,3,5,7 of the SHA-1 of the hguid');
  const dst = /^bz_comb_([0-9]{8})_1\.bzcf$/.exec(p.f('dstfilename'));
  if (!dst) return bad('dstfilename must be bz_comb_<YYYYMMDD>_1.bzcf');
  const file = p.parts.find((x) => x.name === 'bzdata')!;
  if (file.filename !== 'bzdataz.zip') return bad('bzdata must be sent as bzdataz.zip');
  const host = live.host(hguid);
  const checked = checkComb(file.data, host?.privateKey ?? null);
  if (typeof checked === 'string') return bad(checked);
  if (checked.comb.hguid !== hguid || checked.comb.day !== dst[1]) return bad('the comb names a different host or day than the request');
  // A comb never shrinks: the real service's `bzcomb_shrunk` check (MODELLED as a refusal here).
  const name = combName(dst[1]!, hguid);
  const before = live.getBlob(hguid, `bzcomb/${name}`);
  if (before && file.data.length < before.bytes.length) {
    return response(res, 400, { result: 'false', reason: 'bzcomb_shrunk', glaze_detail: `comb is ${file.data.length} bytes, the stored one ${before.bytes.length}` });
  }
  live.putBlob(hguid, `bzcomb/${name}`, file.data);
  of(hguid).requests.push('upload_bzcomb');
  response(res, 200, { result: 'true', reason: '' });
});

// -- upload_backup_state_extras -------------------------------------------------------------

r.post('/api/upload_backup_state_extras', (req: Request, res: Response, next: NextFunction) => {
  const p = formPart(req);
  if (p === 'legacy') return next();
  if ('fail' in p) return p.fail(res);
  const bad = (why: string): void => response(res, 400, { result: 'false', reason: 'bad_request', glaze_detail: why });
  const order = fieldOrderProblem(p.parts, ['cluster_num', 'hguid', 'version', 'bzchk', 'bz_auth_token'], 'bzdata');
  if (order) return bad(order);
  const hguid = p.f('hguid');
  if (hguid !== p.token.hguid) return bad('hguid does not match the token');
  if (p.f('bzchk') !== '123456789') return bad('bzchk must be 123456789');
  const host = live.host(hguid);
  const c = checkExtras(p.parts.find((x) => x.name === 'bzdata')!.data, hguid, host?.privateKey ?? null);
  if (typeof c === 'string') return bad(c);
  const s = of(hguid);
  s.extrasAt = Date.now();
  s.extrasCount++;
  s.extrasNames = c.names;
  s.extrasZip = c.zip;
  if (c.zip) live.putBlob(hguid, 'state/bzbackup_state_extras.zip', c.zip);
  s.requests.push('upload_backup_state_extras');
  response(res, 200, { result: 'true', reason: 'none' });
});

// -- host_testimony -------------------------------------------------------------------------

r.post('/api/host_testimony', (req: Request, res: Response, next: NextFunction) => {
  const p = formPart(req);
  if (p === 'legacy') return next();
  if ('fail' in p) return p.fail(res);
  const bad = (why: string): void => response(res, 400, { result: 'false', reason: 'bad_request', glaze_detail: why });
  const order = fieldOrderProblem(p.parts, ['hguid', 'version', 'cluster_num', 'bzchk', 'bz_auth_token', 'ibs_code', 'bzpost_data_numbytes'], 'bzpostinfo');
  if (order) return bad(order);
  const hguid = p.f('hguid');
  if (hguid !== p.token.hguid) return bad('hguid does not match the token');
  if (p.f('bzchk') !== '0123456789') return bad('bzchk must be 0123456789');
  const file = p.parts.find((x) => x.name === 'bzpostinfo')!;
  if (p.f('bzpost_data_numbytes') !== String(file.data.length)) return bad('bzpost_data_numbytes is not the length of bzpostinfo');
  const body = file.data.toString('utf8');
  const why = testimonyProblem(body);
  if (why) return bad(why);
  const vp = volumesProblem(body);
  if (vp) return bad(vp);
  const t = attrs(body, 'host_testimony');
  if (t.hguid !== hguid) return bad('the testimony names another host');
  const s = of(hguid);
  s.testimonies++;
  s.lastTestimony = t;
  s.lastVolumes = allAttrs(body, 'bzvolume').map((v, i) => ({ ...v, ...Object.fromEntries(Object.entries(allAttrs(body, 'mountpoint')[i] ?? {}).map(([k, x]) => [`mp_${k}`, x])) }));
  s.requests.push('host_testimony');
  const a = { result: 'true', reason: 'none', emailaddr: 'none', bzlogin: 'none', bzuserid: 'none', ibs_err: 'none', ibs_hint: 'none', bzlicense: 'none', bzserver_time: String(Date.now()), cluster_num: 'none', bzlicense_status: 'none' };
  response(res, 200, a);
});

// -- filecheck ------------------------------------------------------------------------------

r.post('/api/filecheck', (req: Request, res: Response, next: NextFunction) => {
  const p = formPart(req);
  if (p === 'legacy') return next();
  if ('fail' in p) return p.fail(res);
  const bad = (why: string): void => response(res, 400, { result: 'false', reason: 'bad_request', glaze_detail: why });
  const order = fieldOrderProblem(p.parts, ['version', 'bzchk', 'hguid', 'bz_auth_token', 'ibs_code'], 'bzdata');
  if (order) return bad(order);
  const hguid = p.f('hguid');
  if (hguid !== p.token.hguid) return bad('hguid does not match the token');
  if (p.f('bzchk') !== '1234') return bad('bzchk must be 1234');
  const q = parseFilecheck(p.parts.find((x) => x.name === 'bzdata')!.data.toString('utf8'));
  if (typeof q === 'string') return bad(q);
  if (q.hguid !== hguid) return bad('the check names another host');
  // Compare each verify with the comb held for that day (what `bzcomb_shrunk`/`remove_from_all_bzdone` guard).
  let clean = true;
  const problems: string[] = [];
  const host = live.host(hguid);
  for (const v of q.verifies) {
    const stored = live.getBlob(hguid, `bzcomb/${combName(v.day, hguid)}`);
    if (!stored) { clean = false; problems.push(`${v.day}: no comb held`); continue; }
    const c = checkComb(stored.bytes, host?.privateKey ?? null);
    if (typeof c === 'string') { clean = false; problems.push(`${v.day}: ${c}`); continue; }
    const diff = [
      ['crcbzff', v.crcbzff === c.crc], ['sha1_bzff', v.sha1_bzff === c.chunkSha1], ['numbytesbzcf', v.numbytesbzcf === stored.bytes.length],
      ['sha1_bzcf', v.sha1_bzcf === c.comb.sha1], ['numbytes_bzindex', v.numbytes_bzindex === c.comb.zip.length], ['sha1_bzindex', v.sha1_bzindex === c.indexSha1],
    ].filter(([, ok]) => !ok).map(([n]) => String(n));
    if (c.bzDone && v.numbytesorig !== c.bzDone.length) diff.push('numbytesorig');
    if (diff.length) { clean = false; problems.push(`${v.day}: ${diff.join(',')}`); }
  }
  const s = of(hguid);
  s.filechecks.push({ clean, verifies: q.verifies.length, at: Date.now() });
  s.requests.push('filecheck');
  const extra = problems.length ? ` glaze_detail="${esc(problems.join('; '))}"` : '';
  res.type('text/xml').send(
    `<?xml version="1.0" encoding="UTF-8" ?><filecheckresponse><metainfo bypass="false" hguid="${hguid}" file_check_is_clean="${clean}" safety_frozen="not_frozen"${extra} /></filecheckresponse>`,
  );
});

// -- bz_comb_inventory ----------------------------------------------------------------------

r.post('/api/bz_comb_inventory', (req: Request, res: Response, next: NextFunction) => {
  let b: { accountId?: string; hguid?: string };
  try { b = (typeof req.body === 'string' ? JSON.parse(req.body) : req.body ?? {}) as typeof b; }
  catch { return void res.status(400).json({ code: 'bad_request', message: 'body must be JSON', status: 400 }); }
  const t = live.writeToken(req.get('authorization'));
  if (!t) { req.body = b; return next(); } // the older stand-in surface answers
  if (!b.accountId) return void res.status(500).json({ code: 'internal_error', message: 'accountId is empty', status: 500 });
  if (b.hguid !== t.hguid || b.accountId !== t.accountId) return void res.status(403).json({ code: 'unauthorized', message: 'accountId or hguid does not match the token', status: 403 });
  const files = live.listBlobs(t.hguid)
    .filter((x) => x.name.startsWith('bzcomb/bz_comb_'))
    .map((x) => {
      const got = live.getBlob(t.hguid, x.name);
      const day = /bz_comb_([0-9]{8})_/.exec(x.name)![1]!;
      return { filename: combName(day, t.hguid), lastModified: x.updatedAt, sha1: sha1hex(got?.bytes ?? Buffer.alloc(0)), sizeInBytes: x.size };
    });
  of(t.hguid).requests.push('bz_comb_inventory');
  res.json({ asOf: Date.now(), bzcombFiles: files, hguid: t.hguid });
});

// -- debug ----------------------------------------------------------------------------------

/** Test aid (BZ_DEBUG): what the server holds and has seen of a host, and what a restore or an inherit would be built from. */
export function debugView(hguid: string): unknown {
  const s = of(hguid);
  const host = live.host(hguid);
  const combs = live.listBlobs(hguid).filter((x) => x.name.startsWith('bzcomb/bz_comb_')).map((x) => {
    const got = live.getBlob(hguid, x.name)!;
    const c = checkComb(got.bytes, host?.privateKey ?? null);
    const day = /bz_comb_([0-9]{8})_/.exec(x.name)![1]!;
    return {
      day, size: x.size, sha1: sha1hex(got.bytes), valid: typeof c !== 'string', problem: typeof c === 'string' ? c : null,
      bzDoneSha1: typeof c !== 'string' && c.bzDone ? sha1hex(c.bzDone) : null,
      bzDoneBytes: typeof c !== 'string' && c.bzDone ? c.bzDone.length : null,
      bzDone: typeof c !== 'string' && c.bzDone ? c.bzDone.toString('base64') : null,
    };
  });
  const zipOk = s.extrasZip !== null;
  return {
    requests: s.requests, combs, testimonies: s.testimonies, lastTestimony: s.lastTestimony, lastVolumes: s.lastVolumes, lastBackupMs: s.lastBackupMs, stage: s.stage,
    extras: { count: s.extrasCount, at: s.extrasAt, names: s.extrasNames, expected: EXTRAS_ENTRIES, opened: zipOk },
    filechecks: s.filechecks,
    // What the real service builds the inherit download from (CONFIRMED structure): the extras
    // as uploaded and each day's bz_done taken out of its comb.
    inheritable: s.extrasCount > 0 && combs.length > 0 && combs.every((c) => c.valid),
  };
}
export default r;
