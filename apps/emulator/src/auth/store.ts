// store.ts — sign-in state in $BZ_DATA_DIR/auth.json: the owner, replica users, sessions and
// brute-force counters. The admin CLI and the server both write this file, so every operation
// is a read-modify-write of the file on disk (`update`), never a cached copy. Writes are atomic
// (tmp + rename). Secrets (hashes, TOTP seeds, tokens) never leave this module's snapshot().

import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';

export type Factor = 'none' | 'totp' | 'sms';
export type Stage = 'password' | 'totp' | 'sms' | 'done';

export interface Owner { accountId: string; passwordHash: string | null; totpSecret: string | null; totpLastStep: number }
export interface ReplicaUser {
  email: string; accountId: string; clusterNum: string; passwordHash: string; factor: Factor;
  phone: string | null; totpSecret: string | null; totpLastStep: number; createdAt: number;
}
export interface Session {
  token: string; email: string; accountId: string | null; stage: Stage; createdAt: number; expires: number;
  wrong: number; clientToken: string | null; smsCodeHash: string | null; smsExpires: number;
}
export interface Failures { times: number[]; lockedUntil: number }
export interface AuthState {
  owner: Owner; users: Record<string, ReplicaUser>; sessions: Record<string, Session>; failures: Record<string, Failures>;
}

export const SESSION_TTL_MS = 44 * 3600 * 1000;

const dataDir = (): string => process.env.BZ_DATA_DIR || '/data';
const file = (): string => path.join(dataDir(), 'auth.json');
export const smsOutboxFile = (): string => path.join(dataDir(), 'sms-outbox.jsonl');

export const rand = (bytes: number): string => crypto.randomBytes(bytes).toString('hex');

const fresh = (): AuthState => ({
  owner: { accountId: rand(6), passwordHash: null, totpSecret: null, totpLastStep: 0 },
  users: {}, sessions: {}, failures: {},
});

export function read(): AuthState {
  try {
    const j = JSON.parse(fs.readFileSync(file(), 'utf8')) as Partial<AuthState>;
    const f = fresh();
    return { ...f, ...j, owner: { ...f.owner, ...j.owner } };
  } catch { return fresh(); }
}

function write(s: AuthState): void {
  fs.mkdirSync(dataDir(), { recursive: true });
  const tmp = `${file()}.${process.pid}.tmp`;
  fs.writeFileSync(tmp, JSON.stringify(s, null, 2), { mode: 0o600 });
  fs.renameSync(tmp, file()); // atomic: a crash never leaves a half-written file
}

/** Read-modify-write against the file on disk. `fn` may mutate the state it is given. */
export function update<T>(fn: (s: AuthState) => T): T {
  const s = read();
  const out = fn(s);
  const now = Date.now();
  for (const [k, v] of Object.entries(s.sessions)) if (v.stage !== 'done' && v.expires < now) delete s.sessions[k];
  for (const [k, v] of Object.entries(s.failures)) if (v.lockedUntil < now && v.times.every((t) => t < now - 15 * 60_000)) delete s.failures[k];
  write(s);
  return out;
}

/** Debug view without secrets. */
export function snapshot(): unknown {
  const s = read();
  return {
    owner: { accountId: s.owner.accountId, password: s.owner.passwordHash !== null, totp: s.owner.totpSecret !== null },
    users: Object.values(s.users).map((u) => ({ email: u.email, accountId: u.accountId, clusterNum: u.clusterNum, factor: u.factor })),
    sessions: Object.values(s.sessions).filter((x) => x.stage === 'done').length,
  };
}
