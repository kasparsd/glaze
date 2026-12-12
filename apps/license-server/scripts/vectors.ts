// Writes conformance/license/v1.json: license-token vectors every verifier must pass.
//   npm run vectors
// Ed25519 signatures are deterministic, so the file is identical on every run.
import { writeFileSync } from 'node:fs';
import { decodeBase58, encodeBase58 } from '../src/base58.ts';
import { GRACE_DAYS, licenseState, signPayloadJson, signToken, verifyToken, type LicensePayload } from '../src/token.ts';

// TEST KEYS ONLY. Never use these seeds for real tokens.
const SEED_TEST = '9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60'; // RFC 8032 test 1
const SEED_OTHER = '4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb'; // RFC 8032 test 2

async function keyFromSeed(seedHex: string): Promise<{ key: CryptoKey; publicKey: string }> {
  const pkcs8 = Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), Buffer.from(seedHex, 'hex')]);
  const key = await crypto.subtle.importKey('pkcs8', pkcs8, { name: 'Ed25519' }, true, ['sign']);
  const jwk = await crypto.subtle.exportKey('jwk', key);
  return { key, publicKey: jwk.x ?? '' };
}

const test = await keyFromSeed(SEED_TEST);
const other = await keyFromSeed(SEED_OTHER);
const publicKeys = { test: test.publicKey };

// One app (backups) on a personal plan; every Psss app ("*") on a family plan.
const personal = { lid: '01JFZK6T7Q2V8M3N4P5R6S7T8V', plan: 'personal', products: ['backups'], seats: 1, to: 'Jane Doe', iat: 1765497600, pt: '2027-12-12' };
const family = { lid: '01JFZK9A1B2C3D4E5F6G7H8J9K', plan: 'family', products: ['*'], seats: 6, to: 'The Bērziņš family', iat: 1765497600, pt: '2027-12-20' };

const validPersonal = await signToken(personal, { kid: 'test', key: test.key });
const validFamily = await signToken(family, { kid: 'test', key: test.key });
const json = (p: object) => JSON.stringify(p);
const enc = new TextEncoder();
const body = (token: string) => decodeBase58(token.slice(4));
const [valid, validBytes] = [validPersonal, body(validPersonal)];
const tamperedPayload = enc.encode(json({ v: 1, kid: 'test', ...personal, plan: 'family', seats: 6 }));
const signatureOf = validBytes.slice(validBytes.length - 64);
const withWhitespace = validFamily.replace(/(.{40})/g, '$1\n').replace('PSS1', 'PSS1 ');
const goodPayload = (p: object) => signPayloadJson(json({ v: 1, kid: 'test', ...personal, ...p }), test.key);
// A stray leading "1" decodes to an extra 0x00 byte, so re-encoding gives a different text than
// the token: refused by the strict check.
const nonCanonical = 'PSS1' + '1' + valid.slice(4);

const tokens: { name: string; token: string }[] = [
  { name: 'valid personal', token: validPersonal },
  { name: 'valid family, non-ASCII display name', token: validFamily },
  { name: 'valid, surrounded by whitespace and a newline from copy and paste', token: `  ${validFamily}\n` },
  { name: 'valid, broken across lines with spaces and tabs inside', token: withWhitespace.replace(/\n/g, '\r\n \t') },
  { name: 'payload changed after signing', token: 'PSS1' + encodeBase58(Uint8Array.from([...tamperedPayload, ...signatureOf])) },
  { name: 'signed by a different key under a known kid', token: await signPayloadJson(json({ v: 1, kid: 'test', ...personal }), other.key) },
  { name: 'unknown kid', token: await signToken(personal, { kid: 'other', key: other.key }) },
  { name: 'wrong version in payload', token: await signPayloadJson(json({ v: 2, kid: 'test', ...personal }), test.key) },
  { name: 'newer format prefix PSS2', token: valid.replace(/^PSS1/, 'PSS2') },
  { name: 'minimal payload: only the required fields', token: await signPayloadJson(json({ v: 1, kid: 'test', lid: personal.lid, products: ['backups'], pt: personal.pt }), test.key) },
  { name: 'valid with the buyer email', token: await signToken({ ...personal, email: 'jane@example.com' }, { kid: 'test', key: test.key }) },
  { name: 'valid with a non-ASCII email', token: await signToken({ ...family, email: 'jānis.bērziņš@example.lv' }, { kid: 'test', key: test.key }) },
  { name: 'unknown extra field is ignored', token: await signPayloadJson(json({ v: 1, kid: 'test', ...personal, note: 'x', nested: { a: [1, 2] } }), test.key) },
  { name: 'missing products', token: await signPayloadJson(json({ v: 1, kid: 'test', lid: 'x', plan: 'personal', seats: 1, to: 'x', iat: 1, pt: '2027-12-12' }), test.key) },
  { name: 'missing pt', token: await signPayloadJson(json({ v: 1, kid: 'test', lid: 'x', plan: 'personal', products: ['backups'], seats: 1, to: 'x', iat: 1 }), test.key) },
  { name: 'optional seats present but not an integer', token: await goodPayload({ seats: 1.5 }) },
  { name: 'optional seats above 2^53', token: await signPayloadJson(`{"v":1,"kid":"test","lid":"${personal.lid}","products":["backups"],"seats":9007199254740993,"pt":"${personal.pt}"}`, test.key) },
  { name: 'optional seats largest safe integer', token: await goodPayload({ seats: 9007199254740991 }) },
  { name: 'optional iat above 2^53', token: await signPayloadJson(`{"v":1,"kid":"test","lid":"${personal.lid}","products":["backups"],"iat":18014398509481984,"pt":"${personal.pt}"}`, test.key) },
  { name: 'optional seats negative', token: await goodPayload({ seats: -1 }) },
  { name: 'pt shaped like a day but month 13', token: await goodPayload({ pt: '2027-13-45' }) },
  { name: 'pt February 30', token: await goodPayload({ pt: '2027-02-30' }) },
  { name: 'pt February 29 in a non-leap year', token: await goodPayload({ pt: '2027-02-29' }) },
  { name: 'pt February 29 in a leap year', token: await goodPayload({ pt: '2028-02-29' }) },
  { name: 'pt day 00', token: await goodPayload({ pt: '2027-12-00' }) },
  { name: 'payload starts with a UTF-8 byte order mark', token: await signPayloadJson('\uFEFF' + json({ v: 1, kid: 'test', ...personal }), test.key) },
  { name: 'optional to present but not a string', token: await goodPayload({ to: 7 }) },
  { name: 'optional email present but not a string', token: await goodPayload({ email: 7 }) },
  { name: 'optional email without an @', token: await goodPayload({ email: 'jane.example.com' }) },
  { name: 'optional email too short', token: await goodPayload({ email: 'a@' }) },
  { name: 'optional email over 254 characters', token: await goodPayload({ email: 'a'.repeat(250) + '@b.co' }) },
  { name: 'optional plan present but null', token: await goodPayload({ plan: null }) },
  { name: 'plan id with capitals', token: await goodPayload({ plan: 'Pro' }) },
  { name: 'no products', token: await goodPayload({ products: [] }) },
  { name: 'product id that is a display name', token: await goodPayload({ products: ['Psss Backups'] }) },
  { name: 'payload is not JSON', token: await signPayloadJson('hello', test.key) },
  { name: 'lowercase prefix', token: valid.replace(/^PSS1/, 'pss1') },
  { name: 'prefix without a version digit', token: valid.replace(/^PSS1/, 'PSSx') },
  { name: 'character 0 in the base58 text', token: valid.slice(0, 20) + '0' + valid.slice(21) },
  { name: 'character O in the base58 text', token: valid.slice(0, 20) + 'O' + valid.slice(21) },
  { name: 'character l in the base58 text', token: valid.slice(0, 20) + 'l' + valid.slice(21) },
  { name: 'non-canonical leading 1', token: nonCanonical },
  { name: 'only the prefix', token: 'PSS1' },
  { name: 'too short, 64 bytes decoded', token: 'PSS1' + encodeBase58(signatureOf) },
  { name: 'too short, 10 bytes decoded', token: 'PSS1' + encodeBase58(signatureOf.slice(0, 10)) },
  { name: 'over 4096 characters', token: 'PSS1' + '2'.repeat(4093) },
  { name: 'empty', token: '' },
];

const cases = [];
for (const t of tokens) {
  const result = await verifyToken(t.token, publicKeys);
  cases.push({ ...t, expect: result.ok ? { ok: true, payload: result.payload satisfies LicensePayload } : { ok: false, reason: result.reason } });
}

const stateCases = [
  { name: 'no token', token: null, product: 'backups', today: '2027-01-01' },
  { name: 'before paid-through', token: validFamily, product: 'backups', today: '2027-06-01' },
  { name: 'on paid-through', token: validFamily, product: 'backups', today: '2027-12-20' },
  { name: 'last day of grace', token: validFamily, product: 'backups', today: '2028-01-19' },
  { name: 'first day after grace', token: validFamily, product: 'backups', today: '2028-01-20' },
  { name: 'all-apps license in another app', token: validFamily, product: 'passwords', today: '2027-06-01' },
  { name: 'one-app license in its app', token: validPersonal, product: 'backups', today: '2027-06-01' },
  { name: 'one-app license in another app', token: validPersonal, product: 'passwords', today: '2027-06-01' },
  { name: 'one-app license in another app, after grace', token: validPersonal, product: 'passwords', today: '2029-01-01' },
  { name: 'not valid', token: tokens.find((t) => t.name === 'payload changed after signing')!.token, product: 'backups', today: '2027-06-01' },
];
const states = [];
for (const c of stateCases) {
  states.push({ ...c, state: licenseState(c.token === null ? null : await verifyToken(c.token, publicKeys), c.product, c.today) });
}

const out = {
  description: 'Psss license tokens, format v1, shared by every Psss app (docs/approach/licensing.md#the-token). Generated by apps/license-server/scripts/vectors.ts; do not edit.',
  format: 'PSS1 + base58(payload JSON ‖ 64-byte Ed25519 signature over "PSS1" ‖ payload JSON); Bitcoin base58 alphabet, strict (canonical) decoding; all whitespace removed before reading; over 4096 characters is malformed; public keys stay base64url',
  check_order: ['malformed', 'unsupported_version', 'unknown_key', 'bad_signature'],
  check_order_note: 'malformed: over 4096 characters, no PSS prefix, 4th character not 1 (a digit 2-9 is unsupported_version), body empty or not canonical base58, 64 bytes or fewer decoded, payload not strict UTF-8 JSON, starting with a byte order mark, or failing validation (required: v, kid, lid, products, pt as a real calendar day; seats and iat, when present, non-negative integers up to 2^53 - 1; plan, seats, to, email and iat are optional and checked only when present; unknown fields are ignored); unsupported_version: payload v is not 1; unknown_key: kid not in public_keys; bad_signature: signature does not verify',
  state_order: 'unregistered (no token) · not_valid · other_app (valid, but products has neither the app id nor "*") · supporter (today <= pt + grace_days) · ended',
  grace_days: GRACE_DAYS,
  public_keys: publicKeys,
  test_seeds_hex: { test: SEED_TEST, other: SEED_OTHER },
  tokens: cases,
  states,
};
const path = new URL('../../../conformance/license/v1.json', import.meta.url);
writeFileSync(path, JSON.stringify(out, null, 2) + '\n');
console.log(`wrote ${path.pathname}: ${cases.length} tokens, ${states.length} states`);
