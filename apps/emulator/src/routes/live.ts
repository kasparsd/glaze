// live.ts — the LIVE protocol surface: the exact flow the real client (and our Rust/Swift
// clients) speak, as captured and verified against production (docs/protocol/spec.md):
//
//   POST /b2api/v1/b2_create_session          JSON   → session token + first challenge
//   POST /b2api/v1/b2_present_credentials     JSON   → next challenge … → accountProfile
//   POST /api2/at_install_time_add_host       JSON (sent as x-www-form-urlencoded, sic)
//   POST /api/sync_host_info                  multipart → <content><response bz_auth_token …/>
//   POST /api2/get_b1_upload_urls             JSON   → uploadTargets [{cvt,url}]
//   POST /api/upload_batch_of_files           raw bz_many_files_2, validated like the real pod
//   POST /api/upload_to_vault                multipart: one part of a large file (bare bzff chunk)
//   POST /api/upload_bzcomb                   the official form is validated in catalog.ts; this older Glaze form (token in Authorization) is stored opaque (MODELLED)
//   POST /glaze/v1/get_chunk                  glaze extension (not Backblaze): raw chunk bytes (TRANSITIONAL)
//
// Uploads are decoded with the canonical codec (packages/protocol-ts), never a stand-in.
//
// Sign-in (create_session / present_credentials) lives in src/auth; modes and rules are in
// docs/approach/self-hosting-auth.md.

import { Router } from 'express';
import type { NextFunction, Request, Response } from 'express';
import { createDecipheriv, createHash, createPrivateKey, createPublicKey, privateDecrypt, constants as cryptoConstants } from 'node:crypto';
import { inflateSync } from 'node:zlib';
import {
  decodeBzmany2, decodeBzffChunk, verifyBzffTrailer, hasBzffPayloadTerminator,
} from '@glaze/protocol-ts/src/bzmany2.ts';
import * as live from '../lib/livestore.ts';
import authRouter from '../auth/router.ts';
import { accountForInstall, accountForSync } from '../auth/sessions.ts';
import { b2Error, publicUrl } from '../lib/http.ts';
import { noteSync } from './catalog.ts';
import { uploadTargets, expectedIbs, podCvt } from './debug.ts';

const debugOn = process.env.BZ_DEBUG === '1';

const r: Router = Router();

function xmlAttr(v: string): string {
  return v.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');
}

/** `<content><response …/></content>` — the control-plane/pod response envelope. */
function xmlResponse(res: Response, status: number, attrs: Record<string, string>): void {
  const a = Object.entries(attrs).map(([k, v]) => `${k}="${xmlAttr(v)}"`).join(' ');
  res.status(status).type('text/xml').send(`<?xml version="1.0" encoding="UTF-8" ?><content><response ${a}/></content>`);
}

/** What production answers a batch whose fguid it already accepted (CONFIRMED: HTTP 500, this reason). */
function refuseReusedFguid(res: Response, fguid: string): void {
  xmlResponse(res, 500, { result: 'false', reason: `interrupted, version: 10.0.4.1081, fguid: ${fguid}` });
}

// 1–2. auth
r.use(authRouter);

// ---------------------------------------------------------------------------
// 3. registration
// ---------------------------------------------------------------------------

r.post('/api2/at_install_time_add_host', (req: Request, res: Response) => {
  const sessionAccount = accountForInstall(req.get('authorization'));
  if (!sessionAccount) return b2Error(res, 401, 'unauthorized', 'sign in first');
  let j: Record<string, unknown>;
  try { j = JSON.parse(typeof req.body === 'string' ? req.body : '') as Record<string, unknown>; }
  catch { return b2Error(res, 400, 'bad_request', 'body must be JSON'); }

  const { accountId, hguid, nqhostHex, privateKey, version } = j as Record<string, string | undefined>;
  if (accountId !== sessionAccount) return b2Error(res, 403, 'unauthorized', 'accountId does not match the session');
  if (!hguid || !/^[0-9a-f]{24}$/.test(hguid)) return b2Error(res, 400, 'bad_request', 'hguid must be 24 lowercase hex');
  if (!privateKey?.startsWith('-----BEGIN RSA PRIVATE KEY-----')) return b2Error(res, 400, 'bad_request', 'privateKey must be PKCS#1 PEM');
  if ('groupToken' in j) return b2Error(res, 400, 'bad_request', 'groupToken is not used by personal backup');
  const nqhost = nqhostHex && /^([0-9a-f]{2})+$/.test(nqhostHex) ? Buffer.from(nqhostHex, 'hex').toString('ascii') : '';

  try {
    const h = live.registerHost({ hguid, accountId, nqhost, privateKey, version: version ?? '' });
    res.json({ accountId, hguid, license: { license: h.license, error: null } });
  } catch (e) {
    b2Error(res, 409, 'conflict', (e as Error).message);
  }
});

// ---------------------------------------------------------------------------
// 4. control plane
// ---------------------------------------------------------------------------

/**
 * True when `pem` (SPKI, as the official client sends it) is the public half of the host's
 * escrowed private key. This is what `bzauthenticatemethod=actualkey` proves: the caller holds
 * the key the host registered. MODELLED check; production's own is not observable.
 */
function isHostPublicKey(h: live.LiveHost, pem: Buffer | undefined): boolean {
  if (!pem || pem.length === 0 || pem.length > 4096) return false;
  try {
    const sent = createPublicKey(pem).export({ type: 'spki', format: 'der' });
    const own = live.hostPublicKeyPem(h.privateKey);
    return own !== null && Buffer.from(sent).equals(Buffer.from(createPublicKey(own).export({ type: 'spki', format: 'der' })));
  } catch { return false; }
}

// Official form (CONFIRMED, 10.0.4.1081 capture): no Authorization header; the host public key
// travels as the `bzpostp` file (SPKI PEM). Older Glaze clients sent the account's authToken in
// Authorization and no key; that form is still accepted.
r.post('/api/sync_host_info', (req: Request, res: Response, next: NextFunction) => {
  const ct = req.get('content-type') ?? '';
  if (!ct.startsWith('multipart/form-data')) return next(); // legacy stand-in surface
  const parts = Buffer.isBuffer(req.body) ? multipartParts(req.body, ct) : null;
  if (!parts) return xmlResponse(res, 400, { result: 'false', reason: 'bad_request' });
  const f: Record<string, string> = {};
  for (const p of parts) if (p.name !== 'bzpostp') f[p.name] = p.data.toString('utf8');
  const keyPem = parts.find((p) => p.name === 'bzpostp')?.data;
  const h = f.hguid ? live.host(f.hguid) : null;
  const authz = req.get('authorization');
  if (authz) {
    // Older Glaze form: the session's authToken identifies the account.
    const account = accountForSync(authz);
    if (!account) return xmlResponse(res, 401, { result: 'false', reason: 'not_authorized' });
    if (!h || h.accountId !== account) return xmlResponse(res, 403, { result: 'false', reason: 'unknown_host' });
  } else {
    if (!keyPem) return xmlResponse(res, 400, { result: 'false', reason: 'empty_bzpostp' });
    if (!h) return xmlResponse(res, 403, { result: 'false', reason: 'unknown_host' });
    if (f.bzauthenticatemethod !== 'actualkey') return xmlResponse(res, 400, { result: 'false', reason: 'bad_request' });
    if (!isHostPublicKey(h, keyPem)) return xmlResponse(res, 401, { result: 'false', reason: 'not_authorized' });
  }
  if (f.bzchk !== '1234') return xmlResponse(res, 400, { result: 'false', reason: 'bad_bzchk' });
  // A seeded host (debug) that was taken over expects the inherit code it was given (production: `incorrect_ibs_code`, HTTP 500, CONFIRMED by status; body MODELLED).
  const wantIbs = debugOn ? expectedIbs(h.hguid) : undefined;
  if (wantIbs !== undefined && f.ibs_code !== wantIbs) return xmlResponse(res, 500, { result: 'false', reason: 'none', ibs_err: 'incorrect_ibs_code' });

  live.touchHost(h.hguid);
  noteSync(h.hguid, f);
  const t = live.mintWriteToken(h);
  xmlResponse(res, 200, {
    result: 'true', reason: 'none', bz_auth_token: t.token, bz_upload_url: publicUrl(req), bz_cvt: t.cvt,
    bzlicense_status: 'licensed', bzserver_time: String(Date.now()), cluster_num: '000',
  });
});

r.post('/api2/get_b1_upload_urls', (req: Request, res: Response) => {
  // The official client sends JSON labelled application/x-www-form-urlencoded (sic, CONFIRMED),
  // which server.ts reads as text; older clients send application/json.
  let b: { hguid?: string; numberOfUrlsNeeded?: number; authToken?: string } = {};
  try { b = (typeof req.body === 'string' ? JSON.parse(req.body) : req.body ?? {}) as typeof b; }
  catch { return b2Error(res, 400, 'bad_request', 'body must be JSON'); }
  const t = live.writeToken(b.authToken);
  if (!t || t.hguid !== b.hguid) return b2Error(res, 401, 'bad_auth_token', 'invalid or expired bz_auth_token');
  // One pod: this server. The protocol allows several; the client rotates through them.
  res.json({ uploadTargets: debugOn ? uploadTargets(t.cvt, publicUrl(req)) : [{ cvt: t.cvt, url: publicUrl(req) }] });
});

// ---------------------------------------------------------------------------
// 5. pod upload — validated exactly as the real pod does (spec §4)
// ---------------------------------------------------------------------------

const sha1 = (b: Buffer): Buffer => createHash('sha1').update(b).digest();


/**
 * Checks the inner record of an official-form chunk, when this host's registered key opens it
 * (on a self-hosted server the data key may differ from the registered one; then nothing can
 * be checked and the chunk is accepted as framed). Official chunks (CONFIRMED, 10.0.4.1081
 * capture) hold `<8 hex: length of the rest>_<the file's bz_done "+" line>`, a 0x00, then the
 * file bytes, as zlib (type digit 1) or stored (0). Chunks from older Glaze clients hold the
 * file bytes alone, always zlib; those carry no record and stay accepted.
 */
function innerProblem(hguid: string, c: { typeDigit: number; fileId: bigint | number; payload: Buffer }, wantCvt?: string): string | null {
  const h = live.host(hguid);
  if (!h) return null;
  let body: Buffer;
  try {
    const kv = privateDecrypt({ key: createPrivateKey(h.privateKey), padding: cryptoConstants.RSA_PKCS1_PADDING }, c.payload.subarray(0, 256));
    if (kv.length !== 32) return null;
    const d = createDecipheriv('aes-128-cbc', kv.subarray(0, 16), kv.subarray(16));
    body = Buffer.concat([d.update(c.payload.subarray(256, c.payload.length - 1)), d.final()]);
  } catch { return null; } // sealed to another key: nothing to check
  let inner: Buffer | null = null;
  if (c.typeDigit === 1) {
    try { inner = inflateSync(body); } catch { return 'type 1 payload is not a zlib stream'; }
  } else {
    inner = body;
  }
  const looksLikeRecord = (b: Buffer): boolean => b.length > 10 && /^[0-9a-f]{8}_5\t/.test(b.subarray(0, 11).toString('latin1'));
  if (c.typeDigit === 0 && !looksLikeRecord(inner)) {
    // Older Glaze chunks are zlib under either digit.
    try { inner = inflateSync(body); } catch { return 'type 0 payload is neither a stored record nor a zlib stream'; }
  }
  if (!looksLikeRecord(inner)) return null; // older Glaze: the file bytes alone
  const n = parseInt(inner.subarray(0, 8).toString('latin1'), 16);
  if (inner.length < 8 + n + 1 || inner[8 + n] !== 0) return 'record length prefix does not end at a NUL';
  const cols = inner.subarray(9, 8 + n).toString('utf8').split('\t'); // after "xxxxxxxx_"; col 0 is the version
  const line = ['5', ...cols.slice(1)];
  if (cols[0] !== '5' || line.length !== 14) return `record has ${cols.length} columns, want 14`;
  if (line[1] !== '+') return 'record is not a + line';
  const data = inner.subarray(8 + n + 1);
  if (line[8] !== createHash('sha1').update(data).digest('hex')) return 'record SHA-1 does not match the file bytes';
  if (line[12] !== String(data.length)) return 'record size does not match the file bytes';
  const fid = BigInt(c.fileId).toString(16).padStart(16, '0');
  const fg = (line[4] ?? '').split('_');
  if (fg.length !== 8 || fg[2] !== `f${fid}`) return 'record fguid fileId differs from the chunk header';
  if (line[6] !== fid && line[11] !== `cf${fid}`) return 'record names neither this fileId nor this part id';
  // BZ_DEBUG target mode (MODELLED): the record's fguid names the cvt of the target it was sealed for.
  if (wantCvt && fg.slice(5).join('_') !== wantCvt) return `record fguid names cvt ${fg.slice(5).join('_')}, this target is ${wantCvt}`;
  return null;
}

/** Test aid (BZ_DEBUG routes): refuse every `upload_to_vault`, as production refuses an oversized body, until disarmed. */
let refuseVault = false;
export function setRefuseVault(on: boolean): void { refuseVault = on; }

const BATCH_LIMIT_TEST_AID = 16_000_000;

/** Returns why a batch would be refused, or null if the pod would accept it. */
function validateBatch(body: Buffer, t: live.WriteToken, podCvtWanted?: string): { reason: string } | { fguid: string; chunks: live.IncomingChunk[] } {
  if (body.length < 15 + 1 + 83 + 4 + 8 + 20) return { reason: 'batch too short' };
  let dec;
  try { dec = decodeBzmany2(body); } catch (e) { return { reason: (e as Error).message }; }
  if (dec.totalSize !== body.length) return { reason: `totalSize ${dec.totalSize} != body ${body.length}` };
  if (!dec.indexSha1Valid) return { reason: 'index SHA-1 mismatch' };
  if (!dec.fguid.endsWith('_' + (podCvtWanted ?? t.cvt))) return { reason: 'fguid does not carry the issued cvt' };
  if (!dec.fguid.startsWith(`4_h${t.hguid}_`)) return { reason: 'fguid hguid does not match the token' };
  if (dec.entries.length === 0) return { reason: 'empty batch' };

  let end = 0;
  const chunks: live.IncomingChunk[] = [];
  for (const e of dec.entries) {
    end += e.chunk.length;
    const fileId = e.fileId.toString(16).padStart(16, '0');
    if (e.chunk.length < 80 + 9) return { reason: `chunk ${fileId}: truncated` };
    let c;
    try { c = decodeBzffChunk(e.chunk); } catch (err) { return { reason: `chunk ${fileId}: ${(err as Error).message}` }; }
    if (c.hguid !== t.hguid) return { reason: `chunk ${fileId}: hguid does not match the token` };
    if (c.fileId !== e.fileId) return { reason: `chunk ${fileId}: header fileId differs from the index` };
    // Official batches (CONFIRMED, 10.0.4.1081 capture) carry 0 or 1 at any position: the digit
    // is not "first entry". Older Glaze clients put 0 first.
    if (c.typeDigit !== 0 && c.typeDigit !== 1) return { reason: `chunk ${fileId}: wrong type digit` };
    if (!verifyBzffTrailer(e.chunk)) return { reason: `chunk ${fileId}: JAMCRC trailer mismatch` };
    const bad = innerProblem(t.hguid, c, podCvtWanted);
    if (bad) return { reason: `chunk ${fileId}: ${bad}` };
    if (!sha1(e.chunk).equals(e.contentSha1)) return { reason: `chunk ${fileId}: content SHA-1 mismatch` };
    // Both native and Glaze uploads use this terminator. The pod stores the body as supplied.
    if (!hasBzffPayloadTerminator(c.payload)) {
      return { reason: `chunk ${fileId}: payload missing the 0x71 terminator` };
    }
    // A fileId is not unique to an upload: the client reuses one per path for life. The stored
    // chunk is keyed by the fileId plus this timestamp (the fguid's date and time).
    if (!/^[0-9]{14}$/.test(c.timestamp)) return { reason: `chunk ${fileId}: header timestamp is not 14 digits` };
    chunks.push({ fileId, stamp: c.timestamp, bytes: Buffer.from(e.chunk), sha1: e.contentSha1.toString('hex') });
  }
  const indexEnd = body.length - end;
  if (indexEnd !== 15 + 1 + 83 + 4 + 8 + 44 * dec.entries.length + 20) return { reason: 'chunk lengths do not match the body' };
  return { fguid: dec.fguid, chunks };
}

r.post('/api/upload_batch_of_files', (req: Request, res: Response, next: NextFunction) => {
  // The legacy stand-in surface authenticates with x-bz-auth; the live flow with Authorization.
  if (!req.get('authorization') && req.get('x-bz-auth')) return next();
  const t = live.writeToken(req.get('authorization'));
  if (!t) return xmlResponse(res, 401, { result: 'false', reason: 'not_authorized' });
  const body = Buffer.isBuffer(req.body) ? req.body : Buffer.alloc(0);
  // Production refused a 26,219,065-byte batch with `content_length_greater_than_maximum` and
  // accepted 15,000,825 bytes (capture, 2026-12-11); its limit lies between. 20,000,000 here is
  // a test aid inside that gap (a full batch is about 15.0 MB plus records), so a client that sends a file too big for a batch fails locally.
  if (body.length > BATCH_LIMIT_TEST_AID) {
    return xmlResponse(res, 400, { result: 'false', reason: 'content_length_greater_than_maximum' });
  }
  const v = validateBatch(body, t, podCvt(req));
  if ('reason' in v) {
    // The real pod answers every framing/integrity failure with "interrupted"; glaze_detail
    // says which check failed (an extension the client surfaces when present).
    return xmlResponse(res, 400, { result: 'false', reason: 'interrupted', glaze_detail: v.reason });
  }
  // The pod refuses an fguid it already accepted (HTTP 500, CONFIRMED; see livestore.fguidTaken).
  const bodySha1 = sha1(body).toString('hex');
  if (live.fguidTaken(t.hguid, v.fguid, bodySha1)) return refuseReusedFguid(res, v.fguid);
  const stored = live.storeChunks(t.hguid, v.fguid, v.chunks);
  if (!stored.ok) {
    // A (fileId, timestamp) that already holds different content is refused, whole batch,
    // nothing stored. The pod's acknowledgement unit is the batch, so this is the protocol's
    // per-item rejection: HTTP 409, reason="conflict", glaze_detail naming each offending
    // fileId. The client reports it as a refused batch with that text (bzkit: `HTTP 409
    // conflict (…)`).
    const detail = stored.conflicts.slice(0, 5).map(c => `chunk ${c.fileId} at ${c.stamp}: ${c.reason}`).join('; ')
      + (stored.conflicts.length > 5 ? `; and ${stored.conflicts.length - 5} more` : '');
    return xmlResponse(res, 409, { result: 'false', reason: 'conflict', glaze_detail: `${detail}. Another machine may be using this identity; ask the server for GET /glaze/v1/hosts/<hguid>/max-file-id before choosing new ids` });
  }
  live.noteAcceptedFguid(t.hguid, v.fguid, bodySha1);
  xmlResponse(res, 200, { result: 'true', reason: 'none' });
});

/**
 * One part of a large file, as the official client sends it (CONFIRMED, 10.0.4.1081 capture):
 * multipart `bz_auth_token`, `fguid`, `bz_sha1`, then the bare bzff32x chunk as `bzdata`
 * (`bzdataz.zip`). The fguid carries the chunk's own fileId. No Authorization header.
 */
r.post('/api/upload_to_vault', (req: Request, res: Response, next: NextFunction) => {
  const ct = req.get('content-type') ?? '';
  if (!ct.startsWith('multipart/form-data')) return next(); // legacy stand-in surface
  const parts = Buffer.isBuffer(req.body) ? multipartParts(req.body, ct) : null;
  const text = (n: string): string | undefined => parts?.find((p) => p.name === n)?.data.toString('latin1');
  const t = live.writeToken(text('bz_auth_token'));
  if (!t) return xmlResponse(res, 401, { result: 'false', reason: 'not_authorized' });
  const fguid = text('fguid') ?? '';
  const chunk = parts?.find((p) => p.name === 'bzdata')?.data;
  const fail = (why: string): void => xmlResponse(res, 400, { result: 'false', reason: 'interrupted', glaze_detail: why });
  if (refuseVault) {
    return xmlResponse(res, 400, { result: 'false', reason: 'content_length_greater_than_maximum' });
  }
  if (!chunk || chunk.length < 80 + 9) return fail('missing or short bzdata');
  if (!/^4_h[0-9a-f]{24}_f[0-9a-f]{16}_d[0-9]{8}_m[0-9]{6}_c[0-9]{3}_v[0-9]{7}_t[0-9]{4}$/.test(fguid)) return fail('bad fguid');
  if (!fguid.endsWith('_' + (podCvt(req) ?? t.cvt))) return fail('fguid does not carry the issued cvt');
  if (!fguid.startsWith(`4_h${t.hguid}_`)) return fail('fguid hguid does not match the token');
  if (text('bz_sha1') !== sha1(chunk).toString('hex')) return fail('bz_sha1 mismatch');
  let c;
  try { c = decodeBzffChunk(chunk); } catch (e) { return fail((e as Error).message); }
  if (c.hguid !== t.hguid) return fail('chunk hguid does not match the token');
  const fileId = c.fileId.toString(16).padStart(16, '0');
  if (fguid.slice(29, 45) !== fileId) return fail('fguid fileId differs from the chunk header');
  if (c.typeDigit !== 0 && c.typeDigit !== 1) return fail('wrong type digit');
  if (!verifyBzffTrailer(chunk)) return fail('JAMCRC trailer mismatch');
  const bad = innerProblem(t.hguid, c, podCvt(req));
  if (bad) return fail(bad);
  if (!hasBzffPayloadTerminator(c.payload)) return fail('payload missing the 0x71 terminator');
  if (!/^[0-9]{14}$/.test(c.timestamp)) return fail('header timestamp is not 14 digits');
  const chunkSha1 = sha1(chunk).toString('hex');
  if (live.fguidTaken(t.hguid, fguid, chunkSha1)) return refuseReusedFguid(res, fguid);
  const stored = live.storeChunks(t.hguid, fguid, [{ fileId, stamp: c.timestamp, bytes: Buffer.from(chunk), sha1: chunkSha1 }]);
  if (!stored.ok) {
    const detail = stored.conflicts.map((x) => `chunk ${x.fileId} at ${x.stamp}: ${x.reason}`).join('; ');
    return xmlResponse(res, 409, { result: 'false', reason: 'conflict', glaze_detail: detail });
  }
  live.noteAcceptedFguid(t.hguid, fguid, chunkSha1);
  xmlResponse(res, 200, { result: 'true', reason: 'none' });
});

// MODELLED, not verified. The official client posts the combined log (`bz_comb_YYYYMMDD_1.bzcf`)
// as multipart/form-data with the file in `bzdata` and its name in `dstfilename` (capture-log §6).
// The container's byte layout (`bzx`/`bzy`, the stripped metadata section) is not documented well
// enough to validate, so the server stores the bytes as sent and checks only the name and that
// the body is not empty. The reply is the same `<content><response result="true"/>` envelope the
// pod uses; the real reply is not captured. Stored as the blob `bzcomb/<dstfilename>` of the host.
interface Part { name: string; data: Buffer }
function multipartParts(body: Buffer, contentType: string): Part[] | null {
  const m = /boundary=(?:"([^"]+)"|([^;]+))/i.exec(contentType);
  const boundary = m?.[1] ?? m?.[2];
  if (!boundary) return null;
  const delim = Buffer.from(`--${boundary}`, 'latin1');
  const parts: Part[] = [];
  let at = body.indexOf(delim);
  while (at >= 0) {
    const next = body.indexOf(delim, at + delim.length);
    if (next < 0) break;
    const raw = body.subarray(at + delim.length + 2, next - 2); // skip CRLF after the delimiter and before the next
    const sep = raw.indexOf('\r\n\r\n');
    if (sep >= 0) {
      const name = /name="([^"]*)"/.exec(raw.subarray(0, sep).toString('latin1'))?.[1];
      if (name !== undefined) parts.push({ name, data: Buffer.from(raw.subarray(sep + 4)) });
    }
    at = next;
  }
  return parts;
}

r.post('/api/upload_bzcomb', (req: Request, res: Response, next: NextFunction) => {
  if (!req.get('authorization') && req.get('x-bz-auth')) return next(); // legacy stand-in surface
  const t = live.writeToken(req.get('authorization'));
  if (!t) return xmlResponse(res, 401, { result: 'false', reason: 'not_authorized' });
  const ct = req.get('content-type') ?? '';
  const parts = Buffer.isBuffer(req.body) && ct.startsWith('multipart/form-data') ? multipartParts(req.body, ct) : null;
  const name = parts?.find((p) => p.name === 'dstfilename')?.data.toString('utf8');
  const data = parts?.find((p) => p.name === 'bzdata')?.data;
  if (!name || !/^bz_comb_[0-9]{8}_[0-9]+\.bzcf$/.test(name) || !data || data.length === 0) {
    return xmlResponse(res, 400, { result: 'false', reason: 'bad_request' });
  }
  live.putBlob(t.hguid, `bzcomb/${name}`, data);
  xmlResponse(res, 200, { result: 'true', reason: 'none' });
});

// ---------------------------------------------------------------------------
// glaze extension: own-key restore needs the exact stored chunk bytes back
// ---------------------------------------------------------------------------

/**
 * TRANSITIONAL. Stands in for `POST /api/download_b1_files_from_vault`, the Restore app's chunk
 * download (since 9.0.1.778). Missing evidence: its request and response bodies are not captured
 * (capture-plan F1, F3). The app has had no bzff decoder since 10.0.1, so the vault response is
 * probably server-packaged and decrypted, which an own-key restore cannot use (the server never
 * holds a Glaze backup's private key). If F1 shows sealed chunks, switch to it. Until then the
 * client needs the exact stored `bzff` bytes, which only this route returns.
 */
r.post('/glaze/v1/get_chunk', (req: Request, res: Response) => {
  const b = (req.body ?? {}) as { hguid?: string; fileId?: string; timestamp?: string; authToken?: string };
  const t = live.writeToken(b.authToken);
  if (!t || t.hguid !== b.hguid) return b2Error(res, 401, 'bad_auth_token', 'invalid or expired bz_auth_token');
  if (!b.fileId || !/^[0-9a-f]{16}$/.test(b.fileId)) return b2Error(res, 400, 'bad_request', 'fileId must be 16 lowercase hex');
  // `timestamp` is the chunk header's 14 digits; a version of a path is told apart by it. A
  // request without one names a chunk stored before chunks were keyed by timestamp.
  if (b.timestamp !== undefined && !/^[0-9]{14}$/.test(b.timestamp)) return b2Error(res, 400, 'bad_request', 'timestamp must be 14 digits (YYYYMMDDHHMMSS)');
  const bytes = live.readChunk(t.hguid, b.fileId, b.timestamp ?? '');
  if (!bytes) return b2Error(res, 404, 'not_found', 'no such chunk for this host');
  res.type('application/octet-stream').send(bytes);
});

export default r;
