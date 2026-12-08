# Self-hosting: sign-in modes

Goal: anyone can run their own glaze server and point clients at it. Clients never change:
they always speak the real sign-in protocol (`b2_create_session` → `b2_present_credentials` ×N,
challenge loop). What changes is **who the server lets in**, selected by `BZ_AUTH_MODE`.

| Mode | For | Accounts | Second factor |
|---|---|---|---|
| `owner` (default) | personal self-hosting: one person, their machines | exactly one, the owner | optional real TOTP |
| `replica` | a faithful stand-in for Backblaze's login service: testing clients, multi-user hosting | many, provisioned by an admin (or open signup) | per user: none, TOTP or SMS (simulated) |

Both modes end in the same place: an authenticated session bound to one `accountId`.
Everything after sign-in (host registration, write tokens, uploads, restore) is shared and
already isolated per account and per host (hguid). So `owner` is not a weaker server, just one
with a single account. Every prefix (backup) of every machine is its own host, isolated from
the others.

## Shared protocol rules (both modes)

From the production capture (`docs/protocol/capture-log.md` §1, `api-verification.md` §1, §7):

- `POST /b2api/v1/b2_create_session`
  - Body `{identity:{identityType:"accountEmail", email}, clientInfo:{deviceName, clientType}}`.
  - `clientInfo` (an object) is **required**. `infoRequested` is **rejected** (400 `bad_request`).
  - Response: `{authToken, apiUrl, challenge:"password", isAuthenticated:false, sessionExpires}`.
  - It never reveals whether the email exists: unknown emails still get a session and a
    password challenge, and fail at the password step.
- `POST <apiUrl>/b2api/v1/b2_present_credentials`
  - Body `{credentials:{credentialsType, password|code|resendCode}, infoRequested?, authToken}`.
  - Challenge progression is server-driven. A wrong secret answers **200** with
    `credentialProblem: {type, message}` and the **same** challenge (it does not advance).
  - Success answers
    `{authToken, apiUrl, isAuthenticated:true, clientToken, scope:[{scopeType:"signedIn"}], sessionExpires, info:{accountProfile}}`.
    `accountProfile` = `{accountId, clusterNum, enabledServices:["backup"], memberOfGroupId:null, authSetting}`.
    `info` is included when `infoRequested` contains `"accountProfile"`. For compatibility,
    always include it.
- Token formats: `authToken` = `5_<clusterNum>-<uuid>_<epochSeconds>_<random>`;
  `clientToken` = `ct_1_<random>`. Either may authorize `at_install_time_add_host` (Backblaze
  sends `5_000-<clientToken>`-style values; glaze clients send the `authToken`).
- Session TTL ~44 h (`sessionExpires`, epoch ms). Expired or unknown token → 401
  `{status:401, code:"bad_auth_token", message}`.
- **Brute-force limit:** 5 wrong answers in one session invalidate it (401 on the next call).
  10 wrong passwords for one account within 15 minutes lock password sign-in for 15 minutes,
  answered as `credentialProblem:{type:"locked"}`.
- In owner mode the password-lockout counter is a single key, so anyone who can reach the
  server can lock **new** sign-ins for 15 minutes at a time. Registered hosts keep backing up
  (refreshing a write token needs no sign-in), so this is a nuisance, not an outage. Keep the
  server behind TLS and, ideally, a VPN or allow-list.
- `/debug/state` exists only with `BZ_DEBUG=1`.
- Secrets are stored as scrypt hashes with a per-user salt and compared in constant time.
  Neither TOTP secrets nor password hashes ever appear in `/debug/state` or logs.

## `owner` mode: personal self-hosting

- One account. The email the client types is accepted as-is: a single-tenant server has no
  directory to look it up in. If `BZ_OWNER_EMAIL` is set, only that email is accepted; any
  other gets `credentialProblem` at the password step, never at `create_session`.
- **Password**, in order of precedence:
  1. `BZ_OWNER_PASSWORD`, or `BZ_OWNER_PASSWORD_FILE` (Docker/Kubernetes secrets).
  2. Otherwise, on first start the server **generates** a password (e.g. `glz-xxxx-xxxx-xxxx`),
     stores only its hash, and prints it **once** to stdout in a clearly marked banner. That
     is the "claim your server" moment, as with Plex or Jupyter. It is never shown again; rotate
     with the admin CLI.
  3. When an env password is set, it wins over a stored generated one, and the server uses
     the env value's hash.
- **Second factor (optional):** `BZ_OWNER_TOTP_SECRET` (base32), or enrolled via the admin CLI
  (secret stored server-side). When present, the password step advances to `challenge:"totp"`,
  verified with RFC 6238 (SHA-1, 6 digits, 30 s step, ±1 step window). A code can't be
  replayed within its window.
- `authSetting` reports `"totp"` or `"none"`.

## `replica` mode: faithful multi-user login service

- Users are provisioned with the admin CLI: email, password, `clusterNum` (default `000`),
  and second factor `none | totp | sms`. With `BZ_OPEN_SIGNUP=1` the first sign-in for an
  unknown email creates the user with that password and no second factor (dev convenience;
  off by default).
- Second factor per user:
  - `totp`: as in owner mode, per-user secret.
  - `sms` (simulated): the challenge is `"sms"`. The code is only "sent" when the client
    presents `{credentialsType:"sms", resendCode:true}`, as in production. That generates a
    6-digit code (valid 10 min, single use), answers 200 with the same `sms` challenge, and
    delivers the code to the **dev outbox**: one JSON line appended to
    `$BZ_DATA_DIR/sms-outbox.jsonl` (`{to, code, at}`) plus a log line. A code presented
    before any `resendCode` is a `credentialProblem`.
- `apiUrl` is the server's public URL (`BZ_PUBLIC_URL`); `clusterNum` comes from the user.
- `authSetting` reports `"none"`, `"totp"` or `"smsSevenDays"` (production's value for SMS).

## Admin CLI (`npm run admin -w @glaze/emulator -- <command>`)

In Docker: `docker compose exec glaze node scripts/admin.ts <command>`.

Operates directly on `$BZ_DATA_DIR` (run it with the server stopped or not; state writes are
atomic and the server re-reads auth state on each sign-in).

```
owner set-password [--password <p>]     # prompt if omitted; replaces the generated one
owner totp enroll                       # prints secret + otpauth:// URI (for an authenticator app)
owner totp disable
users add <email> [--password <p>] [--cluster 000] [--factor none|totp|sms] [--phone <n>]
users list                              # email, accountId, cluster, factor (no secrets)
users passwd <email> [--password <p>]
users totp <email>                      # (re)enroll; prints secret + otpauth:// URI
users remove <email>
```

## Out of scope (deliberately)

- Web UI, email verification, password reset by email, OAuth/SSO.
- Splitting login onto its own host. The protocol allows it (`apiUrl` can point anywhere), but
  write tokens are minted by the control plane and checked at the pod, so one process owns
  the state. Revisit with a real database.
