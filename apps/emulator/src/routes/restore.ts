// restore.ts — restore + "inherit backup state" (migrate to a new Mac) + client logs.

import { Router } from 'express';
import type { Request, Response } from 'express';
import * as store from '../lib/store.ts';
import { principal } from '../lib/auth.ts';

const r: Router = Router();

// POST /api/restoreinfo — what's available to restore for a host
r.post('/api/restoreinfo', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  const hostGuid = (req.get('x-bz-host') || (req.body as Record<string, string>)?.hostGuid) as string | undefined;
  const files = store.listFilesForHost(hostGuid);
  res.json({ result: 'success', hostGuid, count: files.length,
    files: files.map(f => ({ fguid: f.fguid, name: f.name, size: f.size, sha1: f.sha1 })) });
});

// POST /api/myrestore_download — fetch one stored bzff by fguid
r.post('/api/myrestore_download', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  const b = (req.body ?? {}) as Record<string, string>;
  const fguid = b.fguid || req.get('x-bz-fguid');
  const buf = fguid ? store.readBzff(fguid) : null;
  if (!buf) return res.status(404).json({ result: 'fail', reason: 'no such fguid' });
  res.type('application/octet-stream').send(buf);
});

// POST /api/restorezipdownloadex — stream a (fake) zip of a restore selection
r.post('/api/restorezipdownloadex', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  const hostGuid = (req.get('x-bz-host') || (req.body as Record<string, string>)?.hostGuid) as string | undefined;
  res.json({ result: 'success', note: 'emulator-manifest', files: store.combInventory(hostGuid) });
});

// POST /api/cluster_restore — large restore routed to a cluster
r.post('/api/cluster_restore', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  res.json({ result: 'success', restoreId: 'restore_' + store.rand(8), cluster: 'ca000' });
});

// ---- inherit_backup_state_* ----
async function replyInfo(req: Request, res: Response, secure: boolean): Promise<void> {
  if (!(await principal(req))) { res.status(401).json({ result: 'fail' }); return; }
  res.json({ result: 'success', secure, available: true, ibsId: 'ibs_' + store.rand(6) });
}
r.post('/api/inherit_backup_state_info', (req: Request, res: Response) => void replyInfo(req, res, false));
r.post('/api/inherit_backup_state_info_secure', (req: Request, res: Response) => void replyInfo(req, res, true));
r.post('/api/inherit_backup_state_download_request', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  res.json({ result: 'success', ibsId: (req.body as Record<string, string>)?.ibsId || 'ibs_x', numBzDone: 1 });
});
r.post('/api/inherit_backup_state_download_one_bzdone', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  res.type('application/octet-stream').send(Buffer.from('bz_v5000000\temulator\tbz_done placeholder line\n'));
});
r.post('/api/inherit_backup_state_download_commit', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  res.json({ result: 'success', committed: true });
});
r.post('/api/inherit_backup_state_client_unfreeze', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  res.json({ result: 'success', unfrozen: true });
});

// ---- client logs / healing ----
r.post('/api/start_b1_client_log_upload', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  res.json({ result: 'success', logUploadId: 'log_' + store.rand(6) });
});
r.post('/api/finish_b1_client_log_upload', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  res.json({ result: 'success' });
});
r.post('/api/upload_healing_log', async (req: Request, res: Response) => {
  if (!(await principal(req))) return res.status(401).json({ result: 'fail' });
  const buf = Buffer.isBuffer(req.body) ? req.body : Buffer.from(JSON.stringify(req.body ?? {}));
  store.writeClientLog('healing.log', buf);
  res.json({ result: 'success', bytes: buf.length });
});

export default r;
