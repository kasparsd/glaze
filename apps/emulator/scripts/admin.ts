// admin.ts — account administration, directly on $BZ_DATA_DIR/auth.json (docs/approach/self-hosting-auth.md).
//
//   owner set-password [--password <p>]
//   owner totp enroll | disable
//   users add <email> [--password <p>] [--cluster 000] [--factor none|totp|sms] [--phone <n>]
//   users list | passwd <email> [--password <p>] | totp <email> | remove <email>
//
// Safe to run while the server is up: each command is one atomic read-modify-write of the file
// and the server re-reads it on every sign-in.

import readline from 'node:readline';
import { parseArgs } from 'node:util';
import { hashPassword } from '../src/auth/passwords.ts';
import * as store from '../src/auth/store.ts';
import type { Factor } from '../src/auth/store.ts';
import { newSecret, otpauthUri } from '../src/auth/totp.ts';

const USAGE = `usage: npm run admin -w @glaze/emulator -- <command>
  owner set-password [--password <p>]
  owner totp enroll | disable
  users add <email> [--password <p>] [--cluster 000] [--factor none|totp|sms] [--phone <n>]
  users list
  users passwd <email> [--password <p>]
  users totp <email>
  users remove <email>
state: $BZ_DATA_DIR/auth.json (default /data)`;

function fail(msg: string): never { console.error(msg); process.exit(1); }

/** Read a password: no echo on a TTY, a plain line from a pipe. */
async function promptPassword(label = 'Password: '): Promise<string> {
  if (!process.stdin.isTTY) {
    const rl = readline.createInterface({ input: process.stdin });
    for await (const line of rl) { rl.close(); return line; }
    return '';
  }
  process.stderr.write(label);
  process.stdin.setRawMode(true);
  process.stdin.resume();
  process.stdin.setEncoding('utf8');
  return new Promise((resolve) => {
    let buf = '';
    const onData = (chunk: string) => {
      for (const ch of chunk) {
        if (ch === '\r' || ch === '\n' || ch === '\u0004') {
          process.stdin.setRawMode(false); process.stdin.pause(); process.stdin.off('data', onData);
          process.stderr.write('\n');
          return resolve(buf);
        }
        if (ch === '\u0003') { process.stdin.setRawMode(false); process.stderr.write('\n'); process.exit(130); }
        if (ch === '\u007f' || ch === '\b') buf = buf.slice(0, -1); else buf += ch;
      }
    };
    process.stdin.on('data', onData);
  });
}

async function passwordFrom(opt: string | undefined): Promise<string> {
  const pw = opt ?? await promptPassword();
  if (!pw) fail('password must not be empty');
  return pw;
}

function showTotp(label: string, secret: string): void {
  console.log(`secret: ${secret}`);
  console.log(`uri:    ${otpauthUri(label, secret)}`);
}

const { positionals: pos, values: o } = parseArgs({
  allowPositionals: true,
  options: {
    password: { type: 'string' }, cluster: { type: 'string' }, factor: { type: 'string' }, phone: { type: 'string' },
  },
});
const [group, cmd, arg] = pos;
const emailArg = (): string => {
  if (!arg || !arg.includes('@')) fail('an email address is required\n\n' + USAGE);
  return arg.toLowerCase();
};
const userOrFail = (s: store.AuthState, email: string): store.ReplicaUser => s.users[email] ?? fail(`no such user: ${email}`);

if (group === 'owner' && cmd === 'set-password') {
  const hash = hashPassword(await passwordFrom(o.password));
  store.update((s) => { s.owner.passwordHash = hash; });
  console.log('owner password set (BZ_OWNER_PASSWORD, if set on the server, still takes precedence)');
} else if (group === 'owner' && cmd === 'totp' && arg === 'enroll') {
  const secret = newSecret();
  store.update((s) => { s.owner.totpSecret = secret; s.owner.totpLastStep = 0; });
  showTotp('owner', secret);
} else if (group === 'owner' && cmd === 'totp' && arg === 'disable') {
  store.update((s) => { s.owner.totpSecret = null; s.owner.totpLastStep = 0; });
  console.log('owner TOTP disabled (BZ_OWNER_TOTP_SECRET, if set on the server, still applies)');
} else if (group === 'users' && cmd === 'add') {
  const email = emailArg();
  const factor = (o.factor ?? 'none') as Factor;
  if (!['none', 'totp', 'sms'].includes(factor)) fail('--factor must be none, totp or sms');
  if (factor === 'sms' && !o.phone) fail('--factor sms needs --phone');
  const cluster = o.cluster ?? '000';
  if (!/^\d{3}$/.test(cluster)) fail('--cluster must be 3 digits');
  const hash = hashPassword(await passwordFrom(o.password));
  const secret = factor === 'totp' ? newSecret() : null;
  const u = store.update((s) => {
    if (s.users[email]) fail(`user already exists: ${email}`);
    return (s.users[email] = {
      email, accountId: store.rand(6), clusterNum: cluster, passwordHash: hash, factor, phone: o.phone ?? null,
      totpSecret: secret, totpLastStep: 0, createdAt: Date.now(),
    });
  });
  console.log(`added ${u.email}  accountId=${u.accountId}  cluster=${u.clusterNum}  factor=${u.factor}`);
  if (secret) showTotp(email, secret);
} else if (group === 'users' && cmd === 'list') {
  for (const u of Object.values(store.read().users)) console.log([u.email, u.accountId, u.clusterNum, u.factor].join('\t'));
} else if (group === 'users' && cmd === 'passwd') {
  const email = emailArg();
  const hash = hashPassword(await passwordFrom(o.password));
  store.update((s) => { userOrFail(s, email).passwordHash = hash; });
  console.log(`password changed for ${email}`);
} else if (group === 'users' && cmd === 'totp') {
  const email = emailArg();
  const secret = newSecret();
  store.update((s) => { const u = userOrFail(s, email); u.totpSecret = secret; u.totpLastStep = 0; u.factor = 'totp'; });
  console.log(`${email} now uses TOTP`);
  showTotp(email, secret);
} else if (group === 'users' && cmd === 'remove') {
  const email = emailArg();
  store.update((s) => {
    const u = userOrFail(s, email);
    delete s.users[email];
    for (const [k, x] of Object.entries(s.sessions)) if (x.accountId === u.accountId || x.email === email) delete s.sessions[k];
  });
  console.log(`removed ${email}`);
} else {
  fail(USAGE);
}
