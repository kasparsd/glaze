import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { inflateSync, crc32 } from 'node:zlib';
import { DatabaseSync } from 'node:sqlite';
import * as H from '../lib/harness.ts';
import { BIN, ROOT, OWNER_PASSWORD, OWNER_TOTP_SECRET, URL_, check, bz, fetch, state, tmp, tree, photos, dataDir, nextTotp, identity, writeToken, chunkRows, chunkIds, sameBytes, statusJson, waitFor, defaultBackup, startServer, stopServer, makeFixtures, seedSignin, type Scenario, type TestIdentity, type StatusJson } from '../lib/harness.ts';

/** Every size tier through a self-hosted backup, then a second version that reuses its fileId. */
async function checkSizes(): Promise<void> {
  const dir = path.join(tmp, 'sizes');
  fs.mkdirSync(dir, { recursive: true });
  const small = path.join(dir, 'small.txt');
  const medium = path.join(dir, 'medium.bin');
  const large = path.join(dir, 'large.bin');
  fs.writeFileSync(small, 'a small file, batched\n');
  // Above 15,000,000 bytes and up to 100 MiB: whole, alone, by upload_to_vault (a file up to
  // 15,000,000 bytes would be batched with the small file instead).
  fs.writeFileSync(medium, crypto.randomBytes(25 * 1024 * 1024)); // the size production refused as a batch
  // Just over 100 MiB, so it is large: eleven parts of 10 MiB (the last is 1 MiB + 1 byte).
  // A repeating block keeps it quick to compress.
  fs.writeFileSync(large, Buffer.alloc(100 * 1024 * 1024 + 1).fill(crypto.randomBytes(4096)));
  let r = bz(['--profile', 'sizes', 'signin', '--server', URL_, '--email', 'e2e@example.test'], { BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
  check(r.ok, 'sizes: backup registers', r.out);
  r = bz(['--profile', 'sizes', 'backup', dir]);
  // One batch for the small file, one for the medium file, one per large-file part.
  check(r.ok && /13 batch\(es\) accepted .* 0 refused/.test(r.out), 'sizes: small, medium and 11 large parts go up as 13 batches', r.out);
  const hguid = identity('sizes').hguid;
  // The official-format backup log: a line per whole file, per large-file part, and the reassembly
  // record, in bzdata/bzbackup/bzdatacenter inside the profile.
  const logDir = path.join(state, 'profiles', 'sizes', 'bzdata', 'bzbackup', 'bzdatacenter');
  const doneLines = (): string[][] => fs.readdirSync(logDir).filter((n) => /^bz_done_\d{8}_0\.dat$/.test(n)).sort()
    .flatMap((n) => fs.readFileSync(path.join(logDir, n), 'utf8').split('\n').filter(Boolean).map((l) => l.split('\t')));
  let done = doneLines();
  check(done.length === 14 && done.every((c) => c.length === 14 && c[0] === '5' && c[1] !== undefined && '+!'.includes(c[1])),
    'sizes: bz_done holds 14 v5 lines (small, medium, 11 parts, reassembly)', JSON.stringify(done.map((c) => c.slice(0, 8))));
  const parts = done.filter((c) => c[7]!.startsWith('k5_n'));
  check(parts.length === 11 && new Set(parts.map((c) => c[6])).size === 1 && new Set(parts.map((c) => c[11])).size === 11
    && done.at(-1)![1] === '!' && done.at(-1)![7] === 'k1_n0000b' && done.at(-1)![6] === parts[0]![6],
  'sizes: bz_done parts share the file’s fileId, carry their own cf ids, and end with the ! record', JSON.stringify(parts.map((c) => c[11])));
  let rows = chunkRows(hguid);
  check(rows.length === 13 && new Set(rows.map((c) => c.file_id)).size === 13, 'sizes: the server holds 13 chunks under 13 fileIds', JSON.stringify(rows.map((c) => c.size)));
  check(rows.filter((c) => c.size > 3 * 1024 * 1024).length === 1, 'sizes: the medium file is one chunk, whole');
  for (const [f, name] of [[small, 'small'], [medium, 'medium'], [large, 'large']] as const) {
    const out = path.join(tmp, `sizes-restored-${name}`);
    r = bz(['--profile', 'sizes', 'restore', f, '--to', out]);
    check(r.ok && sameBytes(out, f), `sizes: ${name} file restores byte-exact`, r.out);
  }

  // A second version of the medium file reuses its fileId under a new timestamp.
  const v1 = fs.readFileSync(medium);
  fs.writeFileSync(medium, crypto.randomBytes(25 * 1024 * 1024)); // the size production refused as a batch
  r = bz(['--profile', 'sizes', 'backup', dir]);
  check(r.ok && /1 batch\(es\) accepted/.test(r.out), 'sizes: only the changed file uploads again', r.out);
  rows = chunkRows(hguid);
  const ids = new Set(rows.map((c) => c.file_id));
  const reused = [...ids].filter((id) => rows.filter((c) => c.file_id === id).length === 2);
  check(rows.length === 14 && ids.size === 13 && reused.length === 1
    && new Set(rows.filter((c) => c.file_id === reused[0]).map((c) => c.stamp)).size === 2,
  'sizes: the new version reuses the file’s fileId under a new timestamp', JSON.stringify(rows));
  done = doneLines();
  const mediumLines = done.filter((c) => c[13]!.endsWith('/medium.bin'));
  check(done.length === 15 && mediumLines.length === 2 && mediumLines[0]![6] === mediumLines[1]![6] && mediumLines[0]![8] !== mediumLines[1]![8],
    'sizes: bz_done adds a second + line for the changed file, with the same fileId and a new SHA-1');
  const out2 = path.join(tmp, 'sizes-restored-medium-v2');
  r = bz(['--profile', 'sizes', 'restore', medium, '--to', out2]);
  check(r.ok && sameBytes(out2, medium), 'sizes: the new version restores', r.out);
  r = bz(['ls', '--profile', 'sizes', '--json']);
  interface LsFile { path: string; versions: Array<{ uploaded_at: number }> }
  const entry = (JSON.parse(r.out) as { files: LsFile[] }).files.find((f) => f.path.endsWith('/medium.bin'));
  check(r.ok && entry?.versions.length === 2, 'sizes: ls lists both versions of the file', r.out);
  if (entry) {
    const outOld = path.join(tmp, 'sizes-restored-medium-v1');
    r = bz(['--profile', 'sizes', 'restore', '--version', String(entry.versions[entry.versions.length - 1]!.uploaded_at), medium, '--to', outOld]);
    check(r.ok && fs.readFileSync(outOld).equals(v1), 'sizes: the old version still restores, from the same fileId', r.out);
  }

  // A medium file the pod refused once is retried by vault on the next pass, not as a batch
  // (production: a retried 25 MiB file went out as upload_batch_of_files and was refused again).
  const retried = path.join(dir, 'retried.bin');
  fs.writeFileSync(retried, crypto.randomBytes(25 * 1024 * 1024));
  await fetch(`${URL_}/debug/refuse-vault/1`, { method: 'POST' });
  r = bz(['--profile', 'sizes', 'backup', dir]);
  check(!r.ok || /[1-9]\d* refused/.test(r.out), 'sizes: the pod refuses the medium file once', r.out);
  await fetch(`${URL_}/debug/refuse-vault/0`, { method: 'POST' });
  r = bz(['--profile', 'sizes', 'backup', dir]);
  check(r.ok && /1 batch\(es\) accepted .* 0 refused/.test(r.out), 'sizes: the refused medium file is retried and goes by vault', r.out);
  const outRetried = path.join(tmp, 'sizes-restored-retried');
  r = bz(['--profile', 'sizes', 'restore', retried, '--to', outRetried]);
  check(r.ok && sameBytes(outRetried, retried), 'sizes: the retried medium file restores byte-exact', r.out);

  // A copy at a new path uploads nothing: one `=` line (flags d--, its own fileId, the original's
  // fguid), and it restores byte-exact from the original's chunk.
  const copy = path.join(dir, 'small-copy.txt');
  fs.copyFileSync(small, copy);
  r = bz(['--profile', 'sizes', 'backup', dir]);
  check(r.ok && !/[1-9]\d* refused/.test(r.out), 'sizes: the copy is backed up without a refusal', r.out);
  check(chunkRows(hguid).length === 15, 'sizes: the copy uploads no chunk');
  done = doneLines();
  const original = done.find((c) => c[1] === '+' && c[13]!.endsWith('/small.txt'))!;
  const eq = done.filter((c) => c[1] === '=');
  check(eq.length === 1 && eq[0]![2] === 'd--' && eq[0]![5] === 'u--' && eq[0]![13]!.endsWith('/small-copy.txt')
    && eq[0]![4] === original[4] && eq[0]![6] !== original[6] && eq[0]![8] === original[8],
  'sizes: bz_done holds one = line against the original’s fguid with the copy’s own fileId', JSON.stringify(eq));
  const outCopy = path.join(tmp, 'sizes-restored-copy');
  r = bz(['--profile', 'sizes', 'restore', copy, '--to', outCopy]);
  check(r.ok && sameBytes(outCopy, copy), 'sizes: the deduplicated copy restores byte-exact', r.out);
}

const scenario: Scenario = {
  name: 'sizes',
  about: 'every size tier, versions reusing a fileId, the vault refusal retry and deduplicated copies',
  source: 'wine-20261210 flows (upload_batch_of_files, upload_to_vault sizing); spec sections 3 and 4',
  async run() {
    await checkSizes();
  },
};
export default scenario;
