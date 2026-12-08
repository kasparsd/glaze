# Destinations: one app, any backup server

Glaze backs up to a **destination**: Backblaze Personal Backup (the default) or your own Glaze server. Backblaze
is the default in every choice the app offers, but it is one destination among others: screens
read capabilities and never assume it. This page is how that shapes every app, above all setup and sign-in.

Sources: [self-hosting sign-in modes](../approach/self-hosting-auth.md),
[backups and drives](../approach/backups-and-drives.md),
[architecture review](../notes/2026-12-08-architecture-review.md) items 1–2, the emulator's
[own-server loop](../../apps/emulator/README.md), and `bzclient signin --server`.

## What is the same and what differs

The protocol is the same everywhere: `b2_create_session` → `b2_present_credentials` (challenge
loop) → `at_install_time_add_host` → uploads. So most of the app is identical: status, sources,
exclusions, performance, issues. What differs is a short list, and the app reads it from the
destination instead of hard-coding it.

| | Your own Glaze server | Backblaze |
|---|---|---|
| Address | a URL you enter (`backup.example.com`) | built in |
| Accounts | `owner` mode: exactly one; `replica` mode: admin-provisioned | Backblaze account |
| Password | set by the owner, or generated and printed once when the server first starts | Backblaze password |
| Second factor | optional TOTP (`replica`: TOTP or SMS) | SMS or TOTP |
| Create account, reset password | none in the app; the owner uses the server's admin CLI | links to backblaze.com |
| Cost per backup | free | one licence per backup (computer) |
| Restore | **in the app, today**: the client fetches its chunks (`/glaze/v1/get_chunk`), verifies and decrypts them | web-gated: created on backblaze.com, then downloaded. **Blocked for Glaze uploads**, see below |
| What the server can read | file contents never; paths stay in the encrypted catalog (proposed) | contents and paths of files the official client uploads |
| Move to a new computer | future (`adopt`) | inherit backup state |

**Restore on Backblaze is the gap that matters most.** Glaze seals each file's key to its own
host key and keeps it locally. Backblaze stores the ciphertext as an opaque blob and has neither
the key nor a catalog, so its server-side zip restore cannot produce Glaze's files. One path may
fix that without changing the upload format: Backblaze's standalone Restore app downloads stored
chunks directly (`download_b1_files_from_vault`, capture-log), which is what Glaze needs to
decrypt its own files, as it does with `get_chunk`. That flow needs a web session minted through
a sign-in page behind Cloudflare and has not been completed yet. Until one path works end to end,
**files Glaze backs up to Backblaze cannot be restored.** The apps offer no Backblaze restore flow
and say so on Overview and the Restore page. The key and catalog side is specified in
[recovery.md](../approach/recovery.md).

## Capabilities, not brand checks

Screens never test "is this Backblaze?". They read a capability set that comes with the
destination:

```ts
interface Destination {
  kind: 'glaze' | 'backblaze';
  name: string;              // "Home server", "Backblaze"
  url?: string;              // glaze only
  factors: ('totp' | 'sms')[];
  accountLinks: boolean;     // create account / forgot password on the provider's website
  restore: 'direct' | 'web-request' | 'unavailable';
  licencePerBackup: boolean;
  adoptBackup: boolean;      // continue an old computer's backup
  readsPaths: boolean;       // does the server see file names
}
```

A Glaze server describes itself through a small unauthenticated endpoint, proposed as
`GET /glaze/v1/info` → `{product: "glaze", version, name, capabilities}`. A server that does
not answer it, and has the production hostnames, is Backblaze. A server that answers neither is
"not a backup server", which is the most useful error setup can give.

## Setup, step by step

Every desktop setup flow and the iOS sign-in follow this order. Platform steps (Full Disk Access,
tray visibility, the background portal) stay where they are, after sign-in.

1. **Where should your backups go?** Backblaze first and selected, your own server second:
   - **Backblaze** (default). "Use your Backblaze Personal Backup subscription. Each computer
     uses one licence."
   - **Your own server.** "A Glaze server you or someone you trust runs. Free for any number of
     computers. The server can't read your files."
   Continue with the default goes straight to Backblaze sign-in, so the common path is one click
   longer than a Backblaze-only app, not more. A setup link (below) skips this step.
2. **Connect** (own server only). One field, "Server address", that accepts a host name and adds
   `https://`. Connect calls `/glaze/v1/info` and shows the server's name and version before
   asking for anything secret. Problems are answered here, not at the password step:
   - Unreachable: "Can't reach backup.example.com. Check the address, and that the server is
     running."
   - Not a Glaze server: "backup.example.com isn't a Glaze server."
   - Plain `http://`: allowed only for `localhost` and private network addresses, with a
     visible "Not encrypted in transit" note; refused for public addresses.
   - Self-signed certificate (common on home servers): show the SHA-256 fingerprint and ask once
     to trust it. Remember it, and treat a later change as a security issue, not a retry.
3. **Sign in.** Email and password, then the second factor the server asks for:
   - TOTP: a six-digit field with `one-time-code` AutoFill.
   - SMS: an explicit **Text me a code** button. The server only sends a code on that request
     (`resendCode`), so the field must not appear to wait for a text that was never sent.
   - Errors stay generic, because the server never reveals whether an email exists: "That email
     and password don't match." After repeated failures: "Too many attempts. Try again in
     15 minutes."
   - Own server, `owner` mode: under the password field, a disclosure **Where do I find this?**
     "The password the server printed the first time it started, or the one its owner set. To
     reset it, run `glaze admin owner set-password` on the server." No create-account or
     forgot-password links.
   - Backblaze: "Create account" and "Forgot password" open backblaze.com.
4. **Name this computer.** Default: the machine's name. If the account already has a backup with
   that name, offer **Continue that backup** (Backblaze inherit; Glaze `adopt` when it exists) or
   **Start a new one**. On Backblaze, say that a new backup uses another licence.
5. **Save your recovery key** (when recoverability lands; spec: [recovery.md](../approach/recovery.md)). The key that unlocks
   restores lives on this computer; losing the computer must not lose the backup. Show it, let
   people save or print it, and ask them to confirm. Until this exists, Overview carries a
   standing warning: "Your encryption key is only on this computer."
6. **Platform permissions**, then **what to back up**, then **Start backup**, as today.

### Setup links

A Glaze server's first-start banner already prints the generated password once. It should also
print a link, `glaze://connect?server=https://backup.example.com`, and a QR code of it. Opening
the link starts setup at step 3 with the address filled in and checked; the QR code is how the
iOS app adds a server without typing a URL. The password is never in the link. Later option: find
servers on the local network over mDNS (`_glaze._tcp`) and list them under the address field.

## Signed out is rarer than it looks

A registered computer refreshes its write token without signing in, so backups continue after
the ~44 h session expires, and even while sign-in is locked out. The app only asks for the
password when an action needs a session (adding a computer, listing restores on Backblaze,
changing the account). An expired session is not a "signed out" state, not an issue, and
never a reason to stop the status icon from reading "Backed up".

## Settings: Account becomes Destination

The Account pane is renamed **Destination** (macOS: "Destination", Windows/Linux: "Backup
destination") and shows: where backups go (server name and address, or Backblaze), the signed-in
email, second-factor status, the certificate fingerprint for self-signed servers, the server's
version, and for Backblaze the licence and plan. Actions: **Sign out**, and **Move to another
destination…**, which explains that this starts a new backup there, uploads everything again,
and keeps the old one until deleted. Changing destination is never a quiet field edit.

One backup per computer is the default (backups-and-drives §4). A second backup, for example a
copy to Backblaze next to the home server, is an advanced action in this pane later, not part of
setup.

## Status and issues that depend on the destination

| Issue | When | Copy and action |
|---|---|---|
| Server unreachable | own server down, internet fine | "Can't reach Home server. Backups resume when it's back." Distinct from "Offline". |
| Certificate changed | fingerprint differs from the trusted one | error, stops uploads: "Home server's identity changed." Review, Trust, or Sign out. |
| Sign-in locked | 10 wrong passwords in 15 min | only shown during sign-in; backups continue |
| Server storage full | the server refuses uploads for space | open: needs a defined refusal code from the server |
| Restore unavailable | Backblaze, until the engine fix | Restore page explains it; Overview does not claim "Protected" without a restorable backup |

## iOS

- Adding a destination uses the same steps 1–3, plus scanning the server's setup QR code.
- The app can hold more than one destination (Backblaze account and a home server) and lists
  computers per destination. Adding one defaults to Backblaze.
- Open: whether a Glaze server can list an account's computers to the phone (Backblaze does
  this through the account; the emulator has no such call yet).
- Restoring on the phone from a Glaze server needs the computer's key, which only that computer
  has. The phone can list and request; it can restore only once recovery keys exist.

## Copy rules

- The product is Glaze. "Backblaze" appears only as the name of a destination, in text, never
  as a logo, and never in headings like "Sign in to Backblaze" outside that destination's own
  step.
- Neutral words for neutral places: "your backup server", "destination", "account". Not
  "Backblaze account" outside Backblaze-specific copy.
- Licence copy only where `licencePerBackup` is true.

## What changes in the mocks

1. Model: `Destination` with capabilities; fixtures for a home server (`owner` mode, TOTP) and
   Backblaze; a gallery switch for the destination next to the scenario.
2. Setup flows on all platforms gain steps 1–4 (and the step 5 placeholder warning). Backblaze is preselected wherever a destination is chosen, and is the gallery's default destination.
3. Shared `SignIn` and `IosSignIn` become destination-aware: server address and connect,
   TOTP and SMS (with "Text me a code"), generic errors, lockout, per-destination links. Remove
   "Sign in with SSO": nothing in the captured protocol supports it.
4. Account pane → Destination pane, with Move to another destination.
5. Restore page: direct restore for Glaze servers (pick files, choose where, restored and verified
   in the app); for Backblaze, the unavailable explanation until the engine can restore.
6. iOS: add-destination flow with QR, destinations grouping the computers list, restore rules above.
7. Copy: licence lines conditional; Backblaze mentions limited to its destination.

## Open questions

- `/glaze/v1/info`: shape, and whether it may reveal the sign-in mode. Needs a server change.
- Backblaze restore for Glaze uploads: the Restore app's vault chunk download (needs the web
  session behind Cloudflare), or the official key and catalog scheme. Without one, Backblaze is
  write-only for Glaze. This decides whether Backblaze can stay the default destination.
- Server storage-full refusal code and a quota or free-space figure for the Destination pane.
- Listing computers for the iOS app on a Glaze server.
