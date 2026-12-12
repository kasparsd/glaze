import fs from 'node:fs';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { check, bz, journal, resetDebug, seedSignin, officialStyleClient, shapeCheck, tmp, type Scenario } from '../lib/harness.ts';

const scenario: Scenario = {
  name: 'clientversion',
  about: 'R6/R27: the update check (POST clientversion.xml, with its bzpostinfo report) is off by default; with --post-client-info it goes out as the official client sends it: once at start, then hourly, never every pass',
  source: 'wine-machine3 flows (7 requests, gaps 352 s at the start then 3620 s median; field order and bzdatap.zip part; between two requests 3 to 39 syncs and up to 24 batches)',
  async run() {
    await seedSignin('default');
    const c = await officialStyleClient();
    const file = (n: string): string => { const p = path.join(tmp, n); fs.writeFileSync(p, `${n} ${Math.random()}\n`); return p; };
    const count = async (): Promise<number> => (await journal()).filter((e) => e.path === '/api/clientversion.xml').length;

    await resetDebug();
    let r = bz(['push', file('cv-0.txt')], {}, c.data);
    check(r.ok && await count() === 0, 'without --post-client-info no update check is sent', r.out);

    const optIn = '--post-client-info';
    await resetDebug();
    r = bz(['push', optIn, file('cv-1.txt')], {}, c.data);
    check(r.ok && r.out.includes('0 refused'), 'first push', r.out);
    const j = await journal();
    check(await count() === 1, 'the first opted-in pass sends the update check once');
    const order = j.filter((e) => !e.fault).map((e) => e.path.split('/').pop());
    const at = (n: string): number => order.indexOf(n);
    check(at('clientversion.xml') > at('sync_host_info') && at('clientversion.xml') < at('upload_bzcomb') || at('upload_bzcomb') < 0, 'it follows the sync of the pass', order.join(' '));
    // KNOWN GAP (R27): the official bzpostinfo is an encoded <info/> report; Glaze sends the testimony text. The
    // field names, their order, the part and the headers are the official ones.
    shapeCheck(j, 'POST /api/clientversion.xml', [], 'the request has the official shape (field order, bzdatap.zip part)');
    const reply = j.find((e) => e.path === '/api/clientversion.xml');
    check(reply?.status === 200, 'the server answers 200 with the version document');

    r = bz(['push', optIn, file('cv-2.txt')], {}, c.data);
    check(r.ok && await count() === 1, 'a second pass within the hour sends none');

    // An hour later: age the stored time past the interval, as the clock would.
    const db = new DatabaseSync(path.join(c.data, 'profiles', 'default', 'index.sqlite'));
    const moved = db.prepare("UPDATE done_meta SET v = CAST(CAST(v AS INTEGER) - 3700 AS TEXT) WHERE k = 'clientversion_at'").run();
    db.close();
    check(Number(moved.changes) === 1, 'the pass recorded when it asked');
    r = bz(['push', optIn, file('cv-3.txt')], {}, c.data);
    check(r.ok && await count() === 2, 'an hour later the next pass asks again');
  },
};
export default scenario;
