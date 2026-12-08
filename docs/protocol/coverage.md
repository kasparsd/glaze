# Protocol coverage — state of the reverse

Where the Backblaze Personal Backup protocol stands, reversed from the real macOS/Windows
client (`10.0.4.108x`) and verified against **production** with a real test account. This is the
scoreboard; the rules are in [spec.md](spec.md), the evidence in
[capture-log.md](capture-log.md) and [api-verification.md](api-verification.md).

**Verdict:** both directions — **backup (write)** and **restore (read)** — are reversed and
proven end-to-end against production with known plaintext. A fully independent client can back up
with its own keys and restore to a local machine over the API. **One** step remains web-gated:
*creating* a restore job (the exact endpoint is unconfirmed; everything before and after it is
client-token API, verified).

Legend: **LIVE** = driven against production this project · **CAPTURED** = observed on the real
client's wire · **RE** = reconstructed from static analysis / public RE, not yet live-driven ·
**GAP** = not yet reachable with the client token.

## Formats (byte-exact codecs)

| Format | Status | Where |
|---|---|---|
| Identifiers (`hguid`, `fguid` 83-char, `cvt`) | **LIVE** | spec §1 |
| `bz_many_files_2` batch framing | **LIVE** byte-exact | `bzmany2.ts` |
| `bzff32x` chunk + **JAMCRC** trailer + `bzend` | **LIVE** byte-exact | `bzmany2.ts` |
| Payload contract (chunk must end with the `qbzend` marker; its `q`=`0x71`) | **LIVE** | spec §4 |
| `bzcomb` / `.bzcf` catalog container | **CAPTURED**, decoded | capture-log §4/§6 |
| `bzftp` restore-download framing (prelude/postlude) | **RE**, decoder shipped | `bzftp.ts` |

## Control plane / auth

| Endpoint | Status |
|---|---|
| `b2_create_session` → `b2_present_credentials` (password + 2FA) | **CAPTURED** |
| `at_install_time_add_host` (self-register, escrow RSA key, no groupToken) | **CAPTURED** |
| `clientversion.xml`, `authquery`, `hostkey`, `host_testimony` | **CAPTURED** |
| `sync_host_info` (mints write token, **no 2FA** on a registered host) | **LIVE** |
| `get_b1_upload_urls` (rotating pod targets) | **LIVE** |
| `set_pek` (hybrid-encrypted PEK blob) | **CAPTURED**; blob format partial |
| `create_account_in_group_and_add_backup_client` | **CAPTURED** (groups path, not personal) |
| `get_fguids`, `get_hguids` | **RE** |

## Backup (write)

| Endpoint / step | Status |
|---|---|
| `filecheck` (server-side dedup gate) | **CAPTURED** |
| `upload_batch_of_files[_to_server_chosen_vault]` (pod upload) | **LIVE** end-to-end |
| `bz_comb_inventory` (catalog list) | **LIVE** |
| `upload_bzcomb` / `upload_backup_state_extras` / `ul_backup_state_extras` | **CAPTURED** |
| `upload_to_vault`, `upload_metadata_archive` | **RE** |
| Independent client: own AES-128-CBC key → `flag+IV+ct` + `qbzend` → pod `result="true"` | **LIVE** |

## Restore (read)

| Endpoint / step | Status |
|---|---|
| `restoreinfo` — auth gate **and** restore list (`rid serverhost b2_url enc_pass_key state …`) | **LIVE** |
| Zip restore download — signed B2 `b2_url` (token re-minted each `restoreinfo`) → zip → unzip | **LIVE** end-to-end, known-plaintext match |
| Server-side decryption on default (no-passphrase) accounts | **LIVE** (encrypted upload restored as cleartext) |
| `myrestore_download` (readiness long-poll) | **LIVE** (exists; `"timeout"` without a job) |
| `restorezipdownloadex` (byte-ranged `bzftp` on per-restore `restore-*` host) | **RE** topology; framing decoder shipped |
| **Create Restore** (mint the `rid`/job) | **GAP** — web account-session action (`tree-*.secure.backblaze.com`), not on `ca`/`api` |
| `cluster_restore` | **RE** |

## New-computer provisioning (distinct from restore)

| Endpoint | Status |
|---|---|
| `inherit_backup_state_*` (`_info[_secure]`, `_download_request`, `_download_one_bzdone`, `_download_commit`, `_client_unfreeze`) | **RE** — transfers backup **state** (`bz_done` catalog) for dedup/continuity, **not** file data to disk |

## Cryptography

| Item | Status |
|---|---|
| Chunk encryption = AES-128-CBC (client holds the key) | **LIVE** (independent client round-trips its own key) |
| Backblaze's **own** per-file key | **Not recovered** — not on disk, not in any payload/catalog (OAEP scans negative). Unnecessary for an independent client; needed only to read BB's own ciphertext offline. |
| `enc_pass_key` (per-restore) | Documented; drives client-side unwrap on **passphrase** accounts. Not exercised (test account has no passphrase). |

## The remaining gap, concretely

Creating a restore job is the only step not reproduced from code. It is an authenticated
account-session call behind the website file-browser (`baseURL`/`tree-*.secure.backblaze.com`),
not a `ca`/`api` client endpoint (~20 `create`/`prepare` names probed → 404/405). It is still an
HTTP API, so a client that completes sign-in can likely call it; confirming the exact endpoint
needs **one** capture of the web *Create Restore* request (behind 2FA). Once captured, the entire
restore loop — create → `restoreinfo` list → `b2_url`/`restorezipdownloadex` download — is
reproducible headlessly on the account token.
