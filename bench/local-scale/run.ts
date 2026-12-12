// Local-scale benchmark: scan, index, status and watch costs of `bzclient` on a ~1,000,000 file
// synthetic tree, against the local emulator. Measures Glaze only.
//
//   cargo build --release -p bzclient
//   node bench/local-scale/run.ts                 # builds the tree on first use (about 5 minutes)
//
// Environment:
//   BENCH_DIR         scratch directory, outside the repo and NOT under /private/tmp, /tmp or /var/tmp:
//                     the official macOS exclude rules prune those, so a scan of them sees nothing
//                                                                     (default ~/glaze-ls-bench)
//   BENCH_FILES       files in the tree                               (default 1000000)
//   BENCH_LABEL       name of this run, used for the results file     (default "run")
//   BENCH_WATCH_SECS  idle sampling window of `watch`, seconds        (default 45)
//   BENCH_SKIP        comma list of step ids to skip (e.g. "H,G")
//   BZCLIENT_BIN      the binary to measure                           (default target/release/bzclient)
//   BENCH_KEEP=1      keep the profile and emulator data afterwards (the tree is always kept)
//
// Steps (a row each in the results table):
//   A  first scan             fresh index, every file new
//   B  rescan, no change      rows are "awaiting upload" (3 runs, median)
//   P  backup --dry-run       plans the upload of every pending file, sends nothing
//   C  (setup) mark uploaded  rows are set to "uploaded" with the SHA-1 of their content, directly in
//                             SQLite. A shortcut: uploading 1M files would take hours. It gives the
//                             steady state of a finished backup. Not timed.
//   D  rescan, no change      rows are "uploaded", stat equal: the dirty gate (3 runs, median)
//   S  status                 `status`, and `status --all --json`, on the 1M-row index
//   E  rescan after 1%        5,000 files touched (mtime only), 4,000 modified, 500 deleted, 500 new
//   H  backup after 1%        a second 1% change, then a real `backup` against the emulator
//   I  backup, no change      a `backup` pass with nothing to do
//   G  watch                  startup (its initial scan), idle CPU and RSS, one event to upload
//
// Wall, CPU (user+sys) and peak RSS come from `/usr/bin/time -l`; the index size is the SQLite
// file plus its WAL. Nothing but the synthetic tree is read. macOS only.

import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import { DatabaseSync } from 'node:sqlite';
import { createServer } from 'node:net';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';

const ROOT = path.resolve(import.meta.dirname, '..', '..');
const BIN = process.env.BZCLIENT_BIN || path.join(ROOT, 'target', 'release', 'bzclient');
const BASE = process.env.BENCH_DIR || path.join(os.homedir(), 'glaze-ls-bench');
const FILES = Number(process.env.BENCH_FILES || 1_000_000);
const LABEL = process.env.BENCH_LABEL || 'run';
const WATCH_SECS = Number(process.env.BENCH_WATCH_SECS || 45);
const SKIP = new Set((process.env.BENCH_SKIP || '').split(',').filter(Boolean));
const KEEP = process.env.BENCH_KEEP === '1';
const OWNER_PASSWORD = 'pw-1';
const OWNER_TOTP_SECRET = 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP'; // base32, test value for the emulator
const MB = 1024 * 1024;

if (process.platform !== 'darwin') { console.error('needs macOS (/usr/bin/time -l, APFS clones)'); process.exit(1); }
if (/^\/(private\/)?(var\/)?tmp(\/|$)/.test(BASE) || BASE.startsWith('/private/var/tmp') || path.resolve(BASE).startsWith(ROOT)) { console.error('BENCH_DIR must be outside the repo and not under /tmp, /private/tmp or /var/tmp (the exclude rules prune those)'); process.exit(1); }
if (!fs.existsSync(BIN)) { console.error(`bzclient not found at ${BIN}; run \`cargo build --release -p bzclient\``); process.exit(1); }

// ---- TOTP for the emulator's owner account (from bench/run.ts) --------------------------------------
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

// ---- helpers ----------------------------------------------------------------------------------------
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
function mulberry32(a: number) {
  return () => { a |= 0; a = (a + 0x6d2b79f5) | 0; let t = Math.imul(a ^ (a >>> 15), 1 | a); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
}
function psSample(pid: number): { pcpu: number; rssKb: number } | null {
  const r = spawnSync('ps', ['-o', '%cpu=,rss=', '-p', String(pid)], { encoding: 'utf8' });
  const m = /([\d.]+)\s+(\d+)/.exec(r.stdout);
  return m ? { pcpu: Number(m[1]), rssKb: Number(m[2]) } : null;
}
function cpuSeconds(pid: number): number {
  const r = spawnSync('ps', ['-o', 'time=', '-p', String(pid)], { encoding: 'utf8' });
  const t = r.stdout.trim();
  return t ? t.split(':').map(Number).reduce((acc, p) => acc * 60 + p, 0) : NaN;
}

// ---- the tree ---------------------------------------------------------------------------------------
fs.mkdirSync(BASE, { recursive: true });
const dataDir = path.join(BASE, 'data');
const treeRoot = path.join(dataDir, 'tree');
if (!fs.existsSync(path.join(dataDir, 'tree-info.json'))) {
  console.log(`building the tree (${FILES} files) in ${dataDir} ...`);
  const g = spawnSync(process.execPath, [path.join(import.meta.dirname, 'gen-tree.ts'), dataDir, String(FILES)], { stdio: 'inherit' });
  if (g.status !== 0) process.exit(1);
}
const info = JSON.parse(fs.readFileSync(path.join(dataDir, 'tree-info.json'), 'utf8'));
const manifest = fs.readFileSync(path.join(dataDir, 'manifest.tsv'), 'utf8').split('\n').filter(Boolean).map((l) => { const i = l.lastIndexOf('\t'); return { rel: l.slice(0, i), sha1: l.slice(i + 1) }; });
const canonicalTree = fs.realpathSync(treeRoot);

// ---- emulator and client ----------------------------------------------------------------------------
const tmp = fs.mkdtempSync(path.join(BASE, 'run-'));
const serverData = path.join(tmp, 'server');
const state = path.join(tmp, 'client');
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
    env: { ...process.env, BZ_TIER: 'all', PORT: String(port), BZ_DATA_DIR: serverData, BZ_PUBLIC_URL: URL_, BZ_AUTH_MODE: 'owner', BZ_OWNER_PASSWORD: OWNER_PASSWORD, BZ_OWNER_TOTP_SECRET: OWNER_TOTP_SECRET, LOG_FORMAT: 'tiny' },
    stdio: ['ignore', 'ignore', 'inherit'],
  });
  for (let i = 0; i < 100; i++) {
    try { if ((await fetch(`${URL_}/healthz`)).ok) return; } catch { /* not up yet */ }
    await sleep(100);
  }
  throw new Error('emulator did not start');
}
const cleanEnv = { ...process.env, BZ_PASSWORD: '', BZ_CODE: '', BZCLIENT_SERVER: '', BZ_RECOVERY_KEY: '' };
const PROFILE = 'scale';
const profileDir = path.join(state, 'profiles', PROFILE);
const indexFile = path.join(profileDir, 'index.sqlite');

interface Timed { real: number; user: number; sys: number; cpu: number; rssMb: number; footprintMb: number; out: string; ok: boolean }
function timed(args: string[]): Timed {
  const r = spawnSync('/usr/bin/time', ['-l', BIN, '--data', state, '--profile', PROFILE, ...args], { encoding: 'utf8', env: cleanEnv, maxBuffer: 512 * MB });
  const err = r.stderr ?? '';
  const t = /([\d.]+)\s+real\s+([\d.]+)\s+user\s+([\d.]+)\s+sys/.exec(err);
  const rss = /(\d+)\s+maximum resident set size/.exec(err);
  const fp = /(\d+)\s+peak memory footprint/.exec(err);
  if (!t || !rss) throw new Error(`could not parse /usr/bin/time output:\n${err}`);
  const [real, user, sys] = [Number(t[1]), Number(t[2]), Number(t[3])];
  return { real, user, sys, cpu: user + sys, rssMb: Number(rss[1]) / MB, footprintMb: fp ? Number(fp[1]) / MB : NaN, out: (r.stdout ?? '') + err, ok: r.status === 0 };
}
const must = (t: Timed, what: string): Timed => { if (!t.ok) throw new Error(`${what} failed:\n${t.out}`); return t; };
function plain(args: string[], env: Record<string, string> = {}): { ok: boolean; out: string } {
  const r = spawnSync(BIN, ['--data', state, '--profile', PROFILE, ...args], { encoding: 'utf8', env: { ...cleanEnv, ...env }, timeout: 300_000 });
  return { ok: r.status === 0, out: (r.stdout ?? '') + (r.stderr ?? '') };
}
const median = (ts: Timed[]) => ts.slice().sort((a, b) => a.cpu - b.cpu)[Math.floor(ts.length / 2)]!;
const scanLine = (out: string) => /scan: (\d+) files — (\d+) unchanged, (\d+) new\/changed, (\d+) awaiting upload, (\d+) touched \(content same\), (\d+) excluded/.exec(out);
const fileSize = (p: string) => { try { return fs.statSync(p).size; } catch { return 0; } };
const indexBytes = () => fileSize(indexFile) + fileSize(indexFile + '-wal');

interface Row { id: string; what: string; real: number; cpu: number; rssMb: number; indexMb: number; note: string; scan?: string }
const rows: Row[] = [];
function add(id: string, what: string, t: Timed, note = '') {
  const m = scanLine(t.out);
  const row: Row = { id, what, real: t.real, cpu: t.cpu, rssMb: t.rssMb, indexMb: indexBytes() / MB, note, scan: m ? m.slice(1).join(' ') : undefined };
  rows.push(row);
  console.log(`${id.padEnd(3)} ${what.padEnd(46)} wall ${t.real.toFixed(2)}s  cpu ${t.cpu.toFixed(2)}s (user ${t.user.toFixed(2)} sys ${t.sys.toFixed(2)})  rss ${t.rssMb.toFixed(0)} MB  index ${row.indexMb.toFixed(0)} MB  ${row.scan ? `[scan ${row.scan}] ` : ''}${note}`);
}
const on = (id: string) => !SKIP.has(id);

/** A 1% change of the tree: `touch` mtime only, `modify` append, `remove`, `create`. */
function change(tag: string, touch: number, modify: number, remove: number, create: number) {
  const rnd = mulberry32(Array.from(tag).reduce((a, c) => (a * 31 + c.charCodeAt(0)) | 0, 7));
  const half = Math.floor(manifest.length / 2);
  // Touched files come from the upper half and are never modified, so their content stays what the
  // manifest says and the rehash finds it unchanged. Modified and removed files come from the lower half.
  const now = Date.now() / 1000 + 5;
  let n = 0;
  for (let i = 0; n < touch && i < touch * 3; i++) {
    const m = manifest[half + Math.floor(rnd() * half)]!;
    try { fs.utimesSync(path.join(canonicalTree, m.rel), now + n, now + n); n++; } catch { /* gone */ }
  }
  n = 0;
  for (let i = 0; n < modify && i < modify * 3; i++) {
    const m = manifest[Math.floor(rnd() * half)]!;
    try { fs.appendFileSync(path.join(canonicalTree, m.rel), `changed ${tag} ${i}\n`); n++; } catch { /* gone */ }
  }
  n = 0;
  for (let i = 0; n < remove && i < remove * 3; i++) {
    const m = manifest[Math.floor(rnd() * half)]!;
    try { fs.unlinkSync(path.join(canonicalTree, m.rel)); n++; } catch { /* gone */ }
  }
  const dir = path.join(canonicalTree, 'Documents', `new-${tag}`);
  fs.mkdirSync(dir, { recursive: true });
  for (let i = 0; i < create; i++) fs.writeFileSync(path.join(dir, `n-${i}.txt`), `new file ${tag} ${i} ${rnd()}\n`);
}

/** Step C: every indexed row becomes "uploaded" with the SHA-1 of its content (a shortcut). */
function markAllUploaded(): number {
  const bySha = new Map<string, Buffer>();
  const db = new DatabaseSync(indexFile);
  db.exec('PRAGMA journal_mode=WAL; PRAGMA synchronous=OFF;');
  const up = db.prepare('UPDATE files SET state=1, sha1=?, version_key=?, reason=NULL WHERE path=?');
  db.exec('BEGIN');
  let n = 0;
  for (const m of manifest) {
    let b = bySha.get(m.sha1);
    if (!b) { b = Buffer.from(m.sha1, 'hex'); bySha.set(m.sha1, b); }
    const r = up.run(b, crypto.randomBytes(16), `${canonicalTree}/${m.rel}`);
    n += Number(r.changes);
  }
  db.exec('COMMIT; PRAGMA wal_checkpoint(TRUNCATE);');
  db.close();
  return n;
}

let exitCode = 0;
try {
  console.log(`bench "${LABEL}": ${info.files} files, ${info.dirs} dirs, depth ${info.maxDepth}, ${(info.logicalBytes / MB / 1024).toFixed(1)} GB logical, ${info.symlinks} symlinks; client ${BIN}`);
  await startServer();
  {
    const r = plain(['signin', '--server', URL_, '--email', 'bench@example.test'], { BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
    if (!r.ok) throw new Error(`signin failed:\n${r.out}`);
  }

  if (on('A')) {
    const t = must(timed(['scan', treeRoot]), 'scan A');
    add('A', 'first scan (fresh index)', t, `${(info.files / t.real).toFixed(0)} files/s`);
  }
  if (on('B')) {
    const ts = [0, 1, 2].map(() => must(timed(['scan', treeRoot]), 'scan B'));
    add('B', 'rescan, no change, rows awaiting upload', median(ts), `cpu ${Math.min(...ts.map((x) => x.cpu)).toFixed(2)}-${Math.max(...ts.map((x) => x.cpu)).toFixed(2)} s over 3 runs`);
  }
  if (on('P')) {
    // Planning an upload of every pending file, without sending: the memory a first backup needs.
    const t = must(timed(['backup', '--dry-run', treeRoot]), 'backup --dry-run');
    add('P', 'backup --dry-run, 1M files pending (upload planning)', t, t.out.split('\n').find((l) => /dry run/.test(l))?.trim().slice(0, 100) ?? '');
  }
  if (on('C')) {
    const t0 = Date.now();
    const n = markAllUploaded();
    console.log(`C   marked ${n} rows uploaded in ${((Date.now() - t0) / 1000).toFixed(1)} s (setup, not measured); index ${(indexBytes() / MB).toFixed(0)} MB`);
  }
  if (on('D')) {
    const ts = [0, 1, 2].map(() => must(timed(['scan', treeRoot]), 'scan D'));
    add('D', 'rescan, no change, rows uploaded (dirty gate)', median(ts), `cpu ${Math.min(...ts.map((x) => x.cpu)).toFixed(2)}-${Math.max(...ts.map((x) => x.cpu)).toFixed(2)} s over 3 runs`);
  }
  if (on('S')) {
    const t1 = must(timed(['status']), 'status');
    add('S1', '`status`, 1M-row index', t1, t1.out.split('\n').find((l) => /files/.test(l))?.trim().slice(0, 90) ?? '');
    const t2 = must(timed(['status', '--all', '--json']), 'status --all');
    add('S2', '`status --all --json`, 1M-row index', t2);
  }
  if (on('E')) {
    change('e', Math.round(info.files * 0.005), Math.round(info.files * 0.004), Math.round(info.files * 0.0005), Math.round(info.files * 0.0005));
    const t = must(timed(['scan', treeRoot]), 'scan E');
    add('E', 'rescan after 1% change (5000 touched, 4000 modified, 500 deleted, 500 new)', t);
  }
  if (on('H')) {
    change('h', Math.round(info.files * 0.005), Math.round(info.files * 0.004), Math.round(info.files * 0.0005), Math.round(info.files * 0.0005));
    const t = must(timed(['backup', treeRoot]), 'backup H');
    const acc = /upload: (\d+) batch/.exec(t.out);
    add('H', 'backup after another 1% change (uploads ~4.5k files)', t, `${acc ? acc[1] : '?'} batches accepted`);
  }
  if (on('I')) {
    const t = must(timed(['backup', treeRoot]), 'backup I');
    add('I', 'backup, nothing to do', t);
  }
  if (on('G')) {
    watcher = spawn(BIN, ['--data', state, '--profile', PROFILE, 'watch', treeRoot], { env: cleanEnv, stdio: ['ignore', 'pipe', 'pipe'] });
    const log: { t: number; line: string }[] = [];
    let buf = '';
    const onData = (d: Buffer) => { buf += d.toString(); let i; while ((i = buf.indexOf('\n')) >= 0) { log.push({ t: performance.now(), line: buf.slice(0, i) }); buf = buf.slice(i + 1); } };
    watcher.stdout!.on('data', onData); watcher.stderr!.on('data', onData);
    const wpid = watcher.pid!;
    const waitFor = async (re: RegExp, after: number, timeoutMs: number) => {
      const end = performance.now() + timeoutMs;
      while (performance.now() < end) { const hit = log.find((l) => l.t >= after && re.test(l.line)); if (hit) return hit; await sleep(5); }
      return null;
    };
    const t0 = performance.now();
    const ready = await waitFor(/watching /, 0, 600_000);
    if (!ready) throw new Error('watch never reached the watching state:\n' + log.map((l) => l.line).join('\n'));
    const startCpu = cpuSeconds(wpid);
    const startRss = psSample(wpid)?.rssKb ?? 0;
    rows.push({ id: 'G1', what: 'watch: start until "watching" (initial scan + first pass)', real: (ready.t - t0) / 1000, cpu: startCpu, rssMb: startRss / 1024, indexMb: indexBytes() / MB, note: '' });
    console.log(`G1  watch start: ${((ready.t - t0) / 1000).toFixed(2)} s wall, ${startCpu.toFixed(2)} s CPU, rss ${(startRss / 1024).toFixed(0)} MB`);
    await sleep(3000);
    const cpu0 = cpuSeconds(wpid), tw0 = performance.now();
    const rss: number[] = [];
    for (let i = 0; i < WATCH_SECS; i++) { await sleep(1000); const s = psSample(wpid); if (s) rss.push(s.rssKb / 1024); }
    const cpuIdle = cpuSeconds(wpid) - cpu0, wallIdle = (performance.now() - tw0) / 1000;
    rows.push({ id: 'G2', what: `watch: idle ${WATCH_SECS} s, no changes`, real: wallIdle, cpu: cpuIdle, rssMb: Math.max(...rss), indexMb: indexBytes() / MB, note: `${((cpuIdle / wallIdle) * 100).toFixed(3)}% of one core` });
    console.log(`G2  watch idle: ${cpuIdle.toFixed(2)} s CPU in ${wallIdle.toFixed(0)} s, rss max ${Math.max(...rss).toFixed(0)} MB`);
    // One changed file: time until it is queued and accepted.
    const target = path.join(canonicalTree, 'Documents', 'new-e', 'n-0.txt');
    const tw = performance.now();
    fs.appendFileSync(target, 'one more line\n');
    const queued = await waitFor(/change\(s\) queued/, tw, 60_000);
    const accepted = await waitFor(/upload: \d+ batch\(es\) accepted/, tw, 120_000);
    rows.push({ id: 'G3', what: 'watch: one file changed until upload accepted', real: accepted ? (accepted.t - tw) / 1000 : NaN, cpu: NaN, rssMb: NaN, indexMb: indexBytes() / MB, note: `queued after ${queued ? ((queued.t - tw) / 1000).toFixed(2) : '?'} s (2 s debounce included)` });
    console.log(`G3  ${rows.at(-1)!.note}; accepted ${accepted ? ((accepted.t - tw) / 1000).toFixed(2) : '?'} s`);
    // A burst: 1% of the tree changes while the daemon watches.
    const tb = performance.now();
    const rnd = mulberry32(99), half = Math.floor(manifest.length / 2);
    let nb = 0;
    for (let i = 0; nb < Math.round(info.files * 0.01) && i < info.files; i++) { try { fs.appendFileSync(path.join(canonicalTree, manifest[Math.floor(rnd() * half)]!.rel), 'burst\n'); nb++; } catch { /* gone */ } }
    const cpuB0 = cpuSeconds(wpid);
    const queuedB = await waitFor(/change\(s\) queued/, tb, 120_000);
    const acceptedB = await waitFor(/upload: \d+ batch\(es\) accepted/, queuedB?.t ?? tb, 600_000);
    rows.push({ id: 'G4', what: `watch: burst of ${nb} modified files until upload accepted`, real: acceptedB ? (acceptedB.t - tb) / 1000 : NaN, cpu: cpuSeconds(wpid) - cpuB0, rssMb: psSample(wpid)?.rssKb ? psSample(wpid)!.rssKb / 1024 : NaN, indexMb: indexBytes() / MB, note: '' });
    console.log(`G4  ${rows.at(-1)!.what}: ${rows.at(-1)!.real.toFixed(1)} s`);
    watcher.kill('SIGTERM');
    watcher = null;
  }

  // ---- report ---------------------------------------------------------------------------------------
  const sysctl = (k: string) => spawnSync('sysctl', ['-n', k], { encoding: 'utf8' }).stdout.trim();
  const f2 = (n: number, d = 2) => (Number.isNaN(n) ? '-' : n.toFixed(d));
  const md: string[] = [];
  md.push(`Run "${LABEL}" ${new Date().toISOString().slice(0, 10)}: ${sysctl('hw.model')}, ${sysctl('machdep.cpu.brand_string')}, ${sysctl('hw.logicalcpu')} cores, ${(Number(sysctl('hw.memsize')) / 1024 ** 3).toFixed(0)} GB RAM, macOS ${spawnSync('sw_vers', ['-productVersion'], { encoding: 'utf8' }).stdout.trim()}.`, '');
  md.push('| Step | What | Wall (s) | CPU (s) | Peak RSS (MB) | Index (MB) | Notes |', '|---|---|---:|---:|---:|---:|---|');
  for (const r of rows) md.push(`| ${r.id} | ${r.what} | ${f2(r.real)} | ${f2(r.cpu)} | ${f2(r.rssMb, 0)} | ${f2(r.indexMb, 0)} | ${r.note}${r.scan ? ` scan: ${r.scan}` : ''} |`);
  const text = md.join('\n') + '\n';
  fs.writeFileSync(path.join(BASE, `results-${LABEL}.md`), text);
  fs.writeFileSync(path.join(BASE, `results-${LABEL}.json`), JSON.stringify(rows, null, 1));
  console.log('\n' + text);
} catch (err) {
  console.error(err);
  exitCode = 1;
} finally {
  cleanup();
}
process.exit(exitCode);
