// passwords.ts — scrypt password hashes, `scrypt$<salt hex>$<hash hex>`, constant-time compare.

import crypto from 'node:crypto';

const KEYLEN = 32;

export function hashPassword(password: string): string {
  const salt = crypto.randomBytes(16);
  return `scrypt$${salt.toString('hex')}$${crypto.scryptSync(password, salt, KEYLEN).toString('hex')}`;
}

export function verifyPassword(password: string, stored: string | null): boolean {
  const [alg, saltHex, hashHex] = (stored ?? '').split('$');
  if (alg !== 'scrypt' || !saltHex || !hashHex) { burn(password); return false; }
  const want = Buffer.from(hashHex, 'hex');
  const got = crypto.scryptSync(password, Buffer.from(saltHex, 'hex'), KEYLEN);
  return want.length === got.length && crypto.timingSafeEqual(want, got);
}

const DUMMY = hashPassword('dummy');
/** Spend the same time as a real verification (unknown account, no password set). */
export function burn(password: string): void { verifyPassword(password, DUMMY); }

/** A fresh, readable server password: glz-xxxx-xxxx-xxxx (60 bits). */
export function generatePassword(): string {
  const alphabet = 'abcdefghjkmnpqrstuvwxyz23456789';
  const part = () => Array.from(crypto.randomBytes(4), (b) => alphabet[b % alphabet.length]).join('');
  return `glz-${part()}-${part()}-${part()}`;
}
