// control.ts — the "CA" designated-authority cluster (caNNN.backblaze.com).
// Account, licensing, host identity, key registration, version gate.

import { Router } from 'express';
import type { Request, Response } from 'express';
import * as store from '../lib/store.ts';

const r: Router = Router();

function auth(req: Request): store.Account | null {
  const body = req.body as Record<string, unknown> | undefined;
  const token = (req.get('x-bz-auth') || body?.bz_v5_auth_token || body?.auth_token) as string | undefined;
  return token ? store.accountByToken(token) : null;
}

// GET /api/clientversion.xml — version gate + forced-upgrade threshold.
// Faithful copy of the REAL production response (captured from ca000.backblaze.com,
// 2025), so the official client's first unauthenticated handshake step works
// verbatim against the mock. %DEST_HOST%/%B2_HOST% are the client's own
// placeholders; we leave them for the client to substitute as it does in prod.
r.get('/api/clientversion.xml', (_req: Request, res: Response) => {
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
});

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

// POST /api/sync_host_info — push host info; returns DC time for the clock gate
r.post('/api/sync_host_info', (req: Request, res: Response) => {
  if (!auth(req)) return res.status(401).json({ result: 'fail' });
  const b = (req.body ?? {}) as Record<string, string>;
  if (b.hostGuid) store.syncHost(b.hostGuid, { name: b.name, os: b.os });
  res.type('application/xml').send(
    `<?xml version="1.0" encoding="UTF-8"?>
<synchostinfo result="success" datacenter_epoch_millis="${Date.now()}" />`
  );
});

// POST /api/set_pek — register the account RSA public key
r.post('/api/set_pek', (req: Request, res: Response) => {
  const acct = auth(req);
  if (!acct) return res.status(401).json({ result: 'fail' });
  const b = (req.body ?? {}) as Record<string, string>;
  const pek = b.pek || b.publicKeyPem;
  if (!pek) return res.status(400).json({ result: 'fail', reason: 'missing pek' });
  store.setPek(acct.accountId, pek);
  res.type('application/xml').send(`<?xml version="1.0"?><setprivkey result="success" />`);
});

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
