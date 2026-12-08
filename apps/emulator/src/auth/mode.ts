// mode.ts — what a sign-in mode must provide. The router drives the challenge loop; a mode only
// says who the account is and how it is secured.

import type { AuthState, Factor } from './store.ts';

export interface Principal {
  accountId: string;
  clusterNum: string;
  factor: Factor;
  phone: string | null;
  totpSecret: string | null;
  totpLastStep: number;
  verifyPassword(password: string): boolean;
  /** Record the TOTP step just used (replay protection). Mutates the state passed to `principal`. */
  useTotpStep(step: number): void;
  /** `accountProfile.authSetting` as production reports it. */
  authSetting: 'none' | 'totp' | 'smsSevenDays';
}

export interface Mode {
  /** Brute-force counter key: one per account (the single owner in owner mode). */
  lockKey(email: string): string;
  /** The account for `email`, or null if there is none (the caller then fails at the password step). */
  principal(state: AuthState, email: string, password?: string): Principal | null;
}
