// auth-check.ts — HTTP-level test of docs/approach/self-hosting-auth.md. Spawns the emulator
// (BZ_TIER=all, free port, temp BZ_DATA_DIR) in each mode and drives the real sign-in protocol.
// Usage: node scripts/auth-check.ts   (exit code 1 on any failure)

import { spawn, spawnSync } from 'node:child_process';
import type { ChildProcess } from 'node:child_process';
import { createServer } from 'node:net';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { codeForStep, stepAt, base32Encode } from '../src/auth/totp.ts';

const ROOT = path.resolve(import.meta.dirname, '..');
type J = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

let failures = 0;
function check(cond: unknown, msg: string, detail = ''): void {
  if (cond) { console.log('ok   ' + msg); return; }
  failures++;
  console.log('FAIL ' + msg + (detail ? '\n' + detail.replace(/^/gm, '     | ') : ''));
}
const dump = (x: unknown): string => JSON.stringify(x);
const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

// ---- server harness ---------------------------------------------------------

interface Srv { url: string; dir: string; out: () => string; stop: () => Promise<void> }

async function freePort(): Promise<number> {
  return new Promise((resolve) => {
    const s = createServer().listen(0, '127.0.0.1', () => {
      const p = (s.address() as { port: number }).port;
      s.close(() => resolve(p));
    });
  });
}

async function start(dir: string, env: Record<string, string> = {}): Promise<Srv> {
  const port = await freePort();
  const clean = { ...process.env };
  for (const k of Object.keys(clean)) if (k.startsWith('BZ_')) delete clean[k];
  let out = '';
  const p: ChildProcess = spawn(process.execPath, ['src/server.ts'], {
    cwd: ROOT, env: { ...clean, BZ_TIER: 'all', BZ_DEBUG: '1', PORT: String(port), BZ_DATA_DIR: dir, LOG_FORMAT: 'tiny', ...env },
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  p.stdout!.on('data', (d: Buffer) => { out += d.toString(); });
  const url = `http://127.0.0.1:${port}`;
  for (let i = 0; i < 100; i++) {
    try { if ((await fetch(`${url}/healthz`)).ok) break; } catch { /* not up yet */ }
    await sleep(100);
  }
  await sleep(100); // let the listen callback flush the banner
  return {
    url, dir, out: () => out,
    stop: () => new Promise<void>((resolve) => { p.once('exit', () => resolve()); p.kill(); }),
  };
}

const tmpDir = (): string => fs.mkdtempSync(path.join(os.tmpdir(), 'glaze-auth-'));

function admin(dir: string, args: string[], input = ''): { ok: boolean; out: string } {
  const r = spawnSync(process.execPath, ['scripts/admin.ts', ...args], {
    cwd: ROOT, encoding: 'utf8', input, env: { ...process.env, BZ_DATA_DIR: dir },
  });
  return { ok: r.status === 0, out: (r.stdout ?? '') + (r.stderr ?? '') };
}

// ---- protocol helpers -------------------------------------------------------

async function post(url: string, p: string, body: unknown, headers: Record<string, string> = {}): Promise<{ status: number; j: J }> {
  const res = await fetch(url + p, { method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: JSON.stringify(body) });
  const t = await res.text();
  let j: J = {};
  try { j = JSON.parse(t) as J; } catch { j = { raw: t }; }
  return { status: res.status, j };
}
const CLIENT = { deviceName: 'auth-check', clientType: 'com/backblaze/backup/win' };
const create = (url: string, email: string) =>
  post(url, '/b2api/v1/b2_create_session', { identity: { identityType: 'accountEmail', email }, clientInfo: CLIENT });
const present = (url: string, token: string, credentials: unknown) =>
  post(url, '/b2api/v1/b2_present_credentials', { credentials, infoRequested: ['accountProfile'], authToken: token });
const pw = (password: string) => ({ credentialsType: 'password', password });
const code = (type: string, c: string) => ({ credentialsType: type, code: c });

/** A TOTP code for a step no earlier than `afterStep`+1 and not later than the next window. */
async function freshCode(secret: string, afterStep: number): Promise<{ code: string; step: number }> {
  let step = Math.max(stepAt(Date.now()), afterStep + 1);
  while (step > stepAt(Date.now()) + 1) await sleep(1000); // must land inside the ±1 window
  step = Math.max(step, afterStep + 1);
  return { code: codeForStep(secret, step), step };
}

const AUTH_RE = /^5_000-[0-9a-f-]{36}_\d+_/;

// ---- RFC 6238 vector (guards the algorithm independent of the server) -------

check(codeForStep(base32Encode(Buffer.from('12345678901234567890')), 1) === '287082', 'RFC 6238 vector: T=59s → 287082');

const tmps: string[] = [];
const dirFor = (): string => { const d = tmpDir(); tmps.push(d); return d; };

try {
  // ==========================================================================
  // owner mode, generated password
  // ==========================================================================
  {
    const dir = dirFor();
    let s = await start(dir);
    const banners = (s.out().match(/shown once/g) ?? []).length;
    const generated = /glz-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}/.exec(s.out())?.[0] ?? '';
    check(banners === 1 && generated, 'owner/generated: password banner printed once on first start', s.out());

    let c = await create(s.url, 'whoever@example.test');
    check(c.status === 200 && c.j.challenge === 'password' && c.j.isAuthenticated === false, 'create_session: password challenge', dump(c));
    check(AUTH_RE.test(c.j.authToken) && typeof c.j.sessionExpires === 'number' && typeof c.j.apiUrl === 'string', 'create_session: authToken format, sessionExpires, apiUrl', dump(c.j));
    const ttl = c.j.sessionExpires - Date.now();
    check(ttl > 43 * 3600e3 && ttl <= 44 * 3600e3 + 5000, 'sessionExpires is about 44 h away', String(ttl));

    let bad = await post(s.url, '/b2api/v1/b2_create_session', { identity: { identityType: 'accountEmail', email: 'a@example.test' }, clientInfo: CLIENT, infoRequested: ['accountProfile'] });
    check(bad.status === 400 && bad.j.code === 'bad_request', 'create_session rejects infoRequested', dump(bad));
    bad = await post(s.url, '/b2api/v1/b2_create_session', { identity: { identityType: 'accountEmail', email: 'a@example.test' } });
    check(bad.status === 400 && bad.j.code === 'bad_request', 'create_session rejects missing clientInfo', dump(bad));

    let r = await present(s.url, c.j.authToken, pw('nope'));
    check(r.status === 200 && r.j.credentialProblem?.type === 'bad_password' && r.j.challenge === 'password' && r.j.isAuthenticated === false, 'wrong password: 200 credentialProblem + same challenge', dump(r));
    r = await present(s.url, c.j.authToken, pw(generated));
    const prof = r.j.info?.accountProfile ?? {};
    check(r.status === 200 && r.j.isAuthenticated === true && /^ct_1_/.test(r.j.clientToken), 'generated password signs in; clientToken is ct_1_…', dump(r));
    check(AUTH_RE.test(r.j.authToken) && r.j.scope?.[0]?.scopeType === 'signedIn' && typeof r.j.sessionExpires === 'number', 'signed-in response: authToken, scope, sessionExpires', dump(r.j));
    check(/^[0-9a-f]+$/.test(prof.accountId) && prof.clusterNum === '000' && dump(prof.enabledServices) === '["backup"]'
      && prof.memberOfGroupId === null && prof.authSetting === 'none', 'accountProfile fields', dump(prof));
    const ownerAccount = prof.accountId;

    // 5 wrong answers invalidate a session.
    c = await create(s.url, 'x@example.test');
    for (let i = 0; i < 5; i++) await present(s.url, c.j.authToken, pw('wrong-' + i));
    r = await present(s.url, c.j.authToken, pw(generated));
    check(r.status === 401 && r.j.code === 'bad_auth_token', '5 wrong answers invalidate the session (401 next)', dump(r));
    r = await present(s.url, 'nonsense', pw(generated));
    check(r.status === 401 && r.j.code === 'bad_auth_token', 'unknown token → 401 bad_auth_token', dump(r));

    // No secrets in /debug/state.
    const dbg = await (await fetch(`${s.url}/debug/state`)).text();
    check(dbg.includes(ownerAccount) && !/scrypt|passwordHash|totpSecret|secret|ct_1_|5_000-/i.test(dbg) && !dbg.includes(generated), '/debug/state has no hashes, secrets or tokens', dbg.slice(0, 400));
    check(!fs.readFileSync(path.join(dir, 'auth.json'), 'utf8').includes(generated), 'auth.json stores only a hash of the generated password');

    // Restart: no second banner, same password still works.
    await s.stop();
    s = await start(dir);
    check(!/shown once/.test(s.out()), 'owner/generated: no banner on restart', s.out());
    c = await create(s.url, 'whoever@example.test');
    r = await present(s.url, c.j.authToken, pw(generated));
    check(r.j.isAuthenticated === true && r.j.info.accountProfile.accountId === ownerAccount, 'after restart: same password, same accountId');

    // Admin CLI rotates the password while the server runs.
    const a = admin(dir, ['owner', 'set-password'], 'rotated-pw\n');
    check(a.ok, 'admin owner set-password (password on stdin)', a.out);
    c = await create(s.url, 'whoever@example.test');
    r = await present(s.url, c.j.authToken, pw(generated));
    check(r.j.credentialProblem?.type === 'bad_password', 'rotated: old password refused (server re-read auth.json)', dump(r));
    r = await present(s.url, c.j.authToken, pw('rotated-pw'));
    check(r.j.isAuthenticated === true, 'rotated: new password accepted', dump(r));

    // Lockout: 10 wrong passwords lock password sign-in, even for the right password.
    let last: J = {};
    for (let i = 0; i < 11; i++) {
      c = await create(s.url, 'whoever@example.test');
      last = (await present(s.url, c.j.authToken, pw('guess-' + i))).j;
    }
    check(last.credentialProblem?.type === 'locked', 'account lockout after 10 wrong passwords', dump(last));
    c = await create(s.url, 'whoever@example.test');
    r = await present(s.url, c.j.authToken, pw('rotated-pw'));
    check(r.j.credentialProblem?.type === 'locked' && r.j.isAuthenticated === false, 'locked: even the right password is refused', dump(r));
    await s.stop();
  }

  // ==========================================================================
  // owner mode, env password + TOTP + email restriction
  // ==========================================================================
  {
    const dir = dirFor();
    const secret = base32Encode(Buffer.from('owner-totp-secret!!!'));
    const s = await start(dir, { BZ_OWNER_PASSWORD: 'env-pw', BZ_OWNER_TOTP_SECRET: secret, BZ_OWNER_EMAIL: 'Me@Example.test' });
    check(!/shown once/.test(s.out()), 'owner/env password: no banner', s.out());

    let c = await create(s.url, 'someone-else@example.test');
    check(c.status === 200 && c.j.challenge === 'password', 'BZ_OWNER_EMAIL: other email still gets a session at create_session');
    let r = await present(s.url, c.j.authToken, pw('env-pw'));
    check(r.j.credentialProblem?.type === 'bad_password' && r.j.isAuthenticated === false, 'BZ_OWNER_EMAIL: other email fails at the password step', dump(r));

    c = await create(s.url, 'me@example.test');
    r = await present(s.url, c.j.authToken, pw('wrong'));
    check(r.j.credentialProblem?.type === 'bad_password' && r.j.challenge === 'password', 'owner: wrong password, same challenge');
    r = await present(s.url, c.j.authToken, pw('env-pw'));
    check(r.status === 200 && r.j.challenge === 'totp' && r.j.isAuthenticated === false && !r.j.credentialProblem, 'password step advances to the totp challenge', dump(r));
    r = await present(s.url, c.j.authToken, code('totp', '000000'));
    check(r.j.credentialProblem?.type === 'bad_code' && r.j.challenge === 'totp', 'wrong TOTP code: same challenge', dump(r));
    const first = await freshCode(secret, 0);
    r = await present(s.url, c.j.authToken, code('totp', first.code));
    check(r.j.isAuthenticated === true && r.j.info.accountProfile.authSetting === 'totp', 'valid TOTP code signs in; authSetting totp', dump(r));
    const token = r.j.authToken as string;
    const clientToken = r.j.clientToken as string;
    const accountId = r.j.info.accountProfile.accountId as string;

    // Replay: the same code in a fresh session is refused.
    c = await create(s.url, 'me@example.test');
    await present(s.url, c.j.authToken, pw('env-pw'));
    r = await present(s.url, c.j.authToken, code('totp', first.code));
    check(r.j.credentialProblem?.type === 'bad_code', 'TOTP replay within its window is refused', dump(r));
    const second = await freshCode(secret, first.step);
    r = await present(s.url, c.j.authToken, code('totp', second.code));
    check(r.j.isAuthenticated === true, 'next step’s code is accepted', dump(r));

    // Registration with either token form; sync with the authToken even after expiry.
    const privateKey = '-----BEGIN RSA PRIVATE KEY-----\nMIIB\n-----END RSA PRIVATE KEY-----\n';
    const addHost = (hguid: string, auth: string | undefined) => fetch(`${s.url}/api2/at_install_time_add_host`, {
      method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded', ...(auth ? { authorization: auth } : {}) },
      body: JSON.stringify({ accountId, hguid, nqhostHex: '', privateKey, version: '10.0.4.1082' }),
    });
    const h = [0, 1, 2, 3].map((i) => String(i).repeat(24));
    check((await addHost(h[0]!, token)).status === 200, 'add_host accepts the session authToken');
    check((await addHost(h[1]!, clientToken)).status === 200, 'add_host accepts the clientToken');
    check((await addHost(h[2]!, '5_000-' + clientToken)).status === 200, 'add_host accepts 5_000-<clientToken>');
    check((await addHost(h[3]!, 'ct_1_bogus')).status === 401, 'add_host refuses an unknown token');
    check((await addHost(h[3]!, undefined)).status === 401, 'add_host refuses a missing token');

    const sync = async (hguid: string) => {
      const form = new FormData(); form.set('hguid', hguid); form.set('bzchk', '1234');
      const res = await fetch(`${s.url}/api/sync_host_info`, { method: 'POST', headers: { authorization: token }, body: form });
      return { status: res.status, text: await res.text() };
    };
    let y = await sync(h[0]!);
    check(y.status === 200 && /bz_auth_token="1_/.test(y.text), 'sync_host_info mints a write token for an owned host', y.text);

    const f = path.join(dir, 'auth.json');
    const st = JSON.parse(fs.readFileSync(f, 'utf8')) as { sessions: Record<string, { expires: number }> };
    for (const x of Object.values(st.sessions)) x.expires = Date.now() - 1000;
    fs.writeFileSync(f, JSON.stringify(st));
    y = await sync(h[0]!);
    check(y.status === 200, 'sync_host_info still accepts an expired signed-in session that owns the host', y.text);
    check((await addHost(h[3]!, token)).status === 401, 'add_host enforces the session TTL');
    c = await create(s.url, 'me@example.test');
    r = await present(s.url, c.j.authToken, pw('env-pw'));
    check(r.j.challenge === 'totp', 'a new session still signs in after others expired');
    await s.stop();
  }

  // ==========================================================================
  // replica mode
  // ==========================================================================
  {
    const dir = dirFor();
    const s = await start(dir, { BZ_AUTH_MODE: 'replica' });
    check(!/shown once/.test(s.out()), 'replica: no owner banner', s.out());

    let a = admin(dir, ['users', 'add', 'plain@example.test', '--password', 'pw-plain', '--cluster', '123']);
    check(a.ok, 'admin users add (no factor)', a.out);
    a = admin(dir, ['users', 'add', 'totp@example.test', '--password', 'pw-totp', '--factor', 'totp']);
    const secret = /secret:\s+([A-Z2-7]+)/.exec(a.out)?.[1] ?? '';
    check(a.ok && secret && a.out.includes('otpauth://totp/'), 'admin users add --factor totp prints secret + otpauth URI', a.out);
    a = admin(dir, ['users', 'add', 'sms@example.test', '--password', 'pw-sms', '--factor', 'sms', '--phone', '+15550100']);
    check(a.ok, 'admin users add --factor sms', a.out);
    check(!admin(dir, ['users', 'add', 'sms2@example.test', '--password', 'x', '--factor', 'sms']).ok, 'admin: sms factor requires --phone');
    check(!admin(dir, ['users', 'add', 'plain@example.test', '--password', 'x']).ok, 'admin: duplicate user refused');
    a = admin(dir, ['users', 'list']);
    check(a.out.includes('plain@example.test') && a.out.includes('sms') && !/scrypt|[A-Z2-7]{32}/.test(a.out), 'admin users list: no secrets', a.out);

    // unknown email, open signup off
    let c = await create(s.url, 'ghost@example.test');
    check(c.status === 200 && c.j.challenge === 'password' && AUTH_RE.test(c.j.authToken), 'unknown email still gets a session and password challenge');
    let r = await present(s.url, c.j.authToken, pw('anything'));
    check(r.j.credentialProblem?.type === 'bad_password' && r.j.challenge === 'password', 'unknown email fails at the password step, like a wrong password', dump(r));

    // none
    c = await create(s.url, 'Plain@Example.test');
    r = await present(s.url, c.j.authToken, pw('pw-plain'));
    const p1 = r.j.info?.accountProfile ?? {};
    check(r.j.isAuthenticated === true && p1.clusterNum === '123' && p1.authSetting === 'none', 'factor none: signs in with the user’s cluster, authSetting none', dump(r));

    // totp
    c = await create(s.url, 'totp@example.test');
    r = await present(s.url, c.j.authToken, pw('pw-totp'));
    check(r.j.challenge === 'totp', 'factor totp: challenge totp', dump(r));
    const t = await freshCode(secret, 0);
    r = await present(s.url, c.j.authToken, code('totp', t.code));
    check(r.j.isAuthenticated === true && r.j.info.accountProfile.authSetting === 'totp' && r.j.info.accountProfile.accountId !== p1.accountId, 'factor totp: signed in, distinct accountId', dump(r));
    c = await create(s.url, 'totp@example.test');
    await present(s.url, c.j.authToken, pw('pw-totp'));
    r = await present(s.url, c.j.authToken, code('totp', t.code));
    check(r.j.credentialProblem?.type === 'bad_code', 'replica totp: replay refused', dump(r));

    // sms
    const outbox = path.join(dir, 'sms-outbox.jsonl');
    c = await create(s.url, 'sms@example.test');
    r = await present(s.url, c.j.authToken, pw('pw-sms'));
    check(r.j.challenge === 'sms' && !fs.existsSync(outbox), 'factor sms: challenge sms, nothing sent yet', dump(r));
    r = await present(s.url, c.j.authToken, code('sms', '123456'));
    check(r.j.credentialProblem?.type === 'bad_code' && r.j.challenge === 'sms', 'sms code before resendCode is a credentialProblem', dump(r));
    r = await present(s.url, c.j.authToken, { credentialsType: 'sms', resendCode: true });
    check(r.status === 200 && r.j.challenge === 'sms' && !r.j.credentialProblem, 'resendCode: 200, same sms challenge', dump(r));
    const lines = fs.existsSync(outbox) ? fs.readFileSync(outbox, 'utf8').trim().split('\n').map((l) => JSON.parse(l) as J) : [];
    const sent = lines.at(-1) ?? {};
    check(lines.length === 1 && /^\d{6}$/.test(sent.code) && sent.to === '+15550100' && typeof sent.at === 'string', 'sms-outbox.jsonl has {to, code, at}', dump(lines));
    r = await present(s.url, c.j.authToken, code('sms', sent.code === '000000' ? '000001' : '000000'));
    check(r.j.credentialProblem?.type === 'bad_code', 'wrong sms code refused', dump(r));
    r = await present(s.url, c.j.authToken, code('sms', sent.code));
    check(r.j.isAuthenticated === true && r.j.info.accountProfile.authSetting === 'smsSevenDays', 'sms code signs in; authSetting smsSevenDays', dump(r));
    check(!(await (await fetch(`${s.url}/debug/state`)).text()).includes(sent.code), '/debug/state does not leak the sms code');

    // challenge/credential mismatch
    c = await create(s.url, 'sms@example.test');
    r = await present(s.url, c.j.authToken, code('sms', '123456'));
    check(r.status === 400 && r.j.code === 'bad_request', 'credentials of the wrong type for the challenge → 400', dump(r));

    // passwd / totp / remove
    check(admin(dir, ['users', 'passwd', 'plain@example.test', '--password', 'pw-new']).ok, 'admin users passwd');
    c = await create(s.url, 'plain@example.test');
    r = await present(s.url, c.j.authToken, pw('pw-plain'));
    check(r.j.credentialProblem?.type === 'bad_password', 'passwd: old password refused');
    r = await present(s.url, c.j.authToken, pw('pw-new'));
    check(r.j.isAuthenticated === true, 'passwd: new password accepted');
    check(admin(dir, ['users', 'remove', 'plain@example.test']).ok, 'admin users remove');
    c = await create(s.url, 'plain@example.test');
    r = await present(s.url, c.j.authToken, pw('pw-new'));
    check(r.j.credentialProblem?.type === 'bad_password', 'removed user cannot sign in');
    await s.stop();
  }

  // replica with open signup
  {
    const dir = dirFor();
    const s = await start(dir, { BZ_AUTH_MODE: 'replica', BZ_OPEN_SIGNUP: '1' });
    const c = await create(s.url, 'new@example.test');
    let r = await present(s.url, c.j.authToken, pw('chosen-pw'));
    check(r.j.isAuthenticated === true, 'replica + BZ_OPEN_SIGNUP=1: first sign-in creates the user', dump(r));
    const c2 = await create(s.url, 'new@example.test');
    r = await present(s.url, c2.j.authToken, pw('other'));
    check(r.j.credentialProblem?.type === 'bad_password', 'open signup: later sign-ins must match');
    await s.stop();
  }

  // A self-hosted server may face the internet: no debug endpoint unless asked for.
  {
    const s = await start(dirFor(), { BZ_DEBUG: '0', BZ_OWNER_PASSWORD: 'x' });
    const r = await fetch(`${s.url}/debug/state`);
    check(r.status === 404, '/debug/state is off unless BZ_DEBUG=1', `HTTP ${r.status}`);
    await s.stop();
  }
} finally {
  if (failures === 0) for (const d of tmps) fs.rmSync(d, { recursive: true, force: true });
  else console.log(`\nstate kept: ${tmps.join(' ')}`);
}

console.log(failures === 0 ? '\nAUTH CHECK PASSED' : `\nAUTH CHECK FAILED (${failures})`);
process.exit(failures === 0 ? 0 : 1);
