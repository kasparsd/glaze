// Reproducible performance benchmark for the Glaze client (bzclient) against the local emulator.
// Measures Glaze only. It makes no claim about any other client.
//
//   cargo build --release -p bzclient && node bench/run.ts
//
// Environment:
//   BENCH_FILES       files in the synthetic tree            (default 100000)
//   BENCH_SUBSET      files in the subset that is uploaded   (default 5000)
//   BENCH_WATCH_SECS  idle-watch sampling window, seconds    (default 60)
//   BENCH_DIR         scratch directory                      (default <os tmp>/glaze-bench)
//   BENCH_KEEP=1      keep the scratch directory afterwards
//   BENCH_FULL=1      extra step h: back up the WHOLE tree, then an incremental pass (slow; shows how a
//                     one-file change scales with the number of files already backed up)
//   BZCLIENT_BIN      path to the bzclient binary            (default target/release/bzclient)
//
// macOS only: wall time, CPU time and peak RSS come from `/usr/bin/time -l`.

import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import { createServer } from 'node:net';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';

const ROOT = path.resolve(import.meta.dirname, '..');
const BIN = process.env.BZCLIENT_BIN || path.join(ROOT, 'target', 'release', 'bzclient');
const FILES = Number(process.env.BENCH_FILES || 100_000);
const SUBSET = Number(process.env.BENCH_SUBSET || 5_000);
const WATCH_SECS = Number(process.env.BENCH_WATCH_SECS || 60);
const BASE = process.env.BENCH_DIR || path.join(os.tmpdir(), 'glaze-bench');
const KEEP = process.env.BENCH_KEEP === '1';
const FULL = process.env.BENCH_FULL === '1';
const OWNER_PASSWORD = 'pw-1';
const OWNER_TOTP_SECRET = 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP'; // base32

if (process.platform !== 'darwin') { console.error('bench/run.ts needs macOS (/usr/bin/time -l)'); process.exit(1); }
if (!fs.existsSync(BIN)) { console.error(`bzclient not found at ${BIN}; run \`cargo build --release -p bzclient\``); process.exit(1); }

// ---- TOTP (copied from e2e/bzclient-emulator.ts) ----------------------------------------------
function b32decode(s: string): Buffer {
  const A = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
  let bits = 0, v = 0;
  const out: number[] = [];
  for (const ch of s) { v = (v << 5) | A.indexOf(ch); bits += 5; if (bits >= 8) { out.push((v >>> (bits - 8)) & 255); bits -= 8; } }
  return Buffer.from(out);
}
function totpAt(step: number): string {
  const ctr = Buffer.alloc(8);
  ctr.writeBigUInt64BE(BigInt(step));
  const h = crypto.createHmac('sha1', b32decode(OWNER_TOTP_SECRET)).update(ctr).digest();
  const o = h[h.length - 1]! & 15;
  return String((h.readUInt32BE(o) & 0x7fffffff) % 1_000_000).padStart(6, '0');
}
let lastStep = 0;
async function nextTotp(): Promise<string> {
  const now = () => Math.floor(Date.now() / 30_000);
  const step = Math.max(now(), lastStep + 1);
  while (step > now() + 1) await new Promise((r) => setTimeout(r, 500));
  lastStep = step;
  return totpAt(step);
}

// ---- helpers ----------------------------------------------------------------------------------
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const median = (xs: number[]) => { const s = [...xs].sort((a, b) => a - b); return s[Math.floor(s.length / 2)]!; };
const mean = (xs: number[]) => xs.reduce((a, b) => a + b, 0) / (xs.length || 1);
const MB = 1024 * 1024;

function duBytes(dir: string): number {
  let n = 0;
  const walk = (d: string) => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p); else if (e.isFile()) n += fs.statSync(p).size;
    }
  };
  if (fs.existsSync(dir)) walk(dir);
  return n;
}

/** `ps -o time` ("m:ss.cc" or "h:mm:ss") to seconds. */
function cpuSeconds(pid: number): number {
  const r = spawnSync('ps', ['-o', 'time=', '-p', String(pid)], { encoding: 'utf8' });
  const t = r.stdout.trim();
  if (!t) return NaN;
  const parts = t.split(':').map(Number);
  return parts.reduce((acc, p) => acc * 60 + p, 0);
}
function psSample(pid: number): { pcpu: number; rssKb: number } | null {
  const r = spawnSync('ps', ['-o', '%cpu=,rss=', '-p', String(pid)], { encoding: 'utf8' });
  const m = /([\d.]+)\s+(\d+)/.exec(r.stdout);
  return m ? { pcpu: Number(m[1]), rssKb: Number(m[2]) } : null;
}

// ---- synthetic tree ---------------------------------------------------------------------------
// Deterministic (seeded) so two runs build the same shape. Random directory tree up to depth 8
// per top-level directory; file sizes are heavily skewed to small, as in a home directory.
function mulberry32(a: number) {
  return () => { a |= 0; a = (a + 0x6d2b79f5) | 0; let t = Math.imul(a ^ (a >>> 15), 1 | a); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
}
interface TreeInfo { files: number; bytes: number; dirs: number; maxDepth: number; topDirs: string[]; subsetDir: string; subsetFiles: number; subsetBytes: number; bigFiles: number; histogram: Record<string, number> }

function buildTree(root: string): TreeInfo {
  const rnd = mulberry32(20261208);
  const pool = crypto.randomBytes(8 * MB);
  const topCount = Math.max(1, Math.round(FILES / SUBSET));
  const perTop = Math.floor(FILES / topCount);
  const exts = ['txt', 'md', 'json', 'jpg', 'png', 'pdf', 'swift', 'rs', 'ts', 'csv', 'html', 'css', 'log', 'heic', 'mov', 'docx'];
  const hist: Record<string, number> = { '<4K': 0, '4K-32K': 0, '32K-256K': 0, '256K-1M': 0, 'big': 0 };
  let bytes = 0, dirsTotal = 0, maxDepth = 0, files = 0, subsetBytes = 0, subsetFiles = 0, big = 0;
  const topDirs: string[] = [];
  const sizeOf = (): number => {
    const r = rnd();
    if (r < 0.78) { hist['<4K']!++; return 200 + Math.floor(rnd() * 3800); }
    if (r < 0.96) { hist['4K-32K']!++; return 4096 + Math.floor(rnd() * 28672); }
    if (r < 0.995) { hist['32K-256K']!++; return 32768 + Math.floor(rnd() * 229376); }
    hist['256K-1M']!++; return 262144 + Math.floor(rnd() * 786432);
  };
  const writeFile = (p: string, size: number, id: number) => {
    const fd = fs.openSync(p, 'w');
    const header = Buffer.alloc(16); header.writeUInt32LE(id, 0); header.writeUInt32LE(size, 4); header.writeUInt32LE(crypto.randomInt(2 ** 31), 8);
    fs.writeSync(fd, header);
    let off = Math.floor(rnd() * (pool.length - Math.min(size, pool.length)));
    let left = size;
    while (left > 0) { const n = Math.min(left, pool.length - off, 4 * MB); fs.writeSync(fd, pool, off, n); left -= n; off = Math.floor(rnd() * (pool.length - 4 * MB)); }
    fs.closeSync(fd);
  };
  let id = 0;
  for (let t = 0; t < topCount; t++) {
    const top = path.join(root, `d${String(t).padStart(2, '0')}`);
    topDirs.push(top);
    // Random recursive directory tree, depth <= 8.
    const dirs: { p: string; depth: number }[] = [{ p: top, depth: 1 }];
    fs.mkdirSync(top, { recursive: true });
    const nDirs = Math.max(1, Math.floor(perTop / 12));
    for (let i = 1; i < nDirs; i++) {
      const parent = dirs[Math.floor(rnd() * rnd() * dirs.length)]!; // bias toward older dirs: skewed fan-out
      if (parent.depth >= 8) continue;
      const p = path.join(parent.p, `dir${i}`);
      fs.mkdirSync(p);
      dirs.push({ p, depth: parent.depth + 1 });
      maxDepth = Math.max(maxDepth, parent.depth + 1);
    }
    dirsTotal += dirs.length;
    // A few big files: 4 x 20 MB in the subset directory (d00), 1 x 15 MB in d01 when it exists.
    const bigs = t === 0 ? [20, 20, 20, 20] : t === 1 ? [15] : [];
    for (const mb of bigs) {
      writeFile(path.join(top, `big-${mb}mb-${id}.bin`), mb * MB, id++);
      bytes += mb * MB; files++; big++; hist['big']!++;
      if (t === 0) { subsetBytes += mb * MB; subsetFiles++; }
    }
    for (let i = bigs.length; i < perTop; i++) {
      const d = dirs[Math.floor(rnd() * dirs.length)]!;
      const size = sizeOf();
      writeFile(path.join(d.p, `file-${id}.${exts[Math.floor(rnd() * exts.length)]}`), size, id++);
      bytes += size; files++;
      if (t === 0) { subsetBytes += size; subsetFiles++; }
    }
  }
  return { files, bytes, dirs: dirsTotal, maxDepth, topDirs, subsetDir: topDirs[0]!, subsetFiles, subsetBytes, bigFiles: big, histogram: hist };
}

function listFiles(dir: string, out: string[] = []): string[] {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) listFiles(p, out); else if (e.isFile()) out.push(p);
  }
  return out;
}

// ---- server + client --------------------------------------------------------------------------
fs.mkdirSync(BASE, { recursive: true });
const tmp = fs.mkdtempSync(path.join(BASE, 'run-'));
const dataDir = path.join(tmp, 'server');
const state = path.join(tmp, 'client');
const treeRoot = path.join(tmp, 'tree');
fs.mkdirSync(treeRoot, { recursive: true });

let server: ChildProcess | null = null;
let watcher: ChildProcess | null = null;
function cleanup(): void {
  try { watcher?.kill('SIGKILL'); } catch { /* gone */ }
  try { server?.kill('SIGKILL'); } catch { /* gone */ }
  if (!KEEP) fs.rmSync(tmp, { recursive: true, force: true });
}
for (const sig of ['SIGINT', 'SIGTERM'] as const) process.on(sig, () => { cleanup(); process.exit(130); });

const port: number = await new Promise((resolve) => {
  const s = createServer().listen(0, '127.0.0.1', () => { const p = (s.address() as { port: number }).port; s.close(() => resolve(p)); });
});
const URL_ = `http://127.0.0.1:${port}`;

async function startServer(): Promise<void> {
  server = spawn(process.execPath, ['src/server.ts'], {
    cwd: path.join(ROOT, 'apps', 'emulator'),
    env: { ...process.env, BZ_TIER: 'all', PORT: String(port), BZ_DATA_DIR: dataDir, BZ_PUBLIC_URL: URL_, BZ_AUTH_MODE: 'owner', BZ_OWNER_PASSWORD: OWNER_PASSWORD, BZ_OWNER_TOTP_SECRET: OWNER_TOTP_SECRET, LOG_FORMAT: 'tiny' },
    stdio: ['ignore', 'ignore', 'inherit'],
  });
  for (let i = 0; i < 100; i++) {
    try { if ((await fetch(`${URL_}/healthz`)).ok) return; } catch { /* not up yet */ }
    await sleep(100);
  }
  throw new Error('emulator did not start');
}

const cleanEnv = { ...process.env, BZ_PASSWORD: '', BZ_CODE: '', BZCLIENT_SERVER: '', BZ_RECOVERY_KEY: '' };

interface Timed { real: number; user: number; sys: number; cpu: number; rssMb: number; footprintMb: number; out: string; ok: boolean }
/** Run bzclient under `/usr/bin/time -l`. */
function timed(prefix: string, args: string[]): Timed {
  const r = spawnSync('/usr/bin/time', ['-l', BIN, '--data', state, '--profile', prefix, ...args], { encoding: 'utf8', env: cleanEnv, maxBuffer: 256 * MB });
  const err = r.stderr ?? '';
  const t = /([\d.]+)\s+real\s+([\d.]+)\s+user\s+([\d.]+)\s+sys/.exec(err);
  const rss = /(\d+)\s+maximum resident set size/.exec(err);
  const fp = /(\d+)\s+peak memory footprint/.exec(err);
  if (!t || !rss) throw new Error(`could not parse /usr/bin/time output:\n${err}`);
  const [real, user, sys] = [Number(t[1]), Number(t[2]), Number(t[3])];
  return { real, user, sys, cpu: user + sys, rssMb: Number(rss[1]) / MB, footprintMb: fp ? Number(fp[1]) / MB : NaN, out: (r.stdout ?? '') + err, ok: r.status === 0 };
}
function must(t: Timed, what: string): Timed {
  if (!t.ok) throw new Error(`${what} failed:\n${t.out}`);
  return t;
}
function plain(prefix: string, args: string[], env: Record<string, string> = {}): { ok: boolean; out: string } {
  const r = spawnSync(BIN, ['--data', state, '--profile', prefix, ...args], { encoding: 'utf8', env: { ...cleanEnv, ...env }, timeout: 120_000 });
  return { ok: r.status === 0, out: (r.stdout ?? '') + (r.stderr ?? '') };
}
async function signin(prefix: string): Promise<void> {
  const r = plain(prefix, ['signin', '--server', URL_, '--email', 'bench@example.test'], { BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
  if (!r.ok) throw new Error(`signin failed:\n${r.out}`);
}
const scanLine = (out: string) => /scan: (\d+) files — (\d+) unchanged, (\d+) new\/changed, (\d+) awaiting upload, (\d+) touched/.exec(out);
function dirSize(p: string): number { return duBytes(p); }

// ---- run --------------------------------------------------------------------------------------
interface Row { id: string; what: string; real: number; cpu: number; rssMb: number; note: string }
const rows: Row[] = [];
const extra: string[] = [];
const add = (id: string, what: string, t: Timed, note: string) => {
  rows.push({ id, what, real: t.real, cpu: t.cpu, rssMb: t.rssMb, note });
  console.log(`${id.padEnd(4)} ${what.padEnd(44)} wall ${t.real.toFixed(2)}s  cpu ${t.cpu.toFixed(2)}s  rss ${t.rssMb.toFixed(0)} MB  ${note}`);
};

let exitCode = 0;
try {
  console.log(`bench: ${FILES} files (subset ${SUBSET}), scratch ${tmp}`);
  const t0 = Date.now();
  const tree = buildTree(treeRoot);
  console.log(`tree: ${tree.files} files, ${tree.dirs} dirs, depth <= ${tree.maxDepth + 1}, ${(tree.bytes / MB).toFixed(0)} MB, built in ${((Date.now() - t0) / 1000).toFixed(0)}s`);

  await startServer();
  await signin('full');
  await signin('subset');

  // (a) initial scan: index build, no upload.
  const a = must(timed('full', ['scan', treeRoot]), 'scan (a)');
  const aLine = scanLine(a.out);
  add('a', `initial scan, ${tree.files} files`, a, `${aLine?.[3] ?? '?'} queued; ${(a.real ? tree.files / a.real : 0).toFixed(0)} files/s`);
  const indexBytes = ['index.sqlite', 'index.sqlite-wal', 'index.sqlite-shm'].reduce((n, f) => {
    try { return n + fs.statSync(path.join(state, 'profiles', 'full', f)).size; } catch { return n; }
  }, 0);

  // (b) unchanged rescan: the dirty gate. Three runs; report the median.
  const bs: Timed[] = [];
  for (let i = 0; i < 3; i++) bs.push(must(timed('full', ['scan', treeRoot]), 'scan (b)'));
  const bMed = bs.slice().sort((x, y) => x.cpu - y.cpu)[1]!;
  const bLine = scanLine(bMed.out);
  add('b', `rescan, nothing changed (median of 3)`, bMed, `${(bMed.cpu / tree.files * 1000 * 1000).toFixed(0)} ms CPU per 1k files; cpu range ${Math.min(...bs.map((x) => x.cpu)).toFixed(2)}-${Math.max(...bs.map((x) => x.cpu)).toFixed(2)}s; ${bLine?.[4] ?? '?'} awaiting upload`);

  // (c) scan after touching 100 (mtime only) and modifying 100 (append) files, on the scan-only index.
  const all = listFiles(treeRoot).filter((p) => !p.includes('big-'));
  const pick = (n: number, from: number) => all.slice(from, from + n);
  const touchSet = pick(100, Math.floor(all.length * 0.1)), modSet = pick(100, Math.floor(all.length * 0.5));
  const now = new Date();
  for (const p of touchSet) fs.utimesSync(p, now, new Date(now.getTime() + 1000));
  for (const p of modSet) fs.appendFileSync(p, 'x');
  const c = must(timed('full', ['scan', treeRoot]), 'scan (c)');
  const cLine = scanLine(c.out);
  add('c', `rescan, 100 touched + 100 modified (not yet uploaded)`, c, `queued ${cLine?.[3] ?? '?'}, touched-same-content ${cLine?.[5] ?? '?'}; files were still pending, so no rehash`);

  // (d) first full backup of the subset.
  const sub = tree.subsetDir;
  const serverPid = server!.pid!;
  const srvCpu0 = cpuSeconds(serverPid);
  const d = must(timed('subset', ['backup', sub]), 'backup (d)');
  const srvCpuD = cpuSeconds(serverPid) - srvCpu0;
  const dBytes = /\((\d+) bytes\)/.exec(d.out);
  const gb = tree.subsetBytes / (1024 * MB);
  add('d', `first backup, ${tree.subsetFiles} files / ${(tree.subsetBytes / MB).toFixed(0)} MB`, d,
    `user ${d.user.toFixed(2)}s sys ${d.sys.toFixed(2)}s; ${(tree.subsetFiles / d.real).toFixed(0)} files/s, ${(tree.subsetBytes / MB / d.real).toFixed(1)} MB/s, ${(d.cpu / gb).toFixed(1)} CPU-s per GB; wire ${dBytes ? (Number(dBytes[1]) / MB).toFixed(0) : '?'} MB; emulator CPU ${srvCpuD.toFixed(1)}s`);
  if (!/upload: \d+ batch/.test(d.out)) extra.push('WARNING: backup (d) output has no accepted-batch line:\n' + d.out);

  // (e) incremental backup after modifying 10 files.
  const subFiles = listFiles(sub).filter((p) => !p.includes('big-'));
  for (const p of subFiles.slice(Math.floor(subFiles.length * 0.1), Math.floor(subFiles.length * 0.1) + 10)) fs.appendFileSync(p, 'y');
  const e = must(timed('subset', ['backup', sub]), 'backup (e)');
  const eCat = /catalog: (\d+) file/.exec(e.out);
  add('e', `incremental backup, 10 files modified`, e, `catalog line: ${eCat ? eCat[1] + ' files re-published' : 'none'}`);

  // (c') touch/modify on files that were already uploaded: this exercises the rehash path.
  const touch2 = subFiles.slice(Math.floor(subFiles.length * 0.2), Math.floor(subFiles.length * 0.2) + 100), mod2 = subFiles.slice(Math.floor(subFiles.length * 0.4), Math.floor(subFiles.length * 0.4) + 100);
  const now2 = new Date();
  for (const p of touch2) fs.utimesSync(p, now2, new Date(now2.getTime() + 1000));
  for (const p of mod2) fs.appendFileSync(p, 'z');
  const c2 = must(timed('subset', ['scan', sub]), 'scan (c2)');
  const c2Line = scanLine(c2.out);
  add("c'", `rescan of ${tree.subsetFiles} uploaded files, 100 touched + 100 modified`, c2, `queued ${c2Line?.[3] ?? '?'}, touched-same-content ${c2Line?.[5] ?? '?'} (rehash path)`);
  must(timed('subset', ['backup', sub]), 'settle backup'); // settle: upload the 100 modified files

  // Idle watch.
  watcher = spawn(BIN, ['--data', state, '--profile', 'subset', 'watch', sub], { env: cleanEnv, stdio: ['ignore', 'pipe', 'pipe'] });
  const log: { t: number; line: string }[] = [];
  let buf = '';
  const onData = (d: Buffer) => { buf += d.toString(); let i; while ((i = buf.indexOf('\n')) >= 0) { log.push({ t: performance.now(), line: buf.slice(0, i) }); buf = buf.slice(i + 1); } };
  watcher.stdout!.on('data', onData); watcher.stderr!.on('data', onData);
  const wpid = watcher.pid!;
  const waitFor = async (re: RegExp, after: number, timeoutMs: number): Promise<{ t: number; line: string } | null> => {
    const end = performance.now() + timeoutMs;
    while (performance.now() < end) { const hit = log.find((l) => l.t >= after && re.test(l.line)); if (hit) return hit; await sleep(5); }
    return null;
  };
  const ready = await waitFor(/watching /, 0, 120_000);
  if (!ready) throw new Error('watch never reached the watching state:\n' + log.map((l) => l.line).join('\n'));
  await sleep(2000);
  const cpuStart = cpuSeconds(wpid), tStart = performance.now();
  const pcpu: number[] = [], rss: number[] = [];
  for (let i = 0; i < WATCH_SECS; i++) {
    await sleep(1000);
    const s = psSample(wpid);
    if (s) { pcpu.push(s.pcpu); rss.push(s.rssKb / 1024); }
  }
  const cpuIdle = cpuSeconds(wpid) - cpuStart, wallIdle = (performance.now() - tStart) / 1000;
  const idleTrue = (cpuIdle / wallIdle) * 100;
  rows.push({ id: 'f', what: `idle watch, ${WATCH_SECS}s, no changes`, real: wallIdle, cpu: cpuIdle, rssMb: Math.max(...rss), note: `ps %cpu mean ${mean(pcpu).toFixed(2)} max ${Math.max(...pcpu).toFixed(2)}; cumulative CPU ${cpuIdle.toFixed(2)}s = ${idleTrue.toFixed(3)}% of one core; RSS mean ${mean(rss).toFixed(1)} MB max ${Math.max(...rss).toFixed(1)} MB` });
  console.log(`f    idle watch: ${rows.at(-1)!.note}`);

  // Latency: write one file, time until the upload is accepted.
  const target = subFiles[Math.floor(subFiles.length * 0.6)]!;
  const tw = performance.now();
  fs.appendFileSync(target, 'w');
  const queued = await waitFor(/change\(s\) queued/, tw, 60_000);
  const accepted = await waitFor(/upload: \d+ batch\(es\) accepted/, tw, 60_000);
  let statusMs = NaN;
  if (accepted) {
    // Confirm through `status`, as an external observer would, and record how long a poll takes.
    const ts = performance.now();
    const st = plain('subset', ['status']);
    statusMs = performance.now() - ts;
    if (!/0 pending/.test(st.out)) extra.push('WARNING: status after the watch upload still shows pending files:\n' + st.out);
  }
  const lat = accepted ? accepted.t - tw : NaN;
  rows.push({ id: 'g', what: 'watch: one-file change to upload accepted', real: lat / 1000, cpu: NaN, rssMb: NaN, note: `event+debounce(2s default) to queued ${queued ? ((queued.t - tw) / 1000).toFixed(2) : '?'}s; queued to accepted ${queued && accepted ? ((accepted.t - queued.t) / 1000).toFixed(2) : '?'}s; status poll ${statusMs.toFixed(0)} ms` });
  console.log(`g    watch latency: ${lat.toFixed(0)} ms total`);
  watcher.kill('SIGTERM');

  if (FULL) {
    const srv0 = cpuSeconds(serverPid);
    const h1 = must(timed('full', ['backup', treeRoot]), 'backup (h1)');
    const gbAll = tree.bytes / (1024 * MB);
    add('h1', `first backup of the whole tree, ${tree.files} files / ${(tree.bytes / MB).toFixed(0)} MB`, h1,
      `user ${h1.user.toFixed(1)}s sys ${h1.sys.toFixed(1)}s; ${(tree.files / h1.real).toFixed(0)} files/s, ${(tree.bytes / MB / h1.real).toFixed(1)} MB/s, ${(h1.cpu / gbAll).toFixed(1)} CPU-s per GB; emulator CPU ${(cpuSeconds(serverPid) - srv0).toFixed(1)}s`);
    const idle = must(timed('full', ['backup', treeRoot]), 'backup (h2)');
    add('h2', `backup, nothing changed, ${tree.files} files all uploaded`, idle, `${(idle.cpu / tree.files * 1e6).toFixed(1)} ms CPU per 1k files (dirty gate on uploaded rows)`);
    const hf = listFiles(treeRoot).filter((p) => !p.includes('big-'));
    for (const p of hf.slice(Math.floor(hf.length * 0.3), Math.floor(hf.length * 0.3) + 10)) fs.appendFileSync(p, 'h');
    const h3 = must(timed('full', ['backup', treeRoot]), 'backup (h3)');
    const hCat = /catalog: (\d+) file/.exec(h3.out);
    add('h3', `incremental backup, 10 files modified, ${tree.files} files indexed`, h3, `catalog line: ${hCat ? hCat[1] + ' files re-published' : 'none'}`);
    // Time just the catalog: a pass with nothing to upload but the catalog dirty is not reachable from the CLI,
    // so h3 minus h2 is the cost of (10 files + catalog).
    extra.push(`Step h3 minus h2: ${(h3.real - idle.real).toFixed(2)} s wall and ${(h3.cpu - idle.cpu).toFixed(2)} s CPU for 10 changed files plus the catalog re-publication.`);
  }

  // ---- report ---------------------------------------------------------------------------------
  const sysctl = (k: string) => spawnSync('sysctl', ['-n', k], { encoding: 'utf8' }).stdout.trim();
  const swvers = spawnSync('sw_vers', ['-productVersion'], { encoding: 'utf8' }).stdout.trim();
  const date = new Date().toISOString().slice(0, 10);
  const serverBytes = dirSize(dataDir);
  const f2 = (n: number, d = 2) => (Number.isNaN(n) ? '-' : n.toFixed(d));
  const md: string[] = [];
  md.push(`# Glaze client benchmark ${date}`, '');
  md.push(`Machine: ${sysctl('hw.model')}, ${sysctl('machdep.cpu.brand_string')}, ${sysctl('hw.physicalcpu')} physical / ${sysctl('hw.logicalcpu')} logical cores, ${(Number(sysctl('hw.memsize')) / 1024 ** 3).toFixed(0)} GB RAM, macOS ${swvers}, node ${process.version}.`, '');
  md.push(`Tree: ${tree.files} files in ${tree.dirs} directories (max depth ${tree.maxDepth + 1} under the top directory), ${(tree.bytes / MB).toFixed(0)} MB, ${tree.bigFiles} big files. Size histogram: ${Object.entries(tree.histogram).map(([k, v]) => `${k}: ${v}`).join(', ')}.`);
  md.push(`Subset uploaded: ${tree.subsetFiles} files, ${(tree.subsetBytes / MB).toFixed(0)} MB. Index (SQLite, ${tree.files} rows): ${(indexBytes / MB).toFixed(1)} MB. Emulator data after the run: ${(serverBytes / MB).toFixed(0)} MB.`, '');
  md.push('| Step | What | Wall (s) | CPU user+sys (s) | Peak RSS (MB) | Notes |', '|---|---|---:|---:|---:|---|');
  for (const r of rows) md.push(`| ${r.id} | ${r.what} | ${f2(r.real)} | ${f2(r.cpu)} | ${f2(r.rssMb, 0)} | ${r.note} |`);
  md.push('', 'Wall, CPU and RSS for steps a-e come from `/usr/bin/time -l` on a fresh `bzclient` process. Step f samples the long-running `watch` process with `ps`; its row shows the window length, CPU consumed in the window and max RSS. The emulator runs on the same machine, so steps d, e and g include its CPU contention.');
  if (extra.length) md.push('', ...extra);
  const text = md.join('\n') + '\n';
  fs.writeFileSync(path.join(ROOT, 'bench', `results-${date}${FULL ? '-full' : ''}.md`), text);
  console.log('\n' + text);
} catch (err) {
  console.error(err);
  exitCode = 1;
} finally {
  cleanup();
}
process.exit(exitCode);
