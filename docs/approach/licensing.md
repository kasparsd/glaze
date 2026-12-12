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
and there is no second vendor account to run. Reconfirmed at Stripe account setup: "Let us
handle it" (Managed Payments) rather than "Pick what you need". Stripe allows changing this
later, and the Worker switches with `STRIPE_MANAGED_PAYMENTS`; without it we would be the seller
(EU VAT through OSS, UK VAT from the first sale, our own receipts and disputes) to save about
30¢ on a $9 sale. Ask Stripe how existing subscriptions move before ever switching.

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
- Readers require only `v`, `kid`, `lid`, `products` and `pt`. `plan`, `seats`, `to`, `email` and `iat` are
  optional display fields, checked only when present (same rules as when required), and a
  reader shows what it has. **Unknown fields are ignored**, and the signature covers the raw
  payload bytes as signed. Format v1 had shipped nowhere when this was decided, so it was
  redefined rather than versioned. The server still writes every field.
- A typical license is about 310 characters.

Payload, compact JSON:

```json
{"v":1,"kid":"2026a","lid":"01JF…","plan":"family","products":["backups"],"seats":6,"to":"The Bērziņš family","iat":1765500000,"pt":"2027-12-20"}
```

| Field | Meaning |
|---|---|
| `kid` | Which signing key. The app has a table of public keys by `kid` |
| `lid` | Our license id (ULID). Never the provider's id |
| `plan` | Optional. Plan id from the catalog (`[a-z0-9-]`), shown in the app |
| `products` | The apps it covers: stable product ids such as `backups`, never display names, or `["*"]` for every Psss app, including later ones |
| `seats` | Optional. Shown in the app; not enforced |
| `to` | Optional. Display name: the Stripe customer name (cleaned, "Supporter" when there is none) |
| `email` | Optional. The buyer's full email address (3–254 characters, contains `@`), from the license's stored email. It is the login for Find My License and Manage Subscription, so the apps show it to remind people which address they bought with. It travels wherever the license text does (pasted into bug reports, forwarded emails); accepted, because it is the buyer's own address and the buyer chooses where the license goes. It also discourages posting a license publicly: doing so publishes the buyer's address, which fits an honor system better than any check would (decided 2026-12-12). A reader refuses a present `email` that breaks these rules, like any other bad optional field |
| `iat` | Optional. Issued at |
| `pt` | Paid through (end of the paid year). The app adds the grace period, not the server |

- Signing key: Ed25519 (Web Crypto in Workers; CryptoKit on macOS; `ed25519-dalek` in Rust).
  Kept as a Worker secret. Separate from the Sparkle update key.
- Rotation: ship the new public key in an app update first, then start signing with the new
  `kid` ([Rotating the signing key](#rotating-the-signing-key)). To retire a leaked key, drop its
  `kid` from the app; supporters get a new token by refresh.
- One signing key for every Psss app; each app has the same public key table.
- Each app has a fixed product id (Glaze: `backups`). Renaming an app changes its display name
  in `PRODUCTS`, never its id.
- Test vectors (valid, with and without `email`, a payload with only the required fields, an unknown extra field, bad
  signature, unknown `kid`, future `v`, missing or bad `products` and `pt`, bad optional fields, and
  the states below for one-app and all-apps licenses) live in `conformance/license/v1.json`, and
  every verifier runs them.

### App states

| State | When | What shows |
|---|---|---|
| Unregistered | No token | "Unregistered" in Settings › License and one line in the menu |
| Supporter | Valid token, today ≤ `pt` + 30 days | "Supporter license", "Family, through 20 December 2027 · The Bērziņš family" (a token without a plan or name reads "Supporter license, through 20 December 2027"). No marking |
| Ended | Valid token, today > `pt` + 30 days | "Supporter license ended", "It ran until 20 December 2027"; same quiet marking as Unregistered, and the Support Glaze buy buttons show again (there is no separate Renew… button) |
| Other app | Valid token whose `products` has neither this app's id nor `"*"` | "This license is for another app"; treated as Unregistered |
| Not valid | Bad signature, unknown `kid` or `v` | "This license can't be read" with the reason; treated as Unregistered |

Nothing else changes in any state.

## The Worker: `psss-licenses`

Cloudflare Worker + D1 + Email Service binding (`send_email`), in `apps/license-server/`
(TypeScript, Wrangler). It could move to its own repository later; nothing in it depends on
Glaze. Hostname: `my.psss.app` (decided 2026-12-12; links read `my.psss.app/buy/family`). The
email sender stays `thanks@psss.app`. Locally it runs at `my.psss.localhost:8787`, with a
stand-in for the site at `psss.localhost:8787` (`apps/license-server/README.md`, "Local").
Staging is a separate Worker at `my.staging.psss.app`, with a site stand-in at
`staging.psss.app`, its own database, Stripe sandbox and a staging signing key (README,
"Staging"). The macOS app talks to `my.psss.app`. Only a test build (`make mac-build-test`, or a
debug build such as `swift run`) can be pointed at a `*.localhost` server or
`https://my.staging.psss.app`: the override and staging's public key are compiled only under
`GLAZE_TEST_LICENSES`, so release builds contain neither, and in a test build the key is trusted
only while the override is set.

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
| `GET /license?apps=<ids>#<token>` | The page emails link to. The token stays in the URL fragment, so it never reaches the server; `apps` lists the covered app ids (`*` for all, unknown ids ignored, none means every app in the catalog) and picks the **Add to <app>** buttons, so the page doesn't decode the token |
| `POST /webhooks/stripe` | Verifies, records the event, normalizes it, applies it |
| `POST /webhooks/polar` | Same for Polar; only if the fallback is ever used |
| `POST /v1/refresh` | Body: `{"token": …, "kids": [...]}`. Verifies the token and returns the newest token for that `lid` (204 if nothing newer; newer means a later `pt`, a different signing key, a new name or email, or a changed plan or apps). `kids` (optional, at most 16 key ids) lists the keys the app can verify: the answer is signed with the newest configured key among them, with the current key when `kids` is absent, and a `kids` that names no configured key gets 204. A malformed `kids` is 400. "Different signing key" is measured against that chosen key |
| `POST /recover` | Body: email. Emails every license for that address. Same answer whether or not it exists; 3 per address per hour, and no `mail_log` row for an address without a license |
| `POST /manage` | Body: email. Emails a one-time link (30 min) that opens the provider's customer portal; one link per billing account when the address has several (bought twice, or another buyer typed this address at checkout), each labelled with its licenses |
| `GET`/`POST /manage/open` | GET only shows a button (mail scanners fetch links); POST uses the link up and redirects to the portal |

A token is not a secret and is never enough to manage a subscription: `/manage` always goes
through the buyer's email.

**Emails link to the https `/license` page, not to `glaze://`.** Gmail and other clients strip
custom-scheme links, so the email's primary link ("Add to Glaze") opens `/license?apps=…#<token>`,
whose button opens the app; the token is also in the email to paste. The `/thanks` page, which is
a browser page, still has the `glaze://` buttons directly.

**Rate limits (per IP, Workers Rate Limiting):** `POST /recover` and `POST /manage` 5 a minute,
`GET /buy/*` 10 a minute (each creates a Stripe session), `POST /v1/refresh` 30 a minute. Over the
limit answers 429 (a short page, or `{"error":"rate_limited"}`). On top of that, 3 emails per
address per hour. Details in the server README.

**CSP:** every page sends `form-action 'self'`; only the `/manage/open` button page adds
`https://billing.stripe.com`, because browsers apply `form-action` to the redirect the POST ends
in (Chrome blocked the hop to Stripe's portal otherwise). Worker logs keep request URLs without
query strings, since `/manage/open?t=` and `/thanks?session_id=` carry one-time secrets.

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
mail_log (email TEXT, kind TEXT, sent_at TEXT)  -- emails really sent on request, for the per-address limit
```

Webhooks are idempotent through `events`. `/thanks` and the webhook can race; both upsert on
`subscription_ref`, so whichever comes first creates the license and the other is a no-op.

### Running it

- Secrets: `LICENSE_SIGNING_KEY` (a JWK carrying its `kid`, or a JSON array of them, newest first), `STRIPE_WEBHOOK_SECRET`, `STRIPE_KEY` (a restricted
  key limited to Checkout, Billing portal, customers, subscriptions and invoices). Polar
  secrets only if the fallback is used.
- Cost: inside Workers Paid ($5/month); Email Service sending needs Workers Paid and is in
  public beta, so keep a fallback (Resend or Postmark) behind the same `sendMail` function.
- Backups: D1 Time Travel, plus a weekly export. If D1 were lost, every token in the wild still
  works offline; only refresh and recovery would need rebuilding from provider data.
- The signing keys are checked before first use: every `kid` in `LICENSE_SIGNING_KEY` must be in
  `LICENSE_PUBLIC_KEYS` with the same public key, or every path that issues a token fails with a
  500 and an error in the log.

#### Rotating the signing key

`LICENSE_SIGNING_KEY` may be a JSON array of private JWKs, newest first. The first is the
current key: the thanks page, emails and recover always sign with it. `POST /v1/refresh` signs
with the newest configured key whose `kid` is in the app's `kids`, so an app that doesn't know
the new key yet still gets a token it can read.

1. `npm run keygen -- <new kid>`; add its public key to `LICENSE_PUBLIC_KEYS`.
2. Ship the new public key in an app update (every platform's key table) before using it.
3. Put the new private JWK first in the array secret and keep the old ones after it. Supporters on
   updated apps get the new key at their next refresh; those on older apps keep getting the old
   key, which their app still trusts.
4. Keep an old private key for as long as app versions that trust only it are supported; then
   remove it from the secret (and its `kid` from `LICENSE_PUBLIC_KEYS` once no app needs it).
5. Keep an offline backup of every production private key. Losing one means supporters on apps
   that trust only it can't be re-signed for them.

A leaked key is retired by an app update that drops its `kid`: the apps stop trusting tokens signed
with it, and the next refresh (with `kids` no longer naming it) signs with a key they still have.
- A plan change inside a paid year (Stripe moves the subscription to another price) updates the
  license row's plan, apps and seats without moving `paid_through` and without an email; the
  next refresh carries the change.
- Tests: Vitest in `workerd` (`@cloudflare/vitest-plugin`) with a fake Stripe API, a fake email
  binding and fake rate limiters, 99 tests including the shared token vectors. Before launch, a
  full run in Stripe test mode.

## The apps

### macOS

- `GlazeCore/License.swift`: parse, verify (CryptoKit `Curve25519.Signing.PublicKey`, macOS
  10.15+, so fine for the macOS 13 target), and the state table above with Glaze's product id
  `backups`. Pure functions, tested against every case in `conformance/license/v1.json`.
- `GlazeCore/LicenseController.swift`: storage, refresh and what the interface reads. Enter
  License refuses a token that can't be read or that covers other apps only, so a wrong paste
  isn't saved; a valid license whose year has ended is accepted. Check License says what
  happened: "Up to date. Paid through …", "License renewed through …", or an error ("Couldn’t
  reach the license server", or, for a 4xx answer such as 404, "The license server doesn’t know
  this license"; the license is unchanged either way). The state is worked out again
  about once a day, so a Mac that stays on moves from supporter to ended without a relaunch.
- Test servers: `LicenseLocalServer` (a `*.localhost` server, or the staging Worker with its
  built-in key) is compiled only when `GLAZE_TEST_LICENSES` is defined: debug builds (`swift run`,
  `swift test`) and `make mac-build-test`. A release build made with `make mac-build` has no URL
  override, no local keys and no staging key string; `strings` on it finds none of them.
- Production keys: `LicenseVerifier.productionKeys` is empty until the first key is made with
  `npm run keygen`. Until then every real license reads as "This license can't be read". The
  RFC 8032 test key must never be added; a test checks that.
- Storage: the token as a plain file, `~/Library/Application Support/Glaze/license.txt`. It isn't
  secret, so no Keychain.
- `glaze://license?token=…` URL scheme, opened by the button on the `/license` page. A valid
  token for this app is **added at once** when no license is stored or the stored one doesn't
  count (unreadable, for another app), and the pane says "License added from the link you
  opened." When a supporter or ended license is stored under a different token, nothing is
  replaced: the field is filled and a note asks "Add it to replace the current license?" until
  Add License is pressed. A link that can't be read, or is for another app, fills the field with
  the reason.
- Refresh: only when there is a token and today is within 14 days of `pt` or after it, at most
  once a day, up to `pt` + 90 days; also on **Check License**. The request carries the token and
  `kids`, the sorted key ids the app's verifier trusts (so the server signs with a key the app can
  read), and nothing else. Any failure keeps the current state.
- **Settings › License** pane (`Form`, `.formStyle(.grouped)`):
  - status: a headline and detail text row (not `LabeledContent`) with Check License at its
    trailing edge, and the result of Check License or of a link added at once as a line below
  - Personal, $9 a year… / Family, $18 a year… (open `/buy/:plan` in the browser)
  - an inline License field with Add License; no sheet. It shows while Glaze is unregistered or
    marked, for a link that waits for a yes (see above), and after **Use a Different License…**
    (with Cancel; adding replaces the stored license)
  - Manage Subscription…, Use a Different License…, Remove License… (with a confirmation) in
    one row while a license is stored, and Find My License… (`/manage` and `/recover` open in
    the browser)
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

- The buyer-facing page on how licenses work, what they contain and what we keep:
  [docs/website/supporter-license.md](../website/supporter-license.md) (draft; open items marked).

- A `LICENSE` file for the code (also needed for W5).
- Terms (seats, honor system, refunds), privacy notice (what `/v1/refresh` and `/recover`
  receive), and a support address. With Managed Payments (or Polar) the provider's buyer terms
  cover the sale itself.
- Stripe: confirm Managed Payments eligibility for the Latvian account and turn it on; two
  yearly Prices; Billing portal configuration (cancel allowed; plan switching off unless wanted);
  Smart Retries, failed-payment emails and renewal reminder emails; webhook endpoint to
  `/webhooks/stripe`; the Worker's custom domain `my.psss.app`; a full run in test mode first.
  The checklist is in the server README.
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
