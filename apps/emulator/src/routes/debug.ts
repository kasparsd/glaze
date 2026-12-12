// debug.ts — BZ_DEBUG=1 only: what the end-to-end scenarios use to set a server up and to look at
// what a client sent. Never mounted unless BZ_DEBUG=1 (see server.ts).
//
//   POST /debug/seed       load a seed: hosts (with their files as official-form chunks, license, ibs_code)
//   POST /debug/faults     script faults: an HTTP status for the next N requests to a path (optionally one pod);
//                          `distinctTargets: true` gives every issued upload target its own pod and cvt (see below)
//   POST /debug/reset      forget faults and the request journal
//   GET  /debug/requests   the journal: every request with headers, body outline and the status sent
//   /pod/<n>/...           the same server as upload pod n (rewritten to /...), so a client can be given
//                          several upload targets and a fault can hit only the first ones
//
// Faults are MODELLED answers (the real error bodies are not captured except where a route says so).

import { appendFileSync } from 'node:fs';
import { Router } from 'express';
import type { NextFunction, Request, Response } from 'express';
import { createHash, createPublicKey, generateKeyPairSync, createPrivateKey } from 'node:crypto';
import { buildNativeBzffChunk } from '@glaze/protocol-ts/src/bzmany2.ts';
import * as live from '../lib/livestore.ts';
import { accountForInstall } from '../auth/sessions.ts';
import * as authStore from '../auth/store.ts';
import { publicUrl } from '../lib/http.ts';

/** Requests being handled now, and the most at once since the last reset. */
let inflight = 0;
let peakInflight = 0;
/**
 * `mode` makes a transport fault instead of an HTTP answer (MODELLED; what a real network does is not captured):
 *  - `drop`: the connection is closed before anything is read from it (the request never gets an answer)
 *  - `dropAfter`: the request is handled in full (the batch is stored, the catalog written), then the connection is closed
 *    without the answer: the client cannot tell whether the server has it
 *  - `truncate`: the answer's headers promise the whole body, half of it is sent, the connection is closed
 *  - `delay`: the answer comes `delayMs` late (a slow server; a delay past the client's timeout is a timeout)
 */
interface Fault { path: string; pod?: number; status: number; times: number; skip: number; reason?: string; body?: string; type?: string; mode?: 'drop' | 'dropAfter' | 'truncate' | 'delay'; delayMs?: number }
let faults: Fault[] = [];
let podCount = 1;
/**
 * `distinctTargets: true`: every target `get_b1_upload_urls` hands out is its own pod
 * (`/pod/<serial>`, serials never reused) with its own cvt (MODELLED; production's four targets
 * are on different vaults). A batch must then name the cvt of the target it goes to, in the batch
 * fguid and in every chunk's own record (MODELLED: a chunk sealed for another target is refused
 * with `interrupted`). Faults by `pod` then hit one target: production refuses with HTTP 500
 * `interrupted` (CONFIRMED), why is UNKNOWN, so a fault is "this target answers 500 for the next
 * n requests", not a use count.
 */
let distinctTargets = false;
let targetSerial = 0;
const podCvts = new Map<number, string>();
interface Entry {
  seq: number; at: number; method: string; path: string; pod: number | null; status: number | null; fault: boolean;
  /** Milliseconds from arrival to the end of the response, and requests being handled when this one arrived (itself included). */
  ms: number | null; inflight: number;
  headers: { names: string[]; contentType: string; userAgent: string; authorization: 'none' | 'present'; accountId: boolean };
  query: string[];
  body: { kind: 'empty' | 'json' | 'text' | 'multipart' | 'binary'; len: number; json?: unknown; text?: string; parts?: Array<{ name: string; filename: string | null; contentType: string | null; size: number; value?: string }> };
}
const journal: Entry[] = [];
/** Every request, one JSON line each, kept across `/debug/reset` (the runner turns it into shape snapshots). */
const journalFile = process.env.BZ_DEBUG_JOURNAL_FILE;
const MAX_JOURNAL = 4000;
let seq = 0;

/** `/pod/<n>/rest` → `/rest`, remembering n. Runs before the body parsers. */
export function podRewrite(req: Request, _res: Response, next: NextFunction): void {
  const m = /^\/pod\/(\d+)(\/.*)$/.exec(req.url);
  if (m) { (req as Request & { pod?: number }).pod = Number(m[1]); req.url = m[2]!; }
  next();
}

/** The upload targets `get_b1_upload_urls` hands out: this server N times, as pods 0..N-1 when more than one. */
export function uploadTargets(cvt: string, base: string): Array<{ cvt: string; url: string }> {
  if (distinctTargets) {
    return Array.from({ length: Math.max(podCount, 1) }, () => {
      const serial = targetSerial++;
      const own = cvt.replace(/_v(\d{7})_/, (_m, v: string) => `_v${String(Number(v) + serial + 1).padStart(7, '0')}_`);
      podCvts.set(serial, own);
      return { cvt: own, url: `${base}/pod/${serial}` };
    });
  }
  if (podCount <= 1) return [{ cvt, url: base }];
  return Array.from({ length: podCount }, (_, i) => ({ cvt, url: `${base}/pod/${i}` }));
}

/** The cvt this request's upload target was issued with, in `distinctTargets` mode. */
export function podCvt(req: Request): string | undefined {
  const pod = (req as Request & { pod?: number }).pod;
  return distinctTargets && pod !== undefined ? podCvts.get(pod) : undefined;
}

function outlineParts(body: Buffer, ct: string): NonNullable<Entry['body']['parts']> {
  const m = /boundary=(?:"([^"]+)"|([^;]+))/i.exec(ct);
  const boundary = m?.[1] ?? m?.[2];
  if (!boundary) return [];
  const delim = Buffer.from(`--${boundary}`, 'latin1');
  const out: NonNullable<Entry['body']['parts']> = [];
  let at = body.indexOf(delim);
  while (at >= 0) {
    const next = body.indexOf(delim, at + delim.length);
    if (next < 0) break;
    const raw = body.subarray(at + delim.length + 2, next - 2);
    const sep = raw.indexOf('\r\n\r\n');
    if (sep >= 0) {
      const head = raw.subarray(0, sep).toString('latin1');
      out.push({
        name: /name="([^"]*)"/.exec(head)?.[1] ?? '', filename: /filename="([^"]*)"/.exec(head)?.[1] ?? null,
        contentType: /content-type:\s*([^\r\n]+)/i.exec(head)?.[1] ?? null, size: raw.length - sep - 4,
        ...(raw.length - sep - 4 <= 200 && !/filename=/.test(head) && /^[\x20-\x7e]*$/.test(raw.subarray(sep + 4).toString('latin1')) ? { value: raw.subarray(sep + 4).toString('latin1') } : {}),
      });
    }
    at = next;
  }
  return out;
}

function record(req: Request, res: Response, next: NextFunction): void {
  const ct = req.get('content-type') ?? '';
  const b = req.body as unknown;
  const body: Entry['body'] = { kind: 'empty', len: 0 };
  if (Buffer.isBuffer(b) && b.length > 0) {
    body.len = b.length;
    if (ct.startsWith('multipart/form-data')) { body.kind = 'multipart'; body.parts = outlineParts(b, ct); } else body.kind = 'binary';
  } else if (typeof b === 'string' && b.length > 0) {
    body.len = b.length; body.kind = 'text';
    try { body.json = JSON.parse(b); body.kind = 'json'; } catch { if (b.length <= 65536) body.text = b; }
  } else if (b && typeof b === 'object' && Object.keys(b).length > 0) {
    body.kind = 'json'; body.json = b; body.len = JSON.stringify(b).length;
  }
  const e: Entry = {
    seq: ++seq, at: Date.now(), method: req.method, path: req.path, pod: (req as Request & { pod?: number }).pod ?? null, status: null, fault: false,
    ms: null, inflight: 0,
    headers: {
      names: Object.keys(req.headers), contentType: ct, userAgent: req.get('user-agent') ?? '',
      authorization: req.get('authorization') ? 'present' : 'none', accountId: !!req.get('account-id'),
    },
    query: Object.keys(req.query), body,
  };
  journal.push(e);
  if (journal.length > MAX_JOURNAL) journal.shift();
  e.inflight = ++inflight;
  peakInflight = Math.max(peakInflight, inflight);
  let counted = true;
  res.on('close', () => { if (counted) { counted = false; inflight--; } });
  res.on('finish', () => {
    e.status = res.statusCode;
    e.ms = Date.now() - e.at;
    if (journalFile) appendFileSync(journalFile, JSON.stringify(e) + '\n');
  });
  (res as Response & { journalEntry?: Entry }).journalEntry = e;
  next();
}

/**
 * A `delay` fault holds the request, then lets it meet the next fault that matches (a slow target that
 * also refuses), so delays and refusals combine; every other mode answers or breaks the connection.
 */
function inject(req: Request, res: Response, next: NextFunction): void {
  const pod = (req as Request & { pod?: number }).pod ?? null;
  const hit = (x: Fault): boolean => x.path === req.path && (x.pod === undefined || x.pod === pod) && x.times > 0;
  const slow = faults.find((x) => x.mode === 'delay' && hit(x));
  if (slow) {
    if (slow.skip > 0) slow.skip--; else {
      slow.times--;
      const e = (res as Response & { journalEntry?: Entry }).journalEntry;
      if (e) e.fault = true;
      setTimeout(() => fault(req, res, next, pod), slow.delayMs ?? 1000);
      return;
    }
  }
  fault(req, res, next, pod);
}

function fault(req: Request, res: Response, next: NextFunction, pod: number | null): void {
  const f = faults.find((x) => x.mode !== 'delay' && x.path === req.path && (x.pod === undefined || x.pod === pod) && x.times > 0);
  if (!f) return next();
  if (f.skip > 0) { f.skip--; return next(); }
  f.times--;
  const e = (res as Response & { journalEntry?: Entry }).journalEntry;
  if (e) e.fault = true;
  if (f.mode === 'drop') { req.socket.destroy(); return; }
  if (f.mode === 'dropAfter') {
    res.end = ((): Response => { req.socket.destroy(); return res; }) as typeof res.end;
    return next();
  }
  if (f.mode === 'truncate') {
    const end = res.end.bind(res) as (chunk?: unknown) => Response;
    res.end = ((chunk?: unknown): Response => {
      if (chunk === undefined || chunk === null || typeof chunk === 'function') { req.socket.destroy(); return res; }
      const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(String(chunk));
      if (!res.headersSent) res.setHeader('content-length', String(buf.length));
      res.write(buf.subarray(0, Math.max(1, Math.floor(buf.length / 2))), () => req.socket.destroy());
      void end;
      return res;
    }) as typeof res.end;
    return next();
  }
  if (f.type === 'xml') {
    res.status(f.status).type('text/xml').send(f.body ?? `<?xml version="1.0" encoding="UTF-8" ?><content><response result="false" reason="${f.reason ?? 'internal_error'}"/></content>`);
  } else {
    res.status(f.status).json({ status: f.status, code: f.reason ?? 'fault', message: 'injected by /debug/faults' });
  }
}

const r: Router = Router();
export const debugMiddleware: Router = Router();
debugMiddleware.use(record, inject);

r.get('/debug/requests', (_req: Request, res: Response) => res.json(journal));
/** The most requests handled at once since the last reset (a slow `delays` entry makes them overlap). */
r.get('/debug/accepted-fguids', (_req: Request, res: Response) => res.json(live.acceptedFguidList()));
r.get('/debug/concurrency', (_req: Request, res: Response) => res.json({ inflight, peak: peakInflight }));
r.post('/debug/reset', (_req: Request, res: Response) => {
  faults = []; inflight = 0; peakInflight = 0; podCount = 1; distinctTargets = false; targetSerial = 0; podCvts.clear(); journal.length = 0; live.forgetAcceptedFguids(); res.json({ ok: true });
});

/** Every write token expires at once: what a client finds after its machine slept past its session. */
r.post('/debug/expire-tokens', (_req: Request, res: Response) => res.json({ expired: live.expireWriteTokens() }));

/**
 * `{faults: [{path, status, times, skip?, pod?, reason?, type?: 'xml'|'json', body?}], delays?: [{path, pod?, ms}], uploadTargets?: n, distinctTargets?: bool}`.
 * `delays` is shorthand for a `mode: 'delay'` fault that never runs out: a slow target.
 * The next `times` requests to `path` (after `skip` good ones) get `status`. `type` defaults to xml for
 * `/api/` paths (the pods and control plane answer XML) and json otherwise.
 */
r.post('/debug/faults', (req: Request, res: Response) => {
  const b = (req.body ?? {}) as { faults?: Array<Partial<Fault>>; delays?: Array<{ path: string; pod?: number; ms: number }>; uploadTargets?: number; distinctTargets?: boolean; replace?: boolean };
  if (b.replace !== false) faults = [];
  // Sugar for a standing `delay` fault (one mechanism): every request to `path` (on one `pod`) waits `ms`.
  for (const d of b.delays ?? []) if (d.path && Number.isFinite(d.ms)) faults.push({ path: d.path, pod: d.pod, status: 0, mode: 'delay', delayMs: d.ms, times: 1e9, skip: 0 });
  for (const f of b.faults ?? []) {
    if (typeof f.path !== 'string' || (typeof f.status !== 'number' && !f.mode)) return void res.status(400).json({ error: 'path and status (or mode) are required' });
    faults.push({ path: f.path, pod: f.pod, status: f.status ?? 0, mode: f.mode, delayMs: f.delayMs, times: f.times ?? 1, skip: f.skip ?? 0, reason: f.reason, body: f.body, type: f.type ?? (f.path.startsWith('/api/') ? 'xml' : 'json') });
  }
  if (typeof b.uploadTargets === 'number') podCount = Math.max(1, Math.min(8, b.uploadTargets));
  if (typeof b.distinctTargets === 'boolean') { distinctTargets = b.distinctTargets; podCvts.clear(); }
  res.json({ faults: faults.length, uploadTargets: podCount, distinctTargets });
});

// ---- seeds ----

/** `partSize`: store the file as a large file's parts of that many bytes (MODELLED shape, see `partChunks`). */
interface SeedFile { path: string; content: string; mtimeMs?: number; partSize?: number }
interface SeedHost {
  hguid?: string; name?: string; license?: string; lastSyncMs?: number; ibsCode?: string; files?: SeedFile[];
}

const seededIbs = new Map<string, string>();
/** The `ibs_code` a seeded host expects in `sync_host_info`, if the seed set one. */
export const expectedIbs = (hguid: string): string | undefined => seededIbs.get(hguid);

function chunkFor(h: live.LiveHost, fileId: number, f: SeedFile, stamp: string): { fileId: string; stamp: string; bytes: Buffer; sha1: string } {
  const data = Buffer.from(f.content, 'base64');
  const mod = f.mtimeMs ?? Date.now();
  const hex16 = (n: number): string => Math.trunc(n).toString(16).padStart(16, '0');
  const fid = hex16(fileId);
  const fguid = `4_h${h.hguid}_f${fid}_d${stamp.slice(0, 8)}_m${stamp.slice(8)}_c003_v0312050_t0050`;
  const text = Buffer.from(['5', '+', 'm--', stamp, fguid, 'u00', fid, 'k0_n00000', createHash('sha1').update(data).digest('hex'), hex16(mod), hex16(mod), '-', String(data.length), f.path].join('\t'));
  const inner = Buffer.concat([Buffer.from(`${(text.length + 1).toString(16).padStart(8, '0')}_`), text, Buffer.from([0]), data]);
  const key = createPublicKey(createPrivateKey(h.privateKey));
  const { chunk } = buildNativeBzffChunk({ typeDigit: 1, hguid: h.hguid, fileId: BigInt(fileId), timestamp: stamp, flags: '000000-------_n___' }, inner, key);
  return { fileId: fid, stamp, bytes: chunk, sha1: createHash('sha1').update(chunk).digest('hex') };
}

/**
 * A large file as the official client uploads it (spec section 4): one chunk per part, each with its
 * own fileId, header and fguid; the `bz_done`-style line inside carries the PATH's fileId (`pathId`),
 * `k5_n<part, 5 hex>`, the part's SHA-1 and size, flags `---`. MODELLED: which of these a Restore App
 * candidate list shows for a large file is not captured; production listed one candidate per part
 * under the same path (2026-12-12), and this seed does the same.
 */
function partChunks(h: live.LiveHost, pathId: number, f: SeedFile, stamp: string): Array<{ fileId: string; stamp: string; bytes: Buffer; sha1: string }> {
  const data = Buffer.from(f.content, 'base64');
  const size = f.partSize!;
  const mod = f.mtimeMs ?? Date.now();
  const hex16 = (n: number): string => Math.trunc(n).toString(16).padStart(16, '0');
  const key = createPublicKey(createPrivateKey(h.privateKey));
  const out: Array<{ fileId: string; stamp: string; bytes: Buffer; sha1: string }> = [];
  for (let i = 0, off = 0; off < data.length; i++, off += size) {
    const part = data.subarray(off, Math.min(off + size, data.length));
    const ownId = 0x100000 + pathId * 0x1000 + i;
    const fguid = `4_h${h.hguid}_f${hex16(ownId)}_d${stamp.slice(0, 8)}_m${stamp.slice(8)}_c003_v0312050_t0050`;
    const text = Buffer.from(['5', '+', '---', stamp, fguid, 'u--', hex16(pathId), `k5_n${i.toString(16).padStart(5, '0')}`, createHash('sha1').update(part).digest('hex'), hex16(mod), hex16(mod), `cf${hex16(ownId)}`, String(part.length), f.path].join('\t'));
    const inner = Buffer.concat([Buffer.from(`${(text.length + 1).toString(16).padStart(8, '0')}_`), text, Buffer.from([0]), part]);
    const { chunk } = buildNativeBzffChunk({ typeDigit: 1, hguid: h.hguid, fileId: BigInt(ownId), timestamp: stamp, flags: '000000-------_n___' }, inner, key);
    out.push({ fileId: hex16(ownId), stamp, bytes: chunk, sha1: createHash('sha1').update(chunk).digest('hex') });
  }
  return out;
}

/**
 * `{hosts: [{hguid?, name?, license?, lastSyncMs?, ibsCode?, files?: [{path, content (base64), mtimeMs?}]}]}`:
 * registers each host on the signed-in owner account with a fresh RSA key and stores its files as
 * official-form chunks sealed to that key (the layout `restoreapp.ts` and the client's restore read).
 * Needs a signed-in session (`Authorization: <authToken>`), as registration does. Returns each host's
 * key so a scenario can build a matching local install.
 */
r.post('/debug/seed', (req: Request, res: Response) => {
  const account = accountForInstall(req.get('authorization'));
  if (!account) return void res.status(401).json({ error: 'sign in first; pass the session authToken in Authorization' });
  const b = (req.body ?? {}) as { hosts?: SeedHost[] };
  const out: Array<{ hguid: string; privateKeyPem: string; publicKeyPem: string; chunks: number }> = [];
  for (const sh of b.hosts ?? []) {
    const hguid = sh.hguid ?? Array.from({ length: 24 }, () => '0123456789abcdef'[Math.floor(Math.random() * 16)]).join('');
    const { privateKey } = generateKeyPairSync('rsa', { modulusLength: 2048 });
    const pem = privateKey.export({ format: 'pem', type: 'pkcs1' }).toString();
    const host = live.registerHost({ hguid, accountId: account, nqhost: sh.name ?? 'seeded-host', privateKey: pem, version: '10.0.4.1081' });
    if (sh.license) live.setLicense(hguid, sh.license);
    if (sh.lastSyncMs !== undefined) live.touchHost(hguid, sh.lastSyncMs);
    if (sh.ibsCode) seededIbs.set(hguid, sh.ibsCode);
    const stamp = new Date(Date.now() - 3600_000).toISOString().replace(/[-:T]/g, '').slice(0, 14);
    const chunks = (sh.files ?? []).flatMap((f, i) => (f.partSize ? partChunks(host, i + 1, f, stamp) : [chunkFor(host, i + 1, f, stamp)]));
    if (chunks.length > 0) live.storeChunks(hguid, `seed-${hguid}`, chunks);
    out.push({ hguid, privateKeyPem: pem, publicKeyPem: createPublicKey(privateKey).export({ type: 'spki', format: 'pem' }).toString(), chunks: chunks.length });
  }
  res.json({ accountId: account, hosts: out });
});

void authStore; void publicUrl;
export default r;
