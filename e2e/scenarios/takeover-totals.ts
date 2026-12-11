import fs from 'node:fs';
import path from 'node:path';
import { check, bz, journal, resetDebug, setFaults, seedSignin, writeOfficialInstall, tmp, URL_, fetch, type Scenario } from '../lib/harness.ts';

interface Catalog { lastTestimony: Record<string, string> | null; testimonies: number; stage: string }

const scenario: Scenario = {
  name: 'takeover-totals',
  platforms: ['darwin'], // the pass publishes a testimony with the machine's volumes (a Linux client sends none)
  about: 'R4: after taking over an official install, the progress in sync_host_info and in the host testimony agrees the way the official client reports it',
  source: 'wine-machine3 flows (89 of 90 steady-state syncs: totfiles = selected - remaining files, totbytes = selected - remaining bytes, curbytes = 0, next to a testimony)',
  async run() {
    await seedSignin('default');
    const inst = await writeOfficialInstall();
    if (!inst) return;
    const { hguid, files, put, edit, bzdata, install } = inst;
    const data = path.join(tmp, 'takeover-client');
    let r = bz(['--profile', 'inh', 'inherit', '--from', bzdata, '--install-dir', install, '--server', URL_], {}, data);
    check(r.ok, 'inherit takes the official install over', r.out);

    // A new file on top of the official state, which the server refuses (HTTP 500 from its one upload
    // target): the pass ends with that file still to send, as the official client's does when it is mid-way.
    const added = put('new.txt', 'a new file after the takeover\n', 1_700_000_300);
    await resetDebug();
    await setFaults({ uploadTargets: 1, faults: [{ path: '/api/upload_batch_of_files', status: 500, times: 50 }] });
    r = bz(['--profile', 'inh', 'backup', files], {}, data);
    check(!r.ok || /[1-9][0-9]* refused/.test(r.out), 'the new file is refused, so the new file and the edited one stay to send', r.out);

    const cat = (await (await fetch(`${URL_}/debug/catalog/${hguid}`)).json()) as Catalog;
    const t = cat.lastTestimony;
    check(t !== null && cat.testimonies >= 1, 'the pass sent a testimony', JSON.stringify(cat.testimonies));
    if (!t) return;
    const n = (k: string): number => Number(t[k]);
    const syncs = (await journal()).filter((e) => e.path === '/api/sync_host_info' && !e.fault);
    const field = (e: (typeof syncs)[number], name: string): number => Number(e.body.parts?.find((p) => p.name === name)?.value);
    const last = syncs.at(-1)!;
    const sel = [n('tot_sel_for_backup_numfiles'), n('tot_sel_for_backup_numbytes')];
    const rem = [n('tot_remaining_files_numfiles'), n('tot_remaining_files_numbytes')];
    check(rem[0] === 2 && rem[1] === fs.statSync(added).size + fs.statSync(edit).size, 'the testimony reports the two refused files as remaining', JSON.stringify(rem));
    check(sel[0]! >= 4, 'the testimony counts the taken-over files and the new one as selected', String(sel[0]));
    check(field(last, 'totfiles') === sel[0]! - rem[0]! && field(last, 'totbytes') === sel[1]! - rem[1]! && field(last, 'curbytes') === 0,
      'the closing sync carries selected minus remaining (files and bytes) and curbytes 0, as the official client does (R4)',
      `sync ${field(last, 'totfiles')}/${field(last, 'curbytes')}/${field(last, 'totbytes')} testimony ${sel.join('/')} remaining ${rem.join('/')}`);
    // At the start of the pass the official client has already counted what is still to send.
    const first = syncs[0]!;
    check(field(first, 'totfiles') <= sel[0]! && field(first, 'curbytes') === 0, 'no sync claims more files done than are selected, and none reports bytes in flight',
      syncs.map((e) => `${field(e, 'totfiles')}/${field(e, 'curbytes')}/${field(e, 'totbytes')}`).join(' '));
  },
};
export default scenario;
