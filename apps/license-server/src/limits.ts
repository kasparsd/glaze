// Per-IP rate limits (Workers Rate Limiting bindings, see wrangler.jsonc). They bound abuse of the
// routes that cost something: mail sends, Stripe checkout sessions, D1 lookups. Counts are per
// Cloudflare location and approximate; the per-address mail limit in email.ts still applies.
import type { AppEnv } from './env.ts';
import { htmlResponse } from './html.ts';

export type Limiter = 'LIMIT_MAIL' | 'LIMIT_BUY' | 'LIMIT_REFRESH';

/** True when this caller may go on. The key is the client address, so nothing else is stored. */
export async function allowed(env: AppEnv, limiter: Limiter, request: Request): Promise<boolean> {
  const ip = request.headers.get('cf-connecting-ip') ?? 'unknown';
  try {
    return (await env[limiter].limit({ key: ip })).success;
  } catch (error) {
    // A limiter that is down must not take licenses down with it.
    console.error('rate limit check failed', limiter, (error as Error).message);
    return true;
  }
}

export function tooManyPage(): Response {
  return htmlResponse({
    status: 429,
    title: 'Too many requests',
    headers: { 'retry-after': '60' },
    body: '<h1>Too many requests</h1><p>Please wait a minute and try again.</p>',
  });
}

export function tooManyJson(): Response {
  return new Response(JSON.stringify({ error: 'rate_limited' }), {
    status: 429,
    headers: { 'content-type': 'application/json', 'cache-control': 'no-store', 'retry-after': '60' },
  });
}
