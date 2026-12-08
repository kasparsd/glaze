// owner.ts — `owner` mode: exactly one account, the owner (docs/approach/self-hosting-auth.md).

import { generatePassword, hashPassword, verifyPassword } from './passwords.ts';
import type { Config } from './config.ts';
import type { Mode, Principal } from './mode.ts';
import * as store from './store.ts';

/** First start without any password: generate one, keep only its hash, return it for the banner. */
export function bootstrap(cfg: Config): string | null {
  if (cfg.envPasswordHash) return null;
  return store.update((s) => {
    if (s.owner.passwordHash) return null;
    const pw = generatePassword();
    s.owner.passwordHash = hashPassword(pw);
    return pw;
  });
}

export function banner(password: string, url: string): string {
  const bar = '='.repeat(64);
  return [
    '', bar,
    '  glaze server: your owner password (shown once, never stored)',
    '',
    `      ${password}`,
    '',
    `  Sign in with: bzclient signin --server ${url} --email <any email you choose>`,
    '  Change it:    npm run admin -w @glaze/emulator -- owner set-password',
    '                (Docker: docker compose exec glaze node scripts/admin.ts owner set-password)',
    bar, '',
  ].join('\n');
}

export function ownerMode(cfg: Config): Mode {
  return {
    lockKey: () => 'owner',
    principal(state, email): Principal | null {
      if (cfg.ownerEmail && email.toLowerCase() !== cfg.ownerEmail) return null;
      const o = state.owner;
      const secret = cfg.envTotpSecret ?? o.totpSecret;
      return {
        accountId: o.accountId, clusterNum: '000', factor: secret ? 'totp' : 'none', phone: null,
        totpSecret: secret, totpLastStep: o.totpLastStep,
        verifyPassword: (pw) => verifyPassword(pw, cfg.envPasswordHash ?? o.passwordHash),
        useTotpStep: (step) => { o.totpLastStep = step; },
        authSetting: secret ? 'totp' : 'none',
      };
    },
  };
}
