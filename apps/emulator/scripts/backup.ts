// backup.ts — a consistent snapshot of the server's own state, for the day this machine dies.
//
//   BZ_DATA_DIR=/var/lib/glaze npm run -w @glaze/emulator backup -- <dest> [--checksum] [--prune]
//
// Safe to run while the server is serving. What lands in <dest>:
//   live.db          SQLite online-backup of the metadata (hosts, tokens, chunks, blobs): a
//                    transactionally consistent copy taken while writers keep going
//   auth.json        sign-in state (owner/users; written atomically by the server, so a plain copy is whole)
//   live-vault/…     chunk and blob files, synced rsync-style: a file is skipped when the copy
//                    already has the same size and a modification time at least as new;
//                    --checksum compares contents (SHA-256) instead of trusting size and time
//   BACKUP.json      when it ran and what it holds
//
// Order matters. Chunk and pack files are immutable and never deleted, so copying the database FIRST and
// the vault SECOND guarantees every row in the copy has its bytes (the vault copy is a superset).
// A final pass checks exactly that against the copy and exits 2 if anything is missing or
// mismatched (re-run: the usual cause is a blob replaced while the copy was running).
//
// --prune removes files from <dest>/live-vault that the server no longer has (deleted blobs).
// Nothing is removed without it. Restore = stop the server, copy <dest> over $BZ_DATA_DIR
// (live.db, auth.json, live-vault), start the server.

import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { DatabaseSync, backup } from 'node:sqlite';

const USAGE = 'usage: BZ_DATA_DIR=<server data dir> node scripts/backup.ts <dest> [--checksum] [--prune]';

const args = process.argv.slice(2);
const flags = new Set(args.filter((a) => a.startsWith('--')));
const positional = args.filter((a) => !a.startsWith('--'));
for (const f of flags) if (f !== '--checksum' && f !== '--prune') { console.error(`unknown option ${f}\n${USAGE}`); process.exit(64); }
if (positional.length !== 1) { console.error(USAGE); process.exit(64); }
const checksum = flags.has('--checksum');
const prune = flags.has('--prune');

const SRC = path.resolve(process.env.BZ_DATA_DIR || '/data');
const DEST = path.resolve(positional[0]!);
if (DEST === SRC || DEST.startsWith(SRC + path.sep) || SRC.startsWith(DEST + path.sep)) {
  console.error('destination and data directory must be separate, non-nested directories');
  process.exit(64);
}
const srcDb = path.join(SRC, 'live.db');
if (!fs.existsSync(srcDb)) { console.error(`no live.db in ${SRC} (set BZ_DATA_DIR to the server's data directory)`); process.exit(64); }

const t0 = Date.now();
const log = (m: string): void => console.log(`[backup] ${m}`);

function fsyncPath(p: string): void {
  const fd = fs.openSync(p, 'r');
  try { fs.fsyncSync(fd); } finally { fs.closeSync(fd); }
}

function sha256File(p: string): string {
  const h = crypto.createHash('sha256');
  const fd = fs.openSync(p, 'r');
  try {
    const buf = Buffer.allocUnsafe(1 << 20);
    for (let n = fs.readSync(fd, buf, 0, buf.length, null); n > 0; n = fs.readSync(fd, buf, 0, buf.length, null)) h.update(buf.subarray(0, n));
  } finally { fs.closeSync(fd); }
  return h.digest('hex');
}

/** Copy `from` to `to` atomically (temp + fsync + rename), keeping the modification time. */
function copyAtomic(from: string, to: string): void {
  fs.mkdirSync(path.dirname(to), { recursive: true });
  const tmp = `${to}.${process.pid}.tmp`;
  fs.copyFileSync(from, tmp);
  fsyncPath(tmp);
  const st = fs.statSync(from);
  fs.utimesSync(tmp, st.atime, st.mtime);
  fs.renameSync(tmp, to);
}

function* walk(dir: string): Generator<string> {
  let entries: fs.Dirent[];
  try { entries = fs.readdirSync(dir, { withFileTypes: true }); } catch { return; }
  for (const e of entries) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) yield* walk(p);
    else if (e.isFile() && !e.name.endsWith('.tmp')) yield p;
  }
}

// 1. metadata: SQLite online backup (consistent even while the server writes)
log(`snapshotting live.db from ${SRC}`);
fs.mkdirSync(DEST, { recursive: true });
const tmpDb = path.join(DEST, `live.db.${process.pid}.tmp`);
for (const x of ['', '-wal', '-shm']) fs.rmSync(tmpDb + x, { force: true });
const source = new DatabaseSync(srcDb);
source.exec('PRAGMA busy_timeout = 30000');
try { await backup(source, tmpDb, { rate: 1000 }); } finally { source.close(); }
{
  const copy = new DatabaseSync(tmpDb);
  const ic = copy.prepare('PRAGMA integrity_check').all() as Array<{ integrity_check: string }>;
  copy.exec('PRAGMA journal_mode = DELETE'); // the copy is one self-contained file, no -wal/-shm beside it
  copy.close();
  if (ic.length !== 1 || ic[0]!.integrity_check !== 'ok') {
    console.error(`[backup] integrity_check failed on the snapshot: ${JSON.stringify(ic).slice(0, 300)}`);
    process.exit(1);
  }
}
fsyncPath(tmpDb);
for (const x of ['-wal', '-shm']) fs.rmSync(path.join(DEST, 'live.db') + x, { force: true });
fs.renameSync(tmpDb, path.join(DEST, 'live.db'));
for (const x of ['-wal', '-shm']) fs.rmSync(tmpDb + x, { force: true });

// 2. sign-in state
if (fs.existsSync(path.join(SRC, 'auth.json'))) copyAtomic(path.join(SRC, 'auth.json'), path.join(DEST, 'auth.json'));

// 3. vault, rsync-style
const srcVault = path.join(SRC, 'live-vault');
const dstVault = path.join(DEST, 'live-vault');
let copied = 0, skipped = 0, bytes = 0, pruned = 0;
const present = new Set<string>();
for (const f of walk(srcVault)) {
  const rel = path.relative(srcVault, f);
  present.add(rel);
  const to = path.join(dstVault, rel);
  let s: fs.Stats;
  try { s = fs.statSync(f); } catch { continue; } // deleted since the walk (a deleted blob)
  let same = false;
  try {
    const d = fs.statSync(to);
    // utimes carries whole milliseconds, so compare at that resolution
    if (d.size === s.size) same = checksum ? sha256File(f) === sha256File(to) : Math.floor(d.mtimeMs) >= Math.floor(s.mtimeMs);
  } catch { /* not in the copy yet */ }
  if (same) { skipped++; continue; }
  try { copyAtomic(f, to); } catch (e) {
    if ((e as NodeJS.ErrnoException).code === 'ENOENT') continue; // vanished mid-copy
    throw e;
  }
  copied++; bytes += s.size;
  if (copied % 10000 === 0) log(`${copied} files copied…`);
}
if (prune) {
  for (const f of walk(dstVault)) {
    if (!present.has(path.relative(dstVault, f))) { fs.rmSync(f); pruned++; }
  }
}

// 4. verify the copy against its own database
const copy = new DatabaseSync(path.join(DEST, 'live.db'), { readOnly: true });
const problems: string[] = [];
let chunkRows = 0, blobRows = 0;
for (const r of copy.prepare('SELECT hguid, file_id, size, pack, off FROM chunks').iterate() as Iterable<{ hguid: string; file_id: string; size: number; pack: string | null; off: number | null }>) {
  chunkRows++;
  // pack rows live inside <hguid>/packs/<pack>.pack at `off`; NULL pack is the legacy <fileId>.bzff file
  const p = r.pack === null ? path.join(dstVault, r.hguid, `${r.file_id}.bzff`) : path.join(dstVault, r.hguid, 'packs', `${r.pack}.pack`);
  const need = r.pack === null ? Number(r.size) : Number(r.off) + Number(r.size);
  try {
    const size = fs.statSync(p).size;
    if (r.pack === null ? size !== need : size < need) problems.push(`chunk ${r.hguid}/${r.file_id}: ${size} bytes in the copy, row needs ${need}`);
  } catch { problems.push(`chunk ${r.hguid}/${r.file_id}: missing from the copy`); }
}
for (const r of copy.prepare('SELECT hguid, name, size, sha256 FROM blobs').iterate() as Iterable<{ hguid: string; name: string; size: number; sha256: string }>) {
  blobRows++;
  const p = path.join(dstVault, r.hguid, 'blobs', r.name.replaceAll('/', '__'));
  try {
    if (fs.statSync(p).size !== Number(r.size) || sha256File(p) !== r.sha256) problems.push(`blob ${r.hguid}/${r.name}: content differs from its row (replaced while copying?)`);
  } catch { problems.push(`blob ${r.hguid}/${r.name}: missing from the copy`); }
}
const hostRows = (copy.prepare('SELECT COUNT(*) AS n FROM hosts').get() as { n: number }).n;
copy.close();

const manifest = {
  version: 1, finishedAt: new Date().toISOString(), source: SRC, hosts: Number(hostRows), chunks: chunkRows, blobs: blobRows,
  vaultFilesCopied: copied, vaultFilesSkipped: skipped, vaultBytesCopied: bytes, pruned, checksum, ok: problems.length === 0,
};
fs.writeFileSync(path.join(DEST, 'BACKUP.json'), JSON.stringify(manifest, null, 2));
log(`${hostRows} host(s), ${chunkRows} chunk(s), ${blobRows} blob(s); vault: ${copied} file(s) copied (${(bytes / 1048576).toFixed(1)} MiB), ${skipped} unchanged${prune ? `, ${pruned} pruned` : ''}; ${((Date.now() - t0) / 1000).toFixed(1)} s`);
if (problems.length > 0) {
  for (const p of problems.slice(0, 20)) console.error(`[backup] PROBLEM ${p}`);
  if (problems.length > 20) console.error(`[backup] … and ${problems.length - 20} more`);
  console.error('[backup] the copy is NOT complete; run the backup again');
  process.exit(2);
}
log(`ok: ${DEST}`);
