// router.ts — b2_create_session + b2_present_credentials (docs/approach/self-hosting-auth.md).
// The challenge loop is server-driven: password → (totp | sms) → signed in. A wrong answer is a
// 200 with `credentialProblem` and the same challenge. Who the account is comes from the mode.

import crypto from 'node:crypto';
import fs from 'node:fs';
import { Router } from 'express';
import type { Request, Response } from 'express';
import { b2Error, publicUrl } from '../lib/http.ts';
import { loadConfig } from './config.ts';
import type { Config } from './config.ts';
import type { Mode, Principal } from './mode.ts';
import { ownerMode } from './owner.ts';
import { replicaMode } from './replica.ts';
import { burn } from './passwords.ts';
import * as store from './store.ts';
import type { Session, Stage } from './store.ts';
import { verifyTotp } from './totp.ts';

const MAX_WRONG_PER_SESSION = 5;
const MAX_WRONG_PASSWORDS = 10;
const LOCK_WINDOW_MS = 15 * 60_000;
const SMS_TTL_MS = 10 * 60_000;

export const config: Config = loadConfig();
const mode: Mode = config.mode === 'owner' ? ownerMode(config) : replicaMode(config);

const sha256 = (s: string): Buffer => crypto.createHash('sha256').update(s).digest();

/** `5_<cluster>-<uuid>_<epoch seconds>_<random>` (production's shape). */
function newAuthToken(): string {
  return `5_000-${crypto.randomUUID()}_${Math.floor(Date.now() / 1000)}_${store.rand(12)}`;
}

interface Reply { status: number; body: Record<string, unknown> }
const problem = (type: string, message: string) => ({ type, message });

function pending(s: Session, apiUrl: string, extra: Record<string, unknown> = {}): Reply {
  return { status: 200, body: { authToken: s.token, apiUrl, challenge: s.stage, isAuthenticated: false, sessionExpires: s.expires, ...extra } };
}

function signedIn(s: Session, p: Principal, apiUrl: string, legacyTree = false): Reply {
  return {
    status: 200,
    body: {
      authToken: s.token, apiUrl, isAuthenticated: true, clientToken: s.clientToken,
      scope: [{ scopeType: 'signedIn' }], sessionExpires: s.expires,
      info: {
        accountProfile: {
          accountId: p.accountId, clusterNum: p.clusterNum, enabledServices: ['backup'],
          memberOfGroupId: null, authSetting: p.authSetting,
        },
        // What the Restore App asks for (CONFIRMED): where to browse and restore. One host here.
        ...(legacyTree ? { legacyTreeRestore: { restoreInfoUrl: `${apiUrl}/api/restoreInfo`, restoreUrl: `${apiUrl}/api/restore_proxy`, treeBrowsingUrl: apiUrl } } : {}),
      },
    },
  };
}

const r: Router = Router();

r.post('/b2api/v1/b2_create_session', (req: Request, res: Response) => {
  const b = (req.body ?? {}) as { identity?: { email?: unknown }; clientInfo?: unknown; infoRequested?: unknown };
  const email = b.identity?.email;
  if (typeof email !== 'string' || !email.includes('@')) return b2Error(res, 400, 'bad_request', 'identity.email is required');
  if (b.clientInfo === null || typeof b.clientInfo !== 'object' || Array.isArray(b.clientInfo)) {
    return b2Error(res, 400, 'bad_request', 'clientInfo is required');
  }
  if ('infoRequested' in b) return b2Error(res, 400, 'bad_request', 'infoRequested is not accepted by b2_create_session');
  // Never reveals whether the email exists: the same session and challenge for everyone.
  const now = Date.now();
  const s: Session = {
    token: newAuthToken(), email: email.toLowerCase(), accountId: null, stage: 'password', createdAt: now,
    expires: now + store.SESSION_TTL_MS, wrong: 0, clientToken: null, smsCodeHash: null, smsExpires: 0,
  };
  store.update((st) => { st.sessions[s.token] = s; });
  const reply = pending(s, publicUrl(req));
  res.status(reply.status).json(reply.body);
});

r.post('/b2api/v1/b2_present_credentials', (req: Request, res: Response) => {
  const b = (req.body ?? {}) as { authToken?: unknown; credentials?: Record<string, unknown>; infoRequested?: unknown };
  const wantsTree = Array.isArray(b.infoRequested) && b.infoRequested.includes('legacyTreeRestore');
  const token = typeof b.authToken === 'string' ? b.authToken : '';
  const c = b.credentials ?? {};
  const apiUrl = publicUrl(req);
  const reply = store.update((st): Reply => {
    const s = st.sessions[token];
    const now = Date.now();
    if (!s || s.stage === 'done' || s.expires < now) return { status: 401, body: { status: 401, code: 'bad_auth_token', message: 'unknown or expired session' } };
    if (c.credentialsType !== s.stage) {
      return { status: 400, body: { status: 400, code: 'bad_request', message: `expected ${s.stage} credentials` } };
    }

    const stage: Stage = s.stage;
    const password = typeof c.password === 'string' ? c.password : '';
    const code = typeof c.code === 'string' ? c.code : '';
    const p = mode.principal(st, s.email, stage === 'password' ? password : undefined);
    if (stage !== 'password' && !p) {
      delete st.sessions[token];
      return { status: 401, body: { status: 401, code: 'bad_auth_token', message: 'unknown or expired session' } };
    }

    // Count a wrong answer; the 5th invalidates the session (the next call is a 401).
    const wrong = (prob: { type: string; message: string }): Reply => {
      if (++s.wrong >= MAX_WRONG_PER_SESSION) delete st.sessions[token];
      return pending(s, apiUrl, { credentialProblem: prob });
    };
    const done = (pr: Principal): Reply => {
      s.stage = 'done'; s.accountId = pr.accountId; s.clientToken = 'ct_1_' + store.rand(24);
      s.expires = now + store.SESSION_TTL_MS; s.wrong = 0; s.smsCodeHash = null;
      return signedIn(s, pr, apiUrl, wantsTree);
    };
    const advance = (pr: Principal): Reply => {
      if (pr.factor === 'none') return done(pr);
      s.stage = pr.factor;
      return pending(s, apiUrl);
    };

    if (stage === 'password') {
      if (!password) return { status: 400, body: { status: 400, code: 'bad_request', message: 'expected password credentials' } };
      const key = mode.lockKey(s.email);
      const f = st.failures[key] ?? { times: [], lockedUntil: 0 };
      if (f.lockedUntil > now) return wrong(problem('locked', 'too many wrong passwords; try again later'));
      if (!p) burn(password);
      if (p?.verifyPassword(password)) {
        delete st.failures[key];
        return advance(p);
      }
      f.times = [...f.times.filter((t) => t > now - LOCK_WINDOW_MS), now];
      if (f.times.length >= MAX_WRONG_PASSWORDS) { f.lockedUntil = now + LOCK_WINDOW_MS; f.times = []; }
      st.failures[key] = f;
      return wrong(problem('bad_password', 'incorrect email or password'));
    }

    const pr = p!;
    if (stage === 'totp') {
      const step = pr.totpSecret ? verifyTotp(pr.totpSecret, code, pr.totpLastStep, now) : null;
      if (step === null) return wrong(problem('bad_code', 'incorrect or already used code'));
      pr.useTotpStep(step);
      return done(pr);
    }

    // sms (simulated): the code only exists after the client asks for it with resendCode.
    if (c.resendCode === true) {
      const sms = String(crypto.randomInt(0, 1_000_000)).padStart(6, '0');
      s.smsCodeHash = sha256(sms).toString('hex');
      s.smsExpires = now + SMS_TTL_MS;
      const line = { to: pr.phone, code: sms, at: new Date(now).toISOString() };
      fs.appendFileSync(store.smsOutboxFile(), JSON.stringify(line) + '\n');
      console.log(`[bz-emulator] sms to ${pr.phone}: ${sms}`);
      return pending(s, apiUrl);
    }
    if (!s.smsCodeHash || s.smsExpires < now) return wrong(problem('bad_code', 'no valid code: request one with resendCode'));
    const ok = code.length > 0 && crypto.timingSafeEqual(sha256(code), Buffer.from(s.smsCodeHash, 'hex'));
    if (!ok) return wrong(problem('bad_code', 'incorrect code'));
    return done(pr);
  });
  res.status(reply.status).json(reply.body);
});

export default r;
export { mode };
