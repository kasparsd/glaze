import fs from 'node:fs';
import path from 'node:path';
import { check, bz, journal, resetDebug, setFaults, seedSignin, officialStyleClient, tmp, type Scenario } from '../lib/harness.ts';

/** `count` small files with distinct contents (equal contents would be deduplicated, not uploaded). */
function manyFiles(name: string, count: number): string {
  const dir = path.join(tmp, name);
  fs.mkdirSync(dir, { recursive: true });
  for (let i = 0; i < count; i++) fs.writeFileSync(path.join(dir, `f${String(i).padStart(5, '0')}.txt`), `${name} file ${i}, ${'x'.repeat(40)}\n`);
  return dir;
}

const UPLOADS = new Set(['/api/upload_batch_of_files', '/api/upload_to_vault']);
const pods = (j: Array<{ pod: number | null; status: number | null }>): string => j.map((e) => `${e.pod}:${e.status}`).join(' ');
/** The same, by pod (then status): with batches in flight together the order requests arrive in is not fixed. */
const podsSorted = (j: Array<{ pod: number | null; status: number | null }>): string => pods([...j].sort((a, b) => (a.pod ?? 0) - (b.pod ?? 0) || (a.status ?? 0) - (b.status ?? 0)));

const scenario: Scenario = {
  snapshotShapes: false,
  name: 'upload-targets',
  about: 'R26: one get_b1_upload_urls per pass; four slots, each with a primary and a fallback target; a refused batch goes at once to the fallback (and the slot swaps); when both refuse, one more fetch and the pass ends with the batch pending, reported plainly with a failing exit status',
  source: 'machine 3 captures and the client binary (docs/protocol/spec.md, "When targets are fetched"); the production refusals (HTTP 500 interrupted) of the Windows benchmark, 2026-12-11, whose cause is UNKNOWN. Which target is a slot\'s fallback, and which slot a batch uses, is ASSUMED',
  async run() {
    await seedSignin('default');
    const c = await officialStyleClient();

    // 1. A pass of six batches (5,500 files, 999 per batch) on one fetch: four batches are in flight, one per slot,
    // so all four targets are used, none twice at once (see concurrent-uploads).
    const many = manyFiles('targets-many', 5500);
    await resetDebug();
    await setFaults({ uploadTargets: 4, distinctTargets: true });
    let r = bz(['backup', many], {}, c.data);
    let j = await journal();
    let up = j.filter((e) => UPLOADS.has(e.path));
    let fetches = j.filter((e) => e.path === '/api2/get_b1_upload_urls').length;
    check(r.ok && /6 batch\(es\) accepted .*, 0 refused/.test(r.out), 'a pass of six batches succeeds', r.out);
    check(fetches === 1, 'targets are fetched once per pass, not per batch', `${fetches} fetches`);
    const perPod = [0, 1, 2, 3].map((p) => up.filter((e) => e.pod === p && e.status === 200).length);
    check(up.length === 6 && perPod.every((n) => n >= 1 && n <= 3), 'batches go to the four slots, each slot keeping its target for the pass', pods(up));

    // 1b. One batch in flight: the slots go in turn.
    const turn = manyFiles('targets-turn', 4500); // 5 batches
    await resetDebug();
    await setFaults({ uploadTargets: 4, distinctTargets: true });
    r = bz(['backup', turn, '--batches-in-flight', '1'], {}, c.data);
    j = await journal();
    up = j.filter((e) => UPLOADS.has(e.path));
    check(r.ok && pods(up) === '0:200 1:200 2:200 3:200 0:200', 'with one batch in flight the four slots go in turn', pods(up));

    // 2. The first batch's target refuses (HTTP 500 interrupted): the same batch goes at once to the slot's fallback,
    // sealed for that target (the emulator refuses a chunk naming another target's cvt), and the slot keeps the fallback.
    const refuse = manyFiles('targets-refuse', 3500);
    await resetDebug();
    await setFaults({ uploadTargets: 4, distinctTargets: true, faults: [{ path: '/api/upload_batch_of_files', pod: 0, status: 500, reason: 'interrupted', times: 1 }] });
    r = bz(['backup', refuse], {}, c.data);
    j = await journal();
    up = j.filter((e) => UPLOADS.has(e.path));
    fetches = j.filter((e) => e.path === '/api2/get_b1_upload_urls').length;
    check(r.ok && /4 batch\(es\) accepted .*, 0 refused/.test(r.out), 'a batch refused by its target is accepted by the fallback and the pass succeeds', r.out);
    check(podsSorted(up) === '0:500 1:200 1:200 2:200 3:200' && fetches === 1, 'the fallback is tried at once, the slot swaps to it, and no new fetch is made', `${pods(up)}; ${fetches} fetches`);
    check(/1 batch\(es\) were refused by their target and sent to the fallback target/.test(r.out), 'the summary mentions the fallback', r.out);

    // 3. Both targets refuse: one more fetch, the pass ends, the batch (and the rest) wait; plain summary, failing exit status.
    const refusedAll = manyFiles('targets-refused-all', 3100);
    await resetDebug();
    await setFaults({ uploadTargets: 4, distinctTargets: true, faults: [{ path: '/api/upload_batch_of_files', status: 500, reason: 'interrupted', times: 1000 }] });
    r = bz(['backup', refusedAll, '--batches-in-flight', '1'], {}, c.data);
    j = await journal();
    up = j.filter((e) => UPLOADS.has(e.path));
    fetches = j.filter((e) => e.path === '/api2/get_b1_upload_urls').length;
    check(!r.ok, 'a pass that leaves files waiting exits with an error', r.out);
    check(/NOT FINISHED: 3100 file\(s\) still waiting to upload/.test(r.out), 'the summary says how many files are still waiting', r.out);
    check(/upload incomplete: 3100 file\(s\) still waiting/.test(r.out), 'the error line says the upload is incomplete', r.out);
    check(up.length === 2 && fetches === 2, 'it tries the primary and the fallback, fetches targets once more, and ends the pass', `${pods(up)}; ${fetches} fetches`);

    // 3b. The same with four batches in flight: each of the four tries twice, the pass fetches once more (not once per batch)
    // and ends; everything is still waiting.
    await resetDebug();
    // (Each request takes 3 s to answer, so all four batches are sent before the first one's second try is refused.)
    await setFaults({ uploadTargets: 4, distinctTargets: true, delays: [{ path: '/api/upload_batch_of_files', ms: 3000 }], faults: [{ path: '/api/upload_batch_of_files', status: 500, reason: 'interrupted', times: 1000 }] });
    r = bz(['backup', refusedAll], {}, c.data);
    j = await journal();
    up = j.filter((e) => UPLOADS.has(e.path));
    fetches = j.filter((e) => e.path === '/api2/get_b1_upload_urls').length;
    check(!r.ok && /NOT FINISHED: 3100 file\(s\) still waiting to upload/.test(r.out), 'four refused batches in flight leave everything waiting and exit with an error', r.out);
    check(up.length === 8 && fetches === 2, 'each of the four tries a primary and a fallback, and targets are fetched once more, not four times', `${pods(up)}; ${fetches} fetches`);

    // 4. The next pass, with the targets healthy again, sends everything.
    await resetDebug();
    await setFaults({ uploadTargets: 4, distinctTargets: true });
    r = bz(['backup', refusedAll], {}, c.data);
    check(r.ok && /, 0 refused/.test(r.out) && /0 pending, 0 rejected/.test(r.out), 'the next pass uploads the waiting files and finishes', r.out);

    // 5. The diagnostic: per attempt, the host, slot, sizes and timings, and the pod's answer, never a token.
    const traced = manyFiles('targets-trace', 30);
    await resetDebug();
    await setFaults({ uploadTargets: 4, distinctTargets: true, faults: [{ path: '/api/upload_batch_of_files', pod: 0, status: 500, reason: 'interrupted', times: 1 }] });
    r = bz(['backup', traced], { BZCLIENT_UPLOAD_TRACE: '1' }, c.data);
    check(/upload-trace: batch=0 slot=0 attempt=1 host=127\.0\.0\.1:\d+ files=30 bytes=\d+ since_fetch=[\d.]+s seal=\d+ms send=\d+ms result=refused/.test(r.out)
      && /upload-trace: batch=0 slot=0 attempt=2 .*result=accepted/.test(r.out)
      && /upload-trace: reply call=upload_batch_of_files host=127\.0\.0\.1:\d+ request_bytes=\d+ status=500 body=.*reason="interrupted"/.test(r.out), 'BZCLIENT_UPLOAD_TRACE=1 logs each attempt with its host, timings and the pod\'s answer', r.out);
    check(!/bz_auth_token|authorization/i.test(r.out.split('\n').filter((l) => l.startsWith('upload-trace')).join('\n')), 'the trace shows no token');
  },
};
export default scenario;
