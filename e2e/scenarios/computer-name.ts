import os from 'node:os';
import { check, bz, journal, resetDebug, seedSignin, identity, nextTotp, OWNER_PASSWORD, URL_, type Scenario } from '../lib/harness.ts';

const decode = (hex: string): string => Buffer.from(hex, 'hex').toString('utf8');
const today = (): string => new Date().toISOString().slice(0, 10).replace(/-/g, '_');

const scenario: Scenario = {
  name: 'computer-name',
  about: 'R5: the computer is registered as <name>_YYYY_MM_DD (the name from --host, else the machine name), in the registration and in every sync',
  source: 'wine-machine2, wine-machine3, wine3 flows (at_install_time_add_host and sync_host_info nqhostHex: a computer name, a dash, then the date; the 12-hex ids in the captures are Glaze\'s own)',
  async run() {
    await resetDebug();
    await seedSignin('default', 'glaze-r5-box');
    let j = await journal();
    const add = j.find((e) => e.path === '/api2/at_install_time_add_host');
    const sent = decode(String((add?.body.json as { nqhostHex?: string } | undefined)?.nqhostHex ?? ''));
    check(sent === `glaze-r5-box_${today()}`, 'signin --host names the computer <host>_YYYY_MM_DD in the registration', sent);
    const session = j.find((e) => e.path === '/b2api/v1/b2_create_session');
    const device = ((session?.body.json as { clientInfo?: { deviceName?: string } } | undefined)?.clientInfo?.deviceName) ?? '';
    check(device === 'glaze-r5-box', 'the session names the same computer (deviceName)', device);

    // No --host: the machine's own name, never a random id.
    await resetDebug();
    const r = bz(['--profile', 'plain', 'signin', '--server', URL_, '--email', 'e2e@example.test'], { BZ_PASSWORD: OWNER_PASSWORD, BZ_CODE: await nextTotp() });
    check(r.ok, 'signin without --host', r.out);
    j = await journal();
    const plain = decode(String(((j.find((e) => e.path === '/api2/at_install_time_add_host')?.body.json) as { nqhostHex?: string } | undefined)?.nqhostHex ?? ''));
    check(plain === `${os.hostname()}_${today()}`, 'without --host the computer is named after this machine', `${plain} (machine: ${os.hostname()})`);
    check(!/^[0-9a-f]{12}_/.test(plain) || /^[0-9a-f]{12}$/.test(os.hostname()), 'the name is not a random 12-hex id');
    // The identity keeps the name, and every later sync_host_info repeats it (nqhost_hex is built from it).
    check((identity('default') as { nqhost?: string }).nqhost === `glaze-r5-box_${today()}`, 'the stored identity holds the same computer name');
  },
};
export default scenario;
