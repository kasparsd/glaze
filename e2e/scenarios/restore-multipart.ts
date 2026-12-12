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
  about: 'restore-account with a large file: put together from its parts, nothing left when a part fails; mixed selections; local write safety (existing files, linked folders, interrupted downloads)',
  source: 'production candidate list of a 200 MiB file, 2026-12-12 (header k1_n00014 and 20 k5 lines); spec section 6',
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
    const big = 'Users/seed/Big/large.bin';
    const whole = (to: string): boolean => fs.existsSync(path.join(to, big)) && fs.readFileSync(path.join(to, big)).equals(large);

    // 1. A large file alone: put together from its parts, byte-exact.
    await resetDebug();
    let to = path.join(tmp, 'mp-large');
    let r = await restore(to, '/Users/seed/Big/large.bin');
    check(r.ok && whole(to) && /SHA-1 of each of 6 parts verified/.test(r.out), 'a large file restores byte-exact from its parts', r.out);
    check(walk(to).length === 1 && Math.abs(fs.statSync(path.join(to, big)).mtimeMs - 1_700_000_200_000) < 2000, 'nothing else is left, and it carries its modification time', walk(to).join(' '));
    let s = await stats();
    check(s.length === 1 && s[0]!.restoreSuccess === true && s[0]!.filesSuccessfullyRestored === 1 && s[0]!.bytesSuccessfullyRestored === large.length, 'the statistics report one file and its size once', JSON.stringify(s));

    // 2. Mixed, in both orders (a second path must not drop the first pick).
    for (const order of [['/Users/seed/Documents/small.txt', '/Users/seed/Big/large.bin'], ['/Users/seed/Big/large.bin', '/Users/seed/Documents/small.txt']]) {
      const name = order[0]!.includes('Big') ? 'large-first' : 'small-first';
      to = path.join(tmp, `mp-mixed-${name}`);
      r = await restore(to, ...order);
      const got = path.join(to, 'Users/seed/Documents/small.txt');
      check(r.ok && whole(to) && fs.existsSync(got) && fs.readFileSync(got).equals(small) && walk(to).length === 2, `mixed selection (${name}): both files restore byte-exact`, r.out);
    }

    // 3. A part that is cut short on the way: no file under the final name and no temporary.
    to = path.join(tmp, 'mp-cut');
    await setFaults({ faults: [{ path: '/api/download_b1_files_from_vault', status: 200, times: 50, mode: 'truncate' }] });
    r = await restore(to, '/Users/seed/Big/large.bin');
    check(!r.ok && walk(to).length === 0 && /part 1 of 6: .*tried 5 times/s.test(r.out), 'a large file with a failed part names it and leaves nothing', r.out + walk(to).join(' '));
    await setFaults({ faults: [] });

    // A download that fails twice and then works: the file still restores.
    to = path.join(tmp, 'mp-retry');
    await setFaults({ faults: [{ path: '/api/download_b1_files_from_vault', status: 500, times: 2 }] });
    r = await restore(to, '/Users/seed/Big/large.bin');
    check(r.ok && whole(to) && /trying again/.test(r.out), 'a part that fails twice is retried and the file restores', r.out);
    await setFaults({ faults: [] });

    // Recording the list: every line is saved, nothing is downloaded.
    await resetDebug();
    const list = path.join(tmp, 'mp-list.txt');
    const reported = (await stats()).length;
    r = bz(['restore-account', '--server', URL_, '--email', 'e2e@example.test', '--computer', a!.hguid, '--save-list', list, '/Users/seed/Big/large.bin'], await env());
    const lines = fs.existsSync(list) ? fs.readFileSync(list, 'utf8').split('\n').filter(Boolean) : [];
    check(r.ok && lines.length === 7 && lines[0]!.split('\t')[4] === 'k1_n00006' && lines.every((l) => l.split('\t').length === 11), '--save-list writes each candidate line with all columns', r.out);
    check((await stats()).length === reported, '--save-list reports no restore', r.out);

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
    await setFaults({ faults: [{ path: '/api/download_b1_files_from_vault', status: 200, times: 50, mode: 'truncate' }] });
    r = await restore(to, docs);
    check(!r.ok && walk(to).length === 0, 'an interrupted download leaves no file and no temporary', r.out + walk(to).join(' '));
  },
};
export default scenario;
