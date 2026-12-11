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
import * as livestore from './lib/livestore.ts';
import live, { setRefuseVault } from './routes/live.ts';
import glaze from './routes/glaze.ts';
import debugRoutes, { debugMiddleware, podRewrite } from './routes/debug.ts';
import restoreApp, { debugRestoreStats } from './routes/restoreapp.ts';
import catalog, { debugView as debugCatalog } from './routes/catalog.ts';
import * as authStore from './auth/store.ts';
import { config as authConfig } from './auth/router.ts';
import * as owner from './auth/owner.ts';

const TIER = process.env.BZ_TIER || 'all';
const PORT = Number(process.env.PORT || 8080);

store.init();
livestore.init();
// Owner mode, first start without a configured password: generate one (shown once, below).
const generatedOwnerPassword = TIER === 'all' && authConfig.mode === 'owner' ? owner.bootstrap(authConfig) : null;
const app = express();
app.disable('x-powered-by');
app.use(morgan(process.env.LOG_FORMAT || 'tiny'));
if (process.env.BZ_DEBUG === '1') app.use(podRewrite);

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
// Glaze extension blobs: raw bytes of any content-type, PUT only (before the JSON parsers).
app.put('/glaze/v1/blobs/*', express.raw({ type: () => true, limit: '512mb' }));
// bz_comb_inventory sends JSON labelled x-www-form-urlencoded (sic, CONFIRMED, official client).
app.use('/api/bz_comb_inventory', express.text({ type: 'application/x-www-form-urlencoded', limit: '1mb' }));
// Registration sends a JSON body labelled x-www-form-urlencoded (sic); read it as text.
app.use('/api2/at_install_time_add_host', express.text({ type: '*/*', limit: '1mb' }));
// get_b1_upload_urls does the same: JSON labelled x-www-form-urlencoded (CONFIRMED, official client).
app.use('/api2/get_b1_upload_urls', express.text({ type: 'application/x-www-form-urlencoded', limit: '1mb' }));
// The Restore App's calls also send JSON labelled x-www-form-urlencoded (sic, CONFIRMED).
app.use(['/api2/user_b1_build_file_tree', '/api/download_b1_files_from_vault', '/api2/upload_restore_stats', '/api2/list_b1_computers'],
  express.text({ type: 'application/x-www-form-urlencoded', limit: '1mb' }));
// The live control plane posts multipart/form-data; keep the raw bytes for live.ts to parse.
app.use(express.raw({ type: 'multipart/form-data', limit: '32mb' }));
app.use(express.json({ limit: '32mb' }));
app.use(express.urlencoded({ extended: true, limit: '32mb' }));

if (process.env.BZ_DEBUG === '1') { app.use(debugMiddleware); app.use(debugRoutes); }
app.get('/healthz', (_req: Request, res: Response) => res.json({ ok: true, tier: TIER }));
app.get('/', (_req: Request, res: Response) => res.json({
  service: 'backblaze-backend-emulator', tier: TIER, version: '10.0.4.1082',
  note: 'Reconstructed 1:1 API. Not affiliated with Backblaze.'
}));
// Debug state lists accounts, hosts and chunks (and the legacy store's tokens): never on by
// default, since a self-hosted server may face the internet. BZ_DEBUG=1 for tests and dev.
if (process.env.BZ_DEBUG === '1') {
  app.post('/debug/refuse-vault/:on', (req: Request, res: Response) => { setRefuseVault(req.params.on === '1'); res.json({ refusing: req.params.on === '1' }); });
  app.get('/debug/catalog/:hguid', (req: Request, res: Response) => res.json(debugCatalog(String(req.params.hguid))));
  app.get('/debug/restore-stats', (_req: Request, res: Response) => res.json(debugRestoreStats()));
  app.get('/debug/state', (_req: Request, res: Response) => res.json({ ...store.snapshot(), live: livestore.snapshot(), auth: authStore.snapshot() }));
}

// The live flow mints write tokens on the control plane and checks them at the pod, so it needs
// both planes' state: it runs in the all-in-one tier (the split tiers serve the legacy surface).
if (TIER === 'all') { app.use(catalog); app.use(live); app.use(restoreApp); app.use(glaze); }
if (TIER === 'ca' || TIER === 'all') app.use(control);
if (TIER === 'b2' || TIER === 'all') { app.use(storage); app.use(restore); }

app.use((req: Request, res: Response) =>
  res.status(404).json({ result: 'fail', reason: 'no such endpoint', path: req.path, tier: TIER }));

app.listen(PORT, '0.0.0.0', () => {
  console.log(`[bz-emulator] tier=${TIER} auth=${authConfig.mode} listening on :${PORT}`);
  if (generatedOwnerPassword) console.log(owner.banner(generatedOwnerPassword, process.env.BZ_PUBLIC_URL || `http://localhost:${PORT}`));
});
