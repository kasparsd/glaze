// Stripe adapter: Checkout in subscription mode, with Managed Payments (Stripe as merchant of
// record) unless STRIPE_MANAGED_PAYMENTS is "false". Plain fetch, no SDK: the Worker uses five
// endpoints and the webhook signature check.
//
// Managed Payments refuses automatic_tax, tax_id_collection, payment_method_types and a few
// other Checkout parameters, so none are sent in that mode
// (https://docs.stripe.com/payments/managed-payments/update-checkout).

import type { AppEnv } from './env.ts';
import { type PlanInfo, planForStripePrice } from './plans.ts';
import { type NormalizedEvent, type PaymentProvider, WebhookSignatureError } from './provider.ts';
import { cleanDisplayName, utcDay } from './token.ts';

type Params = Record<string, unknown>;

export class StripeApiError extends Error {
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

/** Stripe's form encoding: nested objects and arrays as a[b][0]=… */
export function formEncode(params: Params): URLSearchParams {
  const out = new URLSearchParams();
  const add = (key: string, value: unknown): void => {
    if (value === undefined || value === null) return;
    if (Array.isArray(value)) value.forEach((v, i) => add(`${key}[${i}]`, v));
    else if (typeof value === 'object') for (const [k, v] of Object.entries(value)) add(`${key}[${k}]`, v);
    else out.append(key, String(value));
  };
  for (const [k, v] of Object.entries(params)) add(k, v);
  return out;
}

export async function stripeRequest<T>(env: AppEnv, method: 'GET' | 'POST', path: string, params: Params = {}): Promise<T> {
  const body = formEncode(params);
  const url = `https://api.stripe.com/v1/${path}${method === 'GET' && [...body].length ? `?${body}` : ''}`;
  const response = await fetch(url, {
    method,
    headers: {
      authorization: `Bearer ${env.STRIPE_KEY}`,
      'stripe-version': env.STRIPE_API_VERSION,
      ...(method === 'POST' ? { 'content-type': 'application/x-www-form-urlencoded' } : {}),
    },
    body: method === 'POST' ? body : undefined,
  });
  const json = (await response.json()) as T & { error?: { message?: string } };
  if (!response.ok) throw new StripeApiError(response.status, json.error?.message ?? `Stripe ${method} ${path}: ${response.status}`);
  return json;
}

const encoder = new TextEncoder();

function constantTimeEqual(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

/** Stripe-Signature: t=<unix>,v1=<hex HMAC-SHA256 of "t.body">[,v1=…]. */
export async function verifyStripeSignature(body: string, header: string | null, secret: string, nowSeconds: number, toleranceSeconds = 300): Promise<boolean> {
  if (!header || !secret) return false;
  const fields = header.split(',').map((f) => f.split('=', 2) as [string, string | undefined]);
  const timestamp = Number(fields.find(([k]) => k === 't')?.[1]);
  const signatures = fields.filter(([k]) => k === 'v1').map(([, v]) => v ?? '');
  if (!Number.isInteger(timestamp) || signatures.length === 0) return false;
  if (Math.abs(nowSeconds - timestamp) > toleranceSeconds) return false;
  const key = await crypto.subtle.importKey('raw', encoder.encode(secret), { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  const mac = new Uint8Array(await crypto.subtle.sign('HMAC', key, encoder.encode(`${timestamp}.${body}`)));
  const expected = Array.from(mac, (b) => b.toString(16).padStart(2, '0')).join('');
  return signatures.some((s) => constantTimeEqual(s, expected));
}

// The few fields read from Stripe objects. API version pinned by STRIPE_API_VERSION; period
// ends moved from the subscription to its items in 2025-03-31.basil, so both are read.
interface StripeCustomer { id: string; email: string | null; name: string | null; deleted?: boolean }
interface StripeSubscription {
  id: string;
  customer: string | StripeCustomer;
  current_period_end?: number;
  items: { data: { price: { id: string }; current_period_end?: number }[] };
}
interface StripeCheckoutSession {
  id: string;
  mode: string;
  status: string | null;
  payment_status: string;
  subscription: string | StripeSubscription | null;
}
interface StripeInvoice {
  id: string;
  subscription?: string | null;
  parent?: { subscription_details?: { subscription?: string | null } | null } | null;
}
interface StripeEvent { id: string; type: string; data: { object: Record<string, unknown> } }

export function stripeProvider(env: AppEnv): PaymentProvider {
  const managed = env.STRIPE_MANAGED_PAYMENTS !== 'false';

  /** The paid event for a subscription, read fresh so the newest period end wins. */
  async function paidEvent(eventId: string, subscriptionId: string): Promise<Extract<NormalizedEvent, { kind: 'paid' }> | null> {
    const sub = await stripeRequest<StripeSubscription>(env, 'GET', `subscriptions/${encodeURIComponent(subscriptionId)}`, { expand: ['customer'] });
    const item = sub.items.data[0];
    const plan = item ? planForStripePrice(env, item.price.id) : null;
    if (!item || !plan) {
      console.warn(`stripe: subscription ${sub.id} is not for a plan in PLANS; ignored`);
      return null;
    }
    const periodEnd = item.current_period_end ?? sub.current_period_end;
    if (!periodEnd) throw new Error(`stripe: subscription ${sub.id} has no period end`);
    const customer = typeof sub.customer === 'string' ? await stripeRequest<StripeCustomer>(env, 'GET', `customers/${encodeURIComponent(sub.customer)}`) : sub.customer;
    if (!customer.email) throw new Error(`stripe: customer ${customer.id} has no email`);
    return {
      kind: 'paid',
      eventId,
      subscriptionRef: sub.id,
      customerRef: customer.id,
      email: customer.email,
      displayName: cleanDisplayName(customer.name ?? '') || 'Supporter',
      plan: plan.id,
      paidThrough: utcDay(periodEnd),
    };
  }

  const idOf = (value: string | { id: string } | null | undefined): string | null => (typeof value === 'string' ? value : value?.id ?? null);

  return {
    name: 'stripe',

    async checkoutUrl(plan: PlanInfo): Promise<string> {
      const session = await stripeRequest<{ url: string }>(env, 'POST', 'checkout/sessions', {
        mode: 'subscription',
        line_items: [{ price: plan.stripe_price, quantity: 1 }],
        success_url: `${env.PUBLIC_URL}/thanks?session_id={CHECKOUT_SESSION_ID}`,
        cancel_url: env.SITE_URL,
        metadata: { psss_plan: plan.id },
        subscription_data: { metadata: { psss_plan: plan.id } },
        ...(managed ? { managed_payments: { enabled: true } } : { automatic_tax: { enabled: true }, billing_address_collection: 'required' }),
      });
      return session.url;
    },

    async parseWebhook(request: Request): Promise<NormalizedEvent[]> {
      const body = await request.text();
      const ok = await verifyStripeSignature(body, request.headers.get('stripe-signature'), env.STRIPE_WEBHOOK_SECRET, Math.floor(Date.now() / 1000));
      if (!ok) throw new WebhookSignatureError('bad Stripe signature');
      const event = JSON.parse(body) as StripeEvent;
      const object = event.data.object;
      switch (event.type) {
        case 'checkout.session.completed':
        case 'checkout.session.async_payment_succeeded': {
          const session = object as unknown as StripeCheckoutSession;
          const subscription = idOf(session.subscription);
          if (session.mode !== 'subscription' || session.payment_status !== 'paid' || !subscription) return [];
          const paid = await paidEvent(event.id, subscription);
          return paid ? [paid] : [];
        }
        case 'invoice.paid': {
          const invoice = object as unknown as StripeInvoice;
          const subscription = invoice.parent?.subscription_details?.subscription ?? invoice.subscription;
          if (!subscription) return [];
          const paid = await paidEvent(event.id, subscription);
          return paid ? [paid] : [];
        }
        case 'customer.subscription.deleted':
          return [{ kind: 'ended', eventId: event.id, subscriptionRef: String(object.id) }];
        default:
          return [];
      }
    },

    async lookupCheckout(params: URLSearchParams) {
      const id = params.get('session_id');
      if (!id || !/^cs_[A-Za-z0-9_]+$/.test(id)) return null;
      const session = await stripeRequest<StripeCheckoutSession>(env, 'GET', `checkout/sessions/${id}`);
      const subscription = idOf(session.subscription);
      if (session.mode !== 'subscription' || session.status !== 'complete' || session.payment_status !== 'paid' || !subscription) return null;
      return paidEvent(`checkout:${session.id}`, subscription);
    },

    async portalUrl(customerRef: string): Promise<string> {
      const portal = await stripeRequest<{ url: string }>(env, 'POST', 'billing_portal/sessions', {
        customer: customerRef,
        return_url: env.SITE_URL,
      });
      return portal.url;
    },
  };
}
