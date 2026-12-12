import fs from 'node:fs';
import path from 'node:path';
import { check, bz, journal, resetDebug, setFaults, seedSignin, officialStyleClient, tmp, URL_, type Scenario } from '../lib/harness.ts';

/**
 * `count` files of 1 MiB with distinct contents (equal contents would be deduplicated, not uploaded):
 * a heading and zeros, which seal cheaply. Ten of them make one batch (a batch is sent when it
 * reaches 10 MiB), so `count` of 40 is four batches. Sealing stays quick, so the time of the pass is
 * the time on the wire, which the scenarios set.
 */
function batchesOfFiles(name: string, batches: number): string {
  const dir = path.join(tmp, name);
  fs.mkdirSync(dir, { recursive: true });
  for (let i = 0; i < batches * 10; i++) {
    const body = Buffer.alloc(1 << 20);
    body.write(`${name} file ${i}\n`);
    fs.writeFileSync(path.join(dir, `f${String(i).padStart(4, '0')}.bin`), body);
  }
  return dir;
}

const BATCH = '/api/upload_batch_of_files';

/** The most of these requests that were being handled at once, from each one's arrival time and duration. */
function peakOverlap(entries: Array<{ at?: number; ms?: number | null }>): number {
  const edges: Array<[number, number]> = [];
  for (const e of entries) if (e.at !== undefined && e.ms != null) edges.push([e.at, 1], [e.at + e.ms, -1]);
  edges.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  let now = 0;
  let peak = 0;
  for (const [, d] of edges) peak = Math.max(peak, (now += d));
  return peak;
}

const scenario: Scenario = {
  snapshotShapes: false,
  name: 'concurrent-uploads',
  about: 'Up to 4 batches are in flight at once (the official client has 4 upload threads), each on its own target with its own timestamp; one slow target does not hold the others back; --batches-in-flight 1 sends one at a time',
  source: 'machine 3 captures (docs/protocol/spec.md, "Upload targets, retries and speed tests": 4 slots, up to 4 batches in flight, one get_b1_upload_urls per pass; "Batch timestamps": every batch its own m<time>)',
  async run() {
    await seedSignin('default');
    const c = await officialStyleClient();

    // 1. Four targets that each take 5 s per batch: four batches are on the wire together.
    const four = batchesOfFiles('concurrent-four', 4);
    await resetDebug();
    await setFaults({ uploadTargets: 4, distinctTargets: true, delays: [{ path: BATCH, ms: 5000 }] });
    let r = bz(['backup', four], {}, c.data);
    let j = await journal();
    let up = j.filter((e) => e.path === BATCH);
    check(r.ok && /4 batch\(es\) accepted .*, 0 refused/.test(r.out), 'four batches are all accepted', r.out);
    check(up.length === 4 && up.every((e) => e.status === 200), 'none was refused or sent twice', up.map((e) => `${e.pod}:${e.status}`).join(' '));
    check(peakOverlap(up) === 4, 'four batches were in flight at once, not more', `peak ${peakOverlap(up)}`);
    check(/up to 4 batches were on the wire at once/.test(r.out), 'the pass reports it', r.out);
    check(new Set(up.map((e) => e.pod)).size === 4, 'each went to a different target', up.map((e) => e.pod).join(' '));
    const fguids = (await (await fetch(`${URL_}/debug/accepted-fguids`)).json()) as string[];
    const times = new Set(fguids.map((f) => /_d(\d{8})_m(\d{6})_/.exec(f)?.slice(1).join('')));
    check(fguids.length === 4 && times.size === 4 && !times.has(undefined), 'four batches carry four different timestamps', fguids.join('\n'));
    check(j.filter((e) => e.path === '/api2/get_b1_upload_urls').length === 1, 'one get_b1_upload_urls for the pass');

    // 2. One slow target: the others finish their batches while it is still busy.
    const slow = batchesOfFiles('concurrent-slow-target', 8);
    await resetDebug();
    await setFaults({ uploadTargets: 4, distinctTargets: true, delays: [{ path: BATCH, pod: 0, ms: 8000 }] });
    r = bz(['backup', slow], {}, c.data);
    j = await journal();
    up = j.filter((e) => e.path === BATCH);
    check(r.ok && /8 batch\(es\) accepted .*, 0 refused/.test(r.out), 'a slow target does not fail the pass', r.out);
    const ends = (e: (typeof up)[number]): number => (e.at ?? 0) + (e.ms ?? 0);
    const slowEnd = Math.max(...up.filter((e) => e.pod === 0).map(ends));
    const doneBefore = up.filter((e) => e.pod !== 0 && ends(e) < slowEnd).length;
    // Under load (scenarios run in parallel and sealing is slow in a debug build) the last batch or two may start late.
    check(up.filter((e) => e.pod === 0).length <= 2 && doneBefore >= 4, 'the others finished their batches while the slow target was still busy', `${doneBefore} of ${up.length - 1} done before the slow one; pods ${up.map((e) => e.pod).join(' ')}`);

    // 3. --batches-in-flight 1 sends them one at a time.
    const one = batchesOfFiles('concurrent-one', 4);
    await resetDebug();
    await setFaults({ uploadTargets: 4, distinctTargets: true, delays: [{ path: BATCH, ms: 100 }] });
    r = bz(['backup', one, '--batches-in-flight', '1'], {}, c.data);
    j = await journal();
    up = j.filter((e) => e.path === BATCH);
    check(r.ok && /4 batch\(es\) accepted .*, 0 refused/.test(r.out), 'four batches are accepted', r.out);
    check(peakOverlap(up) === 1, 'never more than one in flight with --batches-in-flight 1', `peak ${peakOverlap(up)}`);
    check(!/on the wire at once/.test(r.out), 'and the pass does not report overlap', r.out);

    // 4. A target that refuses a batch while the others are in flight: the fallback takes it, every batch is accepted once.
    const refuse = batchesOfFiles('concurrent-refused', 4);
    await resetDebug();
    await setFaults({ uploadTargets: 4, distinctTargets: true, delays: [{ path: BATCH, ms: 3000 }], faults: [{ path: BATCH, pod: 2, status: 500, reason: 'interrupted', times: 1 }] });
    r = bz(['backup', refuse], {}, c.data);
    j = await journal();
    up = j.filter((e) => e.path === BATCH);
    check(r.ok && /4 batch\(es\) accepted .*, 0 refused/.test(r.out), 'a refused first send is retried on the fallback while others fly', r.out);
    check(up.length === 5 && up.filter((e) => e.status !== 200).length === 1, 'five sends: four accepted and the one refusal', up.map((e) => `${e.pod}:${e.status}`).join(' '));
    check(peakOverlap(up) >= 3, 'the others stayed in flight', `peak ${peakOverlap(up)}`);
  },
};
export default scenario;
