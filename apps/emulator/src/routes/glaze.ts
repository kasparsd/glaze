// glaze.ts — glaze server extension (not Backblaze protocol): per-host blobs and the account's
// host list, supporting recoverable backups (docs/approach/recovery.md §3).
//
// EVERYTHING IN THIS FILE IS TRANSITIONAL. AGENTS.md says not to invent endpoints; these exist
// only because the official call that would replace each is not documented well enough to
// implement faithfully. Each route below names that call and the capture that would unblock it
// (the full table is in docs/approach/protocol-parity.md, "Glaze-only endpoints"). Do not add
// routes here.
//
//   PUT|GET|DELETE /glaze/v1/blobs/<name>   Authorization: <bz_auth_token>  (scoped to its host)
//   GET            /glaze/v1/blobs          same
//   GET            /glaze/v1/hosts          Authorization: <signed-in session authToken>
//   GET            /glaze/v1/hosts/<hguid>/max-file-id   session authToken (account owns the host)
//                                           or the host's own write token → {hguid,maxFileId,chunks}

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

/**
 * TRANSITIONAL (blobs: PUT, GET, list, DELETE). Stands in for two official things:
 *  - the catalog segments: the uploaded `bz_done` inside `bz_comb` (`upload_bzcomb`), read back by
 *    `inherit_backup_state_*`. Missing evidence: the `bz_comb` inner layout (bzx/bzy, stripped
 *    section, inner bzff32) and every `inherit_backup_state_*` request and response, none of
 *    which is captured (capture-plan E1, E5). The client's `upload_bz_comb` is gated for that reason.
 *  - the `envelope` (data key and catalog key wrapped by the recovery key): no official
 *    equivalent. Backblaze escrows the private key server-side (or re-wraps it with a PEK,
 *    `set_pek`), and Glaze deliberately keeps it off the server (protocol-parity gap 6).
 * `meta` (backup name, drive counts) has no official equivalent either; `hosts` below reads it.
 */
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

/**
 * TRANSITIONAL. Stands in for `POST /api2/list_b1_computers` on the account's caNNN host, the
 * call the Restore app uses to list an account's computers. Request CONFIRMED (bearer
 * `Authorization` + `Account-Id`, body `{}`, capture-log §8h). Missing evidence: the response for
 * an account that has a backed-up computer (only `200 []` was captured), so the item fields
 * (hguid, name, last-backup time) are unknown. Also `hasEnvelope` and `meta` are Glaze's own
 * and have no official place. Unblocked by capture-plan F7.
 */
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
      // Public half of the registered host key (SPKI PEM): what a recovering client sends as
      // `bzpostp` in sync_host_info. Glaze's own field; the key is public, the list is authenticated.
      hostPublicKey: live.hostPublicKeyPem(h.privateKey),
    };
  });
  res.json({ hosts });
});

const HGUID_RE = /^[0-9a-f]{24}$/;

/**
 * TRANSITIONAL, and no client calls it today (only the emulator's checks and the load test).
 * Stands in for the official way a new machine learns which fileIds are taken: "inherit backup
 * state" (`inherit_backup_state_*`), which downloads the uploaded `bz_done`, and the client's
 * own `bzfileids.dat`. Missing evidence: the same as the blobs above (bz_comb layout, inherit
 * request and response; capture-plan E1, E5). Remove once recovery reads the official state.
 *
 * The highest fileId the server holds for a host, so a client taking over an identity on a new
 * machine can choose ids for new paths above every stored chunk. Chunks are keyed by fileId plus
 * stamp, so a reused id under a new stamp is a new version; only the same id and stamp with
 * different content is refused with 409 conflict. `maxFileId` is 16 lowercase hex, or null for a host
 * with no chunks. Callable with the account's session token or the host's own write token.
 */
router.get('/glaze/v1/hosts/:hguid/max-file-id', (req: Request, res: Response) => {
  const hguid = req.params.hguid ?? '';
  const auth = req.get('authorization');
  const t = live.writeToken(auth);
  const accountId = t ? t.accountId : accountForInstall(auth);
  if (!accountId) return b2Error(res, 401, 'bad_auth_token', 'invalid or expired token');
  // Same 404 for "no such host" and "someone else's host": do not reveal other accounts' hguids.
  const h = HGUID_RE.test(hguid) ? live.host(hguid) : null;
  if (!h || h.accountId !== accountId || (t && t.hguid !== hguid)) return b2Error(res, 404, 'not_found', 'no such host');
  res.json({ hguid, ...live.maxFileId(hguid) });
});

export default router;
