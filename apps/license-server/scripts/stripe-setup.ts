// Creates the Stripe product and the yearly prices for every plan in wrangler.jsonc, once.
//   npm run stripe:setup            uses STRIPE_KEY from .dev.vars (sandbox)
//   STRIPE_KEY=rk_live_… npm run stripe:setup   for live mode, at launch
// Safe to run again: prices are found by their lookup key (psss-<plan>-yearly) and reused.
// Prints the price ids to put in PLANS (`stripe_price`) in wrangler.jsonc.
import { existsSync, readFileSync } from 'node:fs';

const API_VERSION = '2026-04-22.dahlia';
const PRODUCT = { name: 'Glaze supporter license', tax_code: 'txcd_10103000', lookup: 'psss-supporter' };
// USD cents a year. The names and plan ids match PLANS in wrangler.jsonc.
const PRICES: Record<string, { amount: number; nickname: string }> = {
  personal: { amount: 900, nickname: 'Personal, yearly' },
  family: { amount: 1800, nickname: 'Family, yearly' },
};

function stripeKey(): string {
  if (process.env.STRIPE_KEY) return process.env.STRIPE_KEY;
  const file = new URL('../.dev.vars', import.meta.url);
  if (existsSync(file)) {
    const m = /^STRIPE_KEY='([^']+)'$/m.exec(readFileSync(file, 'utf8'));
    if (m && !m[1]!.includes('replace_me')) return m[1]!;
  }
  throw new Error('No STRIPE_KEY: set it in .dev.vars or the environment.');
}

const key = stripeKey();
const mode = key.includes('_live_') ? 'LIVE' : 'sandbox';

async function stripe(method: 'GET' | 'POST', path: string, params: Record<string, string> = {}): Promise<any> {
  const body = new URLSearchParams(params).toString();
  const url = `https://api.stripe.com/v1/${path}${method === 'GET' && body ? `?${body}` : ''}`;
  const res = await fetch(url, {
    method,
    headers: { authorization: `Bearer ${key}`, 'stripe-version': API_VERSION, 'content-type': 'application/x-www-form-urlencoded' },
    body: method === 'POST' ? body : undefined,
  });
  const json = await res.json();
  if (!res.ok) throw new Error(`${method} ${path}: ${json?.error?.message ?? res.status}`);
  return json;
}

const lookups = Object.keys(PRICES).map((plan) => `psss-${plan}-yearly`);
const existing = await stripe('GET', 'prices', Object.fromEntries(lookups.map((l, i) => [`lookup_keys[${i}]`, l])));
const found = new Map<string, any>(existing.data.map((p: any) => [p.lookup_key, p]));

let productId: string | undefined = found.values().next().value?.product;
if (!productId) {
  const product = await stripe('POST', 'products', {
    name: PRODUCT.name,
    tax_code: PRODUCT.tax_code,
    'metadata[psss]': PRODUCT.lookup,
  });
  productId = product.id as string;
  console.log(`Created product ${productId} (${mode})`);
}

const ids: Record<string, string> = {};
for (const [plan, { amount, nickname }] of Object.entries(PRICES)) {
  const lookup = `psss-${plan}-yearly`;
  let price = found.get(lookup);
  if (!price) {
    price = await stripe('POST', 'prices', {
      product: productId!,
      currency: 'usd',
      unit_amount: String(amount),
      'recurring[interval]': 'year',
      lookup_key: lookup,
      nickname,
      tax_behavior: 'exclusive',
      'metadata[psss_plan]': plan,
    });
    console.log(`Created ${plan} price ${price.id}`);
  }
  ids[plan] = price.id;
}
console.log(`\n${mode} price ids for PLANS in wrangler.jsonc:\n${JSON.stringify(ids, null, 2)}`);
