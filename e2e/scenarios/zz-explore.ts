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
    const dir = path.join(c.data, 'profiles/default/bzdata/bzbackup/bzdatacenter');
    const day = fs.readdirSync(dir).find((f) => /^bz_done_\d{8}_0\.dat$/.test(f))!;
    const f = path.join(dir, day);
    const orig = fs.readFileSync(f);
    for (const [name, tail] of [['nul tail', Buffer.alloc(37)], ['garbage tail', Buffer.from('5\t+\tm--\t2026')], ['garbage line', Buffer.from('garbage line\n')], ['truncated mid line', null]] as const) {
      fs.writeFileSync(f, orig);
      if (tail) fs.appendFileSync(f, tail); else fs.writeFileSync(f, orig.subarray(0, orig.length - 20));
      fs.writeFileSync(path.join(src, `x-${name.replace(/ /g, '-')}.txt`), crypto.randomBytes(100));
      r = run(['backup', src], c.data); console.log(`--- ${name}`, r.status, r.out);
      console.log('safety', safety(c.data, c.hguid, w));
      console.log('converged', converged(c.data, c.hguid, fs.readdirSync(src).map((x) => path.join(src, x)), true));
      const s = run(['status', '--all', '--json'], c.data); console.log(JSON.stringify(JSON.parse(s.out).backups[0].health));
      r = run(['backup', src], c.data); console.log('   again', r.status, r.out.trim().split('\n').slice(-2).join(' / '));
    }
    check(true, 'x');
  },
};
export default scenario;
