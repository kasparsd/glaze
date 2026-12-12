# Supporter licenses

Status: plan (2026-12-12). Nothing built.

Glaze is open source and fully works without paying. A **supporter license** is a voluntary yearly
payment that removes the "Unregistered" marking and says thank you. Nothing is enforced: no
feature is locked, no backup waits, and a patched build that skips the check is fine.

| Plan | Price | Machines |
|---|---|---|
| Personal | $9 / year | 1 person, their computers |
| Family | $18 / year | Up to 6 computers in one household |

Machine counts are stated in the terms only. The app never counts or registers machines.

The goal is that paying is effortless for the buyer and that running it is effortless for us.

## Shape

```
            ┌──── Stripe, our account, Managed Payments (merchant of record) ────┐
 buyer ──▶  │ Checkout · Billing · tax collected and filed · receipts · portal   │ ──webhook──┐
            └────────────────────────────────────────────────────────────────────┘            ▼
                                                                    glaze-licenses Worker ──▶ D1
            ┌──── fallback: Polar.sh (merchant of record) ────┐               │  signs tokens (Ed25519)
 buyer ──▶  │ only if Managed Payments isn't available to us  │ ──webhook──▶  ├─▶ email (Cloudflare Email Service)
            └─────────────────────────────────────────────────┘               │
 Glaze app ◀──────── token (pasted, glaze:// link, or refreshed) ─────────────┘
```

- **The license is ours, not the payment provider's.** One Cloudflare Worker
  (`glaze-licenses`) issues a signed token after any successful payment. The app only ever
  sees that token and checks it offline with a public key built into the app.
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
- **Check first:** that a Latvia-based Stripe account can turn on Managed Payments, and which
  buyer countries it covers. Stripe's list of supported business locations wasn't confirmed when
  this was written.
- **If we're not eligible:** add the Polar adapter and launch on Polar. Polar is also a merchant
  of record, and nothing else in this plan changes. We would still not use Polar's own
  license-key benefit: it would tie every key to Polar and need an online check.
- **Billing + Stripe Tax without Managed Payments** makes us the seller. Use it only after
  confirming the VAT work with our accountant.

If a second provider is ever added: set `CHECKOUT_PROVIDER` to choose where new buyers go. Old
subscriptions keep renewing where they started and keep hitting their own webhook until they
end; we don't move them.

## The token

One line of text that people can paste, put in a URL and keep in an email:

```
GLZ1.<base64url(payload)>.<base64url(ed25519 signature over "GLZ1." + payload part)>
```

Payload, compact JSON:

```json
{"v":1,"kid":"2026a","lid":"01JF…","plan":"family","seats":6,"to":"The Bērziņš family","iat":1765500000,"pt":"2027-12-20"}
```

| Field | Meaning |
|---|---|
| `kid` | Which signing key. The app has a table of public keys by `kid` |
| `lid` | Our license id (ULID). Never the provider's id |
| `plan`, `seats` | Shown in the app; `seats` is not enforced |
| `to` | Display name the buyer gave at checkout. **No email address**: tokens get pasted into bug reports |
| `iat` | Issued at |
| `pt` | Paid through (end of the paid year). The app adds the grace period, not the server |

- Signing key: Ed25519 (Web Crypto in Workers; CryptoKit on macOS; `ed25519-dalek` in Rust).
  Kept as a Worker secret. Separate from the Sparkle update key.
- Rotation: ship the new public key in an app update first, then start signing with the new
  `kid`. To retire a leaked key, drop its `kid` from the app; supporters get a new token by
  refresh.
- Test vectors (valid, bad signature, unknown `kid`, expired, future `v`) live in
  `conformance/license/` and every verifier runs them.

### App states

| State | When | What shows |
|---|---|---|
| Unregistered | No token | "Unregistered" in Settings › License and one line in the menu |
| Supporter | Valid token, today ≤ `pt` + 30 days | "Supporter: Family, through 20 Dec 2027". No marking |
| Ended | Valid token, today > `pt` + 30 days | "Supporter license ended on 20 Dec 2027" with Renew…; same quiet marking as Unregistered |
| Not valid | Bad signature, unknown `kid` or `v` | "This license can't be read" with the reason; treated as Unregistered |

Nothing else changes in any state.

## The Worker: `glaze-licenses`

Cloudflare Worker + D1 + Email Service binding (`send_email`), in `apps/license-server/`
(TypeScript, Wrangler). Hostname to be decided (for example `licenses.<glaze domain>`).

### Endpoints

| Route | Does |
|---|---|
| `GET /buy/:plan` | 303 to a checkout on `CHECKOUT_PROVIDER`; success URL is `/thanks` |
| `GET /thanks?…` | Looks up the checkout with the provider's API, issues the license if the webhook hasn't yet, shows the token with an **Open in Glaze** button (`glaze://license?token=…`) and a copy button |
| `POST /webhooks/stripe` | Verifies, records the event, normalizes it, applies it |
| `POST /webhooks/polar` | Same for Polar; only if the fallback is ever used |
| `POST /v1/refresh` | Body: a token. Verifies it, returns the newest token for that `lid` (204 if nothing newer) |
| `POST /recover` | Body: email. Emails every license for that address. Same answer whether or not it exists; rate-limited |
| `POST /manage` | Body: email. Emails a one-time link (15 min) that opens the provider's customer portal |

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
  | { kind: "ended"; eventId: string; subscriptionRef: string }
  | { kind: "refunded"; eventId: string; subscriptionRef: string };
```

`paid` creates the license on the first payment for a subscription, or moves `paid_through`
forward on a renewal, then emails the new token ("Thanks, here is your license for another
year"). `ended` and `refunded` only mark the row; the token the person holds keeps working
offline until its own `pt`, and refresh stops extending it.

Plans map to provider ids in Wrangler vars: `STRIPE_PRICE_PERSONAL`, `STRIPE_PRICE_FAMILY`
(and `POLAR_PRODUCT_*` only for the fallback). Checkout sessions are created with Managed
Payments turned on; the exact Checkout parameter is in Stripe's Managed Payments docs.

### D1 tables

```sql
licenses (lid TEXT PRIMARY KEY, plan TEXT, seats INT, display_name TEXT, email TEXT,
          provider TEXT, customer_ref TEXT, subscription_ref TEXT UNIQUE,
          paid_through TEXT, status TEXT,  -- active | ended | refunded
          created_at TEXT, updated_at TEXT)
events   (provider TEXT, event_id TEXT, received_at TEXT, PRIMARY KEY (provider, event_id))
logins   (token_hash TEXT PRIMARY KEY, email TEXT, expires_at TEXT)  -- /manage links
```

Webhooks are idempotent through `events`. `/thanks` and the webhook can race; both upsert on
`subscription_ref`, so whichever comes first creates the license and the other is a no-op.

### Running it

- Secrets: `LICENSE_SIGNING_KEY_<kid>`, `STRIPE_WEBHOOK_SECRET`, `STRIPE_KEY` (a restricted
  key limited to Checkout, Billing portal, customers, subscriptions and invoices). Polar
  secrets only if the fallback is used.
- Cost: inside Workers Paid ($5/month); Email Service sending needs Workers Paid and is in
  public beta, so keep a fallback (Resend or Postmark) behind the same `sendMail` function.
- Backups: D1 Time Travel, plus a weekly export. If D1 were lost, every token in the wild still
  works offline; only refresh and recovery would need rebuilding from provider data.
- Tests: Vitest with `@cloudflare/vitest-pool-workers`, recorded webhook payloads from Stripe
  test mode (`stripe trigger` and real test Checkout runs), and the shared token vectors.

## The apps

### macOS

- `GlazeCore/License.swift`: parse, verify (CryptoKit `Curve25519.Signing.PublicKey`, macOS
  10.15+, so fine for the macOS 13 target), and the state table above. Pure functions with tests
  from `conformance/license/`.
- Storage: the token as a plain file in Glaze's Application Support folder. It isn't secret, so
  no Keychain.
- `glaze://license?token=…` URL scheme. Opening it shows Settings › License with a confirmation
  ("Add the supporter license for The Bērziņš family?") rather than applying it silently.
- Refresh: only when there is a token and today is within 14 days of `pt` or after it, at most
  once a day, up to `pt` + 90 days; also on **Check License**. The request carries the token and
  nothing else. Any failure keeps the current state.
- **Settings › License** pane (`Form`, `.formStyle(.grouped)`):
  - status as `LabeledContent`
  - Buy Personal… / Buy Family… (open `/buy/:plan` in the browser)
  - Enter License… (sheet with a `TextField`, `.defaultAction` / `.cancelAction`)
  - Manage Subscription… and Find My License… (open the web pages for `/manage` and `/recover`)
- Marking while Unregistered or Ended: the License pane status and one standard menu item at the
  bottom of the menu bar extra ("Unregistered · Support Glaze…"). No launch dialog, no
  countdown, no notification at first; consider at most one reminder a month later.
- Mocks: add the License pane and the menu line to `apps/mocks` as *Future* when work starts.

### Windows and the CLI

The Windows app reads the same token. To keep one verifier for non-Apple platforms, add a small
`glaze-license` Rust crate (`ed25519-dalek`) with `bzclient license status --json`; the
Windows app can call that instead of finding an Ed25519 library for .NET. The CLI and the
self-hosted server show no marking.

## Wording

- Say **Support Glaze**, **Supporter license**, **Unregistered**.
- Never say **Unlock**, **Pro**, **Trial** or **Expired**, and never suggest that a license
  affects Backblaze storage, backups or restores.
- Sales page and terms say plainly: Glaze works fully without a license; the license funds
  development.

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

| # | Item | Priority | Complexity |
|---|---|---|---|
| L1 | Token format, signing key, `conformance/license/` vectors, Swift verifier and state machine | P2 | S |
| L2 | `apps/license-server`: Worker, D1, Stripe adapter with Managed Payments, `/buy`, `/thanks`, webhook, email | P2 | M |
| L3 | macOS Settings › License, URL scheme, refresh, menu line; mocks | P2 | M |
| L4 | `/recover`, `/manage` magic links | P2 | S |
| L5 | Polar adapter, only if Managed Payments isn't available to us | P3 | M |
| L6 | `glaze-license` Rust crate and `bzclient license status` for Windows | P3 | S |

## Open questions

- Whether our Stripe account can use Managed Payments (decides between L2 alone and L2 + L5).
- Domain for the Worker and the sales page.
- Prices in USD only, or also EUR (both providers can show local prices).
- Whether to offer a one-time "lifetime supporter" option later; the token format already
  allows it (`pt` far in the future).
- Whether the yearly payment auto-renews by default (more income, more cancellation email) or
  is a one-year payment with a renewal reminder.
