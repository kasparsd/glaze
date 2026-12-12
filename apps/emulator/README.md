# Emulator (`@glaze/emulator`)

A 1:1 local emulator of the Backblaze datacenter API — enough of the control and
storage surface to drive a real account → upload → restore cycle offline. Node 24,
no transpile step (native type stripping), no native modules (`node:sqlite`).

## Live protocol surface (what real clients speak)

In the all-in-one tier (`BZ_TIER=all`) the emulator serves the flow captured from the real
client and verified against production. That makes it a server you can run yourself: point
`bzclient signin --server http://host:8080` at it.

| Step | Endpoint |
|---|---|
| auth | `POST /b2api/v1/b2_create_session` → `b2_present_credentials` (password, then TOTP or SMS if the account has one) |
| register | `POST /api2/at_install_time_add_host` (client hguid + inline PKCS#1 key) |
| session | `POST /api/sync_host_info` (multipart) → `bz_auth_token`, `bz_upload_url`, `bz_cvt` |
| targets | `POST /api2/get_b1_upload_urls` → `uploadTargets` (this server) |
| upload | `POST /api/upload_batch_of_files`: `bz_many_files_2`, validated like the real pod |
| catalog | `POST /api/upload_bzcomb` (multipart: `bzdata` and `dstfilename=bz_comb_YYYYMMDD_N.bzcf`; `Authorization: <bz_auth_token>`). In `backblaze` mode the emulator checks the framing, every SHA-1 and the index against the `bz_done` file; the bytes are stored as sent (blob `bzcomb/<name>`). `bzclient` sends it after each pass on a Backblaze destination ([protocol-parity.md](../../docs/approach/protocol-parity.md)) |
| restore | `POST /glaze/v1/get_chunk` (**glaze extension, transitional**) with `hguid`, `fileId` and `timestamp` (**glaze extension**, not Backblaze; see below). A request without `timestamp` reads a chunk stored before stamps existed |
| blobs | `PUT`/`GET`/`DELETE /glaze/v1/blobs/<name>`, `GET /glaze/v1/blobs` (**glaze extension**; `Authorization: <bz_auth_token>`, scoped to the token's host) |
| hosts | `GET /glaze/v1/hosts` (**glaze extension**; `Authorization: <signed-in session authToken>`) → the account's hosts with `hasEnvelope` and parsed `meta` |
| max id | `GET /glaze/v1/hosts/<hguid>/max-file-id` (**glaze extension**; session authToken of the owning account, or the host's own write token) → `{hguid,maxFileId,chunks}` |

The blob and hosts endpoints support recoverable backups; see
[docs/approach/recovery.md](../../docs/approach/recovery.md) §3.

**Every `/glaze/v1/*` endpoint is transitional.** The project rule is not to invent endpoints, so
each one stays only until the official call it stands in for can be implemented faithfully:
`get_chunk` for `download_b1_files_from_vault`, `hosts` for `list_b1_computers`, the catalog blobs
and `max-file-id` for `bz_comb` and `inherit_backup_state_*`. Each route's doc comment in
`src/routes/glaze.ts` and `src/routes/live.ts` names the call and the missing evidence; the
full table and the captures that unblock them are in
[protocol-parity.md](../../docs/approach/protocol-parity.md#glaze-only-endpoints-and-behaviours-step-4-review).
Nothing is removed yet because the official requests and responses aren't captured. There is no
`/glaze/v1/info`.

- **Real codec only.** Uploads are decoded with `packages/protocol-ts/src/bzmany2.ts`. The pod
  checks framing, `totalSize`, the index SHA-1, each chunk's SHA-1, JAMCRC trailer, type digit,
  hguid and cvt binding, and the payload's `0x71`. Failures answer `reason="interrupted"`, as
  Backblaze does, plus a `glaze_detail` attribute naming the check that failed.
- **Tenancy.** Hosts belong to one account; a write token is bound to one host; chunks are
  indexed per `(hguid, fileId, stamp)`, the stamp being the header's 14-digit timestamp; the bytes are one pack file per batch under `$BZ_DATA_DIR/live-vault/<hguid>/packs/`. A token can only read or write
  its own host's chunks. Metadata is SQLite (`$BZ_DATA_DIR/live.db`, WAL, `synchronous=FULL`):
  one transaction per upload batch, bytes fsynced and renamed before their row commits, so an
  acknowledged batch survives power loss. An old `live.json` is imported on first start and kept
  as `live.json.migrated`.
- **No silent overwrite.** A chunk re-sent with identical content is accepted; a `(fileId, stamp)`
  that already holds different content refuses the whole batch (409, `reason="conflict"`, the
  offending ids in `glaze_detail`). The same fileId under a new stamp is a new version and is
  accepted. Rows from before stamps existed (stamp empty) stay readable by a `get_chunk` with no
  `timestamp`. `GET /glaze/v1/hosts/<hguid>/max-file-id` returns the highest
  stored id so a client taking over an identity can pick safe ones.
- **Accounts.** `BZ_AUTH_MODE=owner` (default): one account, the owner. Set
  `BZ_OWNER_PASSWORD` (or `_FILE`), or let the first start generate one and print it once.
  `BZ_OWNER_TOTP_SECRET` adds a real TOTP challenge; `BZ_OWNER_EMAIL` restricts the email.
  `BZ_AUTH_MODE=replica`: many users provisioned with `npm run admin -w @glaze/emulator -- users add …`
  (second factor none, TOTP or simulated SMS; `BZ_OPEN_SIGNUP=1` lets unknown emails sign up,
  off by default). Passwords are scrypt-hashed; wrong answers are rate limited. Sign-in state is
  `$BZ_DATA_DIR/auth.json`. Full spec: [docs/approach/self-hosting-auth.md](../../docs/approach/self-hosting-auth.md).
  `npm test -w @glaze/emulator` checks it over HTTP.
- **`BZ_PUBLIC_URL`**: the URL handed to clients (set it behind a reverse proxy).
- **Why `get_chunk` exists.** Backblaze restores by decrypting server-side into a zip. That
  can't work for data sealed with the client's own key, so a glaze server returns a chunk's exact
  stored bytes and the client verifies and decrypts them itself.

End-to-end proof: `npm run e2e` (repo root) drives the real Rust client through signin → backup
→ restore (byte-compare), isolation, refusals and a server restart. CI runs it on every push.

The legacy routes below (`upload_to_vault`, `bzcomb`, JSON `sync_host_info`, …) still speak the
older **stand-in** format the Swift CLI's emulator verbs use. They are slated for removal.

## Running it for a family

Durability rules, the `live.json` migration, **backing the server up** (`npm run -w @glaze/emulator
backup -- <dest>`: SQLite online backup plus the vault, safe while running), getting that copy
offsite, and running the server as a systemd or launchd service are in
[docs/apps/server.md](../../docs/apps/server.md). `npm run -w @glaze/emulator load-test` drives a
real server with synthetic batches; results in
[bench/results-2026-12-08-server-sqlite.md](../../bench/results-2026-12-08-server-sqlite.md).

## Two tiers (as in the real architecture)

| Service | Stands in for | Port | `BZ_TIER` |
|---|---|---|---|
| `ca-cluster` | designated-authority control (`caNNN.backblaze.com`) | 8081 | `ca` |
| `b2-api` | B2 storage/vault + restore (`apiNNN.backblazeb2.com`) | 8082 | `b2` |
| `all-in-one` (dev profile) | everything in one process | 8080 | `all` |

The B2 tier validates `bz_v5` auth tokens against the CA tier via an internal
introspection call (`BZ_CA_INTROSPECT_URL`), mirroring the real split.

## Run

```bash
# from the repo root (npm workspaces)
npm run emulator            # docker-compose up, or `npm start -w @glaze/emulator`
npm run emulator:smoke      # account → PEK → fguid → filecheck → upload → restore

# or with Docker directly
docker compose up -d ca-cluster b2-api
curl -s localhost:8081/healthz && curl -s localhost:8082/healthz
```

## Layout

```
src/
  server.ts          tier router (BZ_TIER=ca|b2|all)
  routes/            control.ts (CA) · storage.ts + restore.ts (B2)
  lib/               bzformat.ts (bzff/bzcomb) · store.ts · auth.ts
  lib/livestore.ts   SQLite metadata store + durable vault writes (live flow)
scripts/smoke.ts     end-to-end account→upload→restore check
scripts/backup.ts    consistent snapshot of the server's own state (npm run backup -- <dest>)
scripts/load-test.ts synthetic upload load against a real server process
scripts/*-check.ts   auth-check, glaze-check, store-check (migration, durability, backup): `npm test`
Dockerfile           node:24-alpine, runs .ts via native type-strip
```

> `lib/bzformat.ts` is the emulator's own container codec (an earlier stand-in),
> independent of the capture-validated production codec in
> [`packages/protocol-ts`](../../packages/protocol-ts). The emulator exists for
> offline client development; production behaviour is defined by
> [`docs/protocol/spec.md`](../../docs/protocol/spec.md).
