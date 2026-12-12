// psss-licenses: supporter licenses for every Psss app. Plan: docs/approach/licensing.md.
//
//   GET  /buy/:plan        → Stripe Checkout (plans and apps: PLANS, PRODUCTS in wrangler.jsonc)
//   GET  /thanks           → the license right after paying
//   GET  /license?apps=…#<token> → a license from an email link (token stays in the fragment)
//   POST /webhooks/stripe  → payments and cancellations
//   POST /v1/refresh       → the newest token for a license (the apps call this)
//   GET|POST /recover      → email me my licenses
//   GET|POST /manage       → email me a link to the customer portal
//   GET|POST /manage/open  → use that link

import { allowRequestMail, licenseMail, licenseTitle, manageMail, pasteHint, recoverMail, sendMail } from './email.ts';
import type { AppEnv } from './env.ts';
import { appLink, escapeHtml, htmlResponse } from './html.ts';
import { allowed, tooManyJson, tooManyPage } from './limits.ts';
import { applyEnded, applyPaid, eventSeen, issueToken, licenseById, licensesByEmail, productsOf, publicKeys, recordEvent, signingKeys, type LicenseRow } from './licenses.ts';
import { catalog, coverageText, planById, productsCovered } from './plans.ts';
import { type PaymentProvider, WebhookSignatureError } from './provider.ts';
import { stripeProvider } from './stripe.ts';
import { ID, verifyToken } from './token.ts';
import { encodeBase64url } from './base64url.ts';

/** Seam for tests: the provider in use. */
export function providerFor(env: AppEnv): PaymentProvider {
  return stripeProvider(env);
}

// The license field selects all of itself on focus or tap, so it copies whole. setSelectionRange
// rather than select(): iOS ignores select() on a readonly field. Deferred so the click that
// focused it doesn't move the caret after.
const COPY_SCRIPT = `
document.querySelectorAll('textarea[readonly]').forEach(function (field) {
  function selectAll() { setTimeout(function () { field.setSelectionRange(0, field.value.length); }, 0); }
  field.addEventListener('focus', selectAll);
  field.addEventListener('click', selectAll);
});
document.querySelectorAll('[data-copy]').forEach(function (button) {
  button.addEventListener('click', function () {
    var field = document.getElementById(button.getAttribute('data-copy'));
    navigator.clipboard.writeText(field.value.trim()).then(function () { button.textContent = 'Copied'; });
  });
});`;

function licenseHtml(env: AppEnv, license: LicenseRow, token: string): string {
  const buttons = productsCovered(env, productsOf(license))
    .map((app) => `<a class="button primary" href="${escapeHtml(appLink(app.url_scheme, token))}">Add to ${escapeHtml(app.name)}</a>`)
    .join('');
  return `<p><strong>${escapeHtml(licenseTitle(env, license))}</strong>, in the name of ${escapeHtml(license.display_name)}.</p>
<div class="actions">${buttons}<button type="button" data-copy="token">Copy License</button></div>
<textarea id="token" rows="5" readonly>${escapeHtml(token)}</textarea>
<p class="muted">If the button does nothing, copy the license and paste it in ${escapeHtml(pasteHint(env, license))}. We've also emailed it to you.</p>`;
}

function emailForm(action: string, title: string, intro: string, button: string): Response {
  return htmlResponse({
    title,
    body: `<h1>${escapeHtml(title)}</h1><p>${escapeHtml(intro)}</p>
<form method="post" action="${action}"><p><input type="email" name="email" required autocomplete="email" placeholder="you@example.com" aria-label="Email address"></p>
<div class="actions"><button class="primary" type="submit">${escapeHtml(button)}</button></div></form>`,
  });
}

async function formEmail(request: Request): Promise<string | null> {
  const form = await request.formData().catch(() => null);
  const email = String(form?.get('email') ?? '').trim().toLowerCase();
  return /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email) && email.length <= 254 ? email : null;
}

async function sha256Hex(text: string): Promise<string> {
  const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text)));
  return Array.from(digest, (b) => b.toString(16).padStart(2, '0')).join('');
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json', 'cache-control': 'no-store' } });
}

async function handleWebhook(request: Request, env: AppEnv, ctx: ExecutionContext): Promise<Response> {
  const provider = providerFor(env);
  let events;
  try {
    events = await provider.parseWebhook(request);
  } catch (error) {
    if (error instanceof WebhookSignatureError) return new Response('bad signature', { status: 400 });
    throw error;
  }
  for (const event of events) {
    if (await eventSeen(env, provider.name, event.eventId)) continue;
    if (event.kind === 'paid') {
      const { license, change } = await applyPaid(env, provider.name, event);
      if (change !== 'unchanged') {
        const token = await issueToken(env, license);
        ctx.waitUntil(sendMail(env, licenseMail(env, license, token, change)));
      }
    } else {
      await applyEnded(env, provider.name, event.subscriptionRef);
    }
    await recordEvent(env, provider.name, event.eventId);
  }
  return new Response('ok');
}

async function handleThanks(url: URL, env: AppEnv, ctx: ExecutionContext): Promise<Response> {
  const paid = await providerFor(env).lookupCheckout(url.searchParams);
  if (!paid) {
    return htmlResponse({
      title: 'Finishing your purchase',
      refreshSeconds: 3,
      body: `<h1>Finishing your purchase…</h1><p>This page updates by itself. Your license will also arrive by email.</p>`,
    });
  }
  const { license, change } = await applyPaid(env, providerFor(env).name, paid);
  const token = await issueToken(env, license);
  if (change !== 'unchanged') ctx.waitUntil(sendMail(env, licenseMail(env, license, token, change)));
  return htmlResponse({ title: 'Thank you', body: `<h1>Thank you for supporting ${escapeHtml(coverageText(env, productsOf(license)))}</h1>${licenseHtml(env, license, token)}`, script: COPY_SCRIPT });
}

/**
 * The token arrives in the fragment. Which apps get a button comes from `?apps=` (ids, or `*`
 * for every app; unknown ids are ignored; no `apps` means every app in the catalog), so the page
 * never has to read the token.
 */
function licensePage(url: URL, env: AppEnv): Response {
  const all = Object.entries(catalog(env).products).map(([id, p]) => ({ id, name: p.name, scheme: p.url_scheme }));
  const wanted = url.searchParams.get('apps');
  const ids = wanted === null ? null : wanted.split(',').map((id) => id.trim());
  const apps = all.filter((a) => ids === null || ids.includes('*') || ids.includes(a.id));
  return htmlResponse({
    title: 'Your license',
    body: `<h1>Your supporter license</h1>
<div class="actions" id="actions"><button type="button" data-copy="token">Copy License</button></div>
<textarea id="token" rows="5" readonly></textarea>
<p class="muted">If a button does nothing, copy the license and paste it into the app’s Settings › License.</p>`,
    script: `var apps = ${JSON.stringify(apps).replace(/</g, '\\u003c')};
var t = decodeURIComponent(location.hash.slice(1)).replace(/\\s+/g, '');
document.getElementById('token').value = t;
var actions = document.getElementById('actions');
apps.slice().reverse().forEach(function (a) {
  var link = document.createElement('a');
  link.className = 'button primary';
  link.href = a.scheme + '://license?token=' + encodeURIComponent(t);
  link.textContent = 'Add to ' + a.name;
  actions.insertBefore(link, actions.firstChild);
});${COPY_SCRIPT}`,
  });
}

async function handleRefresh(request: Request, env: AppEnv): Promise<Response> {
  const body = (await request.json().catch(() => null)) as { token?: unknown; kids?: unknown } | null;
  if (typeof body?.token !== 'string' || body.token.length > 2048) return json({ error: 'malformed' }, 400);
  // The key ids the app can verify. Without them, the current key.
  const kids = body.kids;
  if (kids !== undefined && !(Array.isArray(kids) && kids.length <= 16 && kids.every((k) => typeof k === 'string' && ID.test(k)))) return json({ error: 'malformed' }, 400);
  const result = await verifyToken(body.token, publicKeys(env));
  if (!result.ok) return json({ error: result.reason }, 400);
  const license = await licenseById(env, result.payload.lid);
  if (!license) return json({ error: 'unknown_license' }, 404);
  // The newest configured key this app knows; nothing to give an app that knows none of them.
  const configured = await signingKeys(env);
  const signer = kids === undefined ? configured[0]! : configured.find((k) => (kids as string[]).includes(k.kid));
  if (!signer) return new Response(null, { status: 204 });
  const { kid } = signer;
  const payload = result.payload;
  const newer =
    license.paid_through > payload.pt ||
    payload.kid !== kid ||
    license.display_name !== payload.to ||
    license.email !== payload.email ||
    license.plan !== payload.plan ||
    license.seats !== payload.seats ||
    JSON.stringify(productsOf(license)) !== JSON.stringify(payload.products);
  if (!newer) return new Response(null, { status: 204 });
  return json({ token: await issueToken(env, license, signer) });
}

async function handleRecover(request: Request, env: AppEnv, ctx: ExecutionContext): Promise<Response> {
  const email = await formEmail(request);
  if (!email) return emailForm('/recover', 'Find my license', 'That email address doesn’t look right. Try again.', 'Email My License');
  // Unknown addresses do nothing and leave nothing (no mail_log row); the answer is the same.
  const licenses = await licensesByEmail(env, email);
  if (licenses.length > 0 && (await allowRequestMail(env, email, 'recover'))) {
    const withTokens = await Promise.all(licenses.map(async (license) => ({ license, token: await issueToken(env, license) })));
    ctx.waitUntil(sendMail(env, recoverMail(env, email, withTokens)));
  }
  return htmlResponse({ title: 'Check your email', body: `<h1>Check your email</h1><p>If ${escapeHtml(email)} bought a supporter license, it is on the way.</p>` });
}

async function handleManage(request: Request, env: AppEnv, ctx: ExecutionContext): Promise<Response> {
  const email = await formEmail(request);
  if (!email) return emailForm('/manage', 'Manage subscription', 'That email address doesn’t look right. Try again.', 'Email Me a Link');
  const provider = providerFor(env);
  // One link per billing account: an address can have several (bought twice, or someone else
  // typed this address at checkout), and each opens a different Stripe billing page.
  const byCustomer = new Map<string, LicenseRow[]>();
  for (const l of await licensesByEmail(env, email)) {
    if (l.provider !== provider.name) continue;
    byCustomer.set(l.customer_ref, [...(byCustomer.get(l.customer_ref) ?? []), l]);
  }
  if (byCustomer.size > 0 && (await allowRequestMail(env, email, 'manage'))) {
    const now = Date.now();
    await env.DB.prepare('DELETE FROM logins WHERE expires_at < ?').bind(new Date(now).toISOString()).run();
    const links: { licenses: LicenseRow[]; link: string }[] = [];
    for (const [customerRef, licenses] of byCustomer) {
      const secret = encodeBase64url(crypto.getRandomValues(new Uint8Array(32)));
      await env.DB.prepare('INSERT INTO logins (token_hash, provider, customer_ref, expires_at) VALUES (?, ?, ?, ?)')
        .bind(await sha256Hex(secret), provider.name, customerRef, new Date(now + 30 * 60_000).toISOString())
        .run();
      links.push({ licenses, link: `${env.PUBLIC_URL}/manage/open?t=${secret}` });
    }
    ctx.waitUntil(sendMail(env, manageMail(env, email, links)));
  }
  return htmlResponse({ title: 'Check your email', body: `<h1>Check your email</h1><p>If ${escapeHtml(email)} has a supporter subscription, a link to manage it is on the way.</p>` });
}

const STRIPE_PORTAL_ORIGIN = 'https://billing.stripe.com';

/** GET only shows a button: mail scanners fetch links, and that must not use up the link. */
function manageOpenPage(url: URL): Response {
  const t = url.searchParams.get('t') ?? '';
  return htmlResponse({
    title: 'Manage subscription',
    // The POST answers with a redirect to Stripe's portal, which form-action also governs.
    formActionOrigin: STRIPE_PORTAL_ORIGIN,
    body: `<h1>Manage your subscription</h1><form method="post" action="/manage/open"><input type="hidden" name="t" value="${escapeHtml(t)}">
<div class="actions"><button class="primary" type="submit">Continue to Billing</button></div></form>`,
  });
}

async function handleManageOpen(request: Request, env: AppEnv): Promise<Response> {
  const form = await request.formData().catch(() => null);
  const secret = String(form?.get('t') ?? '');
  const row = secret
    ? await env.DB.prepare('DELETE FROM logins WHERE token_hash = ? AND expires_at >= ? RETURNING customer_ref')
        .bind(await sha256Hex(secret), new Date().toISOString())
        .first<{ customer_ref: string }>()
    : null;
  if (!row) {
    return htmlResponse({ status: 410, title: 'Link expired', body: `<h1>This link has expired</h1><p>Links work once, for 30 minutes. <a href="/manage">Get a new one</a>.</p>` });
  }
  return Response.redirect(await providerFor(env).portalUrl(row.customer_ref), 303);
}

/**
 * Testing only: locally (psss.localhost) and on staging (staging.psss.app, SITE_STANDIN "true")
 * the site's address reaches this Worker too, so it gets a stand-in page with the buy links
 * instead of a redirect back to itself. In production psss.app is a different site.
 */
function localSite(url: URL, env: AppEnv): Response | null {
  const siteHost = new URL(env.SITE_URL).host;
  const standin = siteHost.split(':')[0]!.endsWith('localhost') || env.SITE_STANDIN === 'true';
  if (url.host !== siteHost || siteHost === new URL(env.PUBLIC_URL).host || !standin) return null;
  if (url.pathname !== '/') return htmlResponse({ status: 404, title: 'Not found', body: '<h1>Not here</h1>' });
  const buy = Object.values(catalog(env).plans)
    .map((p) => `<li><a href="${escapeHtml(`${env.PUBLIC_URL}/buy/${p.id}`)}">${escapeHtml(p.name)}</a></li>`)
    .join('');
  return htmlResponse({
    title: 'Test site',
    body: `<h1>${escapeHtml(siteHost)}</h1><p>A stand-in for psss.app while testing. The license portal is at <a href="${escapeHtml(env.PUBLIC_URL)}">${escapeHtml(new URL(env.PUBLIC_URL).host)}</a>.</p><ul>${buy}</ul><p><a href="${escapeHtml(env.PUBLIC_URL)}/recover">Find my license</a> · <a href="${escapeHtml(env.PUBLIC_URL)}/manage">Manage</a></p>`,
  });
}

export default {
  async fetch(request: Request, env: AppEnv, ctx: ExecutionContext): Promise<Response> {
    const url = new URL(request.url);
    const site = localSite(url, env);
    if (site) return site;
    const route = `${request.method} ${url.pathname.replace(/\/+$/, '') || '/'}`;
    const buy = /^GET \/buy\/([a-z0-9-]+)$/.exec(route);
    try {
      if (buy) {
        if (!(await allowed(env, 'LIMIT_BUY', request))) return tooManyPage();
        const plan = planById(env, buy[1] ?? '');
        if (!plan) return new Response('unknown plan', { status: 404 });
        return Response.redirect(await providerFor(env).checkoutUrl(plan), 303);
      }
      switch (route) {
        case 'GET /':
          return Response.redirect(env.SITE_URL, 302);
        case 'GET /thanks':
          return await handleThanks(url, env, ctx);
        case 'GET /license':
          return licensePage(url, env);
        case 'POST /webhooks/stripe':
          return await handleWebhook(request, env, ctx);
        case 'POST /v1/refresh':
          if (!(await allowed(env, 'LIMIT_REFRESH', request))) return tooManyJson();
          return await handleRefresh(request, env);
        case 'GET /recover':
          return emailForm('/recover', 'Find my license', 'Enter the email address you paid with. We’ll email every license bought with it.', 'Email My License');
        case 'POST /recover':
          if (!(await allowed(env, 'LIMIT_MAIL', request))) return tooManyPage();
          return await handleRecover(request, env, ctx);
        case 'GET /manage':
          return emailForm('/manage', 'Manage subscription', 'Enter the email address you paid with. We’ll email you a link to change or cancel your subscription.', 'Email Me a Link');
        case 'POST /manage':
          if (!(await allowed(env, 'LIMIT_MAIL', request))) return tooManyPage();
          return await handleManage(request, env, ctx);
        case 'GET /manage/open':
          return manageOpenPage(url);
        case 'POST /manage/open':
          return await handleManageOpen(request, env);
        default:
          return new Response('not found', { status: 404 });
      }
    } catch (error) {
      console.error(`${route} failed`, error);
      return new Response('Something went wrong. Please try again, or reply to your receipt email.', { status: 500 });
    }
  },
} satisfies ExportedHandler<AppEnv>;
