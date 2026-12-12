// Psss license tokens (format v1), shared by every Psss app. Specified in
// docs/protocol/license-v1.md (rationale: docs/approach/licensing.md); every verifier (Worker, apps) must pass
// conformance/license/v1.json.
//
//   PSS1 + base58(payload JSON ‖ Ed25519 signature over "PSS1" ‖ payload JSON)
//
// Readers require only v, kid, lid, products and pt. plan, seats, to, email and iat are optional display
// fields, checked only when present. Unknown fields are ignored; the signature covers the raw bytes.
//
// Letters and digits only, so a double-click selects the whole token. The signature is the
// last 64 bytes of the decoded data.
//
// Runs on Web Crypto only, so the Worker and the Node scripts share it.

import { decodeBase58, encodeBase58 } from './base58.ts';
import { decodeBase64url } from './base64url.ts';

export const TOKEN_PREFIX = 'PSS1';
export const FORMAT_VERSION = 1;
/** Days after `pt` during which the apps still show a supporter license. */
export const GRACE_DAYS = 30;

/** A plan id from the catalog, for example "personal". */
export type Plan = string;
/** A stable app id such as "backups", never a display name. "*" means every Psss app. */
export type Product = string;
export const ALL_PRODUCTS = '*';
/** The pattern for plan and app ids, and for the key ids in a refresh request (a token's own kid is any string). */
export const ID = /^[a-z0-9][a-z0-9-]{0,31}$/;

export interface LicensePayload {
  v: number;
  kid: string;
  lid: string;
  products: Product[];
  /** Paid through, YYYY-MM-DD. */
  pt: string;
  /** Optional, display only: */
  plan?: Plan;
  seats?: number;
  to?: string;
  /** The buyer's email address (3-254 characters, contains "@"): their login for Find My License and Manage Subscription. */
  email?: string;
  iat?: number;
}

export type VerifyFailure = 'malformed' | 'unsupported_version' | 'unknown_key' | 'bad_signature';
export type VerifyResult = { ok: true; payload: LicensePayload } | { ok: false; reason: VerifyFailure };

/** Public keys by kid: raw 32-byte Ed25519 keys, base64url. */
export type PublicKeys = Record<string, string>;

const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });

/** The display name as it may appear in a token: trimmed, no control characters, ≤ 64 characters. */
export function cleanDisplayName(name: string): string {
  const cleaned = name.replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu, ' ').replace(/\s+/g, ' ').trim();
  return Array.from(cleaned).slice(0, 64).join('').trim();
}

/** Serializes in a fixed key order so the same license always gives the same token. */
function payloadJson(p: LicensePayload): string {
  // Absent optional fields are left out (JSON.stringify skips undefined).
  return JSON.stringify({ v: p.v, kid: p.kid, lid: p.lid, plan: p.plan, products: p.products, seats: p.seats, to: p.to, email: p.email, iat: p.iat, pt: p.pt });
}

export interface Signer {
  kid: string;
  key: CryptoKey;
  /** The public half, raw 32 bytes as base64url (the JWK's x). */
  publicKey: string;
}

/**
 * LICENSE_SIGNING_KEY: one private JWK, or a JSON array of them, newest first (the first is the
 * current key). Every key needs a distinct kid.
 */
export async function importSigningKeys(text: string): Promise<Signer[]> {
  const parsed = JSON.parse(text) as unknown;
  const list = Array.isArray(parsed) ? parsed : [parsed];
  if (list.length === 0) throw new Error('LICENSE_SIGNING_KEY is an empty array');
  const signers = await Promise.all(list.map((jwk) => importSigner(jwk as JsonWebKey & { kid?: string })));
  if (new Set(signers.map((x) => x.kid)).size !== signers.length) throw new Error('LICENSE_SIGNING_KEY has two keys with the same kid');
  return signers;
}

export async function importSigningKey(jwkText: string): Promise<Signer> {
  return importSigner(JSON.parse(jwkText) as JsonWebKey & { kid?: string });
}

async function importSigner(jwk: JsonWebKey & { kid?: string }): Promise<Signer> {
  if (jwk.kty !== 'OKP' || jwk.crv !== 'Ed25519' || !jwk.d || !jwk.kid) {
    throw new Error('LICENSE_SIGNING_KEY must be a private Ed25519 JWK with a kid');
  }
  const { kid, ...keyData } = jwk;
  const key = await crypto.subtle.importKey('jwk', keyData, { name: 'Ed25519' }, false, ['sign']);
  return { kid, key, publicKey: jwk.x ?? '' };
}

export async function signToken(
  fields: Omit<LicensePayload, 'v' | 'kid'>,
  signer: Pick<Signer, 'kid' | 'key'>,
): Promise<string> {
  const payload: LicensePayload = { v: FORMAT_VERSION, kid: signer.kid, ...fields };
  return signPayloadJson(payloadJson(payload), signer.key);
}

/** Signs any payload text as-is. For test vectors (other versions, odd payloads); use `signToken`. */
export async function signPayloadJson(json: string, key: CryptoKey): Promise<string> {
  const payload = encoder.encode(json);
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'Ed25519' }, key, concat(encoder.encode(TOKEN_PREFIX), payload)));
  return TOKEN_PREFIX + encodeBase58(concat(payload, signature));
}

function concat(a: Uint8Array, b: Uint8Array): Uint8Array<ArrayBuffer> {
  const out = new Uint8Array(a.length + b.length);
  out.set(a);
  out.set(b, a.length);
  return out;
}

/** A non-negative integer a double holds exactly (seats, iat). Swift's verifier applies the same rule. */
function isCount(x: unknown): boolean {
  return typeof x === 'number' && Number.isSafeInteger(x) && x >= 0;
}

/** `YYYY-MM-DD` (ASCII digits) naming a real calendar day. */
function isRealDay(x: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(x)) return false;
  const y = Number(x.slice(0, 4));
  const m = Number(x.slice(5, 7));
  const d = Number(x.slice(8, 10));
  if (m < 1 || m > 12 || d < 1) return false;
  const leap = (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0;
  const days = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m - 1]!;
  return d <= days;
}

/** The known fields of a checked payload, or null. Unknown fields are dropped; optional ones only when present. */
function readPayload(value: unknown): LicensePayload | null {
  if (typeof value !== 'object' || value === null) return null;
  const p = value as Record<string, unknown>;
  const required =
    typeof p.v === 'number' &&
    typeof p.kid === 'string' &&
    typeof p.lid === 'string' &&
    Array.isArray(p.products) &&
    p.products.length >= 1 &&
    p.products.length <= 16 &&
    p.products.every((x) => typeof x === 'string' && (x === ALL_PRODUCTS || ID.test(x))) &&
    typeof p.pt === 'string' &&
    isRealDay(p.pt);
  const optional =
    (p.plan === undefined || (typeof p.plan === 'string' && ID.test(p.plan))) &&
    (p.seats === undefined || isCount(p.seats)) &&
    (p.to === undefined || typeof p.to === 'string') &&
    (p.email === undefined || (typeof p.email === 'string' && p.email.length >= 3 && p.email.length <= 254 && p.email.includes('@'))) &&
    (p.iat === undefined || isCount(p.iat));
  if (!required || !optional) return null;
  const out: LicensePayload = { v: p.v as number, kid: p.kid as string, lid: p.lid as string, products: p.products as string[], pt: p.pt as string };
  if (p.plan !== undefined) out.plan = p.plan as string;
  if (p.seats !== undefined) out.seats = p.seats as number;
  if (p.to !== undefined) out.to = p.to as string;
  if (p.email !== undefined) out.email = p.email as string;
  if (p.iat !== undefined) out.iat = p.iat as number;
  return out;
}

const MAX_TOKEN_CHARS = 4096;
const SIGNATURE_BYTES = 64;

/**
 * Checks a token. All whitespace is ignored (copy and paste, lines broken in emails). Order of
 * checks: shape, version, key, signature, so a newer format is reported as such and not as
 * tampering.
 */
export async function verifyToken(token: string, keys: PublicKeys): Promise<VerifyResult> {
  const text = token.replace(/\s+/gu, '');
  if (text.length > MAX_TOKEN_CHARS || !text.startsWith('PSS')) return { ok: false, reason: 'malformed' };
  const marker = text[3] ?? '';
  if (/^[2-9]$/.test(marker)) return { ok: false, reason: 'unsupported_version' };
  if (marker !== '1') return { ok: false, reason: 'malformed' };
  let data: Uint8Array<ArrayBuffer>;
  let raw: unknown;
  try {
    const body = text.slice(TOKEN_PREFIX.length);
    if (body === '') return { ok: false, reason: 'malformed' };
    data = decodeBase58(body);
    if (data.length <= SIGNATURE_BYTES) return { ok: false, reason: 'malformed' };
    const text8 = decoder.decode(data.subarray(0, data.length - SIGNATURE_BYTES));
    if (text8.startsWith('\uFEFF')) return { ok: false, reason: 'malformed' };
    raw = JSON.parse(text8);
  } catch {
    return { ok: false, reason: 'malformed' };
  }
  if (typeof raw !== 'object' || raw === null || typeof (raw as { v?: unknown }).v !== 'number') {
    return { ok: false, reason: 'malformed' };
  }
  if ((raw as { v: number }).v !== FORMAT_VERSION) return { ok: false, reason: 'unsupported_version' };
  const fields = readPayload(raw);
  if (!fields) return { ok: false, reason: 'malformed' };
  const publicKey = Object.hasOwn(keys, fields.kid) ? keys[fields.kid] : undefined;
  if (!publicKey) return { ok: false, reason: 'unknown_key' };
  const payload = data.subarray(0, data.length - SIGNATURE_BYTES);
  const signature = data.subarray(data.length - SIGNATURE_BYTES);
  const key = await crypto.subtle.importKey('raw', decodeBase64url(publicKey), { name: 'Ed25519' }, false, ['verify']);
  const valid = await crypto.subtle.verify({ name: 'Ed25519' }, key, signature, concat(encoder.encode(TOKEN_PREFIX), payload));
  return valid ? { ok: true, payload: fields } : { ok: false, reason: 'bad_signature' };
}

export type LicenseState = 'unregistered' | 'supporter' | 'ended' | 'other_app' | 'not_valid';

export function coversProduct(payload: LicensePayload, product: Product): boolean {
  return payload.products.includes(ALL_PRODUCTS) || payload.products.includes(product);
}

/**
 * The state an app shows, for a verified token (or none), the app's own product id and a UTC
 * day (YYYY-MM-DD). A valid license for other Psss apps only is "other_app": the app says so
 * and stays unregistered.
 */
export function licenseState(result: VerifyResult | null, product: Product, today: string): LicenseState {
  if (!result) return 'unregistered';
  if (!result.ok) return 'not_valid';
  if (!coversProduct(result.payload, product)) return 'other_app';
  return today <= addDays(result.payload.pt, GRACE_DAYS) ? 'supporter' : 'ended';
}

export function addDays(day: string, days: number): string {
  const t = Date.parse(`${day}T00:00:00Z`) + days * 86_400_000;
  return new Date(t).toISOString().slice(0, 10);
}

export function utcDay(unixSeconds: number): string {
  return new Date(unixSeconds * 1000).toISOString().slice(0, 10);
}
