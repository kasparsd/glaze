// storage.ts — the B2 storage tier (apiNNN.backblazeb2.com) + vault uploads.

import { Router } from 'express';
import type { Request, Response } from 'express';
import * as store from '../lib/store.ts';
import { decodeBzcomb, decodeBzff, bzffSha1 } from '../lib/bzformat.ts';
import { principal } from '../lib/auth.ts';

const r: Router = Router();

// POST /api/filecheck — backup-state health check, NOT upload dedup (docs/protocol/spec.md §5).
// The real client sends values from its local stats file (numbytesbzcf, numbytesorig, …) and the
// server answers with file_check_is_clean / failure_reason plus optional bzcomb_shrunk and
// remove_from_all_bzdone lines that drive the client's self-heal. Only those attribute and line
// names are known (from the client binary); the exact request fields and line layout are not.
// The emulator models one check: the client reports fewer catalog bytes than the server holds
// for the host. A content SHA-1 in the request is ignored, so nobody can use this as a dedup probe.
r.post('/api/filecheck', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  const b = (req.body ?? {}) as Record<string, string>;
  const hostGuid = (req.get('x-bz-host') || b.hguid || b.hostGuid) as string | undefined;
  if (!hostGuid) return res.status(400).json({ result: 'fail', reason: 'missing hguid' });
  const serverBytes = store.combBytesForHost(hostGuid);
  const reported = b.numbytesbzcf ?? b.numBytesBzcf;
  const clientBytes = reported === undefined || reported === '' ? null : Number(reported);
  const shrunk = clientBytes !== null && Number.isFinite(clientBytes) && clientBytes < serverBytes;
  const lines = shrunk
    ? `\n  <bzcomb_shrunk ca_numbytes_bzcomb="${serverBytes}" client_numbytes_bzcomb="${clientBytes}" />`
    : '';
  res.type('application/xml').send(
    `<?xml version="1.0" encoding="UTF-8"?>
<filecheck file_check_is_clean="${shrunk ? 'FALSE' : 'TRUE'}" failure_reason="${shrunk ? 'bzcomb_shrunk' : ''}">${lines}
</filecheck>`
  );
});

// Client asks the B2 API for upload URLs
r.post('/b2api/v3/b2_get_upload_url', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  const base = `${req.protocol}://${req.get('host')}`;
  res.json({
    result: 'success',
    uploadUrl: `${base}/api/upload_to_vault`,
    uploadAuthToken: 'uploadauth_' + store.rand(12),
    vault: 'vault000'
  });
});

async function ingestBzcomb(req: Request, res: Response, chosenVault: boolean): Promise<void> {
  const acct = await principal(req);
  if (!acct) { res.status(401).json({ result: 'fail' }); return; }
  const hostGuid = (req.get('x-bz-host') || (req.body as Record<string, string>)?.hostGuid) as string | undefined;
  const body = req.body as Buffer;
  if (!Buffer.isBuffer(body) || body.length === 0) {
    res.status(400).json({ result: 'fail', reason: 'empty body' }); return;
  }
  let comb;
  try { comb = decodeBzcomb(body); }
  catch (e) { res.status(400).json({ result: 'fail', reason: String((e as Error).message) }); return; }

  const stored: Array<Record<string, unknown>> = [];
  for (const entry of comb.entries) {
    let info: Record<string, unknown> = {};
    try {
      const ff = decodeBzff(entry.bzff);
      info = { origSize: ff.origSize, bodySha1: ff.sha1, encrypted: ff.encrypted };
    } catch (e) {
      info = { parseError: String((e as Error).message) };
    }
    const bodySha1 = bzffSha1(entry.bzff);
    // The emulator's stand-in fguid carries the plaintext content SHA-1 (chars 41..80).
    // Index by that so restores and inventory can find it.
    const contentSha1 = entry.fguid.substring(41, 81);
    store.storeBzff(entry.fguid, entry.bzff, {
      hostGuid, sha1: contentSha1, bodySha1, size: entry.bzff.length,
      name: (info.name as string) || entry.fguid, vault: 'vault000'
    });
    stored.push({ fguid: entry.fguid, sha1: contentSha1, bodySha1, bytes: entry.bzff.length, ...info });
  }
  res.json({ result: 'success', vault: 'vault000', chosenVault, numStored: stored.length, stored });
}

r.post('/api/upload_to_vault', (req: Request, res: Response) => void ingestBzcomb(req, res, false));
r.post('/api/upload_bzcomb', (req: Request, res: Response) => void ingestBzcomb(req, res, false));
r.post('/api/upload_batch_of_files', (req: Request, res: Response) => void ingestBzcomb(req, res, false));
r.post('/api/upload_batch_of_files_to_server_chosen_vault', (req: Request, res: Response) => void ingestBzcomb(req, res, true));

// POST /api/bz_comb_inventory — server lists what it has for a host.
// Real 10.0.2+ client sends JSON {accountId, hguid} to api<cluster>.backblazeb2.com and production
// answers 500 when accountId is empty (docs/protocol/capture-log.md §3). The emulator shorthand {hostGuid} works too.
r.post('/api/bz_comb_inventory', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  const b = (req.body ?? {}) as Record<string, string>;
  if ('accountId' in b && !b.accountId) return res.status(500).json({ result: 'fail', reason: 'empty accountId' });
  const hostGuid = (req.get('x-bz-host') || b.hguid || b.hostGuid) as string | undefined;
  res.json({ result: 'success', hostGuid, inventory: store.combInventory(hostGuid) });
});

// POST /api2/upload_healing_report — 9.2.2.878+: the client reports fileIds it could not self-heal.
// Body (from the client's JSON template, docs/protocol/client-revisions.md §4.3):
//   {accountId, failures:[{filenameId, backupDateTime, error:{code, details:{message}}}],
//    clientVersion, clientOs, systemInfo}
// The client parses a "successful" key from the reply.
r.post('/api2/upload_healing_report', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  const b = (req.body ?? {}) as { accountId?: string; failures?: unknown; clientVersion?: string };
  if (!b.accountId) return res.status(400).json({ code: 'bad_request', message: 'required field accountId is missing', status: 400 });
  if (!Array.isArray(b.failures)) return res.status(400).json({ code: 'bad_request', message: 'required field failures is missing', status: 400 });
  store.writeClientLog(`healing_report_${b.accountId}.json`, Buffer.from(JSON.stringify(b)));
  res.json({ successful: true, numFailuresRecorded: b.failures.length });
});

// POST /api2/upload_restore_stats — 9.2.2.878+, sent by the Restore app (ApiUploadRestoreStats).
// The body shape is not recovered; the emulator stores whatever JSON arrives.
r.post('/api2/upload_restore_stats', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  store.writeClientLog('restore_stats.json', Buffer.from(JSON.stringify(req.body ?? {})));
  res.json({ successful: true });
});

async function acceptBlob(req: Request, res: Response, kind: string): Promise<void> {
  if (!(await principal(req))) { res.status(401).json({ result: 'fail' }); return; }
  const hostGuid = req.get('x-bz-host') || 'unknown';
  const buf = Buffer.isBuffer(req.body) ? req.body : Buffer.from(JSON.stringify(req.body ?? {}));
  store.writeClientLog(`${kind}_${hostGuid}.bin`, buf);
  res.json({ result: 'success', kind, bytes: buf.length });
}
r.post('/api/upload_metadata_archive', (req: Request, res: Response) => void acceptBlob(req, res, 'metadata'));
r.post('/api/upload_backup_state_extras', (req: Request, res: Response) => void acceptBlob(req, res, 'state_extras'));
r.post('/api/ul_backup_state_extras', (req: Request, res: Response) => void acceptBlob(req, res, 'state_extras'));

export default r;
