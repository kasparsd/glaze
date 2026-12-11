import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { check, bz, seedSignin, officialStyleClient, addToxic, removeToxic, chunkIds, tmp, TOXI, type Scenario } from '../lib/harness.ts';

const scenario: Scenario = {
  snapshotShapes: false, // cut and timed-out transfers leave requests that differ from run to run
  name: 'network-faults',
  about: 'network faults between the client and the server (Toxiproxy): latency, a slow link, a connection cut mid-upload',
  source: 'none (the network is not part of a capture); the official client\'s behaviour under these faults is UNKNOWN, these checks pin what Glaze does',
  async run() {
    if (!TOXI) { check(true, 'skipped: set E2E_TOXIPROXY_API (see e2e/README.md) to run the network faults'); return; }
    await seedSignin('default');
    const c = await officialStyleClient();
    const file = (name: string, n: number): string => { const p = path.join(tmp, name); fs.writeFileSync(p, crypto.randomBytes(n)); return p; };
    const timed = (args: string[]): { ok: boolean; out: string; ms: number } => { const t = Date.now(); const r = bz(args, {}, c.data); return { ...r, ms: Date.now() - t }; };

    const base = timed(['push', file('net-base.bin', 200_000)]);
    check(base.ok && base.out.includes('0 refused'), 'baseline: a push through the proxy works', base.out);

    // Latency on every packet both ways: slower, still correct.
    await addToxic('lat-down', 'latency', { latency: 150, jitter: 30 }, 'downstream');
    await addToxic('lat-up', 'latency', { latency: 150, jitter: 30 }, 'upstream');
    const slow = timed(['push', file('net-lat.bin', 200_000)]);
    check(slow.ok && slow.out.includes('0 refused') && slow.ms > base.ms + 500, `150 ms latency: the push still succeeds, only slower (${base.ms} ms, now ${slow.ms} ms)`, slow.out);
    await removeToxic('lat-down'); await removeToxic('lat-up');

    // A slow uplink: 150 KB/s for a 600 KB file takes at least a few seconds, and the file arrives intact.
    await addToxic('bw-up', 'bandwidth', { rate: 150 }, 'upstream');
    const f = file('net-bw.bin', 600_000);
    const bw = timed(['push', f]);
    check(bw.ok && bw.out.includes('0 refused') && bw.ms > 2500, `150 KB/s uplink: the push succeeds in ${bw.ms} ms`, bw.out);
    await removeToxic('bw-up');

    // The connection is cut after 100 KB of the upload: the push fails, nothing half-written is
    // marked uploaded, and the next push over a healthy link sends the file.
    const before = chunkIds(c.identity.hguid).length;
    await addToxic('cut', 'limit_data', { bytes: 100_000 }, 'upstream');
    const cutFile = file('net-cut.bin', 600_000);
    const cut = timed(['push', cutFile]);
    check(!cut.ok || /[1-9][0-9]* refused/.test(cut.out), 'a connection cut mid-upload fails the push (nothing reported as uploaded)', cut.out);
    check(chunkIds(c.identity.hguid).length === before, 'no chunk of the cut upload is stored on the server');
    await removeToxic('cut');
    const again = timed(['push', cutFile]);
    check(again.ok && again.out.includes('0 refused') && chunkIds(c.identity.hguid).length > before, 'after the link is back the same push uploads the file', again.out);

    // The server stops answering: a timeout toxic makes the client give up instead of hanging for ever.
    await addToxic('hang', 'timeout', { timeout: 0 }, 'downstream');
    const hung = timed(['push', file('net-hang.bin', 50_000)]);
    check(!hung.ok && hung.ms < 100_000, `a server that never answers ends the push with an error (${hung.ms} ms)`, hung.out);
    await removeToxic('hang');
  },
};
export default scenario;
