# Protocol coverage — state of the reverse

Where the Backblaze Personal Backup protocol stands, reversed from the real macOS/Windows
client (`10.0.4.108x`) and verified against **production** with a real test account. This is the
scoreboard; the rules are in [spec.md](spec.md), the evidence in
[capture-log.md](capture-log.md) and [api-verification.md](api-verification.md).

**Verdict:** both directions — **backup (write)** and **restore (read)** — are reversed and
proven end-to-end against production with known plaintext. A fully independent client can back up
with its own keys and restore to a local machine over the API. The one step that is **not** a
client-token API — *creating* a restore job — is now **captured**: it is a web-session Struts2 form
(`POST /user_restore.htm`), authorized by the signed-in session + a page-scoped CSRF token + 2FA, so
it is reproducible only by driving the full web session, not by presenting the client token.
Everything before and after it is client-token API, verified live.

Legend: **LIVE** = driven against production this project · **CAPTURED** = observed on the real
client's/web wire · **RE** = reconstructed from static analysis / public RE, not yet live-driven ·
**WEB** = reachable only via the signed-in web session (not the client token).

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
| **Create Restore** (mint the `rid`/job) | **CAPTURED / WEB** — `POST /user_restore.htm` Struts2 form on `tree-*.secure.backblaze.com`; session + CSRF + 2FA, not a bearer-token call (capture-log §8g) |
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

## Create Restore — captured, and why it's web-only

Creating a restore job is the one step not driven from the client token — now **captured** from the
signed-in browser (capture-log §8g). It is **`POST /user_restore.htm`** on the tree host
(`baseURL`/`tree-*.secure.backblaze.com`): a legacy **Struts2 form** carrying `restore=restore`, the
restore window (`beginBackupTime`/`lastBackupTime`/`endBackupTime`), the output `restoreFileName`,
`hexTopLevelDriveName`, and a page-scoped **Struts2 CSRF token** minted by a prior `GET` of the
restore page. This is why the earlier ~20 `create`/`prepare` API-name probes all 404/405'd — it is
not a `ca`/`api` JSON route but the HTML page's own form action.

Authorization is by **session**, not bearer token: `JSESSIONID` (ties the CSRF token), Cloudflare
`cf_clearance` (browser+IP bound), and the 2FA-verified `bz_2fv` cookie. The account cookie
`bz_auth_token` is the same `5_000-…` family as the client's `bz_v5` token, but the server does not
accept it as a bearer for create. So the create loop is reproducible **only by driving the full
signed-in web session** (sign-in → 2FA → `GET` restore page → `POST` form), consistent with the
product design: the desktop client never creates restores, it only downloads prepared ones. Once a
job exists, the rest of the loop — `restoreinfo` list → `b2_url`/`restorezipdownloadex` download — is
client-token API, verified live.
