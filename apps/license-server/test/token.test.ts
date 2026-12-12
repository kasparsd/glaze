import { describe, expect, it } from 'vitest';
import vectors from '../../../conformance/license/v1.json';
import { cleanDisplayName, importSigningKey, licenseState, signToken, verifyToken, type VerifyResult } from '../src/token.ts';
import { decodeBase58, encodeBase58 } from '../src/base58.ts';
import { env } from 'cloudflare:test';

// Written out by hand, so a change in the verifier can't quietly regenerate its own answers.
const EXPECTED: Record<string, string> = {
  'valid personal': 'ok',
  'valid family, non-ASCII display name': 'ok',
  'valid, surrounded by whitespace and a newline from copy and paste': 'ok',
  'valid, broken across lines with spaces and tabs inside': 'ok',
  'payload changed after signing': 'bad_signature',
  'signed by a different key under a known kid': 'bad_signature',
  'unknown kid': 'unknown_key',
  'wrong version in payload': 'unsupported_version',
  'newer format prefix PSS2': 'unsupported_version',
  'minimal payload: only the required fields': 'ok',
  'valid with the buyer email': 'ok',
  'valid with a non-ASCII email': 'ok',
  'unknown extra field is ignored': 'ok',
  'missing products': 'malformed',
  'missing pt': 'malformed',
  'optional seats present but not an integer': 'malformed',
  'optional seats above 2^53': 'malformed',
  'optional seats largest safe integer': 'ok',
  'optional iat above 2^53': 'malformed',
  'optional seats negative': 'malformed',
  'pt shaped like a day but month 13': 'malformed',
  'pt February 30': 'malformed',
  'pt February 29 in a non-leap year': 'malformed',
  'pt February 29 in a leap year': 'ok',
  'pt day 00': 'malformed',
  'payload starts with a UTF-8 byte order mark': 'malformed',
  'optional to present but not a string': 'malformed',
  'optional email present but not a string': 'malformed',
  'optional email without an @': 'malformed',
  'optional email too short': 'malformed',
  'optional email over 254 characters': 'malformed',
  'optional plan present but null': 'malformed',
  'plan id with capitals': 'malformed',
  'no products': 'malformed',
  'product id that is a display name': 'malformed',
  'payload is not JSON': 'malformed',
  'lowercase prefix': 'malformed',
  'prefix without a version digit': 'malformed',
  'character 0 in the base58 text': 'malformed',
  'character O in the base58 text': 'malformed',
  'character l in the base58 text': 'malformed',
  'non-canonical leading 1': 'malformed',
  'only the prefix': 'malformed',
  'too short, 64 bytes decoded': 'malformed',
  'too short, 10 bytes decoded': 'malformed',
  'over 4096 characters': 'malformed',
  empty: 'malformed',
};

describe('conformance/license/v1.json', () => {
  it('covers every case listed here', () => {
    expect(vectors.tokens.map((c) => c.name).sort()).toEqual(Object.keys(EXPECTED).sort());
  });

  for (const c of vectors.tokens) {
    it(`token: ${c.name}`, async () => {
      const result = await verifyToken(c.token, vectors.public_keys);
      expect(result.ok ? 'ok' : result.reason).toBe(EXPECTED[c.name]);
      expect(result).toEqual(c.expect);
    });
  }

  for (const s of vectors.states) {
    it(`state: ${s.name}`, async () => {
      const result: VerifyResult | null = s.token === null ? null : await verifyToken(s.token, vectors.public_keys);
      expect(licenseState(result, s.product, s.today)).toBe(s.state);
    });
  }

  it('grace is 30 days after paid-through, and a license only counts in the apps it covers', () => {
    expect(vectors.states.map((s) => s.state)).toEqual(['unregistered', 'supporter', 'supporter', 'supporter', 'ended', 'supporter', 'supporter', 'other_app', 'other_app', 'not_valid']);
  });
});

describe('base58', () => {
  it('round-trips and keeps leading zero bytes as leading 1s', () => {
    for (const bytes of [[], [0], [0, 0, 1], [1, 2, 3], [255, 0, 255], Array.from({ length: 300 }, (_, i) => (i * 7) % 256)]) {
      const text = encodeBase58(Uint8Array.from(bytes));
      expect([...decodeBase58(text)]).toEqual(bytes);
    }
    expect(encodeBase58(Uint8Array.from([0, 0, 1]))).toBe('112');
    expect(encodeBase58(new TextEncoder().encode('Hello World!'))).toBe('2NEpo7TZRRrLZSi2U');
  });

  it('refuses characters outside the alphabet', () => {
    for (const c of ['0', 'O', 'I', 'l', '+', '-', '.']) expect(() => decodeBase58(`2${c}2`)).toThrow();
  });
});

describe('tokens', () => {
  it('is one word of letters and digits', async () => {
    const family = vectors.tokens.find((c) => c.name === 'valid family, non-ASCII display name')!.token;
    expect(family).toMatch(/^PSS1[1-9A-HJ-NP-Za-km-z]+$/);
  });

  it('signs with the Worker key and verifies with the public key table', async () => {
    const signer = await importSigningKey(env.LICENSE_SIGNING_KEY);
    const token = await signToken({ lid: 'L1', plan: 'family', products: ['backups'], seats: 6, to: 'Ann', iat: 1, pt: '2027-01-01' }, signer);
    const result = await verifyToken(token, JSON.parse(env.LICENSE_PUBLIC_KEYS));
    expect(result).toEqual({ ok: true, payload: { v: 1, kid: 'test', lid: 'L1', plan: 'family', products: ['backups'], seats: 6, to: 'Ann', iat: 1, pt: '2027-01-01' } });
  });

  it('carries the buyer email and reads it back', async () => {
    const signer = await importSigningKey(env.LICENSE_SIGNING_KEY);
    const token = await signToken({ lid: 'L3', products: ['backups'], email: 'jane@example.com', pt: '2027-01-01' }, signer);
    expect(await verifyToken(token, JSON.parse(env.LICENSE_PUBLIC_KEYS))).toEqual({ ok: true, payload: { v: 1, kid: 'test', lid: 'L3', products: ['backups'], email: 'jane@example.com', pt: '2027-01-01' } });
  });

  it('signs a minimal payload and drops unknown fields when reading', async () => {
    const signer = await importSigningKey(env.LICENSE_SIGNING_KEY);
    const token = await signToken({ lid: 'L2', products: ['*'], pt: '2027-01-01' }, signer);
    expect(await verifyToken(token, JSON.parse(env.LICENSE_PUBLIC_KEYS))).toEqual({ ok: true, payload: { v: 1, kid: 'test', lid: 'L2', products: ['*'], pt: '2027-01-01' } });
    const extra = vectors.tokens.find((c) => c.name === 'unknown extra field is ignored')!;
    expect(JSON.stringify(extra.expect)).not.toContain('note');
  });

  it('refuses a signing key without a kid', async () => {
    const { kid: _, ...noKid } = JSON.parse(env.LICENSE_SIGNING_KEY);
    await expect(importSigningKey(JSON.stringify(noKid))).rejects.toThrow(/kid/);
  });

  it('cleans display names', () => {
    expect(cleanDisplayName('  The\nBērziņš\u200b  family\u2028 ')).toBe('The Bērziņš family');
    expect(cleanDisplayName('x'.repeat(100))).toHaveLength(64);
    expect(cleanDisplayName('\u0000')).toBe('');
  });
});
