// storage.ts — the B2 storage tier (apiNNN.backblazeb2.com) + vault uploads.

import { Router } from 'express';
import type { Request, Response } from 'express';
import * as store from '../lib/store.ts';
import { decodeBzcomb, decodeBzff, bzffSha1 } from '../lib/bzformat.ts';
import { principal } from '../lib/auth.ts';

const r: Router = Router();

// POST /api/filecheck — "is this file already stored?" (dedup / skip)
r.post('/api/filecheck', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  const b = (req.body ?? {}) as Record<string, string>;
  const sha1 = b.sha1 || b.fileSHA1;
  const clean = sha1 ? store.hasFileSha1(sha1) : false;
  res.type('application/xml').send(
    `<?xml version="1.0" encoding="UTF-8"?>
<filecheck file_check_is_clean="${clean ? 'TRUE' : 'FALSE'}" failure_reason="" />`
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
    // The plaintext content SHA-1 is carried in the fguid (chars 41..80),
    // which is also the key `filecheck` dedups on. Index by that.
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

// POST /api/bz_comb_inventory — server lists what it has for a host
r.post('/api/bz_comb_inventory', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  const hostGuid = (req.get('x-bz-host') || (req.body as Record<string, string>)?.hostGuid) as string | undefined;
  res.json({ result: 'success', hostGuid, inventory: store.combInventory(hostGuid) });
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
