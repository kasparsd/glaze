import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { check, bz, journal, resetDebug, seedSignin, seedHosts, shapeCheck, nextTotp, tmp, OWNER_PASSWORD, URL_, type Scenario } from '../lib/harness.ts';

const scenario: Scenario = {
  name: 'restore-seeded',
  about: "restore-account against a seeded account (two computers, one expired license): the Restore App's request shapes and order, bytes verified",
  source: 'wine3 flows (restore: list_b1_computers, user_b1_build_file_tree, candidate list, download_b1_files_from_vault, upload_restore_stats); spec section 6',
  async run() {
    await seedSignin('default');
    const small = Buffer.from('seeded small file\n');
    const other = crypto.randomBytes(5000);
    const [a, b] = await seedHosts([
      { name: 'seeded-mac', license: 'licensed', files: [
        { path: '/Users/seed/Documents/small.txt', content: small, mtimeMs: 1_700_000_000_123 },
        { path: '/Users/seed/Documents/sub/other.bin', content: other, mtimeMs: 1_700_000_100_000 },
        { path: '/Users/seed/Pictures/pic.bin', content: Buffer.from('picture'), mtimeMs: 1_700_000_200_000 },
      ] },
      { name: 'seeded-lapsed', license: 'expired', files: [{ path: '/Users/old/a.txt', content: Buffer.from('lapsed host\n') }] },
    ]);
    check(a !== undefined && b !== undefined && a.chunks === 3, 'seed: two computers, three files on the first');

    await resetDebug();
    const env = async () => ({ BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
    let r = bz(['restore-account', '--server', URL_, '--email', 'e2e@example.test'], await env());
    check(r.ok && r.out.includes(a!.hguid) && r.out.includes(b!.hguid) && /seeded-mac/.test(r.out), 'restore-account lists both seeded computers', r.out);

    const to = path.join(tmp, 'restore-seeded-out');
    r = bz(['restore-account', '--server', URL_, '--email', 'e2e@example.test', '--computer', a!.hguid, '--to', to, '/Users/seed/Documents'], await env());
    const got = (p: string): Buffer | null => (fs.existsSync(path.join(to, p)) ? fs.readFileSync(path.join(to, p)) : null);
    check(r.ok && got('Users/seed/Documents/small.txt')?.equals(small) === true && got('Users/seed/Documents/sub/other.bin')?.equals(other) === true,
      'a folder restores its files byte-exact under --to', r.out);
    check(got('Users/seed/Pictures/pic.bin') === null, 'a file outside the picked folder is not restored');
    const mtime = fs.statSync(path.join(to, 'Users/seed/Documents/small.txt')).mtimeMs;
    check(Math.abs(mtime - 1_700_000_000_123) < 2000, 'the restored file carries its modification time', String(mtime));

    const j = await journal();
    const order = j.filter((e) => !e.fault).map((e) => e.path.startsWith('/file/') ? '/file/*' : e.path);
    const first = (p: string): number => order.indexOf(p);
    const seq = ['/b2api/v1/b2_create_session', '/b2api/v1/b2_present_credentials', '/api2/list_b1_computers', '/api2/user_b1_build_file_tree', '/file/*', '/api/download_b1_files_from_vault', '/api2/upload_restore_stats'];
    const lastOf = (p: string): number => order.lastIndexOf(p);
    // The last of the first restore run: list (second run's) is later than the first run's stats, so look at the second run only.
    const second = order.lastIndexOf('/api2/list_b1_computers');
    const run = order.slice(second);
    check(seq.slice(2).every((p, i, arr) => i === 0 || run.indexOf(p) > run.indexOf(arr[i - 1]!)), 'the restore calls come in the Restore App order (list, tree, candidate list, vault, stats)', run.join(' '));
    void first; void lastOf;
    // KNOWN GAPS: key order of the JSON bodies (R11: Glaze writes keys alphabetically, the app in its own
    // order), and in the stats the platform value and the systemInfo hardware keys (a Mac is not the
    // Windows app; the hw.* and storage values are not collected).
    shapeCheck(j, 'POST /api2/list_b1_computers', [], "the request has the Restore App's shape");
    shapeCheck(j, 'POST /api2/user_b1_build_file_tree', ['key order'], "the request has the Restore App's shape, key order aside (R11)");
    shapeCheck(j, 'POST /api/download_b1_files_from_vault', ['key order'], "the request has the Restore App's shape, key order aside (R11)");
    shapeCheck(j, 'POST /api2/upload_restore_stats', ['key order', 'body.os', 'body.systemInfo'], "the request has the Restore App's shape, key order, os and systemInfo aside (R11, Mac host)");
    // The tree calls: the candidate-list calls carry fewer fields than the browsing ones (CONFIRMED).
    const tree = j.filter((e) => e.path === '/api2/user_b1_build_file_tree');
    const actions = tree.map((e) => String((e.body.json as { action?: string })?.action));
    check(actions[0] === 'load_tree' && actions.includes('update_folder') && actions.includes('assign_restore_id_and_create_candidate_list') && actions.includes('user_b1_candidate_list_status'),
      'the tree calls run load_tree, update_folder, assign_restore_id_and_create_candidate_list, user_b1_candidate_list_status', actions.join(' '));
    const stats = (await (await fetch(`${URL_}/debug/restore-stats`)).json()) as Array<{ filesSuccessfullyRestored: number }>;
    check(stats.length === 1 && stats[0]!.filesSuccessfullyRestored === 2, 'the restore reported two files restored');
    r = bz(['restore-account', '--server', URL_, '--email', 'e2e@example.test', '--computer', b!.hguid, '--to', path.join(tmp, 'lapsed-out'), '/Users/old/a.txt'], await env());
    check(r.ok, 'a computer with an expired license restores (the server decides, as production does for restores)', r.out);
  },
};
export default scenario;
