# License server (`@psss/license-server`)

Supporter licenses for every Psss app (Glaze first): a Cloudflare Worker that takes the yearly
payment through Stripe (Managed Payments, so Stripe is the merchant of record) and issues
license tokens the apps check offline. A token lists the apps it covers. Plan and reasons:
[docs/approach/licensing.md](../../docs/approach/licensing.md). Nothing here depends on Glaze,
so it can move to its own repository later.

Nothing here gates any app. A token only removes the "Unregistered" marking.

Not in the root npm workspaces on purpose: Wrangler and `workerd` are large, and nothing else
needs them. Install here.

```bash
cd apps/license-server && npm ci && npm test
```

## Endpoints

| Route | Does |
|---|---|
| `GET /buy/:plan` | Creates a Checkout Session for a plan in `PLANS` (`mode=subscription`, `managed_payments[enabled]=true`) and redirects to it |
| `GET /thanks?session_id=…` | After paying: looks the session up, issues the license if the webhook hasn't, shows it with **Add to <app>** per covered app (`<scheme>://license?token=…`) and **Copy License** |
| `GET /license?apps=<ids>#<token>` | Page for the link in emails; the token stays in the fragment, so it never reaches the server or its logs. `apps` lists the app ids the license covers (comma separated, `*` for all; unknown ids are ignored, none means every app in the catalog) and decides which **Add to <app>** buttons show, so the page never decodes the token. Emails link here, not to `glaze://`, which mail clients strip |
| `POST /webhooks/stripe` | `checkout.session.completed`, `checkout.session.async_payment_succeeded`, `invoice.paid` (first payment and renewals), `customer.subscription.deleted` |
| `POST /v1/refresh` | `{"token": "PSS1…", "kids": ["2027a", …]}` → `200 {"token": …}` when newer (renewed, plan changed, re-signed with a new key, renamed, new email), `204` when current, `400 {"error": reason}`, `404` for an unknown license, `429` when limited. `kids` is optional (at most 16 key ids): the keys the app can verify. The token is signed with the newest configured key in `kids`, or with the current key when `kids` is absent; if none of `kids` is configured the answer is `204`, because nothing here is readable by that app. "Newer" compares the token's `kid` with the key chosen this way |
| `GET`/`POST /recover` | Emails every license bought with an address. Same answer whether or not it exists |
| `GET`/`POST /manage` | Emails a one-time link (30 minutes) to the Stripe customer portal, one per billing account when the address has several (bought twice, or another buyer typed it), each labelled with its licenses |
| `GET`/`POST /manage/open` | GET only shows a button, so mail scanners that fetch links don't use them up; POST opens the portal. Only this page's CSP allows `form-action https://billing.stripe.com`: browsers apply `form-action` to the redirect a POST ends in, so without it Chrome blocks the hop to Stripe |

### Limits

| What | Limit |
|---|---|
| `POST /recover`, `POST /manage` | 5 per minute per IP (`LIMIT_MAIL`), and 3 emails per address per hour |
| `GET /buy/*` (each creates a Stripe Checkout Session) | 10 per minute per IP (`LIMIT_BUY`) |
| `POST /v1/refresh` | 30 per minute per IP (`LIMIT_REFRESH`) |

The per-IP limits are Workers Rate Limiting bindings (`ratelimits` in `wrangler.jsonc`; the key is
`CF-Connecting-IP`, nothing is stored). They are counted per Cloudflare location and
approximate, which is enough to bound abuse. Over the limit answers `429` with `Retry-After: 60`
(a short page, or `{"error":"rate_limited"}` for refresh). A limiter that errors lets the request
through. The per-address mail limit only counts emails really sent: an address with no license
writes no `mail_log` row and gets the same page as one that has.

What a payment does: the first one for a subscription creates the license; a later one moves
`paid_through` forward. Only the caller that changed the row sends the email, so the webhook and
`/thanks` racing each other send one email. A webhook that fails (Stripe API error) answers 500
and Stripe retries it; applied events are recorded and skipped on redelivery.

Refunds aren't handled: a token is valid offline until its own `pt` anyway, and `paid_through`
only moves when a payment arrives.

## Catalog

`PRODUCTS` (app id → name, URL scheme) and `PLANS` (plan id → name, seats, `products`,
`stripe_price`) in `wrangler.jsonc`. `"products": ["*"]` is a plan for every Psss app. Product
ids go into tokens, so never rename one; plan ids too, so add a plan instead of changing what one
means. A broken catalog makes `/buy` fail rather than sell the wrong thing.

## Tokens

`src/token.ts`, format in [the spec](../../docs/protocol/license-v1.md) (rationale in [the plan](../../docs/approach/licensing.md#the-token)). A token is
`PSS1` followed by the base58 (Bitcoin alphabet) of the payload JSON and its 64-byte Ed25519
signature over `PSS1` and the payload: letters and digits only, so a double-click selects all of
it. Readers ignore all whitespace and refuse anything over 4096 characters. Public keys in the
key tables stay base64url.

Required fields: `v`, `kid`, `lid`, `products`, `pt`. `plan`, `seats`, `to`, `email` (the buyer's address, 3–254 characters with an `@`) and `iat` are optional
display fields: a reader checks them only when present (same rules), and shows what it has. The
server still writes all of them. **Unknown fields are ignored** (so a later server can add more),
and the signature covers the raw payload bytes as signed, never a re-serialization. The shared
vectors are generated here and checked by every verifier:

```bash
npm run vectors   # writes conformance/license/v1.json (deterministic)
```

## Setting it up

1. `npx wrangler d1 create psss-licenses`, put the id in `wrangler.jsonc`, then
   `npm run migrate:remote`.
2. `npm run keygen -- 2027a`: store the private JWK with `npx wrangler secret put LICENSE_SIGNING_KEY`
   and add the public key to `LICENSE_PUBLIC_KEYS` (and later to the apps). Keep an offline copy
   of the private key; losing it means new keys for everyone at the next refresh.
   `LICENSE_SIGNING_KEY` is one JWK, or a JSON array of JWKs, newest first: the first is the
   current key (thanks page, emails, recover), the rest are older keys that apps may still
   trust, used for `POST /v1/refresh` when an app's `kids` names them. Every kid in it must be in
   `LICENSE_PUBLIC_KEYS` with the same public key, or token-issuing paths fail with 500. To rotate,
   see [Rotating the signing key](../../docs/approach/licensing.md#rotating-the-signing-key).
3. Stripe (test mode first):
   - turn on Managed Payments (Settings › Managed Payments) and accept its terms;
   - a product per plan with an eligible digital tax code (for example `txcd_10103000`, SaaS
     for personal use), each with a yearly price; put the price ids in `PLANS`;
   - configure the customer portal (Settings › Billing › Customer portal): cancellation allowed,
     update payment method and invoice history on; plan switching off unless you want
     customers to move between Personal and Family themselves (the Worker follows a plan change,
     but sells nothing outside `PLANS`);
   - Billing: Settings › Billing › Subscriptions and emails: turn on **Smart Retries** for failed
     payments, the failed-payment emails to customers, and the upcoming-renewal reminder emails
     (a yearly subscription should be reminded before it renews; some countries require it);
   - a webhook endpoint `https://<host>/webhooks/stripe` with the four events above:
     `npx wrangler secret put STRIPE_WEBHOOK_SECRET`;
   - a restricted key with write access to Checkout Sessions and Customer portal, read access to
     Customers, Subscriptions and Invoices: `npx wrangler secret put STRIPE_KEY`.
4. Cloudflare Email Service: onboard `psss.app` (Email Sending; it needs Cloudflare DNS), set
   `MAIL_FROM`.
   Needs Workers Paid to send to any address.
5. Check `PUBLIC_URL` (`https://my.psss.app`), `SITE_URL`, `SUPPORT_EMAIL`. Put `psss.app` on
   Cloudflare, uncomment `routes` in `wrangler.jsonc` (`{ "pattern": "my.psss.app",
   "custom_domain": true }`; deploy then creates the DNS record and certificate), and
   `npm run deploy`. The `ratelimits` bindings deploy with the Worker; check the numbers under
   Limits. Logs keep request URLs without query strings (`redact_query_string`), because
   `/manage/open?t=…` and `/thanks?session_id=…` carry one-time secrets; the code never logs them
   either. If you ever add Logpush or a proxy that logs full URLs, redact those two as well.
6. Buy each plan in test mode, cancel one in the portal, and run `/recover` and `/manage`.

`npm run dev` runs it locally with a local D1 (`npm run migrate:local` first) and simulated
email (printed, not sent). Put test secrets in `.dev.vars` (ignored by git). `stripe listen
--forward-to localhost:8787/webhooks/stripe` delivers test webhooks.

## Staging

`env.staging` in `wrangler.jsonc` is a separate Worker, `psss-licenses-staging`:

| | |
|---|---|
| Portal | `https://my.staging.psss.app` |
| Website stand-in | `https://staging.psss.app` (buy links; `SITE_STANDIN` is `"true"`) |
| Database | `psss-licenses-staging` (D1, Western Europe) |
| Stripe | sandbox: prices from `npm run stripe:setup`, webhook `we_1UlomaQ27B9LCW3Gq42tHACY` |
| Signing key | kid `staging`, public `EiReYyeE9p_QhAjNrcEcK9dbk6iXDG328r5xe5UjKMA`; no released app trusts it |

```bash
npm run migrate:staging
```

```bash
npm run deploy:staging
```

To try it in the macOS app: the staging override exists only in test builds, so build one with
`make mac-build-test` (release builds do not contain it, nor the staging key), then:

```bash
defaults write net.glaze.app LicenseServerURL https://my.staging.psss.app
```

Quit and reopen Glaze. `defaults delete net.glaze.app LicenseServerURL` goes back to my.psss.app.
`swift run` and `swift test` are debug builds and have the override too.

Secrets are set per environment: `npx wrangler secret put <NAME> --env staging`. The private
staging key exists only as that secret; to rotate it, make a new one and update the public key
in the staging vars.

`npm run stripe:setup` reads the sandbox key from `.dev.vars` and is safe to run again. At launch
run it with a live restricted key (`STRIPE_KEY=rk_live_… npm run stripe:setup`) and put the printed
ids in the production `PLANS`.

## Production

The top level of `wrangler.jsonc` is production, at `https://my.psss.app`. Before its first real
deploy: make the production key (`npm run keygen`), put its public half in `LICENSE_PUBLIC_KEYS`
and the app's key table, set `LICENSE_SIGNING_KEY`, set live Stripe secrets and a live webhook,
and put the live price ids in `PLANS`.

## Local

Everything runs on this Mac under `*.localhost`, which browsers and macOS resolve to 127.0.0.1
with no `/etc/hosts` changes. `wrangler dev` answers on every host, so:

- `http://my.psss.localhost:8787`: the license portal (`PUBLIC_URL` in `.dev.vars`)
- `http://psss.localhost:8787`: a stand-in for psss.app with the buy links (`SITE_URL`). Only a
  `*.localhost` site address gets it; in production psss.app is a different site.

```bash
npm run local:setup          # once: .dev.vars with a fresh local key "dev" (gitignored)
npm run migrate:local
npm run dev
```

`npm run local:license -- family 365 The Bērziņš family` signs a license with the local key and
prints its page and its `glaze://license` link; a negative number of days makes an ended one.
It isn't in the database, so `/v1/refresh` answers 404 for it, as for any license the server
didn't sell.

To point Glaze at the local server, `local:setup` prints two `defaults write net.glaze.app …`
commands (`LicenseServerURL` and `LicenseLocalKeys`). This works only in a test build (`make mac-build-test`, or `swift run` / `swift test`, which are debug builds); a release build ignores it. The app accepts only a `*.localhost`
address there and trusts the local key only while it is set; `defaults delete` turns it off.
For `swift run`, the same goes in `GLAZE_LICENSE_URL` and `GLAZE_LICENSE_KEYS`.

Checkout needs a Stripe test-mode restricted key in `STRIPE_KEY`, and webhooks need the Stripe
CLI: `stripe listen --forward-to http://my.psss.localhost:8787/webhooks/stripe`, with the
secret it prints in `STRIPE_WEBHOOK_SECRET`. Mail is simulated by `wrangler dev`: messages are
logged, not sent.

## Tests

`npm test` runs Vitest inside `workerd` (`@cloudflare/vitest-plugin`) with a local D1, a fake
Stripe API (stubbed `fetch`) and a fake email binding: the token vectors, the Stripe signature
check and every endpoint end to end. `npm run typecheck` also checks that
`worker-configuration.d.ts` matches `wrangler.jsonc` (`npm run types` regenerates it).
