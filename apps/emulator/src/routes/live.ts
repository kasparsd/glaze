// live.ts — the LIVE protocol surface: the exact flow the real client (and our Rust/Swift
// clients) speak, as captured and verified against production (docs/protocol/spec.md):
//
//   POST /b2api/v1/b2_create_session          JSON   → session token + first challenge
//   POST /b2api/v1/b2_present_credentials     JSON   → next challenge … → accountProfile
//   POST /api2/at_install_time_add_host       JSON (sent as x-www-form-urlencoded, sic)
//   POST /api/sync_host_info                  multipart → <content><response bz_auth_token …/>
//   POST /api2/get_b1_upload_urls             JSON   → uploadTargets [{cvt,url}]
//   POST /api/upload_batch_of_files           raw bz_many_files_2, validated like the real pod
//   POST /glaze/v1/get_chunk                  glaze extension (not Backblaze): raw chunk bytes
//
// Uploads are decoded with the canonical codec (packages/protocol-ts), never a stand-in.
//
// Accounts: with BZ_OPEN_SIGNUP (default on) the first sign-in for an email creates the account
// with that password; later sign-ins must match it. BZ_TOTP_CODE, when set, adds a second
// "totp" challenge that must be answered with that code (exercises the challenge loop).

import { Router } from 'express';
import type { NextFunction, Request, Response } from 'express';
import { createHash } from 'node:crypto';
import {
  decodeBzmany2, decodeBzffChunk, verifyBzffTrailer, BZFF_PAYLOAD_TERMINATOR,
} from '@glaze/protocol-ts/src/bzmany2.ts';
import * as live from '../lib/livestore.ts';

const r: Router = Router();
const OPEN_SIGNUP = process.env.BZ_OPEN_SIGNUP !== '0';
const TOTP_CODE = process.env.BZ_TOTP_CODE || '';

/** The URL clients should use to reach this server (override behind a reverse proxy). */
function publicUrl(req: Request): string {
  return (process.env.BZ_PUBLIC_URL || `${req.protocol}://${req.get('host')}`).replace(/\/+$/, '');
}

function b2Error(res: Response, status: number, code: string, message: string): void {
  res.status(status).json({ status, code, message });
}

function xmlAttr(v: string): string {
  return v.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');
}

/** `<content><response …/></content>` — the control-plane/pod response envelope. */
function xmlResponse(res: Response, status: number, attrs: Record<string, string>): void {
  const a = Object.entries(attrs).map(([k, v]) => `${k}="${xmlAttr(v)}"`).join(' ');
  res.status(status).type('text/xml').send(`<?xml version="1.0" encoding="UTF-8" ?><content><response ${a}/></content>`);
}

// ---------------------------------------------------------------------------
// 1–2. auth
// ---------------------------------------------------------------------------

r.post('/b2api/v1/b2_create_session', (req: Request, res: Response) => {
  const b = (req.body ?? {}) as { identity?: { email?: string }; clientInfo?: unknown };
  const email = b.identity?.email;
  if (typeof email !== 'string' || !email.includes('@') || !b.clientInfo) {
    return b2Error(res, 400, 'bad_request', 'identity.email and clientInfo are required');
  }
  const s = live.createSession(email);
  res.json({ authToken: s.token, apiUrl: publicUrl(req), challenge: 'password', isAuthenticated: false });
});

r.post('/b2api/v1/b2_present_credentials', (req: Request, res: Response) => {
  const b = (req.body ?? {}) as { authToken?: string; credentials?: { credentialsType?: string; password?: string; code?: string } };
  const s = live.session(b.authToken);
  if (!s) return b2Error(res, 401, 'bad_auth_token', 'unknown session');
  const c = b.credentials ?? {};
  const authenticated = (accountId: string) => {
    live.advanceSession(s, 'done', accountId);
    res.json({
      authToken: s.token, apiUrl: publicUrl(req), isAuthenticated: true, clientToken: 'ct_' + s.token.slice(5, 21),
      info: { accountProfile: { accountId, clusterNum: '000' } },
    });
  };

  if (s.stage === 'password') {
    if (c.credentialsType !== 'password' || typeof c.password !== 'string' || !c.password) {
      return b2Error(res, 400, 'bad_request', 'expected password credentials');
    }
    let u = live.user(s.email);
    if (!u) {
      if (!OPEN_SIGNUP) return res.json({ credentialProblem: 'unknown_account' });
      u = live.createUser(s.email, c.password);
    } else if (!live.checkPassword(u, c.password)) {
      return res.json({ credentialProblem: 'bad_password' });
    }
    if (TOTP_CODE) {
      live.advanceSession(s, 'totp', u.accountId);
      return res.json({ authToken: s.token, challenge: { challengeType: 'totp' }, isAuthenticated: false });
    }
    return authenticated(u.accountId);
  }
  if (s.stage === 'totp') {
    if (c.code !== TOTP_CODE) return res.json({ credentialProblem: 'bad_code' });
    return authenticated(s.accountId!);
  }
  return authenticated(s.accountId!);
});

// ---------------------------------------------------------------------------
// 3. registration
// ---------------------------------------------------------------------------

r.post('/api2/at_install_time_add_host', (req: Request, res: Response) => {
  const s = live.session(req.get('authorization'));
  if (!s || s.stage !== 'done' || !s.accountId) return b2Error(res, 401, 'unauthorized', 'sign in first');
  let j: Record<string, unknown>;
  try { j = JSON.parse(typeof req.body === 'string' ? req.body : '') as Record<string, unknown>; }
  catch { return b2Error(res, 400, 'bad_request', 'body must be JSON'); }

  const { accountId, hguid, nqhostHex, privateKey, version } = j as Record<string, string | undefined>;
  if (accountId !== s.accountId) return b2Error(res, 403, 'unauthorized', 'accountId does not match the session');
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

/** Minimal multipart/form-data parser for text fields (all the control plane sends). */
function multipartFields(body: Buffer, contentType: string): Record<string, string> | null {
  const m = /boundary=(?:"([^"]+)"|([^;]+))/i.exec(contentType);
  const boundary = m?.[1] ?? m?.[2];
  if (!boundary) return null;
  const out: Record<string, string> = {};
  for (const part of body.toString('latin1').split(`--${boundary}`)) {
    const sep = part.indexOf('\r\n\r\n');
    if (sep < 0) continue;
    const name = /name="([^"]*)"/.exec(part.slice(0, sep))?.[1];
    if (name === undefined) continue;
    out[name] = Buffer.from(part.slice(sep + 4).replace(/\r\n$/, ''), 'latin1').toString('utf8');
  }
  return out;
}

r.post('/api/sync_host_info', (req: Request, res: Response, next: NextFunction) => {
  const ct = req.get('content-type') ?? '';
  if (!ct.startsWith('multipart/form-data')) return next(); // legacy stand-in surface
  const f = Buffer.isBuffer(req.body) ? multipartFields(req.body, ct) : null;
  if (!f) return xmlResponse(res, 400, { result: 'false', reason: 'bad_request' });
  const s = live.session(req.get('authorization'));
  if (!s || s.stage !== 'done') return xmlResponse(res, 401, { result: 'false', reason: 'not_authorized' });
  const h = f.hguid ? live.host(f.hguid) : null;
  if (!h || h.accountId !== s.accountId) return xmlResponse(res, 403, { result: 'false', reason: 'unknown_host' });
  if (f.bzchk !== '1234') return xmlResponse(res, 400, { result: 'false', reason: 'bad_bzchk' });

  live.touchHost(h.hguid);
  const t = live.mintWriteToken(h);
  xmlResponse(res, 200, {
    result: 'true', reason: 'none', bz_auth_token: t.token, bz_upload_url: publicUrl(req), bz_cvt: t.cvt,
    bzlicense_status: 'licensed', bzserver_time: String(Date.now()), cluster_num: '000',
  });
});

r.post('/api2/get_b1_upload_urls', (req: Request, res: Response) => {
  const b = (req.body ?? {}) as { hguid?: string; numberOfUrlsNeeded?: number; authToken?: string };
  const t = live.writeToken(b.authToken);
  if (!t || t.hguid !== b.hguid) return b2Error(res, 401, 'bad_auth_token', 'invalid or expired bz_auth_token');
  // One pod: this server. The protocol allows several; the client rotates through them.
  res.json({ uploadTargets: [{ cvt: t.cvt, url: publicUrl(req) }] });
});

// ---------------------------------------------------------------------------
// 5. pod upload — validated exactly as the real pod does (spec §4)
// ---------------------------------------------------------------------------

const sha1 = (b: Buffer): Buffer => createHash('sha1').update(b).digest();

/** Returns why a batch would be refused, or null if the pod would accept it. */
function validateBatch(body: Buffer, t: live.WriteToken): { reason: string } | { fguid: string; chunks: Array<{ fileId: string; bytes: Buffer; sha1: string }> } {
  if (body.length < 15 + 1 + 83 + 4 + 8 + 20) return { reason: 'batch too short' };
  let dec;
  try { dec = decodeBzmany2(body); } catch (e) { return { reason: (e as Error).message }; }
  if (dec.totalSize !== body.length) return { reason: `totalSize ${dec.totalSize} != body ${body.length}` };
  if (!dec.indexSha1Valid) return { reason: 'index SHA-1 mismatch' };
  if (!dec.fguid.endsWith('_' + t.cvt)) return { reason: 'fguid does not carry the issued cvt' };
  if (!dec.fguid.startsWith(`4_h${t.hguid}_`)) return { reason: 'fguid hguid does not match the token' };
  if (dec.entries.length === 0) return { reason: 'empty batch' };

  let end = 0;
  const chunks: Array<{ fileId: string; bytes: Buffer; sha1: string }> = [];
  for (const [pos, e] of dec.entries.entries()) {
    end += e.chunk.length;
    const fileId = e.fileId.toString(16).padStart(16, '0');
    if (e.chunk.length < 80 + 9) return { reason: `chunk ${fileId}: truncated` };
    let c;
    try { c = decodeBzffChunk(e.chunk); } catch (err) { return { reason: `chunk ${fileId}: ${(err as Error).message}` }; }
    if (c.hguid !== t.hguid) return { reason: `chunk ${fileId}: hguid does not match the token` };
    if (c.fileId !== e.fileId) return { reason: `chunk ${fileId}: header fileId differs from the index` };
    if (c.typeDigit !== (pos === 0 ? 0 : 1)) return { reason: `chunk ${fileId}: wrong type digit` };
    if (!verifyBzffTrailer(e.chunk)) return { reason: `chunk ${fileId}: JAMCRC trailer mismatch` };
    if (!sha1(e.chunk).equals(e.contentSha1)) return { reason: `chunk ${fileId}: content SHA-1 mismatch` };
    if (c.payload.length === 0 || c.payload[c.payload.length - 1] !== BZFF_PAYLOAD_TERMINATOR) {
      return { reason: `chunk ${fileId}: payload missing the 0x71 terminator` };
    }
    chunks.push({ fileId, bytes: Buffer.from(e.chunk), sha1: e.contentSha1.toString('hex') });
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
  const v = validateBatch(body, t);
  if ('reason' in v) {
    // The real pod answers every framing/integrity failure with "interrupted"; glaze_detail
    // says which check failed (an extension the client surfaces when present).
    return xmlResponse(res, 400, { result: 'false', reason: 'interrupted', glaze_detail: v.reason });
  }
  live.storeChunks(t.hguid, v.fguid, v.chunks);
  xmlResponse(res, 200, { result: 'true', reason: 'none' });
});

// ---------------------------------------------------------------------------
// glaze extension: own-key restore needs the exact stored chunk bytes back
// ---------------------------------------------------------------------------

r.post('/glaze/v1/get_chunk', (req: Request, res: Response) => {
  const b = (req.body ?? {}) as { hguid?: string; fileId?: string; authToken?: string };
  const t = live.writeToken(b.authToken);
  if (!t || t.hguid !== b.hguid) return b2Error(res, 401, 'bad_auth_token', 'invalid or expired bz_auth_token');
  if (!b.fileId || !/^[0-9a-f]{16}$/.test(b.fileId)) return b2Error(res, 400, 'bad_request', 'fileId must be 16 lowercase hex');
  const bytes = live.readChunk(t.hguid, b.fileId);
  if (!bytes) return b2Error(res, 404, 'not_found', 'no such chunk for this host');
  res.type('application/octet-stream').send(bytes);
});

export default r;
