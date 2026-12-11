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

const scenario: Scenario = {
  snapshotShapes: false,
  name: 'batch-timestamps',
  about: 'R9/R26: every batch has its own timestamp (batch fguid, chunk headers), so a target that took a batch does not refuse the next one; the emulator refuses a reused fguid with HTTP 500 interrupted, as production does',
  source: 'machine 3 captures (docs/protocol/spec.md, "Batch timestamps": 51 official batches, each with its own m<time>, none repeated with one cvt); the production refusals of 2026-12-11 and machine 2 flows 186-201 and 5-43 of the second run, where one pass-wide time made every target refuse its second batch',
  async run() {
    await seedSignin('default');
    const c = await officialStyleClient();

    // 1. One target takes every batch of a pass (the case that failed in production on its second batch):
    // six batches, six different fguids.
    const one = manyFiles('stamps-one-target', 5500);
    await resetDebug();
    let r = bz(['backup', one], {}, c.data);
    let j = await journal();
    let up = j.filter((e) => UPLOADS.has(e.path));
    check(r.ok && /6 batch\(es\) accepted .*, 0 refused/.test(r.out), 'six batches to one target are all accepted, each with its own timestamp', r.out);
    check(up.length === 6 && up.every((e) => e.status === 200), 'no batch was refused or sent twice', up.map((e) => e.status).join(' '));

    // 2. Four targets, each takes several batches of the pass: none refuses a later batch.
    const four = manyFiles('stamps-four-targets', 7000);
    await resetDebug();
    await setFaults({ uploadTargets: 4, distinctTargets: true });
    r = bz(['backup', four], {}, c.data);
    j = await journal();
    up = j.filter((e) => UPLOADS.has(e.path));
    check(r.ok && /8 batch\(es\) accepted .*, 0 refused/.test(r.out), 'eight batches over four targets are all accepted', r.out);
    check(up.length === 8 && up.every((e) => e.status === 200), 'every target takes two batches, none is refused', up.map((e) => `${e.pod}:${e.status}`).join(' '));

    // 3. A batch the first target refuses goes to the fallback with the same timestamp but that target's cvt
    // (the official client rewrites the cvt only), and the pass goes on to later batches.
    const refuse = manyFiles('stamps-fallback', 5500);
    await resetDebug();
    await setFaults({ uploadTargets: 4, distinctTargets: true, faults: [{ path: '/api/upload_batch_of_files', pod: 1, status: 500, reason: 'interrupted', times: 1 }] });
    r = bz(['backup', refuse], {}, c.data);
    check(r.ok && /6 batch\(es\) accepted .*, 0 refused/.test(r.out), 'a refused first send, a fallback and later batches all go through', r.out);
  },
};
export default scenario;
