import { spawn, spawnSync, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import https from 'node:https';
import { check, seedSignin, officialStyleClient, tmp, journal, resetDebug, setFaults, fetch, URL_, BIN, waitFor, onPlatform, type Scenario } from '../lib/harness.ts';
import {
  rng, SEED, run, runKilledAfter, runDuring, runWithFailpoint, safety, converged, restoreMatches, newWatch, expectNone,
  clientDb, serverCombs, newestServerStamp, lastUploadStamp, setLastUploadStamp, health, counts,
} from '../lib/chaos.ts';

const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));
const isRoot = typeof process.getuid === 'function' && process.getuid() === 0;

const scenario: Scenario = {
  snapshotShapes: false, // faults change which requests happen
  name: 'resilience',
  about: 'a backup must never lose track of data when things go wrong: network faults (500/503, cut and lost replies, timeouts, DNS, TLS), a kill -9 at each point of a pass, a full or read-only disk, files that change or cannot be read, odd names, clock jumps, a laptop asleep mid-batch, pause/resume, two processes on one profile',
  source: 'none (faults are not in a capture); the official client\'s behaviour under them is UNKNOWN, these checks pin what Glaze does and that it never loses data or corrupts its state',
  async run() {
    await seedSignin('default');
    const c = await officialStyleClient();
    const R = rng(SEED);
    const watch = newWatch();
    const comb = process.platform === 'darwin'; // a Linux client reports no volumes, so the comb is never reached
    const src = path.join(tmp, 'res-src');
    fs.mkdirSync(src, { recursive: true });
    let n = 0;
    const add = (count = 1, size = 3000): string[] => {
      const made: string[] = [];
      for (let i = 0; i < count; i++) { const p = path.join(src, `f${n++}.bin`); fs.writeFileSync(p, R.bytes(size)); made.push(p); }
      return made;
    };
    const walk = (d: string): string[] => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)]));
    const files = (): string[] => walk(src);
    const settle = (label: string, expectPass = true): void => {
      const r = run(['backup', src], c.data);
      if (expectPass) check(r.status === 0, `${label}: the next pass ends 0`, r.out);
      expectNone(converged(c.data, c.hguid, files(), comb), `${label}: converged (every file uploaded and on the server${comb ? ', every comb the size the client recorded' : ''})`);
      expectNone(safety(c.data, c.hguid, watch), `${label}: index intact, nothing recorded uploaded is missing, no duplicate fguid, no comb shrank`);
    };
    add(3);
    let r = run(['backup', src], c.data);
    check(r.status === 0, 'baseline: a pass uploads the first files', r.out);
    expectNone(safety(c.data, c.hguid, watch), 'baseline invariants');

    // ===================================================================================================
    // 1. Network faults, by what the server does (the emulator's debug faults)
    // ===================================================================================================
    type Fault = Record<string, unknown>;
    const failing: Array<[string, Fault]> = [
      ['sync_host_info answers 503', { path: '/api/sync_host_info', status: 503 }],
      ['sync_host_info answers 500 three times', { path: '/api/sync_host_info', status: 500, times: 3 }],
      ['sync_host_info body is cut short', { path: '/api/sync_host_info', mode: 'truncate' }],
      ['get_b1_upload_urls answers 503', { path: '/api2/get_b1_upload_urls', status: 503 }],
      ['get_b1_upload_urls body is cut short', { path: '/api2/get_b1_upload_urls', mode: 'truncate' }],
      ['the upload connection is dropped', { path: '/api/upload_batch_of_files', mode: 'drop' }],
      ['the upload answer is cut short', { path: '/api/upload_batch_of_files', mode: 'truncate' }],
      ['the upload is stored but the answer never arrives (lost ack)', { path: '/api/upload_batch_of_files', mode: 'dropAfter' }],
      ['the upload answers 503', { path: '/api/upload_batch_of_files', status: 503 }],
    ];
    for (const [what, f] of failing) {
      add(2);
      await resetDebug();
      await setFaults({ faults: [{ times: 1, ...f }] });
      r = run(['backup', src], c.data);
      check(r.status !== 0, `network: ${what}: the pass fails (exit ${String(r.status)}) and says so`, r.out);
      check(counts(c.data).pending + counts(c.data).rejected >= 2, `network: ${what}: the new files stay queued or rejected for the next pass, none is called uploaded`, JSON.stringify(counts(c.data)));
      expectNone(safety(c.data, c.hguid, watch), `network: ${what}: nothing recorded uploaded is missing on the server`);
      await resetDebug();
      settle(`network: ${what}`);
    }

    // Combs, the inventory and the file check: the files are already safe, the catalog catches up.
    if (onPlatform(['darwin'], 'faults on the comb, inventory, testimony and file check (a Linux client never reaches them)')) {
      const catalog: Array<[string, Fault]> = [
        ['bz_comb_inventory answers 503', { path: '/api/bz_comb_inventory', status: 503 }],
        ['bz_comb_inventory body is cut short', { path: '/api/bz_comb_inventory', mode: 'truncate' }],
        ['upload_bzcomb answers 503', { path: '/api/upload_bzcomb', status: 503 }],
        ['upload_bzcomb is stored but the answer never arrives', { path: '/api/upload_bzcomb', mode: 'dropAfter' }],
        ['upload_bzcomb connection is dropped', { path: '/api/upload_bzcomb', mode: 'drop' }],
        ['host_testimony answers 503', { path: '/api/host_testimony', status: 503 }],
        ['filecheck body is cut short', { path: '/api/filecheck', mode: 'truncate' }],
        ['filecheck answers 503', { path: '/api/filecheck', status: 503 }],
      ];
      for (const [what, f] of catalog) {
        add(1);
        await resetDebug();
        await setFaults({ faults: [{ times: 1, ...f }] });
        r = run(['backup', src], c.data);
        check(r.status === 0 && counts(c.data).pending === 0, `network: ${what}: the files are uploaded, the pass ends 0`, r.out);
        check(/could not be sent|file check/.test(r.out) || (f.path as string).endsWith('filecheck'), `network: ${what}: the pass says the catalog was not sent and that the next pass retries`, r.out);
        expectNone(safety(c.data, c.hguid, watch), `network: ${what}: no comb shrank`);
        await resetDebug();
        settle(`network: ${what}`);
      }
    }

    // A slow server is only slow.
    add(1);
    await resetDebug();
    await setFaults({ faults: [{ path: '/api/sync_host_info', mode: 'delay', delayMs: 1500, times: 1 }, { path: '/api/upload_batch_of_files', mode: 'delay', delayMs: 1500, times: 1 }] });
    r = run(['backup', src], c.data);
    check(r.status === 0 && r.ms >= 3000, `network: a server answering 1.5 s late on sync and upload only slows the pass (${r.ms} ms)`, r.out);
    await resetDebug();
    settle('network: slow server');

    // A server that answers after the client gave up: the batch is stored, the client saw a timeout.
    add(2);
    await resetDebug();
    await setFaults({ faults: [{ path: '/api/upload_batch_of_files', mode: 'delay', delayMs: 3000, times: 1 }] });
    r = run(['backup', src], c.data, { BZCLIENT_REQUEST_TIMEOUT_SECS: '1' });
    check(r.status !== 0 && /timed out/i.test(r.out), 'network: a timeout is reported as one (the pass fails, "timed out" in the message)', r.out);
    await sleep(3500); // the server finishes the batch the client no longer waits for
    await resetDebug();
    settle('network: timeout then late acceptance');

    // DNS failure, a refused port and TLS errors: pointing the identity at other servers.
    const idPath = path.join(c.data, 'profiles', 'default', 'live-identity.json');
    const idOriginal = fs.readFileSync(idPath, 'utf8');
    const point = (host: string): void => {
      const id = JSON.parse(idOriginal) as { endpoints: Record<string, string | boolean> };
      for (const k of Object.keys(id.endpoints)) if (typeof id.endpoints[k] === 'string') id.endpoints[k] = (id.endpoints[k] as string).replace(/^http:\/\/[^/]+/, host);
      fs.writeFileSync(idPath, JSON.stringify(id), { mode: 0o600 });
    };
    const port = new URL(URL_).port;
    const bad: Array<[string, string, RegExp]> = [
      ['DNS failure', 'http://glaze-no-such-host.invalid', /dns error|lookup|resolve|not known/i],
      ['a refused connection', 'http://127.0.0.1:1', /refused/i],
      ['TLS to a server that does not speak TLS', `https://127.0.0.1:${port}`, /InvalidContentType|corrupt|tls|handshake|certificate/i],
    ];
    // A TLS server with a certificate nobody trusts (when openssl is there to make one).
    let tlsServer: https.Server | null = null;
    try {
      const dir = path.join(tmp, 'tls');
      fs.mkdirSync(dir, { recursive: true });
      execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-subj', '/CN=127.0.0.1', '-keyout', path.join(dir, 'k.pem'), '-out', path.join(dir, 'c.pem')], { stdio: 'ignore' });
      tlsServer = https.createServer({ key: fs.readFileSync(path.join(dir, 'k.pem')), cert: fs.readFileSync(path.join(dir, 'c.pem')) }, (_q, s) => { s.end('hello'); });
      await new Promise<void>((res) => tlsServer!.listen(0, '127.0.0.1', res));
      bad.push(['a certificate nobody trusts', `https://127.0.0.1:${(tlsServer.address() as { port: number }).port}`, /certificate|UnknownIssuer|unknown issuer|not trusted/i]);
    } catch { check(true, 'skipped: the untrusted certificate (openssl is not available)'); }
    const upBefore = counts(c.data).uploaded;
    for (const [what, host, why] of bad) {
      add(1);
      point(host);
      // Async: this process also runs the TLS server, which must be able to answer.
      r = (await runDuring(['backup', src], c.data, {}, 0, () => undefined)) as typeof r;
      check(r.status !== 0 && why.test(r.out), `network: ${what}: the pass fails and the message names the cause`, r.out);
      check(counts(c.data).uploaded >= upBefore && counts(c.data).pending + counts(c.data).rejected >= 1, `network: ${what}: the new file stays queued`, JSON.stringify(counts(c.data)));
      fs.writeFileSync(idPath, idOriginal, { mode: 0o600 });
      settle(`network: ${what}`);
    }
    tlsServer?.close();

    // ===================================================================================================
    // 2. A kill -9 at each point of a pass, then the next pass
    // ===================================================================================================
    const points = ['scan.walked', 'scan.before_commit', 'seal.batch', 'seal.done', 'batch.accepted', 'commit.before', 'batch.committed', ...(comb ? ['comb.before', 'comb.sent'] : [])];
    for (const point of points) {
      add(2);
      const k = runWithFailpoint(['backup', src], c.data, `${point}=kill@1`);
      check(k.killed && k.reached.includes(point), `process: kill -9 at ${point}: the process died there`, `${String(k.status)} ${String(k.signal)} reached=${k.reached.join(',')}\n${k.out}`);
      expectNone(safety(c.data, c.hguid, watch), `process: after kill -9 at ${point}: index intact, nothing recorded uploaded is missing, no duplicate fguid`);
      settle(`process: after kill -9 at ${point}`);
    }
    // Killed twice in a row, then once more during the repair.
    add(3);
    runWithFailpoint(['backup', src], c.data, 'batch.accepted=kill@1');
    runWithFailpoint(['backup', src], c.data, 'batch.committed=kill@1');
    const third = await runKilledAfter(['backup', src], c.data, 400);
    expectNone(safety(c.data, c.hguid, watch), `process: three kills in a row (the last at 400 ms: ${third.killed ? 'killed' : 'finished'})`);
    settle('process: three kills in a row');

    // The stamp of a batch is in the index before the batch is sent: the pod may accept it and the
    // process die before anything is recorded, and the next pass must start past that stamp.
    add(2);
    const held = await runDuring(['backup', src], c.data, { BZCLIENT_FAILPOINTS: 'batch.accepted=sleep:30000' }, 3500, () => {
      const mark = lastUploadStamp(c.data);
      const onServer = newestServerStamp(c.hguid);
      check(mark !== null && mark >= onServer, `process: while a batch the pod has accepted is not yet recorded, the index already holds its stamp (mark ${String(mark)} >= server ${onServer})`);
    }, 500);
    check(held.killed, 'process: that pass was killed while the accepted batch was unrecorded', held.out);
    settle('process: killed with an accepted, unrecorded batch');

    // ===================================================================================================
    // 3. The local machine
    // ===================================================================================================
    // A full disk, as SQLite reports it: the index cannot grow.
    {
      const pages = clientDb(c.data, (db) => Number((db.prepare('PRAGMA page_count').get() as { page_count: number }).page_count));
      add(40, 1500);
      r = run(['backup', src], c.data, { BZCLIENT_DB_MAX_PAGES: String(pages) });
      check(r.status !== 0 && /full/i.test(r.out), 'local: a full disk under the index fails the pass with "database or disk is full", not a panic or a hang', r.out);
      expectNone(safety(c.data, c.hguid, watch), 'local: after the index could not grow: intact, nothing recorded uploaded is missing');
      settle('local: index disk full');
    }
    // A full disk under the bz_done log: the upload stands, the log is written by the next pass.
    {
      add(2);
      r = run(['backup', src], c.data, { BZCLIENT_FAILPOINTS: 'bzdone.write=enospc' });
      check(r.status === 0 && /No space left|bz_done log files are behind/.test(r.out), 'local: a full disk under the bz_done log does not fail the upload, and the pass says the log is behind', r.out);
      check(health(c.data).some((h) => h.condition === 'bzdone'), 'local: health reports the bz_done problem while the log is behind');
      settle('local: log disk full');
      check(!health(c.data).some((h) => h.condition === 'bzdone'), 'local: the problem is gone once the log is written');
    }
    // A power cut can leave zero bytes at the end of the day's log; it must not freeze the log.
    {
      const dir = path.join(c.data, 'profiles', 'default', 'bzdata', 'bzbackup', 'bzdatacenter');
      const day = fs.readdirSync(dir).filter((f) => /^bz_done_\d{8}_0\.dat$/.test(f)).sort().at(-1)!;
      fs.appendFileSync(path.join(dir, day), Buffer.alloc(37));
      add(2);
      settle('local: a zero-byte tail in the bz_done file');
      check(!health(c.data).some((h) => h.condition === 'bzdone'), 'local: no bz_done problem is left after the zero-byte tail was cut');
    }
    // A read-only data directory: refused cleanly, nothing damaged, fine again once writable.
    if (isRoot) check(true, 'skipped: a read-only data directory (root can write anywhere)');
    else {
      add(1);
      spawnSync('chmod', ['-R', 'a-w', c.data]);
      r = run(['backup', src], c.data);
      const st = run(['status', '--all'], c.data);
      spawnSync('chmod', ['-R', 'u+w', c.data]);
      check(r.status !== 0 && /read-?only|denied|cannot write/i.test(r.out) && !/panick/i.test(r.out), 'local: a read-only data directory fails the pass with a clear message', r.out);
      check(st.status === 0 && /registered/.test(st.out), 'local: status still reads a read-only data directory', st.out);
      settle('local: after the data directory was read-only');
    }
    // A file that cannot be read: named, the others go, picked up when the permission returns.
    if (isRoot) check(true, 'skipped: a permission-denied file (root can read anything)');
    else {
      const locked = path.join(src, 'locked.txt');
      fs.writeFileSync(locked, 'private');
      fs.chmodSync(locked, 0);
      add(2);
      r = run(['backup', src], c.data);
      check(r.status === 0 && /could not be read/.test(r.out) && r.out.includes('locked.txt') && !/changed during upload/.test(r.out), 'local: a permission-denied file is named in the pass output, not reported as "changed during upload"', r.out);
      const h = health(c.data).find((x) => x.condition === 'unreadable');
      check(!!h && h.detail.includes('locked.txt'), 'local: health names the unreadable file and why', JSON.stringify(health(c.data)));
      check(counts(c.data).pending === 1, 'local: only the unreadable file stays queued', JSON.stringify(counts(c.data)));
      fs.chmodSync(locked, 0o644);
      settle('local: once the permission is back');
      check(!health(c.data).some((x) => x.condition === 'unreadable'), 'local: the unreadable condition is gone once the file is read');
    }
    // Files that change while they are read: grow, shrink, vanish, are replaced with the mtime put back.
    {
      const victims = ['grow', 'shrink', 'vanish', 'same size, same mtime'].map((w) => { const p = path.join(src, `changing-${w.replace(/\W+/g, '-')}.bin`); fs.writeFileSync(p, R.bytes(200_000)); return [w, p] as const; });
      for (const [how, p] of victims) {
        const before = fs.statSync(p);
        const k = await runDuring(['backup', src], c.data, { BZCLIENT_FAILPOINTS: 'seal.batch=sleep:2500' }, 1200, () => {
          if (how === 'grow') fs.appendFileSync(p, R.bytes(100_000));
          else if (how === 'shrink') fs.truncateSync(p, 1000);
          else if (how === 'vanish') fs.rmSync(p);
          else { fs.writeFileSync(p, R.bytes(200_000)); fs.utimesSync(p, before.atime, before.mtime); }
        });
        check(k.status === 0 || k.status === 1, `local: a file that ${how} while it is read: the pass ends cleanly (exit ${String(k.status)})`, k.out);
        expectNone(safety(c.data, c.hguid, watch), `local: file ${how} during the read: nothing recorded uploaded is missing`);
        settle(`local: file ${how} during the read`);
      }
      const keep = files();
      expectNone(await restoreMatches(c.hguid, src, keep, path.join(tmp, 'res-restore-1')), `local: the ${keep.length} files that changed under the reader restore byte for byte as they are now`);
    }
    // Odd names. Tabs and newlines can't sit in a bz_done line (how the official client writes
    // them is UNKNOWN): the file is uploaded and recorded, the log skips it and health says so.
    {
      const odd = ['emoji-\u{1F600}.txt', 'é-combining.txt', 'rtl-שלום.txt', ' lead and trail ', 'back\\slash.txt', 'quote"q.txt', `${'a'.repeat(200)}.txt`, 'dir sep/inner.txt'];
      const strange = ['new\nline.txt', 'tab\there.txt', 'cr\rhere.txt', 'dir\nnl/inner.txt'];
      for (const name of [...odd, ...strange]) { const p = path.join(src, name); fs.mkdirSync(path.dirname(p), { recursive: true }); fs.writeFileSync(p, `content of ${JSON.stringify(name)}`); }
      r = run(['backup', src], c.data);
      check(r.status === 0, 'names: files with Unicode, spaces, quotes, backslashes, newlines and tabs in their names upload', r.out);
      expectNone(converged(c.data, c.hguid, files(), comb), 'names: every one of them is recorded as uploaded and is on the server');
      check(health(c.data).some((h) => h.condition === 'bzdone' && /tab or newline/.test(h.detail)), 'names: the paths the log cannot hold are counted in health, not silently dropped', JSON.stringify(health(c.data)));
      const again = run(['backup', src], c.data);
      check(again.status === 0 && /nothing to do/.test(again.out), 'names: a second pass has nothing to do (no loop over the odd names)', again.out);
      expectNone(safety(c.data, c.hguid, watch), 'names: invariants');
      // restore-account reads a backslash as a path separator (Windows paths), so that name is not asked for.
      const logged = files().filter((f) => !/[\n\t\r\\]/.test(f.slice(src.length)));
      expectNone(await restoreMatches(c.hguid, src, logged, path.join(tmp, 'res-restore-2')), `names: the ${logged.length} files whose names a log line can hold restore through the account`);
    }
    // The clock. A pass cannot be run at another time, so the index is left as a client whose clock
    // ran ahead would leave it (the mark of the newest stamp), and the real clock is then "back".
    for (const [what, hours] of [['6 hours ahead', 6], ['30 hours ahead (a day later)', 30]] as const) {
      const now = Math.floor(Date.now() / 1000);
      setLastUploadStamp(c.data, now + hours * 3600);
      add(2);
      r = run(['backup', src], c.data);
      check(r.status === 0, `clock: a clock that was ${what} and is back: the pass still uploads`, r.out);
      check((lastUploadStamp(c.data) ?? 0) >= now + hours * 3600, `clock: stamps never go back below the newest one issued (${what})`);
      settle(`clock: after a clock ${what}`);
      add(1);
      settle(`clock: a second pass after a clock ${what}`);
    }
    // A laptop that sleeps mid-batch: the sealed batch waits, the session expires meanwhile.
    {
      add(3);
      const k = await runDuring(['backup', src], c.data, { BZCLIENT_FAILPOINTS: 'seal.done=sleep:2500' }, 1200, async () => { await fetch(`${URL_}/debug/expire-tokens`, { method: 'POST' }); });
      check(k.status !== 0 && /NOT FINISHED/.test(k.out), 'sleep: a session that expired while the machine slept fails the pass with "NOT FINISHED", nothing recorded', k.out);
      expectNone(safety(c.data, c.hguid, watch), 'sleep: nothing recorded uploaded is missing');
      settle('sleep: after the machine woke');
      add(2);
      const long = await runDuring(['backup', src], c.data, { BZCLIENT_FAILPOINTS: 'batch.accepted=sleep:3000' }, 0, () => undefined);
      check(long.status === 0, 'sleep: a pass that stalls for 3 s between the pod accepting a batch and recording it still ends 0', long.out);
      settle('sleep: a pause between accept and record');
    }

    // ===================================================================================================
    // 4. The daemon, and two processes on one profile
    // ===================================================================================================
    {
      const logPath = path.join(tmp, 'resilience-daemon.log');
      const startDaemon = (env: Record<string, string> = {}): ReturnType<typeof spawn> => {
        const log = fs.openSync(logPath, 'a');
        return spawn(BIN, ['--data', c.data, 'daemon'], { stdio: ['ignore', log, log], env: { ...process.env, BZ_PASSWORD: '', BZ_CODE: '', BZCLIENT_SERVER: '', ...env } });
      };
      const status = (): { daemon: { state: string; paused: boolean; running: boolean }; backups: Array<{ files: number; uploaded: number; pending: number }> } =>
        JSON.parse(run(['status', '--all', '--json'], c.data).out);
      const stopped = (d: ReturnType<typeof spawn>): Promise<void> => new Promise((res) => { if (d.exitCode !== null || d.signalCode !== null) res(); else d.once('exit', () => res()); });

      let d = startDaemon({ BZCLIENT_FAILPOINTS: 'seal.done=sleep:3500' });
      const idle = await waitFor('the daemon to be idle', () => { const s = status(); return s.daemon.running && s.daemon.state === 'idle' && s; }, 30_000);
      check(idle !== false, 'daemon: starts and goes idle');
      r = run(['daemon'], c.data);
      check(r.status !== 0 && /already running/.test(r.out), 'daemon: a second daemon on the same data directory is refused', r.out);

      // Pause while a batch is in flight: it finishes, nothing new starts, resume picks up the rest.
      add(50, 2000);
      const busy = await waitFor('the daemon to start a pass', () => { const s = status(); return s.daemon.state !== 'idle' && s.daemon.state !== 'paused' && s; }, 30_000);
      check(busy !== false, `daemon: starts a pass when files appear (${busy ? busy.daemon.state : 'never'})`);
      r = run(['pause'], c.data);
      check(r.status === 0 && /paused/.test(r.out), 'daemon: pause while a batch is in flight', r.out);
      const afterPause = add(3);
      void afterPause;
      await sleep(6500);
      let s = status();
      check(s.daemon.paused && s.backups[0]!.pending > 0 && s.backups[0]!.uploaded > 0, `daemon: the batch in flight finished, the rest waits while paused (${s.backups[0]!.uploaded} uploaded, ${s.backups[0]!.pending} pending)`, JSON.stringify(s));
      expectNone(safety(c.data, c.hguid, watch), 'daemon: invariants while paused');
      r = run(['resume'], c.data);
      const done = await waitFor('the daemon to finish after resume', () => { const x = status(); return !x.daemon.paused && x.backups[0]!.pending === 0 && x.daemon.state === 'idle' && x; }, 60_000);
      check(done !== false, 'daemon: resume uploads everything that waited', JSON.stringify(status()));
      expectNone(converged(c.data, c.hguid, files(), false), 'daemon: after resume every file is uploaded and on the server');

      // A manual backup while the daemon is mid-pass waits for it (backup.lock) and finds nothing left to send.
      add(25, 2000);
      await waitFor('the daemon to start a pass', () => { const x = status(); return x.daemon.state !== 'idle' && x.daemon.state !== 'paused' && x; }, 30_000);
      const uploadsBefore = (await journal()).filter((e) => e.path === '/api/upload_batch_of_files' && e.status === 200).length;
      const manual = run(['backup', src], c.data);
      check(manual.status === 0, 'daemon: a manual backup during the daemon\'s pass waits for backup.lock and ends 0', manual.out);
      await waitFor('the daemon to be idle', () => status().daemon.state === 'idle', 30_000);
      const uploadsAfter = (await journal()).filter((e) => e.path === '/api/upload_batch_of_files' && e.status === 200).length;
      check(uploadsAfter - uploadsBefore <= 2, `daemon: the files were sent once, by whichever got the lock (${uploadsAfter - uploadsBefore} batches for 25 small files)`);
      expectNone(converged(c.data, c.hguid, files(), false), 'daemon: daemon plus manual backup: every file uploaded once and on the server');
      expectNone(safety(c.data, c.hguid, watch), 'daemon: daemon plus manual backup: invariants');

      // kill -9 on the daemon in the middle of a batch: status says stopped, a new daemon finishes the work.
      add(30, 2000);
      await waitFor('the daemon to start a pass', () => { const x = status(); return x.daemon.state !== 'idle' && x.daemon.state !== 'paused' && x; }, 30_000);
      d.kill('SIGKILL');
      await stopped(d);
      check(!status().daemon.running, 'daemon: after kill -9 status says it is not running');
      expectNone(safety(c.data, c.hguid, watch), 'daemon: after kill -9 mid-pass: invariants');
      d = startDaemon();
      const back = await waitFor('the new daemon to finish', () => { const x = status(); return x.daemon.running && x.daemon.state === 'idle' && x.backups[0]!.pending === 0 && x; }, 60_000);
      check(back !== false, 'daemon: a new daemon takes over and uploads what the killed one left', JSON.stringify(status()));
      d.kill('SIGTERM');
      await stopped(d);
      settle('daemon: after the restart');

      // Two manual passes at once on one profile.
      add(20, 2000);
      const go = (): Promise<{ status: number | null; out: string }> => new Promise((res) => {
        const p = spawn(BIN, ['--data', c.data, 'backup', src], { env: { ...process.env, BZ_PASSWORD: '', BZ_CODE: '', BZCLIENT_SERVER: '', BZCLIENT_FAILPOINTS: 'seal.batch=sleep:1200' } });
        let out = '';
        p.stdout.on('data', (x: Buffer) => { out += x.toString(); });
        p.stderr.on('data', (x: Buffer) => { out += x.toString(); });
        p.on('exit', (code) => res({ status: code, out }));
      });
      await resetDebug();
      const [a, b] = await Promise.all([go(), go()]);
      check(a.status === 0 && b.status === 0, 'lock: two backups started together on one profile both end 0', `${a.out}\n---\n${b.out}`);
      const sent = (await journal()).filter((e) => e.path === '/api/upload_batch_of_files' && e.status === 200).length;
      check(sent === 1, `lock: the batch was sent once, not twice (${sent})`);
      settle('lock: two backups at once');
    }

    const keep = files().filter((f) => !/[\n\t\r\\]/.test(f.slice(src.length)));
    expectNone(await restoreMatches(c.hguid, src, keep, path.join(tmp, 'res-restore-3')), `end: all ${keep.length} files restore through the account byte for byte`);
    check(!comb || serverCombs(c.hguid).size > 0, 'end: the server holds the catalog');
  },
};
export default scenario;
