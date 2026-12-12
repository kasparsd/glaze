// End-to-end through the Worker's fetch handler: real D1 (local), a fake Stripe API and a fake
// email binding.
import { createExecutionContext, env as testEnv, waitOnExecutionContext } from 'cloudflare:test';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppEnv } from '../src/env.ts';
import worker from '../src/index.ts';
import { importSigningKey, signToken, verifyToken } from '../src/token.ts';

interface FakeSub { id: string; price: string; periodEnd: number; customer: { id: string; email: string; name: string | null } }

let subs: Map<string, FakeSub>;
let sessions: Map<string, object>;
let stripeCalls: { method: string; path: string; body: URLSearchParams }[];
let mails: { to: string; subject: string; text: string; html: string }[];
let limits: Record<'LIMIT_MAIL' | 'LIMIT_BUY' | 'LIMIT_REFRESH', number>;
let limitCalls: { limiter: string; key: string }[];
let env: AppEnv;

const YEAR = 365 * 86_400;
const T2027 = Date.UTC(2027, 11, 12) / 1000; // 2027-12-12

function fakeStripe(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  const url = new URL(String(input));
  const path = url.pathname.replace(/^\/v1\//, '');
  const body = new URLSearchParams(typeof init?.body === 'string' ? init.body : init?.body ? String(init.body) : url.search);
  stripeCalls.push({ method: init?.method ?? 'GET', path, body });
  const ok = (o: object) => Promise.resolve(Response.json(o));
  if (path === 'checkout/sessions' && init?.method === 'POST') return ok({ url: 'https://checkout.stripe.com/c/pay/cs_test_new' });
  if (path === 'billing_portal/sessions') return ok({ url: `https://billing.stripe.com/p/session/${body.get('customer')}` });
  const sub = /^subscriptions\/(.+)$/.exec(path);
  if (sub) {
    const s = subs.get(decodeURIComponent(sub[1] ?? ''));
    if (!s) return Promise.resolve(Response.json({ error: { message: 'No such subscription' } }, { status: 404 }));
    return ok({ id: s.id, customer: s.customer, items: { data: [{ price: { id: s.price }, current_period_end: s.periodEnd }] } });
  }
  const session = /^checkout\/sessions\/(.+)$/.exec(path);
  if (session) return ok(sessions.get(session[1] ?? '') ?? {});
  return Promise.resolve(Response.json({ error: { message: `unexpected ${path}` } }, { status: 400 }));
}

async function call(path: string, init?: RequestInit): Promise<Response> {
  const ctx = createExecutionContext();
  const response = await worker.fetch(new Request(`https://licenses.test${path}`, { redirect: 'manual', ...init }), env, ctx);
  await waitOnExecutionContext(ctx);
  return response;
}

async function webhook(event: object, secret = env.STRIPE_WEBHOOK_SECRET): Promise<Response> {
  const body = JSON.stringify(event);
  const t = Math.floor(Date.now() / 1000);
  const key = await crypto.subtle.importKey('raw', new TextEncoder().encode(secret), { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  const mac = new Uint8Array(await crypto.subtle.sign('HMAC', key, new TextEncoder().encode(`${t}.${body}`)));
  const v1 = Array.from(mac, (b) => b.toString(16).padStart(2, '0')).join('');
  return call('/webhooks/stripe', { method: 'POST', body, headers: { 'stripe-signature': `t=${t},v1=${v1}` } });
}

const invoicePaid = (eventId: string, subscription: string) => ({
  id: eventId,
  type: 'invoice.paid',
  data: { object: { id: `in_${eventId}`, parent: { subscription_details: { subscription } } } },
});

function addSub(id: string, opts: Partial<FakeSub> = {}): FakeSub {
  const s: FakeSub = { id, price: 'price_family', periodEnd: T2027, customer: { id: `cus_${id}`, email: `${id}@Example.com`, name: 'The Bērziņš family' }, ...opts };
  subs.set(id, s);
  return s;
}

function tokenFrom(text: string): string {
  const match = /PSS1[1-9A-HJ-NP-Za-km-z]+/.exec(text);
  if (!match) throw new Error(`no token in: ${text}`);
  return match[0];
}

const keys = () => JSON.parse(env.LICENSE_PUBLIC_KEYS);

beforeEach(() => {
  subs = new Map();
  sessions = new Map();
  stripeCalls = [];
  mails = [];
  limitCalls = [];
  // Allowances left per limiter, a fake of the Workers Rate Limiting bindings.
  limits = { LIMIT_MAIL: 1000, LIMIT_BUY: 1000, LIMIT_REFRESH: 1000 };
  const limiter = (name: keyof typeof limits) =>
    ({ limit: async ({ key }: { key: string }) => (limitCalls.push({ limiter: name, key }), { success: limits[name]-- > 0 }) }) as unknown as RateLimit;
  env = {
    ...(testEnv as unknown as AppEnv),
    EMAIL: { send: async (m: { to: string; subject: string; text: string; html: string }) => (mails.push(m), { messageId: 'm' }) } as unknown as SendEmail,
    LIMIT_MAIL: limiter('LIMIT_MAIL'),
    LIMIT_BUY: limiter('LIMIT_BUY'),
    LIMIT_REFRESH: limiter('LIMIT_REFRESH'),
  };
  vi.stubGlobal('fetch', vi.fn(fakeStripe));
});
afterEach(() => vi.unstubAllGlobals());

describe('buying', () => {
  it('sends the buyer to a Managed Payments checkout for the plan', async () => {
    const response = await call('/buy/family');
    expect(response.status).toBe(303);
    expect(response.headers.get('location')).toBe('https://checkout.stripe.com/c/pay/cs_test_new');
    const { body } = stripeCalls[0]!;
    expect(body.get('mode')).toBe('subscription');
    expect(body.get('line_items[0][price]')).toBe('price_family');
    expect(body.get('managed_payments[enabled]')).toBe('true');
    expect(body.get('automatic_tax[enabled]')).toBeNull();
    expect(body.get('success_url')).toBe('https://licenses.test/thanks?session_id={CHECKOUT_SESSION_ID}');
  });

  it('uses automatic tax instead when Managed Payments is off', async () => {
    env = { ...env, STRIPE_MANAGED_PAYMENTS: 'false' };
    await call('/buy/personal');
    expect(stripeCalls[0]!.body.get('managed_payments[enabled]')).toBeNull();
    expect(stripeCalls[0]!.body.get('automatic_tax[enabled]')).toBe('true');
  });

  it('refuses an unknown plan', async () => {
    expect((await call('/buy/pro')).status).toBe(404);
    expect((await call('/buy/constructor')).status).toBe(404);
    expect(stripeCalls).toHaveLength(0);
  });

  it('refuses to sell from a broken catalog', async () => {
    env = { ...env, PLANS: { personal: { name: 'Personal', seats: 1, products: ['nonexistent-app'], stripe_price: 'price_personal' } } };
    expect((await call('/buy/personal')).status).toBe(500);
    expect(stripeCalls).toHaveLength(0);
  });

  it('sells a plan for every Psss app', async () => {
    await call('/buy/everything');
    expect(stripeCalls[0]!.body.get('line_items[0][price]')).toBe('price_everything');
    expect(stripeCalls[0]!.body.get('metadata[psss_plan]')).toBe('everything');
  });
});

describe('webhooks', () => {
  it('issues a license once per payment and once more per renewal', async () => {
    addSub('sub_a');
    expect((await webhook(invoicePaid('evt_1', 'sub_a'))).status).toBe(200);
    expect(mails).toHaveLength(1);
    expect(mails[0]!.to).toBe('sub_a@example.com');
    expect(mails[0]!.subject).toBe('Your Glaze supporter license');
    expect(mails[0]!.text).toContain('Thank you for supporting Glaze.');
    expect(mails[0]!.text).toContain('Family supporter license for Glaze');
    expect(mails[0]!.text).toContain('Glaze works fully without a license; yours pays for its development.');
    expect(mails[0]!.text).toContain('Glaze › Settings › License');
    const first = await verifyToken(tokenFrom(mails[0]!.text), keys());
    expect(first.ok && first.payload).toMatchObject({ plan: 'family', products: ['backups'], seats: 6, to: 'The Bērziņš family', pt: '2027-12-12' });
    expect(mails[0]!.text).not.toContain('sub_a@example.com');
    // The primary link is the https license page; no custom-scheme link that mail clients strip.
    expect(mails[0]!.text).toContain(`https://licenses.test/license?apps=backups#${tokenFrom(mails[0]!.text)}`);
    expect(mails[0]!.html).toContain(`href="https://licenses.test/license?apps=backups#${tokenFrom(mails[0]!.text)}"`);
    expect(mails[0]!.html).toContain('>Add to Glaze</a>');
    expect(mails[0]!.text + mails[0]!.html).not.toContain('glaze://');

    await webhook(invoicePaid('evt_1', 'sub_a')); // redelivery
    await webhook({ id: 'evt_2', type: 'checkout.session.completed', data: { object: { id: 'cs_1', mode: 'subscription', payment_status: 'paid', subscription: 'sub_a' } } });
    expect(mails).toHaveLength(1);

    subs.get('sub_a')!.periodEnd = T2027 + YEAR;
    await webhook(invoicePaid('evt_3', 'sub_a'));
    expect(mails).toHaveLength(2);
    expect(mails[1]!.subject).toBe('Your Glaze supporter license, renewed');
    const renewed = await verifyToken(tokenFrom(mails[1]!.text), keys());
    expect(renewed.ok && renewed.payload.pt).toBe('2028-12-11');
    expect(renewed.ok && first.ok && renewed.payload.lid).toBe(first.ok && first.payload.lid);
  });

  it('refuses a bad signature and changes nothing', async () => {
    addSub('sub_bad');
    expect((await webhook(invoicePaid('evt_bad', 'sub_bad'), 'whsec_wrong')).status).toBe(400);
    expect(mails).toHaveLength(0);
    expect(await env.DB.prepare('SELECT COUNT(*) AS n FROM licenses WHERE subscription_ref = ?').bind('sub_bad').first('n')).toBe(0);
  });

  it('gives an all-apps license a button for every app', async () => {
    addSub('sub_all', { price: 'price_everything' });
    sessions.set('cs_test_all', { id: 'cs_test_all', mode: 'subscription', status: 'complete', payment_status: 'paid', subscription: 'sub_all' });
    const html = await (await call('/thanks?session_id=cs_test_all')).text();
    expect(html).toContain('Thank you for supporting every app from Psss');
    expect(html).toContain('Everything supporter license for every app from Psss');
    expect(html).toContain('glaze://license?token=PSS1');
    expect(html).toContain('psss-passwords://license?token=PSS1');
    expect(html).toContain('the app’s Settings › License');
    const result = await verifyToken(tokenFrom(html), keys());
    expect(result.ok && result.payload.products).toEqual(['*']);
    expect(mails[0]!.text).toContain('Add it to your apps:');
    expect(mails[0]!.text).toContain(`https://licenses.test/license?apps=*#PSS1`);
    expect(mails[0]!.html).not.toContain('psss-passwords://');
    expect(mails[0]!.subject).toBe('Your supporter license');
    expect(mails[0]!.text).toContain('Every app from Psss works fully without a license; yours pays for their development.');
  });

  it('ignores subscriptions for other products', async () => {
    addSub('sub_other', { price: 'price_something_else' });
    expect((await webhook(invoicePaid('evt_other', 'sub_other'))).status).toBe(200);
    expect(mails).toHaveLength(0);
  });

  it('asks Stripe to retry when its API fails', async () => {
    expect((await webhook(invoicePaid('evt_missing', 'sub_missing'))).status).toBe(500);
    addSub('sub_missing');
    expect((await webhook(invoicePaid('evt_missing', 'sub_missing'))).status).toBe(200);
    expect(mails).toHaveLength(1);
  });

  it('marks a cancelled subscription as ended', async () => {
    addSub('sub_end');
    await webhook(invoicePaid('evt_e1', 'sub_end'));
    await webhook({ id: 'evt_e2', type: 'customer.subscription.deleted', data: { object: { id: 'sub_end' } } });
    expect(await env.DB.prepare('SELECT status FROM licenses WHERE subscription_ref = ?').bind('sub_end').first('status')).toBe('ended');
  });
});

describe('/thanks', () => {
  it('shows the license right away and emails it once, whichever of page and webhook comes first', async () => {
    addSub('sub_t', { price: 'price_personal' });
    sessions.set('cs_test_t', { id: 'cs_test_t', mode: 'subscription', status: 'complete', payment_status: 'paid', subscription: 'sub_t' });
    const page = await call('/thanks?session_id=cs_test_t');
    expect(page.status).toBe(200);
    const html = await page.text();
    const result = await verifyToken(tokenFrom(html), keys());
    expect(result.ok && result.payload.plan).toBe('personal');
    expect(html).toContain('glaze://license?token=PSS1');
    expect(page.headers.get('content-security-policy')).toContain("script-src 'nonce-");
    await webhook(invoicePaid('evt_t', 'sub_t'));
    await call('/thanks?session_id=cs_test_t');
    expect(mails).toHaveLength(1);
  });

  it('waits while the payment is still processing', async () => {
    sessions.set('cs_test_p', { id: 'cs_test_p', mode: 'subscription', status: 'complete', payment_status: 'unpaid', subscription: 'sub_p' });
    const html = await (await call('/thanks?session_id=cs_test_p')).text();
    expect(html).toContain('http-equiv="refresh"');
    expect(html).not.toMatch(/PSS1[1-9A-Za-z]/);
  });

  it('does not ask Stripe about ids that are not session ids', async () => {
    await call('/thanks?session_id=../customers/cus_1');
    expect(stripeCalls).toHaveLength(0);
  });
});

describe('plan changes', () => {
  it('follows a plan change in the middle of a year without a new email, and refresh hands out the new plan', async () => {
    addSub('sub_pc', { price: 'price_personal' });
    await webhook(invoicePaid('evt_pc1', 'sub_pc'));
    const old = tokenFrom(mails[0]!.text);
    subs.get('sub_pc')!.price = 'price_family'; // same period end: only the plan moved
    await webhook(invoicePaid('evt_pc2', 'sub_pc'));
    const row = await env.DB.prepare('SELECT plan, seats, paid_through FROM licenses WHERE subscription_ref = ?').bind('sub_pc').first();
    expect(row).toEqual({ plan: 'family', seats: 6, paid_through: '2027-12-12' });
    expect(mails).toHaveLength(1);
    const response = await call('/v1/refresh', { method: 'POST', body: JSON.stringify({ token: old }) });
    expect(response.status).toBe(200);
    const result = await verifyToken(((await response.json()) as { token: string }).token, keys());
    expect(result.ok && result.payload).toMatchObject({ plan: 'family', seats: 6, pt: '2027-12-12' });
  });
});

/** A fresh Ed25519 signing key: its private JWK, and the public half for LICENSE_PUBLIC_KEYS. */
async function newKey(kid: string): Promise<{ jwk: object; publicKey: string }> {
  const pair = (await crypto.subtle.generateKey({ name: 'Ed25519' }, true, ['sign', 'verify'])) as CryptoKeyPair;
  const jwk = (await crypto.subtle.exportKey('jwk', pair.privateKey)) as JsonWebKey;
  return { jwk: { kty: jwk.kty, crv: jwk.crv, d: jwk.d, x: jwk.x, kid }, publicKey: jwk.x ?? '' };
}

describe('key rotation', () => {
  const refresh = (body: object) => call('/v1/refresh', { method: 'POST', body: JSON.stringify(body), headers: { 'content-type': 'application/json' } });
  const kidOf = async (response: Response) => {
    const result = await verifyToken(((await response.json()) as { token: string }).token, keys());
    return result.ok ? result.payload.kid : undefined;
  };

  /** Keys "test" (the old one), "k2" and "k3", newest first in the secret, all published. */
  async function rotate(): Promise<string> {
    const k2 = await newKey('k2');
    const k3 = await newKey('k3');
    env = {
      ...env,
      LICENSE_SIGNING_KEY: JSON.stringify([k3.jwk, k2.jwk, JSON.parse(testEnv.LICENSE_SIGNING_KEY)]),
      LICENSE_PUBLIC_KEYS: JSON.stringify({ ...JSON.parse(testEnv.LICENSE_PUBLIC_KEYS), k2: k2.publicKey, k3: k3.publicKey }),
    };
    // A token signed by the old key, as an app that has not refreshed since holds it.
    addSub('sub_rot');
    const license = await signedByOldKey('sub_rot');
    return license;
  }

  async function signedByOldKey(sub: string): Promise<string> {
    const old = await importSigningKey(testEnv.LICENSE_SIGNING_KEY);
    await webhook(invoicePaid(`evt_${sub}`, sub));
    const row = (await env.DB.prepare('SELECT * FROM licenses WHERE subscription_ref = ?').bind(sub).first()) as { lid: string; plan: string; seats: number; display_name: string; email: string; paid_through: string; products: string };
    return signToken({ lid: row.lid, plan: row.plan, products: JSON.parse(row.products) as string[], seats: row.seats, to: row.display_name, email: row.email, iat: 1, pt: row.paid_through }, old);
  }

  it('still works with a single JWK as the secret', async () => {
    addSub('sub_single');
    const old = await signedByOldKey('sub_single');
    expect((await refresh({ token: old })).status).toBe(204);
    expect((await refresh({ token: old, kids: ['test'] })).status).toBe(204);
  });

  it('signs what people get with the first key of an array secret', async () => {
    const old = await rotate();
    expect(await verifyToken(old, keys())).toMatchObject({ ok: true });
    const mail = mails.at(-1)!;
    expect((await verifyToken(tokenFrom(mail.text), keys()))).toMatchObject({ ok: true, payload: { kid: 'k3' } });
    // Without kids, refresh uses the current key too.
    const response = await refresh({ token: old });
    expect(response.status).toBe(200);
    expect(await kidOf(response)).toBe('k3');
  });

  it('refresh with kids signs with the newest key the app knows', async () => {
    const old = await rotate();
    const both = await refresh({ token: old, kids: ['test', 'k2'] });
    expect(both.status).toBe(200);
    expect(await kidOf(both)).toBe('k2');
    expect(await kidOf(await refresh({ token: old, kids: ['k3', 'k2', 'test'] }))).toBe('k3');
  });

  it('answers 204 when the app knows none of the configured keys', async () => {
    const old = await rotate();
    expect((await refresh({ token: old, kids: ['other'] })).status).toBe(204);
    expect((await refresh({ token: old, kids: [] })).status).toBe(204);
  });

  it('answers 204 when the token already has the chosen key and is otherwise current', async () => {
    const old = await rotate();
    const response = await refresh({ token: old, kids: ['test'] });
    expect(response.status).toBe(204);
    // Still newer by another measure: a renewal is delivered, signed with the chosen key.
    subs.get('sub_rot')!.periodEnd = T2027 + YEAR;
    await webhook(invoicePaid('evt_rot2', 'sub_rot'));
    const renewed = await refresh({ token: old, kids: ['test'] });
    expect(renewed.status).toBe(200);
    expect(await kidOf(renewed)).toBe('test');
  });

  it('refuses malformed kids', async () => {
    const old = await rotate();
    for (const kids of ['test', [1], ['Test'], ['a b'], [''], Array.from({ length: 17 }, (_, i) => `x${i}`), null, {}]) {
      const response = await refresh({ token: old, kids });
      expect(response.status, JSON.stringify(kids)).toBe(400);
      expect(await response.json()).toEqual({ error: 'malformed' });
    }
    expect((await refresh({ token: old, kids: Array.from({ length: 16 }, (_, i) => `x${i}`) })).status).toBe(204);
  });

  it('fails token-issuing paths when any key of the array is not published', async () => {
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});
    const k2 = await newKey('k2');
    env = { ...env, LICENSE_SIGNING_KEY: JSON.stringify([JSON.parse(testEnv.LICENSE_SIGNING_KEY), k2.jwk]) };
    addSub('sub_bad');
    expect((await webhook(invoicePaid('evt_bad', 'sub_bad'))).status).toBe(500);
    expect(error.mock.calls.flat().join(' ')).toContain('"k2" does not match');
    error.mockRestore();
  });
});

describe('signing key', () => {
  it('refuses to issue tokens when its kid is not in LICENSE_PUBLIC_KEYS, or the public half differs', async () => {
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});
    addSub('sub_k', { price: 'price_personal' });
    sessions.set('cs_test_k', { id: 'cs_test_k', mode: 'subscription', status: 'complete', payment_status: 'paid', subscription: 'sub_k' });
    env = { ...env, LICENSE_PUBLIC_KEYS: '{}' };
    expect((await call('/thanks?session_id=cs_test_k')).status).toBe(500);
    addSub('sub_k2');
    expect((await webhook(invoicePaid('evt_k', 'sub_k2'))).status).toBe(500);
    expect(error.mock.calls.flat().join(' ')).toContain('kid missing');
    env = { ...env, LICENSE_PUBLIC_KEYS: '{"test":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}' };
    expect((await call('/thanks?session_id=cs_test_k')).status).toBe(500);
    expect(error.mock.calls.flat().join(' ')).toContain('different public key');
    error.mockRestore();
    env = { ...env, LICENSE_PUBLIC_KEYS: testEnv.LICENSE_PUBLIC_KEYS };
    expect((await call('/thanks?session_id=cs_test_k')).status).toBe(200);
  });
});

describe('/v1/refresh', () => {
  it('returns a newer token after a renewal and nothing when current', async () => {
    addSub('sub_r');
    await webhook(invoicePaid('evt_r1', 'sub_r'));
    const old = tokenFrom(mails[0]!.text);
    const refresh = (token: string) => call('/v1/refresh', { method: 'POST', body: JSON.stringify({ token }), headers: { 'content-type': 'application/json' } });

    expect((await refresh(old)).status).toBe(204);
    subs.get('sub_r')!.periodEnd = T2027 + YEAR;
    await webhook(invoicePaid('evt_r2', 'sub_r'));
    const response = await refresh(old);
    expect(response.status).toBe(200);
    const { token } = (await response.json()) as { token: string };
    const result = await verifyToken(token, keys());
    expect(result.ok && result.payload.pt).toBe('2028-12-11');
  });

  it('puts the buyer email in every token, and reissues an older token that lacks it', async () => {
    addSub('sub_e');
    await webhook(invoicePaid('evt_em1', 'sub_e'));
    const current = tokenFrom(mails[0]!.text);
    const issued = await verifyToken(current, keys());
    const row = (await env.DB.prepare('SELECT email, lid FROM licenses WHERE subscription_ref = ?').bind('sub_e').first()) as { email: string; lid: string };
    expect(issued.ok && issued.payload.email).toBe(row.email);
    expect(row.email).toContain('@');
    const refresh = (token: string) => call('/v1/refresh', { method: 'POST', body: JSON.stringify({ token }), headers: { 'content-type': 'application/json' } });
    expect((await refresh(current)).status).toBe(204);
    // A token signed before email existed: same license, no email field.
    const signer = await importSigningKey(env.LICENSE_SIGNING_KEY);
    const license = (await env.DB.prepare('SELECT * FROM licenses WHERE lid = ?').bind(row.lid).first()) as { plan: string; seats: number; display_name: string; paid_through: string; products: string };
    const older = await signToken({ lid: row.lid, plan: license.plan, products: JSON.parse(license.products) as string[], seats: license.seats, to: license.display_name, iat: 1, pt: license.paid_through }, signer);
    const response = await refresh(older);
    expect(response.status).toBe(200);
    const result = await verifyToken(((await response.json()) as { token: string }).token, keys());
    expect(result.ok && result.payload.email).toBe(row.email);
  });

  it('explains what is wrong with a token', async () => {
    const response = await call('/v1/refresh', { method: 'POST', body: JSON.stringify({ token: 'PSS1nope' }) });
    expect(response.status).toBe(400);
    expect(await response.json()).toEqual({ error: 'malformed' });
    expect((await call('/v1/refresh', { method: 'POST', body: 'not json' })).status).toBe(400);
  });
});

describe('/recover', () => {
  const recover = (email: string) => call('/recover', { method: 'POST', body: new URLSearchParams({ email }) });

  it('emails the licenses, answers the same for unknown addresses, and limits requests', async () => {
    addSub('sub_rc');
    await webhook(invoicePaid('evt_rc', 'sub_rc'));
    mails = [];
    const known = await (await recover('SUB_RC@example.com ')).text();
    const unknown = await (await recover('nobody@example.com')).text();
    expect(known.replace('sub_rc@example.com', 'X')).toBe(unknown.replace('nobody@example.com', 'X'));
    expect(mails).toHaveLength(1);
    expect(mails[0]!.to).toBe('sub_rc@example.com');
    expect((await verifyToken(tokenFrom(mails[0]!.text), keys())).ok).toBe(true);
    await recover('sub_rc@example.com');
    await recover('sub_rc@example.com');
    await recover('sub_rc@example.com');
    expect(mails).toHaveLength(3);
    expect(await env.DB.prepare('SELECT COUNT(*) AS n FROM mail_log WHERE email = ?').bind('sub_rc@example.com').first('n')).toBe(3);
  });

  it('writes no mail_log row for an address without a license', async () => {
    await recover('nobody@example.com');
    await call('/manage', { method: 'POST', body: new URLSearchParams({ email: 'nobody@example.com' }) });
    expect(await env.DB.prepare('SELECT COUNT(*) AS n FROM mail_log WHERE email = ?').bind('nobody@example.com').first('n')).toBe(0);
  });
});

describe('content security policy', () => {
  it('lets only the manage page submit a form on to Stripe, whose redirect form-action also governs', async () => {
    const manage = await call('/manage/open?t=abc');
    expect(manage.headers.get('content-security-policy')).toContain("form-action 'self' https://billing.stripe.com;");
    for (const path of ['/license', '/recover', '/manage', '/thanks?session_id=cs_test_none']) {
      const csp = (await call(path)).headers.get('content-security-policy');
      expect(csp, path).toContain("form-action 'self';");
      expect(csp, path).not.toContain('stripe.com');
    }
  });
});

describe('rate limits', () => {
  const post = (path: string, body: object) => call(path, { method: 'POST', body: new URLSearchParams(body as Record<string, string>), headers: { 'cf-connecting-ip': '203.0.113.7' } });

  it('limits /recover and /manage per IP, with the same answer for any address', async () => {
    limits.LIMIT_MAIL = 1;
    expect((await post('/recover', { email: 'a@example.com' })).status).toBe(200);
    const limited = await post('/recover', { email: 'a@example.com' });
    expect(limited.status).toBe(429);
    expect(limited.headers.get('retry-after')).toBe('60');
    expect(await limited.text()).toContain('Too many requests');
    expect((await post('/manage', { email: 'a@example.com' })).status).toBe(429);
    expect(limitCalls.every((c) => c.limiter === 'LIMIT_MAIL' && c.key === '203.0.113.7')).toBe(true);
    // Showing the form costs nothing and is not counted.
    expect((await call('/recover')).status).toBe(200);
    expect(limitCalls).toHaveLength(3);
  });

  it('limits /buy before any Stripe session is created', async () => {
    limits.LIMIT_BUY = 1;
    expect((await call('/buy/family')).status).toBe(303);
    expect((await call('/buy/family')).status).toBe(429);
    expect(stripeCalls).toHaveLength(1);
  });

  it('limits /v1/refresh with a JSON answer', async () => {
    limits.LIMIT_REFRESH = 0;
    const response = await call('/v1/refresh', { method: 'POST', body: JSON.stringify({ token: 'PSS1nope' }) });
    expect(response.status).toBe(429);
    expect(response.headers.get('content-type')).toBe('application/json');
    expect(await response.json()).toEqual({ error: 'rate_limited' });
  });

  it('keeps serving when the limiter itself fails', async () => {
    env = { ...env, LIMIT_BUY: { limit: async () => { throw new Error('down'); } } as unknown as RateLimit };
    expect((await call('/buy/family')).status).toBe(303);
  });
});

describe('/manage', () => {
  it('emails a one-time link to the customer portal', async () => {
    addSub('sub_m');
    await webhook(invoicePaid('evt_m', 'sub_m'));
    await call('/manage', { method: 'POST', body: new URLSearchParams({ email: 'sub_m@example.com' }) });
    const link = /https:\/\/licenses\.test\/manage\/open\?t=([A-Za-z0-9_-]+)/.exec(mails.at(-1)!.text);
    expect(link).not.toBeNull();
    const t = link![1]!;

    const page = await call(`/manage/open?t=${t}`); // what a mail scanner does
    expect(await page.text()).toContain('Continue to Billing');
    const open = () => call('/manage/open', { method: 'POST', body: new URLSearchParams({ t }) });
    const first = await open();
    expect(first.status).toBe(303);
    expect(first.headers.get('location')).toBe('https://billing.stripe.com/p/session/cus_sub_m');
    expect((await open()).status).toBe(410);
  });

  it('emails one link per billing account when an address has several', async () => {
    // Two checkouts with the same address: two Stripe customers, two subscriptions.
    addSub('sub_sh1', { customer: { id: 'cus_sh1', email: 'shared@example.com', name: 'Jane' } });
    addSub('sub_sh2', { price: 'price_personal', customer: { id: 'cus_sh2', email: 'Shared@example.com', name: 'Someone' } });
    expect((await webhook(invoicePaid('evt_sh1', 'sub_sh1'))).status).toBe(200);
    expect((await webhook(invoicePaid('evt_sh2', 'sub_sh2'))).status).toBe(200);
    await call('/manage', { method: 'POST', body: new URLSearchParams({ email: 'shared@example.com' }) });
    const mail = mails.at(-1)!;
    expect(mail.subject).toBe('Manage your supporter subscriptions');
    expect(mail.text).toContain('Family supporter license');
    expect(mail.text).toContain('Personal supporter license');
    const tokens = [...mail.text.matchAll(/\/manage\/open\?t=([A-Za-z0-9_-]+)/g)].map((m) => m[1]!);
    expect(tokens).toHaveLength(2);
    const portals = [];
    for (const t of tokens) {
      const r = await call('/manage/open', { method: 'POST', body: new URLSearchParams({ t }) });
      expect(r.status).toBe(303);
      portals.push(r.headers.get('location'));
    }
    expect(portals.sort()).toEqual(['https://billing.stripe.com/p/session/cus_sh1', 'https://billing.stripe.com/p/session/cus_sh2']);
  });

  it('sends nothing for an address without a subscription', async () => {
    await call('/manage', { method: 'POST', body: new URLSearchParams({ email: 'none@example.com' }) });
    expect(mails).toHaveLength(0);
  });
});

describe('pages', () => {
  it('reads the license page token from the fragment only', async () => {
    const html = await (await call('/license')).text();
    expect(html).toContain('location.hash');
    expect(html).not.toMatch(/PSS1[1-9A-Za-z]/);
  });

  it('shows buttons for the apps in ?apps= without reading the token', async () => {
    const page = async (query: string) => (await call(`/license${query}`)).text();
    const names = (html: string) => (html.match(/"name":"[^"]+"/g) ?? []).sort();
    expect(names(await page('?apps=backups'))).toEqual(['"name":"Glaze"']);
    expect(names(await page('?apps=*'))).toEqual(['"name":"Glaze"', '"name":"Psss Passwords"']);
    expect(names(await page('?apps=passwords,nonsense'))).toEqual(['"name":"Psss Passwords"']);
    expect(names(await page('?apps=nonsense'))).toEqual([]);
    expect(names(await page(''))).toEqual(['"name":"Glaze"', '"name":"Psss Passwords"']);
    const html = await page('?apps=backups');
    expect(html).not.toContain('BigInt');
    expect(html).not.toContain('123456789ABCDEFGH');
  });

  it('redirects home to the website', async () => {
    const response = await call('/');
    expect(response.headers.get('location')).toBe('https://psss.test/');
  });
});
