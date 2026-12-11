import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { inflateSync, crc32 } from 'node:zlib';
import { DatabaseSync } from 'node:sqlite';
import * as H from '../lib/harness.ts';
import { BIN, ROOT, OWNER_PASSWORD, OWNER_TOTP_SECRET, URL_, check, bz, fetch, state, tmp, tree, photos, dataDir, nextTotp, identity, writeToken, chunkRows, chunkIds, sameBytes, statusJson, waitFor, defaultBackup, startServer, stopServer, makeFixtures, seedSignin, type Scenario, type TestIdentity, type StatusJson } from '../lib/harness.ts';

type SigninEvent = { event: string; [k: string]: unknown };

/** Run `signin --json`, answering each challenge line from `answer` (called with the challenge type). */
async function signinJson(global: string[], args: string[], answer: (type: string) => Promise<string>): Promise<{ code: number | null; events: SigninEvent[] }> {
  const child = spawn(BIN, ['--data', state, ...global, 'signin', '--json', ...args], {
    env: { ...process.env, BZ_PASSWORD: '', BZ_CODE: '', BZCLIENT_SERVER: '' },
    stdio: ['pipe', 'pipe', 'pipe'],
  });
  const events: SigninEvent[] = [];
  const exited = new Promise<number | null>((resolve) => child.once('exit', (code) => resolve(code)));
  const timer = setTimeout(() => child.kill('SIGKILL'), 60_000);
  let buf = '';
  let chain = Promise.resolve();
  child.stdout.setEncoding('utf8');
  child.stdout.on('data', (d: string) => {
    buf += d;
    for (let i = buf.indexOf('\n'); i >= 0; i = buf.indexOf('\n')) {
      const ev = JSON.parse(buf.slice(0, i)) as SigninEvent;
      buf = buf.slice(i + 1);
      events.push(ev);
      if (ev.event === 'challenge') {
        chain = chain.then(async () => { child.stdin.write(`${await answer(String(ev.type))}\n`); });
      }
    }
  });
  const code = await exited;
  clearTimeout(timer);
  await chain;
  return { code, events };
}

async function checkSigninJson(): Promise<void> {
  const rawServer = URL_;
  let passwordAsks = 0;
  const { code, events } = await signinJson(['--profile', 'app'], ['--server', rawServer, '--email', 'e2e@example.test', '--host', 'app-box'], async (type) => {
    if (type === 'password') return ++passwordAsks === 1 ? 'wrong' : OWNER_PASSWORD;
    if (type === 'totp') return nextTotp();
    throw new Error(`unexpected challenge ${type}`);
  });
  const dump = JSON.stringify(events);
  check(code === 0, 'signin --json exits 0', dump);
  const kinds = events.map((e) => (e.event === 'challenge' ? `challenge:${String(e.type)}` : e.event === 'error' ? `error:${String(e.retryable)}` : e.event));
  check(kinds.join(' ') === 'challenge:password error:true challenge:password challenge:totp registered',
    'signin --json: wrong password is a retryable error, the password is asked again, then TOTP, then registered', dump);
  check(String(events[1]?.message).includes('bad_password'), 'signin --json: the error event names the credential problem', dump);
  const reg = events[events.length - 1];
  check(reg?.event === 'registered' && reg.backup === 'app' && reg.server === rawServer && reg.destination === 'glaze'
    && /^[0-9a-f]{24}$/.test(String(reg.hguid)) && typeof reg.account_id === 'string' && reg.recovery === 'ready',
    'signin --json: registered event carries backup, server, hguid, account_id, destination, recovery', dump);
  check(/^[A-Z2-7]{4}(?:-[A-Z2-7]{4}){7}$/.test(String(reg?.recovery_key)), 'signin --json: recovery key is 8 groups of 4 base32 characters', dump);
  const app = (statusJson() as unknown as { backups: Array<{ name: string; registered: boolean; recovery: string }> }).backups.find((b) => b.name === 'app');
  check(app?.registered === true && app.recovery === 'ready', 'status --all --json lists the new backup as registered with recovery ready', JSON.stringify(app));
}

const scenario: Scenario = {
  name: 'signin-json',
  about: 'the machine-readable sign-in the macOS app drives (challenges, retry, registration)',
  source: 'wine-20261210 flows (b2_create_session, b2_present_credentials order); no capture covers the JSON lines (Glaze-only)',
  async run() {
    await checkSigninJson();
  },
};
export default scenario;
