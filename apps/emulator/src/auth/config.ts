// config.ts — sign-in configuration from the environment (docs/approach/self-hosting-auth.md).

import fs from 'node:fs';
import { hashPassword } from './passwords.ts';

export type Mode = 'owner' | 'replica';

export interface Config {
  mode: Mode;
  ownerEmail: string | null;
  /** Hash of BZ_OWNER_PASSWORD(_FILE); wins over the stored (generated or CLI-set) password. */
  envPasswordHash: string | null;
  envTotpSecret: string | null;
  openSignup: boolean;
}

export function loadConfig(env = process.env): Config {
  const mode = (env.BZ_AUTH_MODE || 'owner') as Mode;
  if (mode !== 'owner' && mode !== 'replica') throw new Error(`BZ_AUTH_MODE must be owner or replica, got "${mode}"`);
  let pw = env.BZ_OWNER_PASSWORD || '';
  if (!pw && env.BZ_OWNER_PASSWORD_FILE) pw = fs.readFileSync(env.BZ_OWNER_PASSWORD_FILE, 'utf8').replace(/[\r\n]+$/, '');
  return {
    mode,
    ownerEmail: env.BZ_OWNER_EMAIL ? env.BZ_OWNER_EMAIL.toLowerCase() : null,
    envPasswordHash: pw ? hashPassword(pw) : null,
    envTotpSecret: env.BZ_OWNER_TOTP_SECRET ? env.BZ_OWNER_TOTP_SECRET.replace(/[\s=]/g, '').toUpperCase() : null,
    openSignup: env.BZ_OPEN_SIGNUP === '1' || env.BZ_OPEN_SIGNUP === 'true',
  };
}
