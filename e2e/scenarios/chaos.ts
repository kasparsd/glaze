import fs from 'node:fs';
import path from 'node:path';
import { check, seedSignin, officialStyleClient, chunkRows, tmp, type Scenario } from '../lib/harness.ts';
import { rng, SEED, run, runKilledAfter, runWithFailpoint, safety, converged, restoreMatches, newWatch, expectNone } from '../lib/chaos.ts';

// Where the client can be killed: each name is a `failpoint::hit` in the engine (debug builds).
const POINTS = [
  'scan.walked',        // the walk is done, nothing recorded yet
  'scan.before_commit', // the scan's transaction is open
  'seal.batch',         // a batch is about to be read and sealed
  'seal.done',          // sealed, not yet sent
  'batch.accepted',     // the server has the batch, the index does not
  'commit.before',      // the index transaction recording the batch is open
  'batch.committed',    // recorded, the bz_done file not yet written
  'comb.before',        // the comb is built, not sent
  'comb.sent',          // the server has the comb, the client has not recorded it
] as const;

const scenario: Scenario = {
  snapshotShapes: false, // which requests a killed pass made depends on where it died
  name: 'chaos',
  about: `seeded chaos (seed ${SEED}, E2E_SEED to change): the client is killed with SIGKILL at named points and at random moments while files are added, changed, grown and deleted; every following pass must converge`,
  source: 'none (a client that is killed is not part of a capture); invariants: no duplicate fguid, no lost file, no comb smaller than the stored one, the catalog matches the server',
  async run() {
    await seedSignin('default');
    const c = await officialStyleClient();
    const R = rng(SEED);
    const src = path.join(tmp, 'chaos-src');
    fs.mkdirSync(src, { recursive: true });
    let n = 0;
    const live = new Map<string, Buffer>();
    const write = (name: string, body: Buffer): void => {
      const p = path.join(src, name);
      fs.mkdirSync(path.dirname(p), { recursive: true });
      fs.writeFileSync(p, body);
      live.set(p, body);
    };
    const newFile = (): void => {
      const big = R.int(10) === 0;
      write(`${R.pick(['a', 'b', 'c/d'])}/f${n++}.bin`, R.bytes(big ? 400_000 + R.int(300_000) : 500 + R.int(30_000)));
    };
    for (let i = 0; i < 8; i++) newFile();
    write('big/vault.bin', R.bytes(16 * 1024 * 1024)); // whole and alone: the vault upload

    const watch = newWatch();
    const comb = process.platform === 'darwin'; // a Linux client reports no volumes, the emulator refuses its testimony
    const rounds = Number(process.env.E2E_CHAOS_ROUNDS ?? 18);
    let killed = 0, byPoint = 0, byTimer = 0;
    const survivors = new Set<string>();
    for (let round = 1; round <= rounds; round++) {
      // The files change between passes: new ones, rewritten ones, grown ones, deleted ones.
      for (let k = R.int(3); k >= 0; k--) newFile();
      const names = [...live.keys()].filter((p) => !p.includes('big'));
      if (names.length > 3) {
        const m = R.pick(names);
        write(path.relative(src, m), R.bytes(500 + R.int(20_000)));
        const g = R.pick(names);
        if (live.has(g)) write(path.relative(src, g), Buffer.concat([live.get(g)!, R.bytes(1 + R.int(5000))]));
        if (R.int(3) === 0) { const d = R.pick(names); fs.rmSync(d, { force: true }); live.delete(d); }
      }
      if (round === 9) write('big/vault.bin', R.bytes(16 * 1024 * 1024)); // a new version of the big one

      let how: string;
      let died: boolean;
      if (R.int(3) === 0) {
        const ms = 150 + R.int(2500);
        const r = await runKilledAfter(['backup', src], c.data, ms);
        how = `kill -9 after ${ms} ms`; died = r.killed; if (died) byTimer++;
      } else {
        const point = R.pick(POINTS);
        const nth = 1 + R.int(2);
        const r = runWithFailpoint(['backup', src], c.data, `${point}=kill@${nth}`);
        how = `kill -9 at ${point} #${nth} (reached: ${r.reached.includes(point)})`; died = r.killed; if (died) byPoint++;
        if (!died && r.reached.includes(point) && R.int(1) === 0) { /* the point was reached fewer than nth times: fine */ }
      }
      if (died) killed++;
      expectNone(safety(c.data, c.hguid, watch), `round ${round}: ${how}${died ? '' : ' (the pass ended first)'}: index intact, no duplicate fguid, no comb shrank`);

      // Sometimes the next pass is killed too, before any clean one has repaired anything.
      if (round % 3 !== 0) continue;
      const files = [...live.keys()];
      const r = run(['backup', src], c.data);
      check(r.status === 0, `round ${round}: a clean pass after the crashes ends 0`, r.out);
      expectNone(converged(c.data, c.hguid, files, comb), `round ${round}: converged: every file uploaded and on the server${comb ? ', every day\'s comb published at the recorded size' : ''}`);
      expectNone(safety(c.data, c.hguid, watch), `round ${round}: after the clean pass: no duplicate fguid, no comb shrank`);
      for (const f of files) survivors.add(f);
    }
    check(killed >= Math.floor(rounds / 2), `the client was killed in ${killed} of ${rounds} rounds (${byPoint} at a point, ${byTimer} by timer)`);

    // The end: one clean pass, a second that has nothing left to send, and the bytes come back.
    const files = [...live.keys()];
    let r = run(['backup', src], c.data);
    check(r.status === 0, 'final clean pass ends 0', r.out);
    const chunksBefore = chunkRows(c.hguid).length;
    r = run(['backup', src], c.data);
    check(r.status === 0 && chunkRows(c.hguid).length === chunksBefore, 'a further pass sends nothing', r.out);
    expectNone(converged(c.data, c.hguid, files, comb), 'final: converged');
    expectNone(safety(c.data, c.hguid, watch), 'final: no duplicate fguid, no comb shrank');
    expectNone(await restoreMatches(c.hguid, src, files, path.join(tmp, 'chaos-restore')), `every one of the ${files.length} files restores through the account byte for byte`);
  },
};
export default scenario;
