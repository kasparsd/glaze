import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { inflateSync, crc32 } from 'node:zlib';
import { DatabaseSync } from 'node:sqlite';
import * as H from '../lib/harness.ts';
import { BIN, ROOT, OWNER_PASSWORD, OWNER_TOTP_SECRET, URL_, check, bz, fetch, state, tmp, tree, photos, dataDir, nextTotp, identity, writeToken, chunkRows, chunkIds, sameBytes, statusJson, waitFor, defaultBackup, startServer, stopServer, makeFixtures, seedSignin, type Scenario, type TestIdentity, type StatusJson } from '../lib/harness.ts';

let daemon: ChildProcess | null = null;
async function checkDaemon(): Promise<void> {
  const logPath = path.join(tmp, 'daemon.log');
  const log = fs.openSync(logPath, 'w');
  daemon = spawn(BIN, ['--data', state, 'daemon'], {
    env: { ...process.env, BZ_PASSWORD: '', BZ_CODE: '', BZCLIENT_SERVER: '', BZ_RECOVERY_KEY: '' },
    stdio: ['ignore', log, log],
  });
  const exited = new Promise<number | null>((resolve) => daemon!.once('exit', (code) => resolve(code)));
  const dump = () => fs.readFileSync(logPath, 'utf8');

  const settled = await waitFor('daemon idle after its first passes', () => {
    const j = statusJson();
    return j.daemon.running && j.daemon.state === 'idle'
      && (j.daemon.backups ?? []).length >= 2 && (j.daemon.backups ?? []).every((b) => b.last_pass_at !== null) && j;
  });
  check(settled !== false, 'daemon: status --json shows running, idle, every backup has had a pass', dump());
  if (!settled) return;
  check(settled.v === 1 && settled.daemon.pid === daemon.pid && !settled.daemon.paused, 'daemon: pid and paused flag in the JSON');

  let r = bz(['daemon']);
  check(!r.ok && r.out.includes('already running'), 'a second daemon on the same data dir is refused', r.out);

  // An event-driven pass: no backup command, just a new file in the watched tree.
  const before = defaultBackup(settled);
  const added = path.join(tree, 'added-while-running.txt');
  fs.writeFileSync(added, 'created while the daemon watches\n' + crypto.randomBytes(2000).toString('hex'));
  const uploaded = await waitFor('the daemon to upload the new file', () => {
    const j = statusJson();
    const b = defaultBackup(j);
    return b.uploaded > before.uploaded && b.pending === 0 && j.daemon.state === 'idle'
      && (b.last_backup_at ?? 0) > (before.last_backup_at ?? 0) && b;
  });
  check(uploaded !== false, 'daemon: new file uploaded by an event-driven pass (pending 0, last_backup_at advanced)', JSON.stringify(statusJson().backups) + '\n' + dump());
  // The daemon throttles catalog publication (default: once per 15 min), so the upload leaves
  // it pending; that is reported but is not a health condition yet.
  const throttled = defaultBackup(statusJson()) as unknown as { catalog_pending?: boolean; health: Array<{ condition: string }> };
  check(throttled.catalog_pending === true && !throttled.health.some((h) => h.condition === 'catalog'),
    'daemon: the catalog is held back by the throttle (pending, not a health condition)', JSON.stringify(throttled));
  const restoredAdded = path.join(tmp, 'restored-added.txt');
  // FSEvents reports canonical paths (/private/var/... for a /var/... tmpdir); restore canonicalizes
  // the plain tree path the same way.
  r = bz(['restore', added, '--to', restoredAdded]);
  check(r.ok && sameBytes(restoredAdded, added), 'daemon-uploaded file restores byte-exact', r.out);
  if (!uploaded) return;

  // Pause: the change is noticed (pending) but no pass starts.
  r = bz(['pause']);
  check(r.ok && r.out.includes('paused'), 'pause prints the new state', r.out);
  const paused = await waitFor('the daemon to report paused', () => {
    const j = statusJson();
    return j.daemon.paused && j.daemon.state === 'paused' && j;
  }, 15_000);
  check(paused !== false, 'daemon: state paused while D/paused exists', JSON.stringify(statusJson().daemon));
  const held = path.join(tree, 'added-while-paused.txt');
  fs.writeFileSync(held, 'created while paused\n' + crypto.randomBytes(2000).toString('hex'));
  const queued = await waitFor('the paused daemon to notice the change', () => {
    const b = defaultBackup(statusJson());
    return b.pending === 1 && b;
  }, 20_000);
  check(queued !== false, 'daemon: paused, the new file is queued as pending');
  await new Promise((resolve) => setTimeout(resolve, 6000));
  const stillHeld = defaultBackup(statusJson());
  check(stillHeld.pending === 1 && stillHeld.uploaded === uploaded.uploaded, 'daemon: stays pending while paused', JSON.stringify(stillHeld));

  r = bz(['resume']);
  check(r.ok && r.out.includes('resumed'), 'resume prints the new state', r.out);
  const resumed = await waitFor('the daemon to upload after resume', () => {
    const j = statusJson();
    const b = defaultBackup(j);
    return b.pending === 0 && b.uploaded > uploaded.uploaded && j.daemon.state === 'idle' && !j.daemon.paused && b;
  });
  check(resumed !== false, 'daemon: uploads the held file after resume', JSON.stringify(statusJson().backups) + '\n' + dump());
  const restoredHeld = path.join(tmp, 'restored-held.txt');
  r = bz(['restore', held, '--to', restoredHeld]);
  check(r.ok && sameBytes(restoredHeld, held), 'file held by pause restores byte-exact', r.out);

  // Clean stop on SIGTERM.
  daemon.kill('SIGTERM');
  const code = await Promise.race([exited, new Promise<string>((resolve) => setTimeout(() => resolve('timeout'), 20_000))]);
  check(code === 0, 'daemon exits 0 on SIGTERM', `exit: ${String(code)}\n${dump()}`);
  const stopped = statusJson();
  check(!stopped.daemon.running && stopped.daemon.state === 'stopped' && stopped.daemon.pid === null, 'daemon: status shows running false after SIGTERM', JSON.stringify(stopped.daemon));
  daemon = null;
  const flushed = defaultBackup(stopped) as unknown as { catalog_pending?: boolean };
  check(flushed.catalog_pending === false, 'daemon: a clean shutdown publishes the pending catalog', JSON.stringify(flushed));
}

/** A daemon with one source missing still backs up the present one and reports the absent one. */
async function checkMissingSource(): Promise<void> {
  const ssd = path.join(tmp, 'ssd');
  fs.mkdirSync(ssd, { recursive: true });
  fs.writeFileSync(path.join(ssd, 'x.txt'), 'on the drive\n');
  let r = bz(['--profile', 'photos', 'backup', photos, ssd]);
  check(r.ok, 'photos: a second source is recorded and backed up', r.out);
  fs.rmSync(ssd, { recursive: true });
  const logPath = path.join(tmp, 'daemon-missing.log');
  const log = fs.openSync(logPath, 'w');
  daemon = spawn(BIN, ['--data', state, 'daemon'], {
    env: { ...process.env, BZ_PASSWORD: '', BZ_CODE: '', BZCLIENT_SERVER: '', BZ_RECOVERY_KEY: '' },
    stdio: ['ignore', log, log],
  });
  const exited = new Promise<number | null>((resolve) => daemon!.once('exit', (code) => resolve(code)));
  const photosOf = (j: StatusJson) => j.backups.find((b) => b.name === 'photos') as unknown as { uploaded: number; pending: number; absent_sources: Array<{ path: string; label: string }>; health: Array<{ condition: string; kind: string }> };
  const ready = await waitFor('the daemon to settle with a source missing', () => {
    const j = statusJson();
    return j.daemon.running && j.daemon.state === 'idle' && photosOf(j).absent_sources.length === 1 && j;
  });
  check(ready !== false, 'daemon: starts with one source missing and reports it in absent_sources', fs.readFileSync(logPath, 'utf8'));
  // The daemon arms its watcher before the startup scan and logs "watching" once it is armed, so a
  // write from here on is either seen by the scan or queued by the watcher.
  const armed = ready && await waitFor('the photos watcher to start', () => /\[photos\] watching /.test(fs.readFileSync(logPath, 'utf8')), 20_000);
  if (ready && armed) {
    const before = photosOf(ready).uploaded;
    fs.writeFileSync(path.join(photos, 'while-ssd-away.txt'), 'present source keeps backing up\n' + crypto.randomBytes(500).toString('hex'));
    const up = await waitFor('the present source to upload', () => {
      const b = photosOf(statusJson());
      return b.uploaded > before && b.pending === 0 && b;
    });
    check(up !== false, 'daemon: the present source uploads while the other is missing', fs.readFileSync(logPath, 'utf8'));
    const h = photosOf(statusJson()).health.find((c) => c.condition === 'drive_absent');
    check(h?.kind === 'info', 'an absent source within the grace period is an info condition', JSON.stringify(photosOf(statusJson()).health));
  }
  daemon.kill('SIGTERM');
  await Promise.race([exited, new Promise((resolve) => setTimeout(resolve, 20_000))]);
  daemon = null;
}


const scenario: Scenario = {
  name: 'daemon',
  about: 'the backup daemon: event-driven passes, pause and resume, SIGTERM, and a missing source',
  source: 'none (client scheduling is Glaze-only; the uploads it makes follow the pass shapes)',
  async run() {
    makeFixtures();
    await seedSignin('default');
    let r = bz(['backup', tree]);
    check(r.ok, 'seed: default backs up its tree', r.out);
    await seedSignin('photos', 'e2e-photos');
    r = bz(['--profile', 'photos', 'backup', photos]);
    check(r.ok, 'seed: photos backs up its folder', r.out);
    await checkDaemon();
    await checkMissingSource();
  },
  async cleanup() { daemon?.kill('SIGKILL'); },
};
export default scenario;
