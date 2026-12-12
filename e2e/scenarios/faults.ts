import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { check, bz, journal, resetDebug, setFaults, seedSignin, seedHosts, officialStyleClient, clientForSeeded, restoreViaAccount, onPlatform, tmp, type Scenario } from '../lib/harness.ts';

const scenario: Scenario = {
  snapshotShapes: false, // which retries and catalog checks happen depends on timing under faults
  name: 'faults',
  about: 'scripted server faults: HTTP 500 from an upload target, 429 from filecheck, incorrect_ibs_code, a refused vault upload',
  source: 'wine-machine2 flows (HTTP 500 from two pods before the third accepted, R9; incorrect_ibs_code, P12). The official client\'s retry order and delays are UNKNOWN: these checks pin what Glaze does (R26: a refused batch goes at once to its slot\'s fallback target, then, if that refuses too, the pass fetches targets again)',
  async run() {
    await seedSignin('default');
    const c = await officialStyleClient();
    const file = (name: string, body: string | Buffer): string => { const p = path.join(tmp, name); fs.writeFileSync(p, body); return p; };

    // 1. HTTP 500 from the batch's target: the official client sends it at once to the slot's fallback (sealed again for that target's cvt), with no new fetch.
    await resetDebug();
    await setFaults({ uploadTargets: 3, distinctTargets: true, faults: [
      { path: '/api/upload_batch_of_files', pod: 0, status: 500, reason: 'interrupted', times: 1 },
    ] });
    const f1 = file('fault-1.txt', 'first file, through a failing target\n');
    let r = bz(['push', f1], {}, c.data);
    const all = await journal();
    let j = all.filter((e) => e.path === '/api/upload_batch_of_files');
    check(r.ok && j.map((e) => `${e.pod}:${e.status}`).join(' ') === '0:500 1:200' && all.filter((e) => e.path === '/api2/get_b1_upload_urls').length === 1,
      'a batch refused (500) by its slot\'s target goes at once to the slot\'s fallback target and is accepted, with no new fetch (R26)', `${r.out}\n${j.map((e) => `${e.pod}:${e.status}`).join(' ')}`);
    const back = path.join(tmp, 'fault-1.back');
    r = await restoreViaAccount(c.hguid, f1, back);
    check(r.ok && fs.readFileSync(path.join(back, ...f1.split(path.sep).filter(Boolean)), 'utf8') === fs.readFileSync(f1, 'utf8'), 'the file the second attempt accepted restores through the account', r.out);

    // 2. Both targets refuse the batch: two tries, one more fetch, the pass fails, nothing is marked uploaded, the next pass sends it.
    await resetDebug();
    await setFaults({ uploadTargets: 2, distinctTargets: true, faults: [
      { path: '/api/upload_batch_of_files', status: 500, reason: 'interrupted', times: 100 },
    ] });
    const f2 = file('fault-2.txt', 'second file, every target refuses\n');
    r = bz(['push', f2], {}, c.data);
    const jf = await journal();
    const failed = jf.filter((e) => e.path === '/api/upload_batch_of_files').length;
    check(!r.ok && failed === 2 && jf.filter((e) => e.path === '/api2/get_b1_upload_urls').length === 2 && /1 refused/.test(r.out) && /NOT FINISHED: 1 file\(s\) still waiting/.test(r.out), 'when both targets answer 500 the batch is tried twice, targets are fetched once more, and the push fails and says what is waiting', `${failed} tries\n${r.out}`);
    await resetDebug();
    r = bz(['push', f2], {}, c.data);
    check(r.ok && r.out.includes('0 refused'), 'the next push sends the file once the targets accept it', r.out);

    // 3. filecheck answers 429 (the filecheck follows a testimony, which needs the machine's volumes: macOS): the pass still finishes (the upload is safe); the catalog check is retried by a later pass.
    if (onPlatform(['darwin'], 'the 429 from filecheck (the pass reaches filecheck only with a testimony)')) {
    await resetDebug();
    await setFaults({ faults: [{ path: '/api/filecheck', status: 429, times: 1 }] });
    const f3 = file('fault-3.txt', 'third file, filecheck is rate limited\n');
    r = bz(['push', f3], {}, c.data);
    const fc = (await journal()).filter((e) => e.path === '/api/filecheck');
    check(r.ok && r.out.includes('0 refused') && fc.length >= 1 && fc[0]!.status === 429, 'a 429 from filecheck does not fail the upload pass', `${r.out}\n${fc.map((e) => e.status).join(' ')}`);
    }

    // 3b. A file check that is not clean, with instructions: logged, nothing done (R22). The log stays whole and no
    // comb is re-sent; the pass is not a failure.
    if (onPlatform(['darwin'], 'the non-clean file check (the pass reaches filecheck only with a testimony)')) {
    await resetDebug();
    const logFiles = (): string[] => {
      const out: string[] = [];
      const walk = (d: string): void => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const p = path.join(d, e.name); if (e.isDirectory()) walk(p); else if (/^bz_done_\d{8}_0\.dat$/.test(e.name)) out.push(p); } };
      walk(c.data);
      return out.sort();
    };
    const logBefore = logFiles().map((p) => fs.readFileSync(p, 'utf8'));
    await setFaults({ faults: [{ path: '/api/filecheck', status: 200, type: 'xml', times: 1,
      body: '<?xml version="1.0" encoding="UTF-8" ?><filecheckresponse><metainfo bypass="false" hguid="x" file_check_is_clean="false" safety_frozen="not_frozen" />'
        + '<verify_failed filename="bz_done_20261209_1.bzff" reason="wrong_size_bz_comb_3424" />'
        + '<remove_from_all_bzdone bzfileid_short="0123456789abcdef" backupdatetime="20261209000000"/></filecheckresponse>' }] });
    const f3b = file('fault-3b.txt', 'a file checked by a server that is unhappy\n');
    r = bz(['push', f3b], {}, c.data);
    const jb = await journal();
    const combsAfter = jb.filter((e) => e.path === '/api/upload_bzcomb').length;
    const logAfter = logFiles().map((p) => fs.readFileSync(p, 'utf8'));
    check(r.ok && r.out.includes('0 refused') && /file check not clean/.test(r.out) && r.out.includes('wrong_size_bz_comb_3424') && !r.out.includes('0123456789abcdef'),
      'a non-clean file check is logged (reason named, no fileId echoed) and the pass still succeeds', r.out);
    check(logBefore.length > 0 && logAfter.length >= logBefore.length && logBefore.every((t, i) => logAfter[i]!.startsWith(t)) && combsAfter === 1,
      'no instruction in the reply was applied: every log line is still there and no comb was re-sent in answer', `${combsAfter} comb uploads`);
    }

    // 4. incorrect_ibs_code: a taken-over host expects its inherit code in every sync_host_info.
    const [h] = await seedHosts([{ name: 'seeded-inherited', ibsCode: 'ibs_0123456789abcdef01234567' }]);
    await resetDebug();
    const without = clientForSeeded(h!);
    const f4 = file('fault-4.txt', 'fourth file, wrong inherit code\n');
    r = bz(['push', f4], {}, without.data);
    const sync = (await journal()).filter((e) => e.path === '/api/sync_host_info');
    check(!r.ok && sync.length >= 1 && sync.every((e) => e.status === 500), 'sync_host_info with the wrong ibs_code is refused (500) and the push fails', `${r.out}\n${sync.map((e) => e.status).join(' ')}`);
    const withCode = clientForSeeded(h!, 'ibs_0123456789abcdef01234567', path.join(tmp, 'seeded-with-code'));
    r = bz(['push', f4], {}, withCode.data);
    check(r.ok && r.out.includes('0 refused'), 'with the host\'s inherit code the same push succeeds', r.out);

    // 5. The vault refusal, by the generic fault (the older switch is exercised in `sizes`): the file is refused
    // once, reported as such, and a later push sends it.
    await resetDebug();
    await setFaults({ faults: [{ path: '/api/upload_to_vault', status: 400, reason: 'content_length_greater_than_maximum', times: 1 }] });
    const big = file('fault-5.bin', crypto.randomBytes(20 * 1024 * 1024));
    r = bz(['push', big], {}, c.data);
    let v = (await journal()).filter((e) => e.path === '/api/upload_to_vault');
    check(!r.ok && r.out.includes('1 refused'), 'a refused vault upload is reported as refused, and the pass fails', `${r.out}\n${v.map((e) => e.status).join(' ')}`);
    check(v.length === 1 && v[0]!.status === 400, 'the refused vault upload is tried once per pass on a single-target server (no fallback), not in a loop', v.map((e) => e.status).join(' '));
    r = bz(['push', big], {}, c.data);
    v = (await journal()).filter((e) => e.path === '/api/upload_to_vault');
    check(r.ok && v.at(-1)!.status === 200, 'the next push sends it by the vault', `${r.out}\n${v.map((e) => e.status).join(' ')}`);
  },
};
export default scenario;
