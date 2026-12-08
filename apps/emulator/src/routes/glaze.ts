// glaze.ts — glaze server extension (not Backblaze protocol): per-host blobs and the account's
// host list, supporting recoverable backups (docs/approach/recovery.md §3).
//
//   PUT|GET|DELETE /glaze/v1/blobs/<name>   Authorization: <bz_auth_token>  (scoped to its host)
//   GET            /glaze/v1/blobs          same
//   GET            /glaze/v1/hosts          Authorization: <signed-in session authToken>

import { Router } from 'express';
import type { Request, Response } from 'express';
import * as live from '../lib/livestore.ts';
import { accountForInstall } from '../auth/sessions.ts';
import { b2Error } from '../lib/http.ts';

const router = Router();

const NAME_RE = /^[a-z0-9][a-z0-9._-]{0,63}(\/[a-z0-9][a-z0-9._-]{0,63})?$/;
const META_MAX = 64 * 1024;

function blobName(req: Request): string | null {
  const raw = (req.params as Record<string, string | undefined>)[0] ?? '';
  let name: string;
  try { name = decodeURIComponent(raw); } catch { return null; }
  return NAME_RE.test(name) && !name.includes('..') ? name : null;
}

function hostToken(req: Request, res: Response): live.WriteToken | null {
  const t = live.writeToken(req.get('authorization'));
  if (!t) b2Error(res, 401, 'bad_auth_token', 'invalid or expired bz_auth_token');
  return t;
}

router.put('/glaze/v1/blobs/*', (req: Request, res: Response) => {
  const t = hostToken(req, res); if (!t) return;
  const name = blobName(req);
  if (!name) return b2Error(res, 400, 'bad_request', 'invalid blob name');
  const body = Buffer.isBuffer(req.body) ? req.body : Buffer.alloc(0);
  const r = live.putBlob(t.hguid, name, body);
  res.json({ name: r.name, size: r.size, sha256: r.sha256 });
});

router.get('/glaze/v1/blobs/*', (req: Request, res: Response) => {
  const t = hostToken(req, res); if (!t) return;
  const name = blobName(req);
  if (!name) return b2Error(res, 400, 'bad_request', 'invalid blob name');
  const b = live.getBlob(t.hguid, name);
  if (!b) return b2Error(res, 404, 'not_found', 'no such blob');
  res.type('application/octet-stream').send(b.bytes);
});

router.get('/glaze/v1/blobs', (req: Request, res: Response) => {
  const t = hostToken(req, res); if (!t) return;
  res.json({ blobs: live.listBlobs(t.hguid).map(b => ({ name: b.name, size: b.size, sha256: b.sha256, updatedAt: b.updatedAt })) });
});

router.delete('/glaze/v1/blobs/*', (req: Request, res: Response) => {
  const t = hostToken(req, res); if (!t) return;
  const name = blobName(req);
  if (!name) return b2Error(res, 400, 'bad_request', 'invalid blob name');
  if (!live.deleteBlob(t.hguid, name)) return b2Error(res, 404, 'not_found', 'no such blob');
  res.status(204).end();
});

router.get('/glaze/v1/hosts', (req: Request, res: Response) => {
  const accountId = accountForInstall(req.get('authorization'));
  if (!accountId) return b2Error(res, 401, 'bad_auth_token', 'invalid or expired session token');
  const hosts = live.hostsForAccount(accountId).map(h => {
    let meta: unknown = null;
    const m = live.blobMeta(h.hguid, 'meta');
    const mb = m && m.size <= META_MAX ? live.getBlob(h.hguid, 'meta') : null;
    if (mb) {
      try {
        const parsed: unknown = JSON.parse(mb.bytes.toString('utf8'));
        if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) meta = parsed;
      } catch { /* not JSON: null */ }
    }
    return {
      hguid: h.hguid, nqhost: h.nqhost, registeredAt: h.registeredAt, lastSync: h.lastSync,
      hasEnvelope: live.blobMeta(h.hguid, 'envelope') !== null, meta,
    };
  });
  res.json({ hosts });
});

export default router;
