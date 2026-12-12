// Licenses in D1, and the tokens issued for them.
import type { AppEnv } from './env.ts';
import { planById } from './plans.ts';
import type { NormalizedEvent, ProviderName } from './provider.ts';
import { importSigningKeys, type Plan, type Product, type PublicKeys, type Signer, signToken } from './token.ts';
import { ulid } from './ulid.ts';

export interface LicenseRow {
  lid: string;
  plan: Plan;
  /** JSON array of product ids; read it with productsOf(). */
  products: string;
  seats: number;
  display_name: string;
  email: string;
  provider: ProviderName;
  customer_ref: string;
  subscription_ref: string;
  paid_through: string;
  status: 'active' | 'ended';
  created_at: string;
  updated_at: string;
}

export type PaidChange = 'created' | 'renewed' | 'unchanged';

const nowIso = (): string => new Date().toISOString();

export function productsOf(license: Pick<LicenseRow, 'products'>): Product[] {
  return JSON.parse(license.products) as Product[];
}

/**
 * Records a payment. Safe to call twice for the same payment and from two places at once
 * (the webhook and /thanks): only the first creates the license, and paid_through only moves
 * forward, so exactly one caller sees "created" or "renewed" and sends the email.
 */
export async function applyPaid(env: AppEnv, provider: ProviderName, event: Extract<NormalizedEvent, { kind: 'paid' }>): Promise<{ license: LicenseRow; change: PaidChange }> {
  const now = nowIso();
  const email = event.email.trim().toLowerCase();
  const plan = planById(env, event.plan);
  if (!plan) throw new Error(`unknown plan ${event.plan}`);
  const products = JSON.stringify(plan.products);
  const inserted = await env.DB.prepare(
    `INSERT INTO licenses (lid, plan, products, seats, display_name, email, provider, customer_ref, subscription_ref, paid_through, status, created_at, updated_at)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'active', ?, ?)
     ON CONFLICT (provider, subscription_ref) DO NOTHING`,
  )
    .bind(ulid(), plan.id, products, plan.seats, event.displayName, email, provider, event.customerRef, event.subscriptionRef, event.paidThrough, now, now)
    .run();
  let change: PaidChange = inserted.meta.changes === 1 ? 'created' : 'unchanged';
  if (change === 'unchanged') {
    const renewed = await env.DB.prepare(
      `UPDATE licenses SET paid_through = ?, plan = ?, products = ?, seats = ?, email = ?, status = 'active', updated_at = ?
       WHERE provider = ? AND subscription_ref = ? AND paid_through < ?`,
    )
      .bind(event.paidThrough, plan.id, products, plan.seats, email, now, provider, event.subscriptionRef, event.paidThrough)
      .run();
    if (renewed.meta.changes === 1) change = 'renewed';
    else {
      // A plan change in the middle of a year (Stripe moves the subscription to another price)
      // leaves paid_through where it is. The row follows the plan so the next refresh carries
      // the new plan and apps; no email, since nothing was paid for.
      await env.DB.prepare(
        `UPDATE licenses SET plan = ?, products = ?, seats = ?, updated_at = ?
         WHERE provider = ? AND subscription_ref = ? AND (plan != ? OR products != ? OR seats != ?)`,
      )
        .bind(plan.id, products, plan.seats, now, provider, event.subscriptionRef, plan.id, products, plan.seats)
        .run();
    }
  }
  const license = await env.DB.prepare('SELECT * FROM licenses WHERE provider = ? AND subscription_ref = ?')
    .bind(provider, event.subscriptionRef)
    .first<LicenseRow>();
  if (!license) throw new Error('license vanished after upsert');
  return { license, change };
}

export async function applyEnded(env: AppEnv, provider: ProviderName, subscriptionRef: string): Promise<void> {
  await env.DB.prepare(`UPDATE licenses SET status = 'ended', updated_at = ? WHERE provider = ? AND subscription_ref = ?`)
    .bind(nowIso(), provider, subscriptionRef)
    .run();
}

export async function eventSeen(env: AppEnv, provider: ProviderName, eventId: string): Promise<boolean> {
  const row = await env.DB.prepare('SELECT 1 AS seen FROM events WHERE provider = ? AND event_id = ?').bind(provider, eventId).first();
  return row !== null;
}

export async function recordEvent(env: AppEnv, provider: ProviderName, eventId: string): Promise<void> {
  await env.DB.prepare('INSERT OR IGNORE INTO events (provider, event_id, received_at) VALUES (?, ?, ?)').bind(provider, eventId, nowIso()).run();
}

export async function licenseById(env: AppEnv, lid: string): Promise<LicenseRow | null> {
  return env.DB.prepare('SELECT * FROM licenses WHERE lid = ?').bind(lid).first<LicenseRow>();
}

export async function licensesByEmail(env: AppEnv, email: string): Promise<LicenseRow[]> {
  const { results } = await env.DB.prepare('SELECT * FROM licenses WHERE email = ? ORDER BY paid_through DESC')
    .bind(email.trim().toLowerCase())
    .all<LicenseRow>();
  return results;
}

let signers: Promise<Signer[]> | undefined;
let signersSource: string | undefined;

/**
 * The signing keys, newest first, imported once per isolate. LICENSE_SIGNING_KEY is one JWK or an
 * array of them. Before any is used, each kid must be in LICENSE_PUBLIC_KEYS with the same public
 * key: a key the apps can't verify would issue licenses that every app reads as "can't be read".
 * A mismatch is logged and every path that issues a token fails (500) until the config is fixed.
 */
export function signingKeys(env: AppEnv): Promise<Signer[]> {
  const source = `${env.LICENSE_SIGNING_KEY}\n${env.LICENSE_PUBLIC_KEYS}`;
  if (!signers || signersSource !== source) {
    signersSource = source;
    signers = importSigningKeys(env.LICENSE_SIGNING_KEY).then((imported) => {
      const keys = publicKeys(env);
      for (const key of imported) {
        const published = Object.hasOwn(keys, key.kid) ? keys[key.kid] : undefined;
        if (published !== key.publicKey) {
          const message = `LICENSE_SIGNING_KEY "${key.kid}" does not match LICENSE_PUBLIC_KEYS (${published === undefined ? 'kid missing' : 'different public key'}); refusing to sign`;
          console.error(message);
          throw new Error(message);
        }
      }
      return imported;
    });
  }
  return signers;
}

/** The current key: the first one, used for everything issued to people. */
export async function currentSigner(env: AppEnv): Promise<Signer> {
  return (await signingKeys(env))[0]!;
}

export function publicKeys(env: AppEnv): PublicKeys {
  return JSON.parse(env.LICENSE_PUBLIC_KEYS) as PublicKeys;
}

export async function issueToken(env: AppEnv, license: LicenseRow, signer?: Signer): Promise<string> {
  return signToken(
    { lid: license.lid, plan: license.plan, products: productsOf(license), seats: license.seats, to: license.display_name, email: license.email, iat: Math.floor(Date.now() / 1000), pt: license.paid_through },
    signer ?? (await currentSigner(env)),
  );
}
