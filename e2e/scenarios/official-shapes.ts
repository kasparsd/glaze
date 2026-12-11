import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { check, bz, journal, resetDebug, seedSignin, officialStyleClient, shapeCheck, tmp, type Scenario } from '../lib/harness.ts';
import { loadFixtures, bestCompare, type Journal } from '../lib/shapes.ts';

const fixtures = loadFixtures();

const scenario: Scenario = {
  platforms: ['darwin'], // the catalog pass needs volumes in the testimony: a Linux client reports none and the emulator refuses its testimony (400)
  name: 'official-shapes',
  about: "Glaze's requests against the official request shapes of the captures: fields, order, formats, parts, headers",
  source: 'wine-20261210, wine-machine2, wine-machine3, wine3 (e2e/fixtures/official/*.json, made by shape.py)',
  async run() {
    await resetDebug();
    await seedSignin('default');
    const afterSignin = await journal();
    shapeCheck(afterSignin, 'POST /api2/at_install_time_add_host');
    // KNOWN GAP (parity item R11): Glaze labels these JSON bodies application/json and writes the
    // keys alphabetically; the official clients label them application/x-www-form-urlencoded and
    // write their own order. Production accepts both (P1). The check pins the gap to exactly that:
    // it fails the day it grows or closes, so the doc must be updated with it.
    for (const ep of ['POST /b2api/v1/b2_create_session', 'POST /b2api/v1/b2_present_credentials']) {
      const mine = afterSignin.filter((e) => e.path === ep.split(' ')[1]);
      const kinds = new Set<string>();
      for (const e of mine) for (const p of bestCompare(fixtures, ep, e)?.problems ?? []) kinds.add(p.startsWith('content-type') ? 'content-type' : /key order/.test(p) ? 'key order' : p);
      check(mine.length > 0 && [...kinds].sort().join('|') === 'content-type|key order', `${ep}: the only differences from the official request are the content-type label and the key order (known gap R11)`, [...kinds].join('\n'));
    }

    const c = await officialStyleClient();
    const f = path.join(tmp, 'shape-file.txt');
    fs.writeFileSync(f, 'a small file for the shape check\n');
    const big = path.join(tmp, 'shape-medium.bin');
    fs.writeFileSync(big, crypto.randomBytes(20 * 1024 * 1024));
    await resetDebug();
    const r = bz(['push', f, big], {}, c.data);
    check(r.ok && r.out.includes('0 refused'), 'push: a small file (batch) and a medium file (vault)', r.out);
    const j = await journal();
    for (const ep of ['POST /api/sync_host_info', 'POST /api2/get_b1_upload_urls', 'POST /api/upload_batch_of_files', 'POST /api/upload_to_vault',
      'POST /api/host_testimony', 'POST /api/upload_bzcomb', 'POST /api/upload_backup_state_extras', 'POST /api/bz_comb_inventory', 'POST /api/filecheck']) {
      shapeCheck(j, ep);
    }
  },
};
export default scenario;
