// Synthetic home-folder-like tree for the local-scale benchmark. Nothing private is read.
//
//   node bench/local-scale/gen-tree.ts <dir> [files]
//
// Deterministic (seeded) so two runs build the same shape. File contents are APFS clones
// (APFS `clonefile`, through clone.py: node has no binding) of a few template files, so a million files cost metadata, not
// gigabytes of disk. Each clone is its own inode with its own mtime, which is all a scan looks at.
// The logical size is what `stat` reports (several GB); the physical size stays small.
//
// Shape: deep chains (to depth 16) and a few very wide directories, a size mix that is mostly
// tiny, a few multi-MB and two 150 MB files, symlinks (to files, to directories, a loop, broken
// ones), unicode (NFC and NFD), spaces, dotfiles, 200-character names, and the kinds of path the
// official exclude rules prune (Library/Caches, .DS_Store, .Trash).
//
// Writes <dir>/tree (the files to back up), <dir>/templates, and <dir>/manifest.tsv
// ("relative path<TAB>sha1 of its content" for regular files), which the runner uses to put
// plausible SHA-1s on index rows.

import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { spawnSync } from 'node:child_process';

const base = path.resolve(process.argv[2] ?? '');
const FILES = Number(process.argv[3] ?? process.env.BENCH_FILES ?? 1_000_000);
if (!process.argv[2]) { console.error('usage: node bench/local-scale/gen-tree.ts <dir> [files]'); process.exit(2); }
if (/^\/(private\/)?(var\/)?tmp(\/|$)/.test(base) || base.startsWith('/private/var/tmp')) {
  console.error('not under /tmp, /private/tmp or /var/tmp: the official macOS exclude rules prune those, so a scan would see nothing'); process.exit(2);
}
const MB = 1024 * 1024;

function mulberry32(a: number) {
  return () => { a |= 0; a = (a + 0x6d2b79f5) | 0; let t = Math.imul(a ^ (a >>> 15), 1 | a); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
}
const rnd = mulberry32(20261212);
const pick = <T>(xs: T[]): T => xs[Math.floor(rnd() * xs.length)]!;

const tree = path.join(base, 'tree');
const tdir = path.join(base, 'templates');
fs.mkdirSync(tree, { recursive: true });
fs.mkdirSync(tdir, { recursive: true });

// ---- templates ---------------------------------------------------------------------------------
interface Tpl { file: string; sha1: string; size: number }
function makeTemplates(sizes: number[], prefix: string): Tpl[] {
  return sizes.map((size, i) => {
    const buf = crypto.randomBytes(size);
    const file = path.join(tdir, `${prefix}${i}`);
    fs.writeFileSync(file, buf);
    return { file, sha1: crypto.createHash('sha1').update(buf).digest('hex'), size };
  });
}
const empty = makeTemplates([0], 'empty')[0]!;
const tiny = makeTemplates(Array.from({ length: 48 }, (_, i) => 1 + Math.floor(rnd() * 4094) + (i === 0 ? 0 : 0)), 'tiny');
const small = makeTemplates(Array.from({ length: 16 }, () => 4096 + Math.floor(rnd() * 61440)), 'small');
const medium = makeTemplates(Array.from({ length: 8 }, () => 65536 + Math.floor(rnd() * 983040)), 'medium');
const large = makeTemplates([2 * MB, 7 * MB, 15 * MB], 'large');
const huge = makeTemplates([150 * MB], 'huge');

function pickTemplate(): Tpl {
  const r = rnd();
  if (r < 0.03) return empty;
  if (r < 0.90) return pick(tiny);
  if (r < 0.985) return pick(small);
  if (r < 0.9997) return pick(medium);
  return pick(large);
}

// ---- directories -------------------------------------------------------------------------------
const nDirs = Math.max(20, Math.floor(FILES / 20));
const dirs: { p: string; depth: number }[] = [];
const topNames = ['Documents', 'Desktop', 'Pictures', 'Music', 'Projects', 'Work', 'Archive', 'Downloads', 'Library', 'Movies',
  'Dropbox-old', 'Mail', 'Notes', 'Backups', 'Code', 'Photos 2019', 'Photos 2020', 'Photos 2021', 'School', 'Misc', 'Taxes', 'Receipts', 'Games', 'Scans'];
for (const n of topNames) { const p = path.join(tree, n); fs.mkdirSync(p, { recursive: true }); dirs.push({ p, depth: 1 }); }
const MAXDEPTH = 16;
const nameBits = ['src', 'lib', 'assets', 'build', 'docs', 'img', 'tmp', 'old', 'v2', 'data', 'cache', 'sub', 'misc', 'Résumé', 'café', 'draft', 'final', 'x'];
for (let i = topNames.length; i < nDirs; i++) {
  // 30%: extend the newest chain (deep paths); 70%: skewed pick among older directories (wide).
  const parent = rnd() < 0.3 ? dirs[dirs.length - 1]! : dirs[Math.floor(rnd() * rnd() * dirs.length)]!;
  if (parent.depth >= MAXDEPTH) { i--; if (rnd() < 0.5) dirs.push(dirs[Math.floor(rnd() * 24)]!); continue; }
  const name = `${pick(nameBits)}-${i}${rnd() < 0.04 ? ' with spaces' : ''}`;
  const p = path.join(parent.p, name);
  fs.mkdirSync(p);
  dirs.push({ p, depth: parent.depth + 1 });
}
const maxDepth = dirs.reduce((m, d) => Math.max(m, d.depth), 0);
// Directories the official rules prune (macOS): the scan must skip them cheaply.
const cacheDir = path.join(tree, 'Library', 'Caches', 'com.example.app'); fs.mkdirSync(cacheDir, { recursive: true });
const trashDir = path.join(tree, '.Trash'); fs.mkdirSync(trashDir, { recursive: true });
const gitDir = path.join(tree, 'Projects', 'repo', '.git', 'objects'); fs.mkdirSync(gitDir, { recursive: true });

// ---- files -------------------------------------------------------------------------------------
const exts = ['txt', 'md', 'json', 'jpg', 'png', 'pdf', 'swift', 'rs', 'ts', 'csv', 'html', 'css', 'log', 'heic', 'mov', 'docx', 'xlsx', 'js', 'py', 'plist'];
function fileName(id: number): string {
  const r = rnd();
  const ext = pick(exts);
  if (r < 0.90) return `file-${id}.${ext}`;
  if (r < 0.93) return `Rapport final (v${id % 9}) ${id}.${ext}`;
  if (r < 0.945) return `Résumé-${id}.${ext}`.normalize('NFC');
  if (r < 0.96) return `Résumé-${id}.${ext}`.normalize('NFD');
  if (r < 0.97) return `日本語のファイル-${id}.${ext}`;
  if (r < 0.975) return `emoji \u{1F600} ${id}.${ext}`;
  if (r < 0.985) return `.hidden-${id}`;
  if (r < 0.99) return `quote'"&;$(x) ${id}.${ext}`;
  if (r < 0.995) return `${'long-name-'.repeat(19)}${id}.${ext}`; // ~200 characters
  return ` leading and trailing space ${id} .${ext}`;
}

const manifest = fs.openSync(path.join(base, 'manifest.tsv'), 'w');
let mbuf: string[] = [];
function note(rel: string, t: Tpl) { mbuf.push(`${rel}\t${t.sha1}\n`); if (mbuf.length >= 5000) { fs.writeSync(manifest, mbuf.join('')); mbuf = []; } }

const plan = fs.openSync(path.join(base, 'clone-plan.tsv'), 'w');
let pbuf: string[] = [];
let made = 0, bytes = 0, symlinks = 0, excluded = 0, hist = { empty: 0, tiny: 0, small: 0, medium: 0, large: 0, huge: 0 };
function put(dir: string, name: string, t: Tpl, counted = true) {
  const dst = path.join(dir, name);
  pbuf.push(`${dst}\t${t.file}\n`);
  if (pbuf.length >= 5000) { fs.writeSync(plan, pbuf.join('')); pbuf = []; }
  if (counted) {
    note(path.relative(tree, dst), t);
    made++; bytes += t.size;
    if (t === empty) hist.empty++; else if (tiny.includes(t)) hist.tiny++; else if (small.includes(t)) hist.small++; else if (medium.includes(t)) hist.medium++; else if (large.includes(t)) hist.large++; else hist.huge++;
  }
}
const written: string[] = []; // a sample of file paths for symlink targets
let id = 0;
// Wide directories: a camera roll, a mail store, a cache of thumbnails.
const wide = [['Pictures', 40_000], ['Mail', 30_000], ['Photos 2019', 25_000], ['Scans', 20_000]] as const;
const tinyRatio = (n: number) => Math.min(n, FILES);
for (const [top, n0] of wide) {
  const n = Math.floor(tinyRatio(n0) * FILES / 1_000_000);
  const d = path.join(tree, top, 'camera-roll'); fs.mkdirSync(d, { recursive: true });
  for (let i = 0; i < n; i++) put(d, fileName(id++), pickTemplate());
}
// Two very large files.
for (let i = 0; i < 2; i++) put(path.join(tree, 'Movies'), `big-${i}.mov`, huge[0]!);
// Excluded content.
const nEx = Math.floor(20_000 * FILES / 1_000_000);
for (let i = 0; i < nEx; i++) { put(cacheDir, `cache-${i}.db`, pick(tiny), false); excluded++; }
for (let i = 0; i < Math.floor(nEx / 4); i++) { put(trashDir, `trashed-${i}.txt`, pick(tiny), false); excluded++; }
for (let i = 0; i < Math.floor(nEx / 4); i++) { put(gitDir, `obj-${i.toString(16).padStart(8, '0')}`, pick(tiny)); }
// The rest, spread over the directories with skew (some directories hold hundreds of files).
const weights = dirs.map(() => rnd() ** 2.5);
const cum: number[] = []; let acc = 0; for (const w of weights) { acc += w; cum.push(acc); }
const dsMarks = new Set<string>();
while (made < FILES) {
  const x = rnd() * acc;
  let lo = 0, hi = cum.length - 1;
  while (lo < hi) { const m = (lo + hi) >> 1; if (cum[m]! < x) lo = m + 1; else hi = m; }
  const d = dirs[lo]!.p;
  if (!dsMarks.has(d) && rnd() < 0.3) { dsMarks.add(d); put(d, '.DS_Store', pick(tiny), false); excluded++; }
  const name = fileName(id++);
  put(d, name, pickTemplate());
  if (written.length < 50_000 && rnd() < 0.05) written.push(path.join(d, name));
}
fs.writeSync(manifest, mbuf.join('')); fs.closeSync(manifest);
fs.writeSync(plan, pbuf.join('')); fs.closeSync(plan);
// Clone the planned files (APFS clonefile; node can't, so a stdlib-only python3 helper does it).
const cl = spawnSync('python3', ['-I', path.join(import.meta.dirname, 'clone.py'), path.join(base, 'clone-plan.tsv')], { stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8' });
if (cl.status !== 0) { console.error('cloning failed; aborting rather than copying real bytes'); process.exit(1); }
fs.rmSync(path.join(base, 'clone-plan.tsv'));

// ---- symlinks (the scan skips them, but it has to meet them) --------------------------------------
const nLinks = Math.floor(FILES / 100);
for (let i = 0; i < nLinks; i++) {
  const d = dirs[Math.floor(rnd() * dirs.length)]!.p;
  try { fs.symlinkSync(pick(written), path.join(d, `link-${i}.lnk`)); symlinks++; } catch { /* name clash */ }
}
for (let i = 0; i < Math.floor(nLinks / 20); i++) { // directory links
  const d = dirs[Math.floor(rnd() * dirs.length)]!.p;
  try { fs.symlinkSync(dirs[Math.floor(rnd() * dirs.length)]!.p, path.join(d, `dirlink-${i}`)); symlinks++; } catch { /* clash */ }
}
for (let i = 0; i < 100; i++) { try { fs.symlinkSync(path.join(tree, 'does-not-exist', String(i)), path.join(dirs[i % dirs.length]!.p, `broken-${i}`)); symlinks++; } catch { /* clash */ } }
try { fs.symlinkSync(tree, path.join(tree, 'Documents', 'loop-to-root')); symlinks++; } catch { /* clash */ }

fs.writeFileSync(path.join(base, 'tree-info.json'), JSON.stringify({ files: made, dirs: new Set(dirs.map((d) => d.p)).size, maxDepth, logicalBytes: bytes, symlinks, excludedFiles: excluded, histogram: hist }, null, 1));
console.log(`tree: ${made} files (plus ${excluded} that the rules prune), ${new Set(dirs.map((d) => d.p)).size} dirs, depth ${maxDepth}, ${(bytes / MB / 1024).toFixed(1)} GB logical, ${symlinks} symlinks`);
console.log(`sizes: ${JSON.stringify(hist)}`);
