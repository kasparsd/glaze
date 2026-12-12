# Supporter licenses

Status: the license server is built and tested, not deployed: [`apps/license-server`](../../apps/license-server/README.md)
(roadmap L1, L2, L4). The macOS app side (L3) is built: Settings › License, the menu line and
`glaze://license` links, not yet run end to end in a built app. No production signing key yet.

**Psss is the maker** (decided 2026-12-12). Glaze and future apps, such as a password manager,
are Psss apps, and one license system at `psss.app` sells for all of them: one checkout, one
Stripe account, one customer portal, one way to recover a license. A license lists the apps it
covers, so a plan can cover one app or every Psss app. Product names are decided separately
([naming](../naming/rename-options.md)).

Glaze is open source and fully works without paying. A **supporter license** is a voluntary yearly
payment that removes the "Unregistered" marking and says thank you. Nothing is enforced: no
feature is locked, no backup waits, and a patched build that skips the check is fine.

| Plan | Price | Covers | Machines |
|---|---|---|---|
| Personal | $9 / year | Glaze | 1 person, their computers |
| Family | $18 / year | Glaze | Up to 6 computers in one household |

Which apps each plan covers, and any all-apps plan, is configuration (`PLANS` in
`wrangler.jsonc`), not code. Machine counts are stated in the terms only. The apps never count
or register machines.

The goal is that paying is effortless for the buyer and that running it is effortless for us.

## Shape

```
            ┌──── Stripe, our account, Managed Payments (merchant of record) ────┐
 buyer ──▶  │ Checkout · Billing · tax collected and filed · receipts · portal   │ ──webhook──┐
            └────────────────────────────────────────────────────────────────────┘            ▼
                                                                    psss-licenses Worker ──▶ D1
            ┌──── fallback: Polar.sh (merchant of record) ────┐               │  signs tokens (Ed25519)
 buyer ──▶  │ only if Managed Payments isn't available to us  │ ──webhook──▶  ├─▶ email (Cloudflare Email Service)
            └─────────────────────────────────────────────────┘               │
 Psss apps ◀──────── token (pasted, <app>:// link, or refreshed) ─────────────┘
```

- **The license is ours, not the payment provider's.** One Cloudflare Worker
  (`psss-licenses`) issues a signed token after any successful payment. The apps only ever
  see that token and check it offline with a public key built into each app.
- **Stripe is the payment provider.** With Managed Payments switched on, Stripe is the legal
  seller (merchant of record): it collects and files VAT and sales tax, sends receipts and runs
  the customer portal, all in the Stripe account we already have.
- **The provider is still a plug-in.** The Worker talks to payments through one interface, so a
  Polar adapter can be added without touching the token, the app or the endpoints. If two
  providers are ever live, both webhooks stay on, so switching where *new* checkouts go never
  breaks existing subscriptions.

## Payment providers

| | **Stripe, Managed Payments** (chosen) | Polar.sh (fallback) | Stripe, Billing + Tax (last resort) |
|---|---|---|---|
| Who is the seller (merchant of record) | Stripe | Polar | **Us** |
| VAT / sales tax collected and filed | Stripe (75–80+ countries; we handle any others) | Polar | Stripe Tax calculates and collects; **we register and file** (EU OSS, UK, US states as thresholds are met) |
| Receipts, refunds, EU withdrawal right | Stripe | Polar | Us |
| Customer portal (cancel, card, invoices) | Stripe Billing portal | Polar portal | Stripe Billing portal |
| Webhook for "paid" (first and renewals) | `invoice.paid` | `order.paid` | `invoice.paid` |
| Webhook for "ended" | `customer.subscription.deleted` | `subscription.revoked` | `customer.subscription.deleted` |
| Webhook signing | `Stripe-Signature` | Standard Webhooks | `Stripe-Signature` |
| Fee per sale | Card processing + 3.5% of the total including tax, + international and conversion fees where they apply | Check Polar's pricing page | Card processing + Billing + Stripe Tax fees |
| Our books | One payout from Stripe | One payout from Polar | Every sale is ours, per country |

Fees change; check the current pricing pages before launch. On a $9 sale an MoR costs roughly
$0.80–1.00 either way.

**Decision (2026-12-12):** take payments with **Stripe Managed Payments** in our existing
Stripe account. Stripe is then the merchant of record, so our tax work is one payout a month,
and there is no second vendor account to run.

- Managed Payments works only through Stripe Checkout (hosted or embedded) and Payment Links.
  The Worker uses hosted Checkout, so that fits.
- Latvia is on Stripe's list of supported business locations; access still goes through
  Stripe's eligibility review. Buyers can be in 195+ countries; tax is handled in 75–80+.
- Each product needs a tax code from Stripe's eligible digital categories (for example
  `txcd_10103000`, SaaS for personal use).
- Things buyers see: receipts come from Link, the card statement reads `LINK.COM* …`, and
  Stripe may approve refunds itself within 60 days (and answers support escalations we don't
  answer within 48 hours).
- **If we're not eligible:** add the Polar adapter and launch on Polar. Polar is also a merchant
  of record, and nothing else in this plan changes. We would still not use Polar's own
  license-key benefit: it would tie every key to Polar and need an online check.
- **Billing + Stripe Tax without Managed Payments** makes us the seller. Use it only after
  confirming the VAT work with our accountant.

If a second provider is ever added: set `CHECKOUT_PROVIDER` to choose where new buyers go. Old
subscriptions keep renewing where they started and keep hitting their own webhook until they
end; we don't move them.

## The token

One word of letters and digits that people can paste, put in a URL and keep in an email:

```
PSS1<base58(payload ‖ signature)>
```

- base58 is the Bitcoin alphabet: no `0 O I l`, and no punctuation, so a double-click on macOS
  selects the whole license (a `.` or `-` would stop it there; decided 2026-12-12, before any
  release).
- The signature is Ed25519 over `PSS1` ‖ payload bytes, and is always the last 64 bytes, so no
  separator is needed.
- Readers drop all whitespace first (a license broken across lines in an email still works),
  refuse anything over 4096 characters, and decode strictly. `PSS2`–`PSS9` read as a newer
  format ("Update Glaze"), not as damage.
- A typical license is about 310 characters.

Payload, compact JSON:

```json
{"v":1,"kid":"2026a","lid":"01JF…","plan":"family","products":["backups"],"seats":6,"to":"The Bērziņš family","iat":1765500000,"pt":"2027-12-20"}
```

| Field | Meaning |
|---|---|
| `kid` | Which signing key. The app has a table of public keys by `kid` |
| `lid` | Our license id (ULID). Never the provider's id |
| `plan` | Plan id from the catalog (`[a-z0-9-]`), shown in the app |
| `products` | The apps it covers: stable product ids such as `backups`, never display names, or `["*"]` for every Psss app, including later ones |
| `seats` | Shown in the app; not enforced |
| `to` | Display name the buyer gave at checkout. **No email address**: tokens get pasted into bug reports |
| `iat` | Issued at |
| `pt` | Paid through (end of the paid year). The app adds the grace period, not the server |

- Signing key: Ed25519 (Web Crypto in Workers; CryptoKit on macOS; `ed25519-dalek` in Rust).
  Kept as a Worker secret. Separate from the Sparkle update key.
- Rotation: ship the new public key in an app update first, then start signing with the new
  `kid`. To retire a leaked key, drop its `kid` from the app; supporters get a new token by
  refresh.
- One signing key for every Psss app; each app has the same public key table.
- Each app has a fixed product id (Glaze: `backups`). Renaming an app changes its display name
  in `PRODUCTS`, never its id.
- Test vectors (valid, bad signature, unknown `kid`, future `v`, bad `products`, and the states
  below for one-app and all-apps licenses) live in `conformance/license/v1.json`, and every
  verifier runs them.

### App states

| State | When | What shows |
|---|---|---|
| Unregistered | No token | "Unregistered" in Settings › License and one line in the menu |
| Supporter | Valid token, today ≤ `pt` + 30 days | "Supporter: Family, through 20 Dec 2027". No marking |
| Ended | Valid token, today > `pt` + 30 days | "Supporter license ended on 20 Dec 2027" with Renew…; same quiet marking as Unregistered |
| Other app | Valid token whose `products` has neither this app's id nor `"*"` | "This license is for another app"; treated as Unregistered |
| Not valid | Bad signature, unknown `kid` or `v` | "This license can't be read" with the reason; treated as Unregistered |

Nothing else changes in any state.

## The Worker: `psss-licenses`

Cloudflare Worker + D1 + Email Service binding (`send_email`), in `apps/license-server/`
(TypeScript, Wrangler). It could move to its own repository later; nothing in it depends on
Glaze. Hostname: `my.psss.app` (decided 2026-12-12; links read `my.psss.app/buy/family`). The
email sender stays `thanks@psss.app`. Locally it runs at `my.psss.localhost:8787`, with a
stand-in for the site at `psss.localhost:8787` (`apps/license-server/README.md`, "Local").

### Catalog

Two objects in `wrangler.jsonc`, checked when the Worker starts using them:

- `PRODUCTS`: app id → display name and URL scheme, for example
  `"backups": { "name": "Glaze", "url_scheme": "glaze" }`. The pages and emails show an
  **Add to <app>** button per app the license covers.
- `PLANS`: plan id → name, seats, `products` and Stripe price, for example
  `"family": { "name": "Family", "seats": 6, "products": ["backups"], "stripe_price": "price_…" }`.

A license copies the plan's `products` and seats at each payment, so a renewal picks up a plan
that now covers more apps. Add a new plan id rather than changing what an existing one means.

### Endpoints

| Route | Does |
|---|---|
| `GET /buy/:plan` | 303 to a checkout on `CHECKOUT_PROVIDER`; success URL is `/thanks` |
| `GET /thanks?…` | Looks up the checkout with the provider's API, issues the license if the webhook hasn't yet, shows the token with an **Add to <app>** button per covered app (`<scheme>://license?token=…`) and a copy button |
| `GET /license#<token>` | The page emails link to; the token stays in the URL fragment, so it never reaches the server |
| `POST /webhooks/stripe` | Verifies, records the event, normalizes it, applies it |
| `POST /webhooks/polar` | Same for Polar; only if the fallback is ever used |
| `POST /v1/refresh` | Body: a token. Verifies it, returns the newest token for that `lid` (204 if nothing newer) |
| `POST /recover` | Body: email. Emails every license for that address. Same answer whether or not it exists; 3 per address per hour |
| `POST /manage` | Body: email. Emails a one-time link (30 min) that opens the provider's customer portal |
| `GET`/`POST /manage/open` | GET only shows a button (mail scanners fetch links); POST uses the link up and redirects to the portal |

A token is not a secret and is never enough to manage a subscription: `/manage` always goes
through the buyer's email.

### Provider interface

```ts
interface PaymentProvider {
  checkoutUrl(plan: Plan, origin: URL): Promise<URL>;
  parseWebhook(req: Request): Promise<NormalizedEvent[]>;   // verifies the signature
  lookupCheckout(params: URLSearchParams): Promise<NormalizedEvent | null>; // for /thanks
  portalUrl(customerRef: string): Promise<URL>;
}

type NormalizedEvent =
  | { kind: "paid"; eventId: string; subscriptionRef: string; customerRef: string;
      email: string; displayName?: string; plan: Plan; paidThrough: string }
  | { kind: "ended"; eventId: string; subscriptionRef: string };
```

`paid` creates the license on the first payment for a subscription, or moves `paid_through`
forward on a renewal, then emails the new token ("Thanks, here is your license for another
year"). `ended` only marks the row; the token the person holds keeps working offline until its
own `pt`, and refresh stops extending it because `paid_through` no longer moves.

Refunds are not handled: `paid_through` moves only when a payment arrives, and a token already
issued is valid offline until its `pt` anyway. That is the honor system working as intended.

Stripe events used: `checkout.session.completed`, `checkout.session.async_payment_succeeded`,
`invoice.paid` (first payment and renewals) and `customer.subscription.deleted`. For a paid
event the Worker reads the subscription fresh (price → plan, period end → `paid_through`,
customer → email and name), so event order doesn't matter.

Each plan's `stripe_price` maps it to Stripe (a Polar product id would be added the same way
only for the fallback). Checkout sessions are created with `managed_payments[enabled]=true`.

### D1 tables

```sql
licenses (lid TEXT PRIMARY KEY, plan TEXT, products TEXT /* JSON */, seats INT, display_name TEXT, email TEXT,
          provider TEXT, customer_ref TEXT, subscription_ref TEXT UNIQUE,
          paid_through TEXT, status TEXT,  -- active | ended
          created_at TEXT, updated_at TEXT)
events   (provider TEXT, event_id TEXT, received_at TEXT, PRIMARY KEY (provider, event_id))
logins   (token_hash TEXT PRIMARY KEY, provider TEXT, customer_ref TEXT, expires_at TEXT)  -- /manage links
mail_log (email TEXT, kind TEXT, sent_at TEXT)  -- rate limit for /recover and /manage
```

Webhooks are idempotent through `events`. `/thanks` and the webhook can race; both upsert on
`subscription_ref`, so whichever comes first creates the license and the other is a no-op.

### Running it

- Secrets: `LICENSE_SIGNING_KEY` (a JWK carrying its `kid`), `STRIPE_WEBHOOK_SECRET`, `STRIPE_KEY` (a restricted
  key limited to Checkout, Billing portal, customers, subscriptions and invoices). Polar
  secrets only if the fallback is used.
- Cost: inside Workers Paid ($5/month); Email Service sending needs Workers Paid and is in
  public beta, so keep a fallback (Resend or Postmark) behind the same `sendMail` function.
- Backups: D1 Time Travel, plus a weekly export. If D1 were lost, every token in the wild still
  works offline; only refresh and recovery would need rebuilding from provider data.
- Tests: Vitest in `workerd` (`@cloudflare/vitest-plugin`) with a fake Stripe API and email
  binding, and the shared token vectors. Before launch, a full run in Stripe test mode.

## The apps

### macOS

- `GlazeCore/License.swift`: parse, verify (CryptoKit `Curve25519.Signing.PublicKey`, macOS
  10.15+, so fine for the macOS 13 target), and the state table above with Glaze's product id
  `backups`. Pure functions, tested against every case in `conformance/license/v1.json`.
- `GlazeCore/LicenseController.swift`: storage, refresh and what the interface reads. Enter
  License refuses a token that can't be read or that covers other apps only, so a wrong paste
  isn't saved; a valid license whose year has ended is accepted. The state is worked out again
  about once a day, so a Mac that stays on moves from supporter to ended without a relaunch.
- Production keys: `LicenseVerifier.productionKeys` is empty until the first key is made with
  `npm run keygen`. Until then every real license reads as "This license can't be read". The
  RFC 8032 test key must never be added; a test checks that.
- Storage: the token as a plain file, `~/Library/Application Support/Glaze/license.txt`. It isn't
  secret, so no Keychain.
- `glaze://license?token=…` URL scheme. Opening it shows Settings › License with a confirmation
  ("Add the supporter license for The Bērziņš family?") rather than applying it silently.
- Refresh: only when there is a token and today is within 14 days of `pt` or after it, at most
  once a day, up to `pt` + 90 days; also on **Check License**. The request carries the token and
  nothing else. Any failure keeps the current state.
- **Settings › License** pane (`Form`, `.formStyle(.grouped)`):
  - status as `LabeledContent`
  - Personal, $9 a year… / Family, $18 a year… (open `/buy/:plan` in the browser)
  - an inline License field with Add License; no sheet. A `glaze://license` link fills the field
    and says where it came from; nothing is stored until Add License is pressed
  - Check License, Manage Subscription…, Remove License… (with a confirmation) and Find My
    License… (`/manage` and `/recover` open in the browser)
- Marking while Unregistered or Ended: the License pane status and one standard menu item at the
  bottom of the menu bar extra ("Unregistered · Support Glaze…"). No launch dialog, no
  countdown, no notification at first; consider at most one reminder a month later.
- Mocks: the License pane and the menu line are in `apps/mocks`.

### Windows and the CLI

The Windows app reads the same token. To keep one verifier for non-Apple platforms, add a small
`psss-license` Rust crate (`ed25519-dalek`) with `bzclient license status --json`; the
Windows app can call that instead of finding an Ed25519 library for .NET. The CLI and the
self-hosted server show no marking.

## Wording

- **Inside an app, name only the app** (decided 2026-12-12): **Support Glaze**, **Supporter
  license**, **Unregistered**, "This license is for another app". No "Psss" in any app's
  interface until a full rename; Psss appears only as the maker.
- **The store and its emails** name the app a license covers ("Your Glaze supporter license",
  "Thank you for supporting Glaze"). Psss appears only as the maker and sender: the sender name,
  the page title, "every app from Psss" for a license that covers all apps, and the legal seller
  details.
- Never say **Unlock**, **Pro**, **Trial** or **Expired**, and never suggest that a license
  affects Backblaze storage, backups or restores.
- Sales page and terms say plainly: the apps work fully without a license; the license funds
  their development.
- The brand means "secret". Don't let it promise more privacy than an app delivers: on Backblaze,
  Glaze uses Backblaze's own encryption scheme, with its limits
  ([AGENTS.md](../../AGENTS.md)).

## Before launch

- A `LICENSE` file for the code (also needed for W5).
- Terms (seats, honor system, refunds), privacy notice (what `/v1/refresh` and `/recover`
  receive), and a support address. With Managed Payments (or Polar) the provider's buyer terms
  cover the sale itself.
- Stripe: confirm Managed Payments eligibility for the Latvian account and turn it on; two
  yearly Prices; Billing portal configuration; webhook endpoint to `/webhooks/stripe`; a full
  run in test mode first.
- Only if not eligible: Polar organization, two yearly products, webhook to `/webhooks/polar`,
  sandbox run first.

## Work items

| # | Item | Priority | Complexity | Status |
|---|---|---|---|---|
| L1 | Token format, signing key, `conformance/license/` vectors, Swift verifier and state machine | P2 | S | Built (TypeScript and Swift); no production key yet |
| L2 | `apps/license-server`: Worker, D1, Stripe adapter with Managed Payments, `/buy`, `/thanks`, webhook, email | P2 | M | Built and tested; deploy needs the setup in its README |
| L3 | macOS Settings › License, URL scheme, refresh, menu line; mocks | P2 | M | Built; not yet run end to end in a built app |
| L4 | `/recover`, `/manage` magic links | P2 | S | Built |
| L5 | Polar adapter, only if Managed Payments isn't available to us | P3 | M | Open |
| L6 | `psss-license` Rust crate and `bzclient license status` for Windows | P3 | S | Open |

## Open questions

- Whether Stripe's eligibility review lets our account use Managed Payments (decides between L2
  alone and L2 + L5).
- Which plans cover which apps, and whether to sell an all-apps plan once there is a second app.
- Trademark clearance for "Psss" (classes 9 and 42, EU and US) before launch.
- Prices in USD only, or also EUR (both providers can show local prices).
- Whether to offer a one-time "lifetime supporter" option later; the token format already
  allows it (`pt` far in the future).
- Whether the yearly payment auto-renews by default (more income, more cancellation email) or
  is a one-year payment with a renewal reminder.
