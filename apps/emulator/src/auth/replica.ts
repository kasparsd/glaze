// replica.ts — `replica` mode: a faithful multi-user login service (docs/approach/self-hosting-auth.md).

import { hashPassword, verifyPassword } from './passwords.ts';
import type { Config } from './config.ts';
import type { Mode, Principal } from './mode.ts';
import * as store from './store.ts';

export function replicaMode(cfg: Config): Mode {
  return {
    lockKey: (email) => 'user:' + email.toLowerCase(),
    principal(state, email, password): Principal | null {
      const key = email.toLowerCase();
      let u = state.users[key];
      if (!u && cfg.openSignup && password) {
        // Dev convenience: the first sign-in creates the user, with this password and no second factor.
        u = state.users[key] = {
          email: key, accountId: store.rand(6), clusterNum: '000', passwordHash: hashPassword(password),
          factor: 'none', phone: null, totpSecret: null, totpLastStep: 0, createdAt: Date.now(),
        };
      }
      if (!u) return null;
      const user = u;
      return {
        accountId: user.accountId, clusterNum: user.clusterNum, factor: user.factor, phone: user.phone,
        totpSecret: user.totpSecret, totpLastStep: user.totpLastStep,
        verifyPassword: (pw) => verifyPassword(pw, user.passwordHash),
        useTotpStep: (step) => { user.totpLastStep = step; },
        authSetting: user.factor === 'sms' ? 'smsSevenDays' : user.factor === 'totp' ? 'totp' : 'none',
      };
    },
  };
}
