import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { check, seedSignin, officialStyleClient, tmp, journal, resetDebug, URL_, fetch, BIN, type Scenario } from '../lib/harness.ts';
import { run, runWithFailpoint, safety, converged, newWatch } from '../lib/chaos.ts';
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const scenario: Scenario = {
  snapshotShapes: false, name: 'zz-explore', about: 'x', source: 'none',
  async run() {
    await seedSignin('default');
    const c = await officialStyleClient();
    const src = path.join(tmp, 'src'); fs.mkdirSync(src);
    const w = newWatch();
    fs.writeFileSync(path.join(src, 'plain.txt'), 'plain');
    let r = run(['backup', src], c.data); console.log('base', r.status, r.out);
    // sleep mid-batch + token expiry
    for (let i = 0; i < 3; i++) fs.writeFileSync(path.join(src, `s${i}.bin`), crypto.randomBytes(5000));
    const p = spawn(BIN, ['--data', c.data, 'backup', src], { env: { ...process.env, BZCLIENT_FAILPOINTS: 'seal.done=sleep:2500' } });
    let out = ''; p.stdout.on('data', (d) => (out += d)); p.stderr.on('data', (d) => (out += d));
    await sleep(1500);
    console.log('expire', await (await fetch(`${URL_}/debug/expire-tokens`, { method: 'POST' })).text());
    const code = await new Promise((res) => p.on('exit', res));
    console.log('slept pass', code, out);
    r = run(['backup', src], c.data); console.log('next', r.status, r.out);
    console.log('safety', safety(c.data, c.hguid, w), 'converged', converged(c.data, c.hguid, fs.readdirSync(src).map((x) => path.join(src, x)), true));
    // DNS + TLS
    const idp = path.join(c.data, 'profiles/default/live-identity.json');
    const orig = fs.readFileSync(idp, 'utf8');
    const swap = (host: string) => { const id = JSON.parse(orig); for (const k of Object.keys(id.endpoints)) if (typeof id.endpoints[k] === 'string') id.endpoints[k] = id.endpoints[k].replace(/^http:\/\/[^/]+/, host); fs.writeFileSync(idp, JSON.stringify(id)); };
    fs.writeFileSync(path.join(src, 'dns.bin'), crypto.randomBytes(1000));
    console.log(JSON.parse(orig).endpoints);
    for (const host of ['http://no-such-host.invalid', `https://127.0.0.1:${new URL(URL_).port}`, 'http://127.0.0.1:1']) {
      swap(host);
      r = run(['backup', src], c.data); console.log('---', host, r.status, r.ms, r.out);
    }
    fs.writeFileSync(idp, orig);
    r = run(['backup', src], c.data); console.log('back', r.status, r.out);
    console.log('safety', safety(c.data, c.hguid, w), 'converged', converged(c.data, c.hguid, fs.readdirSync(src).map((x) => path.join(src, x)), true));
    check(true, 'x');
  },
};
export default scenario;
