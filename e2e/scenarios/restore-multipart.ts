import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { check, bz, resetDebug, setFaults, seedSignin, seedHosts, nextTotp, tmp, OWNER_PASSWORD, URL_, type Scenario } from '../lib/harness.ts';

/** Every file below `dir` (relative paths), temporary files included. */
function walk(dir: string, base = dir): string[] {
  if (!fs.existsSync(dir)) return [];
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = path.join(dir, e.name);
    return e.isDirectory() ? walk(p, base) : [path.relative(base, p)];
  });
}

const scenario: Scenario = {
  name: 'restore-multipart',
  about: 'restore-account with a large (multipart) file: refused up front, no partial file; mixed selections restore the small files; local write safety (existing files, linked folders, interrupted downloads)',
  source: 'production restore of a 200 MiB file, 2026-12-12 (20 candidates under one path; only the part model is MODELLED, see apps/emulator/src/routes/restoreapp.ts); spec section 6',
  async run() {
    await seedSignin('default');
    const small = Buffer.from('seeded small file\n');
    const other = Buffer.from('another small file\n');
    const large = crypto.randomBytes(5 * 64 * 1024 + 123); // 6 parts of 64 KiB, modelled (production: 10 MiB parts)
    const [a] = await seedHosts([
      { name: 'multipart-mac', license: 'licensed', files: [
        { path: '/Users/seed/Documents/small.txt', content: small, mtimeMs: 1_700_000_000_123 },
        { path: '/Users/seed/Documents/other.txt', content: other, mtimeMs: 1_700_000_100_000 },
        { path: '/Users/seed/Big/large.bin', content: large, mtimeMs: 1_700_000_200_000, partSize: 64 * 1024 },
      ] },
    ]);
    check(a !== undefined && a.chunks === 3 + 5, 'seed: two small files and one file stored as six parts');

    const env = async () => ({ BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
    const restore = async (to: string, ...paths: string[]) =>
      bz(['restore-account', '--server', URL_, '--email', 'e2e@example.test', '--computer', a!.hguid, '--to', to, ...paths], await env());
    const stats = async () => (await (await fetch(`${URL_}/debug/restore-stats`)).json()) as Array<Record<string, number | boolean>>;
    const refusal = /this file is stored in 6 parts; multipart restore is not supported yet/;

    // 1. A large file alone: refused before anything is written; no file, no directory, no temporary.
    await resetDebug();
    let to = path.join(tmp, 'mp-large');
    let r = await restore(to, '/Users/seed/Big/large.bin');
    check(!r.ok && refusal.test(r.out) && r.out.includes('/Users/seed/Big/large.bin'), 'a multipart file is refused with a clear message naming it', r.out);
    check(walk(to).length === 0, 'a refused multipart file leaves no file behind, not even a first part or a temporary', walk(to).join(' '));
    let s = await stats();
    check(s.length === 1 && s[0]!.restoreSuccess === false && s[0]!.filesFailedToRestore === 1 && s[0]!.filesSuccessfullyRestored === 0, 'the restore statistics report the file as failed', JSON.stringify(s));

    // 2. Mixed, small first and large first (a second path must not drop the first pick).
    for (const order of [['/Users/seed/Documents/small.txt', '/Users/seed/Big/large.bin'], ['/Users/seed/Big/large.bin', '/Users/seed/Documents/small.txt']]) {
      to = path.join(tmp, `mp-mixed-${order[0]!.includes('Big') ? 'large-first' : 'small-first'}`);
      r = await restore(to, ...order);
      const got = path.join(to, 'Users/seed/Documents/small.txt');
      check(!r.ok && fs.existsSync(got) && fs.readFileSync(got).equals(small), `mixed selection (${order[0]!.split('/').at(-1)} first): the small file restores byte-exact`, r.out);
      check(refusal.test(r.out) && !fs.existsSync(path.join(to, 'Users/seed/Big')), 'mixed selection: the large file is reported and not written', r.out);
      check(Math.abs(fs.statSync(got).mtimeMs - 1_700_000_000_123) < 2000, 'mixed selection: the small file keeps its modification time');
      check(walk(to).length === 1, 'mixed selection: nothing else is left in the folder', walk(to).join(' '));
    }
    s = await stats();
    check(s.at(-1)!.filesSuccessfullyRestored === 1 && s.at(-1)!.filesFailedToRestore === 1 && s.at(-1)!.restoreSuccess === false, 'mixed selection: the statistics say one restored, one failed');

    // 3. Folders holding small and large files, two paths in one run: same split.
    to = path.join(tmp, 'mp-folders');
    r = await restore(to, '/Users/seed/Documents', '/Users/seed/Big');
    check(!r.ok && refusal.test(r.out) && walk(to).length === 2 && !walk(to).some((f) => f.includes('large')), 'folders: the small files restore, the large one is refused', r.out + walk(to).join(' '));

    // 4. Local write safety, through the real client.
    const docs = '/Users/seed/Documents/small.txt';
    // 4a. An existing sibling named like the old temporary name survives, and so does an existing final file.
    to = path.join(tmp, 'safe-sibling');
    fs.mkdirSync(path.join(to, 'Users/seed/Documents'), { recursive: true });
    const sib = path.join(to, 'Users/seed/Documents/small.bzrestore-part');
    fs.writeFileSync(sib, 'my own file');
    const mine = path.join(to, 'Users/seed/Documents/other.txt');
    fs.writeFileSync(mine, 'my other file');
    r = await restore(to, '/Users/seed/Documents');
    check(fs.readFileSync(sib, 'utf8') === 'my own file', 'an existing small.bzrestore-part is not touched', r.out);
    check(fs.readFileSync(mine, 'utf8') === 'my other file' && !r.ok && /already exists/.test(r.out), 'an existing file at the final name is not replaced and the file fails', r.out);
    check(fs.readFileSync(path.join(to, docs)).equals(small), 'the other file in the selection still restores', r.out);
    check(walk(to).every((f) => !f.includes('.bzrestore-') || f.endsWith('small.bzrestore-part')), 'no temporary file is left', walk(to).join(' '));

    // 4b. A linked folder inside the destination is never followed.
    if (process.platform !== 'win32') {
      to = path.join(tmp, 'safe-link');
      const outside = path.join(tmp, 'safe-link-outside');
      fs.mkdirSync(to, { recursive: true });
      fs.mkdirSync(outside, { recursive: true });
      fs.symlinkSync(outside, path.join(to, 'Users'));
      r = await restore(to, docs);
      check(!r.ok && walk(outside).length === 0 && /link or not a folder/.test(r.out), 'a symbolic link below the destination is refused and nothing lands outside', r.out + walk(outside).join(' '));
    }

    // 4c. A download cut short leaves nothing under the final name.
    to = path.join(tmp, 'safe-cut');
    await setFaults({ faults: [{ path: '/api/download_b1_files_from_vault', status: 200, times: 5, mode: 'truncate' }] });
    r = await restore(to, docs);
    check(!r.ok && walk(to).length === 0, 'an interrupted download leaves no file and no temporary', r.out + walk(to).join(' '));
  },
};
export default scenario;
