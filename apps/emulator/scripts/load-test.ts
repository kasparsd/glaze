// load-test.ts — drives a real server process through the real batch path
// (POST /api/upload_batch_of_files: decode, validate, store) with synthetic bz_many_files_2
// batches, and records throughput and memory as the number of stored records grows.
//
//   node scripts/load-test.ts                              # 300,000 chunk records, ~10 GB
//   LOAD_FILES=20000 LOAD_AVG_KB=4 node scripts/load-test.ts
//
// Environment:
//   LOAD_FILES      chunk records to upload                  (default 300000)
//   LOAD_MIN_KB / LOAD_MAX_KB  chunk payload size range      (default 4 / 62: mean ~33 KB, 10 GB at 300k)
//   LOAD_BATCH      records per batch                        (default 100)
//   LOAD_SAMPLE     sample every N records                   (default 10000)
//   LOAD_DIR        scratch directory                        (default <os tmp>/glaze-load-test)
//   LOAD_SERVER     emulator checkout to run (cwd of `node src/server.ts`; default this one).
//                   Point it at a copy of an older commit to compare stores.
//   LOAD_LABEL      label for the output                     (default "sqlite")
//   LOAD_OUT        write the samples as JSON here
//   LOAD_MAX_SECS   stop early after this many wall seconds and report what was reached (default: no limit)
//   LOAD_KEEP=1     keep the data directory afterwards
//
// Time spent generating batches is excluded: records/s is records divided by time the server
// took to answer. RSS and CPU are the server process's, from ps.

import { spawn, spawnSync } from 'node:child_process';
import type { ChildProcess } from 'node:child_process';
import { createServer } from 'node:net';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { buildBzffChunk, BZFF_FLAG, BZFF_PAYLOAD_TERMINATOR, encodeBzmany2, framePayload, type Bzmany2Entry } from '@glaze/protocol-ts/src/bzmany2.ts';
import { makeProdFguid } from '@glaze/protocol-ts/src/bzformat.ts';

const HERE = path.resolve(import.meta.dirname, '..');
const FILES = Number(process.env.LOAD_FILES || 300_000);
const MIN_KB = Number(process.env.LOAD_MIN_KB || 4);
const MAX_KB = Number(process.env.LOAD_MAX_KB || 62);
const BATCH = Number(process.env.LOAD_BATCH || 100);
const SAMPLE = Number(process.env.LOAD_SAMPLE || 10_000);
const DIR = process.env.LOAD_DIR || path.join(os.tmpdir(), 'glaze-load-test');
const SERVER = path.resolve(process.env.LOAD_SERVER || HERE);
const LABEL = process.env.LOAD_LABEL || 'sqlite';
const OUT = process.env.LOAD_OUT;
const KEEP = process.env.LOAD_KEEP === '1';
const MAX_SECS = Number(process.env.LOAD_MAX_SECS || 0);
const PASSWORD = 'load-test-pw';

type J = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

const freePort = (): Promise<number> => new Promise((resolve) => {
  const s = createServer().listen(0, '127.0.0.1', () => { const p = (s.address() as { port: number }).port; s.close(() => resolve(p)); });
});

async function post(url: string, p: string, body: unknown): Promise<J> {
  const res = await fetch(url + p, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
  return (await res.json()) as J;
}

/** RSS (MiB) and cumulative CPU seconds of a process, from ps. */
function ps(pid: number): { rssMiB: number; cpuS: number } {
  const o = spawnSync('ps', ['-o', 'rss=,time=', '-p', String(pid)], { encoding: 'utf8' }).stdout.trim().split(/\s+/);
  const t = (o[1] ?? '0').split(':').map(Number);
  const cpuS = t.reduce((a, v) => a * 60 + v, 0);
  return { rssMiB: Number(o[0]) / 1024, cpuS };
}
const dirBytes = (p: string): number => {
  let n = 0;
  for (const e of fs.readdirSync(p, { withFileTypes: true })) {
    const f = path.join(p, e.name);
    n += e.isDirectory() ? dirBytes(f) : fs.statSync(f).size;
  }
  return n;
};

fs.rmSync(DIR, { recursive: true, force: true });
const data = path.join(DIR, 'data');
fs.mkdirSync(data, { recursive: true });

const port = await freePort();
const clean = { ...process.env };
for (const k of Object.keys(clean)) if (k.startsWith('BZ_') && k !== 'BZ_VAULT_FSYNC' && k !== 'BZ_SQLITE_SYNC') delete clean[k]; // keep the durability knobs under test
const proc: ChildProcess = spawn(process.execPath, ['--disable-warning=ExperimentalWarning', 'src/server.ts'], {
  cwd: SERVER,
  env: { ...clean, BZ_TIER: 'all', BZ_AUTH_MODE: 'owner', BZ_OWNER_PASSWORD: PASSWORD, PORT: String(port), BZ_DATA_DIR: data, LOG_FORMAT: 'none' },
  stdio: ['ignore', 'ignore', 'inherit'],
});
const url = `http://127.0.0.1:${port}`;
const stop = async (): Promise<void> => { if (proc.exitCode === null) { const x = new Promise((r) => proc.once('exit', r)); proc.kill(); await x; } };
let exitCode = 0;
try {
  for (let i = 0; ; i++) {
    try { if ((await fetch(`${url}/healthz`)).ok) break; } catch { /* not up yet */ }
    if (i > 100) throw new Error('server did not start');
    await new Promise((r) => setTimeout(r, 100));
  }

  // sign in, register a host, get a write token and an upload target
  const c = await post(url, '/b2api/v1/b2_create_session', {
    identity: { identityType: 'accountEmail', email: 'owner@example.test' }, clientInfo: { deviceName: 'load-test', clientType: 'com/backblaze/backup/win' },
  });
  const r = await post(url, '/b2api/v1/b2_present_credentials', {
    credentials: { credentialsType: 'password', password: PASSWORD }, infoRequested: ['accountProfile'], authToken: c.authToken,
  });
  const session = r.authToken as string, accountId = r.info.accountProfile.accountId as string;
  const hguid = 'e'.repeat(24);
  const a = await fetch(`${url}/api2/at_install_time_add_host`, {
    method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded', authorization: session },
    body: JSON.stringify({ accountId, hguid, nqhostHex: Buffer.from('load').toString('hex'), privateKey: '-----BEGIN RSA PRIVATE KEY-----\nMIIB\n-----END RSA PRIVATE KEY-----\n', version: '10.0.4.1082' }),
  });
  if (a.status !== 200) throw new Error('add_host failed: ' + a.status);
  const form = new FormData(); form.set('hguid', hguid); form.set('bzchk', '1234');
  const y = await fetch(`${url}/api/sync_host_info`, { method: 'POST', headers: { authorization: session }, body: form });
  const token = /bz_auth_token="([^"]+)"/.exec(await y.text())?.[1];
  if (!token) throw new Error('no bz_auth_token');
  const targets = await post(url, '/api2/get_b1_upload_urls', { hguid, authToken: token });
  const cvt = /^c(\d+)_v(\d+)_t(\d+)$/.exec(targets.uploadTargets?.[0]?.cvt ?? '');
  if (!cvt) throw new Error('no cvt');
  const fguid = makeProdFguid({ hguid, fileId: 0, cluster: cvt[1]!, vault: cvt[2]!, target: cvt[3]! });

  // synthetic chunks: sizes uniform in [MIN_KB, MAX_KB], bytes sliced from a random pool (every
  // chunk still differs through its header and fileId, and is hashed and checksummed in full)
  const pool = crypto.randomBytes(8 << 20);
  let seed = 0x9e3779b9;
  const rnd = (): number => { seed ^= seed << 13; seed >>>= 0; seed ^= seed >>> 17; seed ^= seed << 5; seed >>>= 0; return seed / 2 ** 32; };
  const makeBatch = (first: number, n: number): { body: Buffer; bytes: number } => {
    const entries: Bzmany2Entry[] = [];
    let bytes = 0;
    for (let i = 0; i < n; i++) {
      const size = Math.floor((MIN_KB * 1024 + rnd() * (MAX_KB - MIN_KB) * 1024) / 16) * 16;
      const off = Math.floor(rnd() * (pool.length - size));
      const payload = Buffer.concat([framePayload(BZFF_FLAG, pool.subarray(off, off + size)), Buffer.from([BZFF_PAYLOAD_TERMINATOR])]);
      const e = buildBzffChunk({ typeDigit: i === 0 ? 0 : 1, hguid, fileId: BigInt(first + i), timestamp: '20261208120000', payload });
      entries.push(e); bytes += e.chunk.length;
    }
    return { body: encodeBzmany2(fguid, entries), bytes };
  };

  const samples: Array<{ records: number; recordsPerS: number; rssMiB: number; serverCpuS: number; mibPerS: number }> = [];
  const start = ps(proc.pid!);
  console.log(`[${LABEL}] ${FILES} records, ${MIN_KB}-${MAX_KB} KB each, batches of ${BATCH}; server rss ${start.rssMiB.toFixed(0)} MiB at start`);
  let done = 0, totalBytes = 0, serverMs = 0, winMs = 0, winRecords = 0, winBytes = 0;
  const wall = Date.now();
  let truncated = false;
  while (done < FILES) {
    if (MAX_SECS > 0 && (Date.now() - wall) / 1000 > MAX_SECS) { truncated = true; break; }
    const n = Math.min(BATCH, FILES - done);
    const { body, bytes } = makeBatch(done + 1, n);
    const t = performance.now();
    const res = await fetch(`${url}/api/upload_batch_of_files`, { method: 'POST', headers: { authorization: token, 'content-type': 'text/xml' }, body });
    const text = await res.text();
    const dt = performance.now() - t;
    if (res.status !== 200) throw new Error(`batch at ${done} refused: ${res.status} ${text.slice(0, 300)}`);
    done += n; totalBytes += bytes; serverMs += dt; winMs += dt; winRecords += n; winBytes += bytes;
    if (done % SAMPLE === 0 || done === FILES) {
      const p = ps(proc.pid!);
      const s = { records: done, recordsPerS: Math.round(winRecords / (winMs / 1000)), rssMiB: Math.round(p.rssMiB), serverCpuS: Math.round(p.cpuS * 10) / 10, mibPerS: Math.round(winBytes / 1048576 / (winMs / 1000) * 10) / 10 };
      samples.push(s);
      console.log(`[${LABEL}] ${String(done).padStart(7)} records  ${String(s.recordsPerS).padStart(6)} rec/s  ${String(s.mibPerS).padStart(6)} MiB/s  rss ${s.rssMiB} MiB  cpu ${s.serverCpuS} s`);
      winMs = 0; winRecords = 0; winBytes = 0;
    }
  }
  const end = ps(proc.pid!);
  const stored = (await (await fetch(`${url}/glaze/v1/hosts/${hguid}/max-file-id`, { headers: { authorization: session } })).json().catch(() => ({}))) as J;
  const dbBytes = ['live.db', 'live.db-wal', 'live.json'].reduce((n, f) => n + (fs.existsSync(path.join(data, f)) ? fs.statSync(path.join(data, f)).size : 0), 0);
  const summary = {
    label: LABEL, records: done, requested: FILES, truncated, batch: BATCH, chunkBytes: totalBytes, serverSeconds: Math.round(serverMs / 100) / 10, wallSeconds: Math.round((Date.now() - wall) / 100) / 10,
    avgRecordsPerS: Math.round(done / (serverMs / 1000)),
    firstWindowRecordsPerS: samples[0]?.recordsPerS, lastWindowRecordsPerS: samples.at(-1)?.recordsPerS,
    rssStartMiB: Math.round(start.rssMiB), rssEndMiB: Math.round(end.rssMiB), serverCpuS: Math.round(end.cpuS * 10) / 10,
    metadataBytes: dbBytes, storedChunks: stored.chunks ?? null, samples,
  };
  console.log(`[${LABEL}] done${truncated ? ` (stopped at ${done} of ${FILES} records after ${MAX_SECS} s)` : ''}: ${summary.avgRecordsPerS} rec/s average over ${summary.serverSeconds} s of server time; first window ${summary.firstWindowRecordsPerS} rec/s, last ${summary.lastWindowRecordsPerS} rec/s; rss ${summary.rssStartMiB} → ${summary.rssEndMiB} MiB; metadata ${(dbBytes / 1048576).toFixed(1)} MiB; ${(totalBytes / 1e9).toFixed(2)} GB of chunks; vault ${(dirBytes(path.join(data, 'live-vault')) / 1e9).toFixed(2)} GB on disk`);
  if (stored.chunks !== undefined && stored.chunks !== done) { console.error(`[${LABEL}] expected ${done} stored chunks, server reports ${stored.chunks}`); exitCode = 1; }
  if (OUT) fs.writeFileSync(OUT, JSON.stringify(summary, null, 2));
} catch (e) {
  console.error(e instanceof Error ? e.stack : e);
  exitCode = 1;
} finally {
  await stop();
  if (!KEEP) fs.rmSync(DIR, { recursive: true, force: true });
}
process.exit(exitCode);
