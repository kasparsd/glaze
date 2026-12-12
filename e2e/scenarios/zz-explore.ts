import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { check, seedSignin, officialStyleClient, tmp, journal, type Scenario } from '../lib/harness.ts';
import { run, runWithFailpoint, safety, converged, newWatch } from '../lib/chaos.ts';
const scenario: Scenario = {
  snapshotShapes: false, name: 'zz-explore', about: 'x', source: 'none',
  async run() {
    await seedSignin('default');
    const c = await officialStyleClient();
    const src = path.join(tmp, 'src'); fs.mkdirSync(src);
    const w = newWatch();
    fs.writeFileSync(path.join(src, 'plain.txt'), 'plain');
    let r = run(['backup', src], c.data); console.log('base', r.status, r.out);
    for (let i = 0; i < 2300; i++) fs.writeFileSync(path.join(src, `n${i}.bin`), crypto.randomBytes(100));
    for (const k of [2, 2, 3]) {
    for (let i = 0; i < 2300; i++) fs.writeFileSync(path.join(src, `n${i}.bin`), crypto.randomBytes(100));
    const x = runWithFailpoint(['backup', src], c.data, `batch.accepted=kill@${k}`); console.log('crash', x.status, x.signal, x.out.slice(0, 200));
    r = run(['backup', src], c.data); console.log('next', r.status, r.out);
    const j = (await journal()).filter((e) => e.path === '/api/upload_batch_of_files').map((e) => `${e.status}`).join(' ');
    console.log('uploads', j);
    console.log('safety', safety(c.data, c.hguid, w));
    console.log('converged', converged(c.data, c.hguid, fs.readdirSync(src).map((x) => path.join(src, x)), true));
    }
    check(true, 'x');
  },
};
export default scenario;
