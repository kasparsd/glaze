# Destinations: one app, any backup server

Glaze backs up to a **destination**: your own Glaze server (fully supported: backup, restore and recovery
are verified end to end in CI) or Backblaze Personal Backup (experimental: it runs alongside the Backblaze
app, and restore of Glaze uploads there is unverified). In the macOS app "My Glaze server" is the first,
preselected choice. Screens read capabilities and never assume either. This page is how that shapes every app,
above all setup and sign-in.

**Source of truth.** The macOS app (`apps/glaze-macos`) and [macos-app.md](../approach/macos-app.md) define
what is implemented: the `destination` field is `glaze` or `backblaze`, `recovery` is `ready`, `not_set_up`,
`unsupported` or `unregistered`, and the destination decides the safety wording (below). Sections here marked
**Future** are design the app doesn't have yet.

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
| Restore | **in the app, today**: the client fetches its chunks (`/glaze/v1/get_chunk`, **transitional**: the official `download_b1_files_from_vault` isn't captured, see [protocol-parity.md](../approach/protocol-parity.md#glaze-only-endpoints-and-behaviours-step-4-review)), verifies and decrypts them | Backblaze's web ZIP restored an official-client upload. Restore for Glaze uploads remains unverified |
| What the server can read | file contents never; paths stay in the encrypted catalog (proposed) | contents and paths of files the official client uploads |
| Recovery key | 32 base32 characters in 8 groups of 4, shown once at setup (`recovery: ready`) | none: `recovery: unsupported` |
| What the app says about status | "Your files are backed up" | "Uploaded to Backblaze … Backblaze app still protects this Mac", never "backed up" |
| Move to a new computer | future (`adopt`) | inherit backup state |

**Backblaze restore for Glaze uploads remains unverified.** The recovered
default-account envelope carries the AES key and IV encrypted to the escrowed RSA
public key. Glaze writes that envelope to both destinations. For a Glaze server the key
is sealed to the backup's own data key instead, which only the client holds. Backblaze can
read chunks written for it using the escrowed private key. The production integration still needs
to establish the required inner records and catalog publication, then demonstrate
restore-tree visibility and byte-exact download for a Glaze upload. The standalone
Restore app's vault response also remains unverified. [Production capture and
restore evidence](../protocol/capture-log.md#8-restore-and-download)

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

A Glaze server could describe itself through a small unauthenticated endpoint, proposed as
`GET /glaze/v1/info` → `{product: "glaze", version, name, capabilities}`. **Not built, and withdrawn
for now:** the project rule is not to invent endpoints (AGENTS.md), and no official call serves
this. It needs evidence of what a server can answer with official calls alone before it comes
back ([protocol-parity.md](../approach/protocol-parity.md#glaze-only-endpoints-and-behaviours-step-4-review)). A server that does not answer it, and has the production hostnames, is Backblaze. A server that
answers neither is "not a backup server", which is the most useful error setup can give.

## Setup, step by step

**Implemented (macOS setup window).** One step per screen, in this order
(`SetupCoordinator.Step`; the app drives `bzclient signin --json`, see [macos-app.md](../approach/macos-app.md)):

1. **Destination.** "Where should Glaze keep your backups?" Two choices, "My Glaze server" first and
   selected, with a field for the server address (an `http(s)` URL with a host; otherwise "Enter the
   address of your Glaze server, starting with https://"), and "Backblaze (experimental — runs alongside
   the Backblaze app)". Backblaze passes `--server production`.
2. **Email.** "Enter the email address of your account."
3. **Password.** A `challenge` of type `password`. A wrong password shows "That password didn't work.
   Please try again." and the same challenge is re-sent, up to 3 attempts; after that the app returns to the email step.
4. **Code.** A second `challenge`: `totp` ("Enter the 6-digit code from your authenticator app"), `sms`
   ("We texted you a code") or `email`.
5. **Folders.** "What should Glaze back up?" Defaults to the home folder; Add Folder… and remove. The app
   records them with `backup --dry-run <folders>` (no upload yet).
6. **Recovery key** (Glaze server only: `recovery: ready`). 8 groups of 4 in two rows of four, Copy, and a
   required "I've saved my recovery key" before Continue. Shown once and never written to disk by the app.
   A Backblaze destination has no recovery key (`recovery: unsupported`), so this step is skipped.
7. **Finishing.** "Looking through your folders…", then "Starting background backups…" (`service install`).
   A failure shows the error and Try Again.
8. **Done.** "Glaze is backing up in the background." The Backblaze variant adds that the Backblaze app keeps
   protecting this Mac.

Not in the macOS flow yet (all **Future**): Full Disk Access and Open at Login steps (the menu offers Open
Privacy Settings… later), naming the computer or continuing an existing backup, a Connect step with
server discovery, and platform setup steps for Windows and Linux.

**Windows, Linux and iOS (not implemented yet).** Their mocks embed the same steps in Settings › Account
(Windows, Linux) or the companion app's sign-in (iOS, which ends after the code: it has no folders or recovery
key), with the same wording and the same recovery key format.

**Future design.** The longer flow below is the earlier design. It stays as the target for server discovery
and richer sign-in, but where it differs from the list above (Backblaze is no longer first or the default, and
the recovery key comes after folders), the implementation wins.

1. **Where should your backups go?** Two choices. The implemented order puts your own server first:
   - **Your own server.** "A Glaze server you or someone you trust runs. Free for any number of
     computers. The server can't read your files."
   - **Backblaze** (experimental). "Use your Backblaze Personal Backup subscription. Each computer
     uses one licence." Runs alongside the Backblaze app.
   A setup link (below) skips this step.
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
5. **Platform permissions**, then **what to back up**, then **Start backup**.

The recovery key (spec: [recovery.md](../approach/recovery.md)) is implemented: it is shown after the
folders step, as above.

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

## Settings: Account becomes Destination (Future)

The macOS app has no Settings window yet; what follows is the design. Today the destination is chosen at
setup and shown on each backup row (a "Backblaze" capsule and the alongside note).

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

Implemented: only the Backblaze rule in the last row and the engine's `unverified` condition. The rest are Future.

| Issue | When | Copy and action |
|---|---|---|
| Server unreachable | own server down, internet fine | "Can't reach Home server. Backups resume when it's back." Distinct from "Offline". |
| Certificate changed | fingerprint differs from the trusted one | error, stops uploads: "Home server's identity changed." Review, Trust, or Sign out. |
| Sign-in locked | 10 wrong passwords in 15 min | only shown during sign-in; backups continue |
| Server storage full | the server refuses uploads for space | open: needs a defined refusal code from the server |
| Restore unavailable | Backblaze, until the engine fix | **Implemented as a state:** the app never says "backed up" for a Backblaze-only destination ("Uploaded to Backblaze"). The Restore page explanation is Future |

## iOS

- Adding a destination uses the same steps 1–3, plus scanning the server's setup QR code.
- The app can hold more than one destination (Backblaze account and a home server) and lists
  computers per destination (Future; the iOS app is not implemented yet).
- Open: whether a Glaze server can list an account's computers to the phone. Backblaze does it
  with `list_b1_computers`. The server has `GET /glaze/v1/hosts` (transitional, used by `recover`)
  and not the official call, because that call's non-empty response isn't captured
  (capture F7, [protocol-parity.md](../approach/protocol-parity.md#glaze-only-endpoints-and-behaviours-step-4-review)).
- Restoring on the phone from a Glaze server needs the computer's key, which only that computer
  has. The phone can list and request; it can restore only once recovery keys exist.

## Copy rules

- The product is Glaze. "Backblaze" appears only as the name of a destination, in text, never
  as a logo, and never in headings like "Sign in to Backblaze" outside that destination's own
  step.
- Neutral words for neutral places: "your backup server", "destination", "account". Not
  "Backblaze account" outside Backblaze-specific copy.
- Licence copy only where `licencePerBackup` is true.

## What the mocks do

Done (they follow the implementation):

1. The state model is the contract's: `destination` `glaze | backblaze`, `recovery` states and health
   conditions (`apps/mocks/src/lib/model/contract.ts`). Fixtures use the contract's example shape, and the
   gallery's **Backblaze alongside** scenario shows the destination rule.
2. One shared setup flow (`screens/SetupFlow.svelte`) with the implemented steps, wording and recovery key
   format, shown in the macOS setup window and embedded in the Windows, Linux and iOS mocks.
   "My Glaze server" is the first choice; Backblaze is experimental. "Sign in with SSO" is gone:
   nothing in the captured protocol supports it.

Future (not built, not in the mocks yet):

3. A capabilities model (`Destination` with `factors`, `restore`, `licencePerBackup`, …), a Connect step
   with `/glaze/v1/info`, TOTP/SMS "Text me a code", lockout and per-destination links.
4. Account pane → Destination pane, with Move to another destination.
5. Restore page: direct restore for Glaze servers; for Backblaze, the unavailable explanation.
6. iOS: add-destination flow with QR, destinations grouping the computers list.
7. Copy: licence lines conditional; Backblaze mentions limited to its destination.

## Open questions

- `/glaze/v1/info`: not built and withdrawn until an official call can serve it (see above).
- Backblaze restore for Glaze uploads: determine the native inner records and
  catalog publication, then verify restore of a single-file and a multi-chunk
  upload. The native Restore app's response format is also open.
- **Local decryption for Backblaze restores.** Backblaze's web, ZIP and USB restores
  need the private key on its servers (REPORTED, [spec §6](../protocol/spec.md#6-restore-read-direction)).
  If native vault downloads (`download_b1_files_from_vault`) return the encrypted chunks,
  Glaze can decrypt locally and never hand over the key. That would make restore on this
  destination as private as on a Glaze server.
- **Version ageing on Backblaze.** The client's author says Backblaze builds a file's
  history from uploads that share its fileId, and ages out old versions when a fileId's
  contents are replaced. Glaze's uploads now reuse each path's fileIds and are planned as
  the stock client plans them (whole small files batched, 10 MiB parts), on both destinations. Pruning also reads the uploaded `bz_done`, which Glaze writes
  locally but doesn't yet publish, so older versions may still never expire there. Until that is settled the
  local index keeps them, since restore may still need them. The takeover verification checks
  this ([version ageing](../approach/backblaze-takeover-verification.md#stage-2-full-matrix-only-after-outcome-a)).
- Server storage-full refusal code and a quota or free-space figure for the Destination pane.
- Listing computers for the iOS app on a Glaze server.
