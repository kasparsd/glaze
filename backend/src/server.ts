// server.ts — entrypoint. One image, selectable tier (BZ_TIER=ca|b2|all).
//   ca  → designated-authority control cluster  (caNNN.backblaze.com)
//   b2  → storage/vault + restore              (apiNNN.backblazeb2.com)
//   all → everything in one process (handy for local dev)

import express from 'express';
import type { Request, Response } from 'express';
import morgan from 'morgan';
import * as store from './lib/store.ts';
import control from './routes/control.ts';
import storage from './routes/storage.ts';
import restore from './routes/restore.ts';

const TIER = process.env.BZ_TIER || 'all';
const PORT = Number(process.env.PORT || 8080);

store.init();
const app = express();
app.disable('x-powered-by');
app.use(morgan(process.env.LOG_FORMAT || 'tiny'));

// Binary endpoints: bzcomb uploads + state blobs come as raw octet-stream.
const RAW_PATHS = [
  '/api/upload_to_vault',
  '/api/upload_bzcomb',
  '/api/upload_batch_of_files',
  '/api/upload_batch_of_files_to_server_chosen_vault',
  '/api/upload_metadata_archive',
  '/api/upload_backup_state_extras',
  '/api/ul_backup_state_extras',
  '/api/upload_healing_log'
];
app.use(RAW_PATHS, express.raw({ type: '*/*', limit: '1gb' }));
app.use(express.json({ limit: '32mb' }));
app.use(express.urlencoded({ extended: true, limit: '32mb' }));

app.get('/healthz', (_req: Request, res: Response) => res.json({ ok: true, tier: TIER }));
app.get('/', (_req: Request, res: Response) => res.json({
  service: 'backblaze-backend-emulator', tier: TIER, version: '10.0.4.1082',
  note: 'Reconstructed 1:1 API. Not affiliated with Backblaze.'
}));
app.get('/debug/state', (_req: Request, res: Response) => res.json(store.snapshot()));

if (TIER === 'ca' || TIER === 'all') app.use(control);
if (TIER === 'b2' || TIER === 'all') { app.use(storage); app.use(restore); }

app.use((req: Request, res: Response) =>
  res.status(404).json({ result: 'fail', reason: 'no such endpoint', path: req.path, tier: TIER }));

app.listen(PORT, '0.0.0.0', () => {
  console.log(`[bz-emulator] tier=${TIER} listening on :${PORT}`);
});
