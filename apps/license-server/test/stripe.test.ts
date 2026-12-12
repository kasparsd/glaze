import { describe, expect, it } from 'vitest';
import { formEncode, verifyStripeSignature } from '../src/stripe.ts';

async function sign(body: string, secret: string, t: number): Promise<string> {
  const key = await crypto.subtle.importKey('raw', new TextEncoder().encode(secret), { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  const mac = new Uint8Array(await crypto.subtle.sign('HMAC', key, new TextEncoder().encode(`${t}.${body}`)));
  return Array.from(mac, (b) => b.toString(16).padStart(2, '0')).join('');
}

describe('formEncode', () => {
  it('encodes nested objects and arrays the way Stripe expects', () => {
    const body = formEncode({ mode: 'subscription', line_items: [{ price: 'p', quantity: 1 }], managed_payments: { enabled: true }, skip: undefined, expand: ['customer'] });
    expect([...body]).toEqual([
      ['mode', 'subscription'],
      ['line_items[0][price]', 'p'],
      ['line_items[0][quantity]', '1'],
      ['managed_payments[enabled]', 'true'],
      ['expand[0]', 'customer'],
    ]);
  });
});

describe('verifyStripeSignature', () => {
  const body = '{"id":"evt_1"}';
  const now = 1_800_000_000;

  it('accepts a valid signature, also among several', async () => {
    const v1 = await sign(body, 'whsec_a', now);
    expect(await verifyStripeSignature(body, `t=${now},v1=${v1}`, 'whsec_a', now)).toBe(true);
    expect(await verifyStripeSignature(body, `t=${now},v1=${'0'.repeat(64)},v1=${v1}`, 'whsec_a', now)).toBe(true);
  });

  it('refuses a wrong secret, a changed body, an old timestamp and a missing header', async () => {
    const v1 = await sign(body, 'whsec_a', now);
    expect(await verifyStripeSignature(body, `t=${now},v1=${v1}`, 'whsec_b', now)).toBe(false);
    expect(await verifyStripeSignature(`${body} `, `t=${now},v1=${v1}`, 'whsec_a', now)).toBe(false);
    expect(await verifyStripeSignature(body, `t=${now},v1=${v1}`, 'whsec_a', now + 301)).toBe(false);
    expect(await verifyStripeSignature(body, null, 'whsec_a', now)).toBe(false);
    expect(await verifyStripeSignature(body, `t=${now}`, 'whsec_a', now)).toBe(false);
  });
});
