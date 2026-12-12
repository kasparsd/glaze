// control.ts — the "CA" designated-authority cluster (caNNN.backblaze.com).
// Account, licensing, host identity, key registration, version gate.

import { createPublicKey } from 'node:crypto';
import { Router } from 'express';
import type { Request, Response } from 'express';
import * as store from '../lib/store.ts';

const r: Router = Router();

function auth(req: Request): store.Account | null {
  const body = req.body as Record<string, unknown> | undefined;
  const token = (req.get('x-bz-auth') || req.get('authorization') || body?.bz_v5_auth_token || body?.auth_token) as string | undefined;
  return token ? store.accountByToken(token) : null;
}

/** True when `pem` is the SPKI public key registered for the account (set_pek). */
function keyIsRegistered(acct: store.Account, pem: string | undefined): boolean {
  if (!acct.pek || !pem || pem.length > 4096) return false;
  try {
    const der = (k: string): Buffer => createPublicKey(k).export({ type: 'spki', format: 'der' }) as Buffer;
    return der(pem).equals(der(acct.pek));
  } catch { return false; }
}

const xmlEsc = (v: unknown): string => String(v ?? '').replace(/[&<>"']/g, c =>
  ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&apos;' }[c]!));

// Production JSON error envelope for the JSON-bodied CA endpoints (see docs/protocol/api-verification.md).
function badRequest(res: Response, message: string): Response {
  return res.status(400).json({ code: 'bad_request', message, status: 400 });
}

// GET /api/clientversion.xml — version gate + forced-upgrade threshold.
// Faithful copy of the REAL production response (captured from ca000.backblaze.com,
// 2025), so the official client's first unauthenticated handshake step works
// verbatim against the mock. %DEST_HOST%/%B2_HOST% are the client's own
// placeholders; we leave them for the client to substitute as it does in prod.
// The official client also POSTs it (multipart: hguid, version, bzchk, ibs_code, bzpostinfo) on
// start and then hourly (machine 3 capture); the answer is the same document.
const clientVersion = (_req: Request, res: Response): void => {
  res.type('text/xml').send(
    `<?xml version="1.0" encoding="UTF-8"?>

<clientversion forceupdate="false" popup_upgrade_dialog_version="7.0.1.443" update_hguids_firstchar="0123456789abcdef">
  <revision num="4"/>
  <update win32_version="10.0.4.1081" win32_url="%DEST_HOST%/api/install_backblaze?file=bzinstall-win32-10.0.4.1081.exe" win32_msi_version="10.0.4.1081" win32_msi_url="%DEST_HOST%/api/install_backblazemsi?file=bzinstall-win32-msi-10.0.4.1081.msi" mac_version="10.0.4.1082" mac_url="%DEST_HOST%/api/install_backblaze?file=bzinstall-mac-10.0.4.1082.zip" linux_version="1.0.0.16" linux_url="%DEST_HOST%/api/install_backblaze?file=bzinstall-linux-1.0.0.16"/>
  <release win32_version="10.0.4.1081" win32_url="%DEST_HOST%/api/install_backblaze?file=bzinstall-win32-10.0.4.1081.exe" win32_msi_version="10.0.4.1081" win32_msi_url="%DEST_HOST%/api/install_backblazemsi?file=bzinstall-win32-msi-10.0.4.1081.msi" mac_version="10.0.4.1082" mac_url="%DEST_HOST%/api/install_backblaze?file=bzinstall-mac-10.0.4.1082.zip" linux_version="1.0.0.16" linux_url="%DEST_HOST%/api/install_backblaze?file=bzinstall-linux-1.0.0.16"/>
  <autoupdate win32_version="9.2.2.897" win32_url="%B2_HOST%/windows/computerbackup/bzinstall-win32-9.2.2.897.exe" win32_msi_version="9.2.2.897" win32_msi_url="%B2_HOST%/windows/computerbackup/bzinstall-win32-msi-9.2.2.897.msi" mac_version="9.2.2.898" mac_url="%B2_HOST%/macos/computerbackup/bzinstall-mac-9.2.2.898.zip" linux_version="1.0.0.16" linux_url="%B2_HOST%/linux/computerbackup/bzinstall-linux-1.0.0.16"/>
  <endoflife version="1.0.0.1"/>
</clientversion>`
  );
};
r.get('/api/clientversion.xml', clientVersion);
r.post('/api/clientversion.xml', clientVersion);

// POST /api/create_account_in_group_and_add_backup_client
r.post('/api/create_account_in_group_and_add_backup_client', (req: Request, res: Response) => {
  const b = (req.body ?? {}) as Record<string, string>;
  const addr = b.emailAddress || b.email;
  if (!addr) return res.status(400).json({ result: 'fail', reason: 'missing email' });
  const acct = store.accountByEmail(addr) || store.createAccount({ email: addr, groupId: b.groupId, region: b.region });
  const host = store.addHost(acct.accountId, { name: b.hostname, os: 'mac' });
  res.json({
    result: 'success',
    hex_account_id: acct.accountId,
    bz_v5_auth_token: acct.token,
    hostGuid: host.hostGuid,
    region: acct.region
  });
});

// Username/password (or SSO) session — mirrors B2_create_session / at_install_time_authquery
r.post('/api/authquery', (req: Request, res: Response) => {
  const b = (req.body ?? {}) as Record<string, string>;
  const addr = b.emailAddress || b.email;
  if (!addr) return res.json({ result: 'fail', responseInt: 1, reason: 'missing email' });
  const acct = store.accountByEmail(addr);
  if (!acct) return res.json({ result: 'fail', responseInt: 1, reason: 'unknown-user' });
  if (!b.password) return res.json({ result: 'need-password', responseInt: 2 });
  res.json({ result: 'success', bz_v5_auth_token: acct.token, hex_account_id: acct.accountId });
});

// POST /api/hostkey — host registration / license key
r.post('/api/hostkey', (req: Request, res: Response) => {
  const acct = auth(req);
  if (!acct) return res.status(401).json({ result: 'fail', reason: 'auth' });
  const b = (req.body ?? {}) as Record<string, string>;
  const host = store.addHost(acct.accountId, { name: b.hostname, os: b.os });
  res.json({ result: 'success', hostGuid: host.hostGuid });
});

// POST /api/host_testimony — host attestation ping
r.post('/api/host_testimony', (req: Request, res: Response) => {
  if (!auth(req)) return res.status(401).json({ result: 'fail' });
  res.json({ result: 'success', licensed: true });
});

// POST /api/sync_host_info — mints the session token + upload target; also the clock gate.
// Real envelope is <content><response result="true" .../></content>. The attribute set is the one
// 10.0.2+ clients read by XPath (/content/response/@…, docs/protocol/client-revisions.md §4.4) plus the
// upload fields from the live capture (docs/protocol/capture-log.md §3). Values for
// renewal_fail_* and bzgeoloc are placeholders: only the names are known.
//
// TRUST MODEL (legacy stand-in surface; the multipart route in live.ts is the one that models
// production). A caller is accepted with a signed-in account token, OR with the host id AND the
// public key registered for that host's account (JSON field `bzpostp` or `public_key`, SPKI PEM).
// The host id alone is NOT enough: production P2 and P12 (docs/approach/protocol-parity.md) show
// the host id and the public key travel together. Do not read the key as proof that the original
// device is present: a public key can be copied, so a leaked installation (id + public key) can
// resume writes (docs/approach/backblaze-security-review.md, "Host installation data can confer
// write access"). Production's own check is not observable; this one is MODELLED. Keep this
// fixture distinct from live.ts, which also checks seeded inheritance state.
r.post('/api/sync_host_info', (req: Request, res: Response) => {
  const b = (req.body ?? {}) as Record<string, string>;
  const hguid = b.hguid || b.hostGuid;
  const host = hguid ? store.getHost(hguid) : null;
  const owner = host ? store.accountById(host.accountId) : null;
  const acct = auth(req) ?? (owner && keyIsRegistered(owner, b.bzpostp || b.public_key) ? owner : null);
  if (!acct) return res.status(401).json({ result: 'fail', reason: 'not_authorized' });
  if (host) store.syncHost(host.hostGuid, { name: b.name || host.name, os: b.os || host.os });
  const nqhost = b.nqhost_hex ? Buffer.from(b.nqhost_hex, 'hex').toString('utf8') : (host?.name ?? '');
  const uploadUrl = process.env.BZ_B2_PUBLIC_URL || `${req.protocol}://${req.get('host')}`;
  const attrs: Record<string, string | number> = {
    result: 'true',
    reason: 'none',
    bzlicense_status: 'billing_active',
    bzlicense: 'unlimitedstorage_billing',
    bz_upload_url: uploadUrl,
    bz_auth_token: acct.token,
    bz_cvt: 'c000_v0000001_t0001',
    cluster_num: '000',
    hexAccountId: acct.accountId,
    emailaddr: acct.email,
    bzlogin: acct.email,
    nqhost,
    bzgeoloc: acct.region,
    hostkey: host?.hostGuid ?? '',
    safety_frozen: host?.safetyFrozen ? 'true' : 'false',
    renewal_fail_datetime_gmt: '',
    renewal_fail_reason: 'none',
    bzserver_time: Date.now(),
    datacenter_epoch_millis: Date.now()
  };
  const attrStr = Object.entries(attrs).map(([k, v]) => `${k}="${xmlEsc(v)}"`).join(' ');
  res.type('text/xml').send(`<?xml version="1.0" encoding="UTF-8" ?><content><response ${attrStr}/></content>`);
});

// POST /api/set_pek — change the account's private encryption key.
// Two request shapes:
//  - 10.0.0+ real client: JSON {hguid, cluster_num, version, data}, where `data` is the client's
//    "Base74"-encoded blob carrying {timestamp, hexoldprivkey, hexnewprivkey, public_key}
//    (docs/protocol/api-verification.md §7c, docs/protocol/client-revisions.md §4.2). Stored opaquely per host.
//    Missing fields fail like production: 400 {code:"bad_request", message:"required field … is missing"}.
//    The success body is an assumption: 10.x looks for a "result" key in the reply JSON.
//  - Emulator shorthand used by the Glaze clients: {pek: <RSA public key PEM>}.
function setPek(req: Request, res: Response, group: boolean): Response {
  const acct = auth(req);
  if (!acct) return res.status(401).json({ result: 'fail' });
  const b = (req.body ?? {}) as Record<string, string>;
  if (!group && (b.pek || b.publicKeyPem)) {
    store.setPek(acct.accountId, b.pek || b.publicKeyPem!);
    return res.type('application/xml').send(`<?xml version="1.0"?><setprivkey result="success" />`);
  }
  const required = ['cluster_num', 'hguid', 'data', ...(group ? ['groupId', 'groupToken'] : [])];
  for (const f of required) if (!b[f]) return badRequest(res, `required field ${f} is missing`);
  const host = store.getHost(b.hguid!);
  if (!host || host.accountId !== acct.accountId) return badRequest(res, 'unknown hguid');
  store.setHostPekData(host.hostGuid, {
    data: b.data!, clusterNum: b.cluster_num!, version: b.version ?? '',
    ...(group ? { groupId: b.groupId } : {}), at: Date.now()
  });
  return res.json({ result: 'true' });
}
r.post('/api/set_pek', (req: Request, res: Response) => void setPek(req, res, false));
r.post('/api/set_pek_group', (req: Request, res: Response) => void setPek(req, res, true));

// POST /api/get_fguids — allocate file GUIDs
r.post('/api/get_fguids', (req: Request, res: Response) => {
  if (!auth(req)) return res.status(401).json({ result: 'fail' });
  const n = Math.max(1, Math.min(10000, Number((req.body as Record<string, unknown>)?.count) || 1));
  res.json({ result: 'success', fguids: store.allocFguids(n) });
});

// POST /api/get_hguids — allocate host GUIDs
r.post('/api/get_hguids', (req: Request, res: Response) => {
  if (!auth(req)) return res.status(401).json({ result: 'fail' });
  const n = Math.max(1, Math.min(1000, Number((req.body as Record<string, unknown>)?.count) || 1));
  res.json({ result: 'success', hguids: store.allocHguids(n) });
});

// GET /internal/introspect — identity authority: validate a token for the B2 tier.
r.get('/internal/introspect', (req: Request, res: Response) => {
  const acct = store.accountByToken(req.query.token as string | undefined);
  if (!acct) return res.status(404).json({ result: 'unknown-token' });
  res.json({ accountId: acct.accountId, email: acct.email, region: acct.region });
});

export default r;
export { auth };
