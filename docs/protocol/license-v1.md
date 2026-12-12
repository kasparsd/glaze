# Psss supporter license, format v1

> **This is Glaze's own format. It is not part of the reverse-engineered Backblaze protocol**
> in [spec.md](spec.md), and nothing here touches what Glaze sends to Backblaze. Design
> rationale, pricing and operations: [approach/licensing.md](../approach/licensing.md).

This is the implementer's spec: what a verifier, a refresh client and the license server must do.
Where the reference code is silent, this page says **Unspecified**.

Reference implementations: verifier and signer `apps/license-server/src/token.ts`, server
`apps/license-server/src/{index,licenses}.ts`, macOS app
`apps/glaze-macos/Sources/GlazeCore/{License,LicenseController}.swift`. Both verifiers must give
the same answer for every case in [conformance/license/v1.json](../../conformance/license/v1.json).

## 1. Scope and status

- Format version **1**, token prefix `PSS1`. Owned by Glaze/Psss; one format for every Psss app.
- A license is voluntary: nothing is enforced, so a verifier only decides what an app *shows*.
- **Stability promise:** any token that a release accepted stays readable by every later release
  (same verdict, same fields). A change that would make an old token fail needs a new format
  version (`PSS2`), never a redefinition. Format v1 was redefined once before any release
  (decided 2026-12-12); no such room remains after the first release.
- No production signing key exists yet (`LicenseVerifier.productionKeys` is empty).

## 2. Token encoding

```
token = "PSS1" ‖ base58( payload ‖ signature )
signature = Ed25519( "PSS1" ‖ payload )      -- 64 bytes
```

| Item | Rule |
|---|---|
| Prefix | The four ASCII bytes `PSS1`, case-sensitive |
| base58 | Bitcoin alphabet `123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz`; each leading `0x00` byte is one leading `1`. Decoding is **strict**: a character outside the alphabet, or text that does not re-encode to exactly itself (for example a stray leading `1`), is malformed |
| `payload` | The payload JSON as UTF-8 bytes (section 3) |
| `signature` | Always the **last 64 bytes** of the decoded data; no separator |
| Signed bytes | The ASCII bytes `PSS1` followed by the payload bytes exactly as they appear in the token. Never a re-serialization |
| Whitespace | All whitespace is removed from the text before anything else (JavaScript `\s`: Unicode White_Space plus U+FEFF) |
| Size | After whitespace removal, more than **4096 characters** is malformed. The decoded data must be more than 64 bytes. A typical token is 300-370 characters |
| Public keys | Raw 32-byte Ed25519 keys, **base64url without padding**, strict (canonical) decoding |

## 3. Payload

Compact JSON object, UTF-8. A verifier must not require any key order or exact whitespace, and
**ignores unknown fields**. The signature covers the raw bytes. The server writes keys in the order
below and omits absent optional fields.

| Field | Type | Required | Rule |
|---|---|---|---|
| `v` | number | yes | Must be `1`. See step 6 of section 4 for what any other number means |
| `kid` | string | yes | Signing key id. Any string when reading; it must be in the verifier's key table (section 6) |
| `lid` | string | yes | License id (ULID when the server issues it). Any string when reading. Never the payment provider's id |
| `plan` | string | no | Plan id. If present: matches `^[a-z0-9][a-z0-9-]{0,31}$` |
| `products` | array of string | yes | 1 to 16 entries, each `"*"` (every Psss app) or an id matching `^[a-z0-9][a-z0-9-]{0,31}$` (Glaze: `backups`). Never a display name |
| `seats` | number | no | If present: a non-negative integer no larger than 2^53 - 1 (`Number.isSafeInteger`). Display only |
| `to` | string | no | If present: a string, any content. The server writes a display name with control characters removed, whitespace collapsed and at most 64 characters. Display only |
| `email` | string | no | If present: 3 to 254 UTF-16 code units and contains `@`. No further syntax check. The buyer's login for Find My License and Manage Subscription |
| `iat` | number | no | If present: a non-negative integer no larger than 2^53 - 1. Issued at, Unix seconds |
| `pt` | string | yes | Paid through: a UTC day, matches `^\d{4}-\d{2}-\d{2}$` (ASCII digits) and is a real calendar date (`2027-13-45` and `2027-02-30` are malformed; `2028-02-29` is fine) |

Notes:

- An optional field that is **present with the wrong type, including `null`, makes the token
  malformed**; absent is fine.
- A payload that starts with a UTF-8 byte order mark is malformed (the bytes are not stripped).
- `seats` and `iat` outside the range above (negative, fractional, or above 2^53 - 1) make the token
  malformed in both verifiers. A number such as `1.0` or `1e2` counts as the integer it equals.
- Because `pt` is always a real date, adding the grace period to it cannot fail for a verified token.
- **Unspecified:** duplicate keys in the payload JSON. JavaScript and Foundation both take the last
  one; Foundation's `JSONSerialization` cannot report duplicates without a custom parser, so
  neither verifier rejects them and nothing is tested. Issuers must not write them.
- The server computes `pt` from the provider's paid period; apps never add the grace period to
  it in the token, only when computing the state.

Example (shown wrapped; the real payload is one line, in this key order):

```json
{"v":1,"kid":"2027a","lid":"01JFZK9A1B2C3D4E5F6G7H8J9K","plan":"family","products":["backups"],"seats":6,"to":"The Bērziņš family","email":"jane@example.com","iat":1765500000,"pt":"2027-12-20"}
```

## 4. Verification algorithm

Input: a token string and the key table (`kid` to public key). Output: a payload or one failure.
Run the steps in this order; the first that fails decides.

| # | Step | Failure |
|---|---|---|
| 1 | Remove all whitespace. If longer than 4096 characters, or it does not start with `PSS` | `malformed` |
| 2 | Look at the 4th character. If it is a digit `2`-`9` | `unsupported_version` (a newer format; the app says to update) |
| 3 | If the 4th character (or its absence) is anything other than `1` | `malformed` |
| 4 | Take the text after `PSS1`. If empty, not strictly canonical base58, or decodes to 64 bytes or fewer | `malformed` |
| 5 | Split off the last 64 bytes as the signature. Decode the rest as strict UTF-8 and parse as JSON. A payload that fails to decode or parse, or that starts with a UTF-8 byte order mark (U+FEFF, bytes `EF BB BF`), or is not a JSON object, or has no numeric `v` | `malformed` |
| 6 | If `v` is a number other than 1 | `unsupported_version` (checked before the other fields, so a future payload with new field rules is still "newer", not "damaged") |
| 7 | Validate the fields of section 3 | `malformed` |
| 8 | If `kid` is not a key in the table (own keys only; inherited object properties do not count) | `unknown_key` |
| 9 | Verify the Ed25519 signature over `PSS1` ‖ payload bytes with that key. A key that does not decode, or a signature that does not verify | `bad_signature` |
| 10 | Otherwise | valid: the payload, reduced to the known fields |

The step order is also listed in the conformance file (`check_order`, `check_order_note`).

## 5. Product coverage and states

A valid token **covers** an app when `products` contains `"*"` or the app's product id. Dates are
UTC days written `YYYY-MM-DD` and compared as text.

```
graceEnd = pt + 30 days            (calendar days, UTC; GRACE_DAYS = 30, graceDays = 30)
```

| State | When | Evaluated in this order |
|---|---|---|
| `unregistered` | No token | 1 |
| `not_valid` | A token exists and verification failed (any reason) | 2 |
| `other_app` | Valid, but does not cover this app's product id | 3 |
| `supporter` | Valid, covers this app, and `today <= graceEnd` | 4 |
| `ended` | Valid, covers this app, and `today > graceEnd` | 5 |

- `today` is the **UTC date** of the current instant, not the local date.
- The comparison is **inclusive**: on `pt` and through `pt + 30 days` the state is `supporter`.
  Example: `pt` 2027-12-20 is `supporter` on 2028-01-19 and `ended` on 2028-01-20.
- The grace period is applied by the reader, never by the server.
- Only `supporter` removes the "Unregistered" marking; every other state shows it. Nothing else changes in any
  state (nothing is enforced).
- `other_app` is checked before expiry: a license for another app is `other_app` whatever its date.

## 6. Keys

| Key id (`kid`) | Where | Use |
|---|---|---|
| production keys, for example `2027a` | `LicenseVerifier.productionKeys` (apps), `LICENSE_PUBLIC_KEYS` (server) | None exist yet |
| `staging` | Public key `EiReYyeE9p_QhAjNrcEcK9dbk6iXDG328r5xe5UjKMA`, built into the macOS app only under `GLAZE_TEST_LICENSES` | The staging Worker `my.staging.psss.app`. **Test builds only**; a release build contains neither the key nor the URL override. Trusted only while the staging or a local server URL is set |
| `test` / `other` | `public_keys` and `test_seeds_hex` in the conformance file | RFC 8032 test keys. They must never be in a production key table (a Swift test checks this) |

- **Key id format:** the server's refresh endpoint requires each id in `kids` to match
  `^[a-z0-9][a-z0-9-]{0,31}$`. `npm run keygen -- <kid>` creates ids of 1-16 characters of
  `a-z`, `0-9`, `-` (default: the year and `a`, for example `2027a`). **Unspecified:** a reader does
  not check `kid` against that pattern, only against its table.
- **One key table for every Psss app.** Each app has the same public keys. Private keys stay in
  the Worker secret `LICENSE_SIGNING_KEY`: one private Ed25519 JWK carrying its `kid`, or a JSON
  array of them, **newest first**. Each `kid` must be unique and must be in `LICENSE_PUBLIC_KEYS`
  with the same public key, or every token-issuing path fails with 500.
- **Signing:** the first key is the **current** key; the thanks page, emails and recovery always
  sign with it.

Rotation:

1. Create the key (`npm run keygen -- <new kid>`); add its public half to `LICENSE_PUBLIC_KEYS`.
2. **Apps first:** ship the new public key in an app update, on every platform's key table, before
   the server signs with it.
3. Put the new private JWK first in `LICENSE_SIGNING_KEY`, older ones after it.
4. Refresh picks the newest configured key whose `kid` is in the app's `kids` (section 7), so an
   older app still gets a token it can verify.
5. Remove an old private key only when no supported app version trusts only it.

**Retiring a leaked key:** ship an app update that drops its `kid`. Those apps then report
`unknown_key` for tokens signed with it and, because their `kids` no longer names it, refresh
returns a token signed with a key they still have.

## 7. Refresh: `POST /v1/refresh`

Host `https://my.psss.app`. Rate limit 30 a minute per client IP.

Request, `application/json`:

```json
{"token": "PSS1...", "kids": ["2027a", "2027b"]}
```

- `token`: a string of at most 2048 characters (the check is on the raw string, before whitespace
  removal).
- `kids`: optional; at most 16 strings each matching the key id pattern. The macOS app sends the
  sorted ids of the keys it trusts, and nothing else.

Server steps: validate body and `kids`, verify the token against `LICENSE_PUBLIC_KEYS`, find the
license by `lid`, choose the signer (the newest configured key whose `kid` is in `kids`; the
current key when `kids` is absent), then compare. The reply is **newer** when any holds: the
license's `paid_through` is later than the token's `pt`; the token's `kid` differs from the chosen
signer's; or the license's name, email, plan, seats or products differ from the token's
(products compared as an ordered list).

| Status | Body | Meaning |
|---|---|---|
| 200 | `{"token": "PSS1..."}` | A newer token, signed with the chosen key |
| 204 | none | Nothing newer; **or** `kids` names no configured key (nothing the app could read) |
| 400 | `{"error":"malformed"}` | Body not JSON, `token` not a string or over 2048 characters, or `kids` invalid |
| 400 | `{"error":"<reason>"}` | The token failed verification; the reason is the section 4 failure: `malformed`, `unsupported_version`, `unknown_key` or `bad_signature` |
| 404 | `{"error":"unknown_license"}` | No license with that `lid` |
| 429 | `{"error":"rate_limited"}`, header `retry-after: 60` | Rate limited |
| 500 | text | Server fault, including a signing-key configuration mismatch |

JSON responses carry `cache-control: no-store`.

What a client does (`HTTPLicenseRefresher`, `LicenseController`):

| Response | Client |
|---|---|
| 200 with a `token` string | Verify it with the app's verifier. If it equals the stored text, nothing changed. If it is valid, covers this app, has the stored `lid` and a `pt` not earlier than the stored one, **replace** the stored token and re-evaluate. Otherwise (unreadable, another key, newer format, other app, another license, an earlier `pt`) keep the old one and report "can't use" |
| 204 | **Keep**; up to date |
| 200 without a string `token` | Treated as a failed attempt (retry later) |
| 4xx except 408 and 429 (in practice 400, 404) | A **rejection**: keep the license, and for Check License say "The license server doesn't know this license". Nothing is deleted or marked in storage |
| 408, 429, 5xx, other statuses, network errors, timeouts (20 s) | **Retry later**: keep the license; Check License says "Couldn't reach the license server" |

The background refresh never changes the displayed state on any failure and never shows a message.

When the app calls it:

- Automatically only when a token is stored, and today (UTC) is from `pt - 14 days` to `pt + 90
  days` inclusive, and the last attempt (successful or not) was more than 24 hours ago. The app
  checks about once a day while running and at launch.
- **Check License** calls it at once, regardless of schedule.
- Every attempt records its time before the request is sent.

**Accepting a refreshed token.** A client replaces the stored token only when the new one (a) verifies,
(b) covers this app, (c) has the same `lid` as the stored token, and (d) has a `pt` not earlier than
the stored `pt` (equal is fine: a re-signed copy). The stored token must itself verify. Anything else
is "can't use": keep the stored token and, for Check License, say so.

## 8. Links

| Link | Format |
|---|---|
| App link | `<scheme>://license?token=<percent-encoded token>`; Glaze's scheme is `glaze`. Built with `encodeURIComponent` |
| Page link (emails) | `https://my.psss.app/license?apps=<ids>#<token>`. `ids` is the license's `products`, each percent-encoded, comma-separated (`*` for all). The token is in the **fragment**, so it never reaches the server or its logs |
| Page behaviour | `GET /license` returns a static page. It reads the token from the fragment (percent-decoded, whitespace removed) and makes an **Add to <app>** link per app in `apps` (unknown ids ignored; no `apps` means every app in the catalog) pointing at the app link. It shows a Copy License button too |
| Thanks page | `GET /thanks` shows the app links directly |

Emails link to the https page because mail clients strip custom-scheme links.

How the macOS app handles `glaze://license?token=…` (`LicenseController.receive`):

1. Ignore any other URL (scheme and host compared case-insensitively). Take the first `token`
   query item, percent-decoded and trimmed.
2. Verify it. Clear any earlier error, result and pending link.
3. **Add at once** (store it, show "License added from the link you opened.") when it is valid,
   covers this app, **and** one of these holds:
   - no stored license counts: none stored, the stored token is unreadable, or it is for another
     app;
   - the stored license is a supporter or ended one and the link has the **same token text**, or
     the **same `lid`** with `pt` equal to or later than the stored `pt` (the same license,
     renewed or re-issued: every visit to the thanks page signs a fresh copy).
4. Otherwise nothing is replaced. The token waits as a pending link: the License field is filled and
   a note asks "Add it to replace the current license?" until the person presses Add License.
   A link that is unreadable, or valid but for another app, also waits, so the pane can say why.
5. Settings › License is brought to the front.

A token pasted into the License field is stored only when valid and covering this app; a valid
license whose year has ended is accepted.

## 9. Conformance

[conformance/license/v1.json](../../conformance/license/v1.json), generated by
`apps/license-server/scripts/vectors.ts` (`npm run vectors` in `apps/license-server`; signatures
are deterministic, so reruns give an identical file). Do not edit by hand.

Top-level keys: `description`, `format`, `check_order`, `check_order_note`, `state_order`,
`grace_days` (30), `public_keys` (kid to base64url key, `test` only), `test_seeds_hex`, `tokens`,
`states`.

- **`tokens[]`**: `{name, token, expect}`. `expect` is `{"ok": true, "payload": {...}}` (the
  payload has exactly the known fields, absent optionals omitted) or `{"ok": false, "reason":
  "malformed" | "unsupported_version" | "unknown_key" | "bad_signature"}`. Run the verifier on
  `token` with `public_keys` and compare the whole result. There are 47 token cases and 10 state cases (including byte order mark, integer range and impossible-date cases).
- **`states[]`**: `{name, token (or null), product, today, state}`. Verify `token` (or none), then
  compute the state for `product` and the UTC day `today`; the result must equal `state`
  (`unregistered`, `not_valid`, `other_app`, `supporter`, `ended`). The Swift test also checks that
  the marking shows for every state except `supporter`.

**Every verifier must pass every case.** Current runners: `apps/license-server/test/token.test.ts`
(`cd apps/license-server && npm test`) and `LicenseVectorTests` in
`apps/glaze-macos/Tests/GlazeCoreTests/LicenseTests.swift`.
