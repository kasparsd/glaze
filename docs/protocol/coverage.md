# Protocol coverage — state of the reverse

Where the Backblaze Personal Backup protocol stands, reversed from the real macOS/Windows
client (`10.0.4.108x`) and verified against **production** with a real test account. This is the
scoreboard; the rules are in [spec.md](spec.md), the evidence in
[capture-log.md](capture-log.md) and [api-verification.md](api-verification.md).

**Verdict:** both directions — **backup (write)** and **restore (read)** — are reversed and
proven end-to-end against production with known plaintext. A fully independent client can back up
with its own keys and restore to a local machine over the API. *Creating* a restore job is
**session-gated**, and both front doors — the **web** Struts2 form (`POST /user_restore.htm`,
captured) and the **native Restore app's** `api2` flow (`user_b1_build_file_tree`[AssignRestoreId] →
`download_b1_files_from_vault`, RE from the 10.0.4.1082 binary, with its **login driven live incl.
2FA** this session) — ultimately need a `secure.backblaze.com` web session minted behind Cloudflare
(`user_signin.htm`/SSO). The `api2` endpoints are reachable headless but return an invariant
`401 timeout` without that session, and `user_signin.htm` `403`s this datacenter IP
(`cf-mitigated: challenge`). So create was not completed to a `200` from the cloud container — an
IP/edge limit, not a protocol gap. Everything before and after create is client-token API, verified
live.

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
| **Login** — `b2_create_session` → `b2_present_credentials` ×2 (password, sms) | **LIVE** — driven end-to-end this session incl. 2FA; yields authenticated `authToken` + `clientToken` |
| **Restore-app transport** — `list_b1_computers` → `user_b1_build_file_tree`[AssignRestoreId+CandidateList] → `candidate_list_status` → `download_b1_files_from_vault` → local `FileChunks` hunk reassembly | **RE** (macOS restore app 10.0.4.1082). **LIVE-probed:** `api2` endpoints are reachable and not themselves edge-gated, but **invariant `401 timeout`/`empty_input`** to every credential — they need a `secure.backblaze.com` web/SSO session (`bz_sso`/`JSESSIONID`) the app mints via `user_signin.htm`, which **`403`s (`cf-mitigated: challenge`) this datacenter IP**. Not completed to a `200` from here |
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

## Create Restore — session-gated, with two front doors

Creating a restore job is the one step not driven from the bare client token. It is **session-gated,
not bearer-gated**, and there are **two** documented ways in.

**(1) The web flow — CAPTURED (capture-log §8g).** `POST /user_restore.htm` on the tree host
(`baseURL`/`tree-*.secure.backblaze.com`): a legacy **Struts2 form** (`restore=restore`, the
`begin`/`last`/`endBackupTime` window, `restoreFileName`, `hexTopLevelDriveName`, a page-scoped
**Struts2 CSRF token** from a prior `GET`). Authorized by `JSESSIONID` + CSRF token + Cloudflare
`cf_clearance` + 2FA `bz_2fv`. This is why the earlier ~20 `create`/`prepare` API-name probes
404/405'd — it is the HTML page's form action, not a JSON route. It produces a server-built **ZIP**
(§8b).

**(2) The native Restore app flow — RE, login LIVE, create blocked at the SSO wall (capture-log §8h).**
The standalone macOS Restore app `10.0.4.1082` creates the restore over the **`api2` API**:
`user_b1_build_file_tree`[AssignRestoreId+CreateCandidateList] → `candidate_list_status` →
`download_b1_files_from_vault` (direct vault **chunk** download, reassembled locally from a
`FileChunks` table). This session **drove its login live, 2FA included** —
`b2_create_session` → `b2_present_credentials`×2 → authenticated `authToken` + `clientToken`. The
`api2` endpoints are reachable and not themselves edge-gated, **but** they returned an **invariant
`401 timeout`/`empty_input`** to every credential (fresh `authToken`, `clientToken`, host `bz_v5`
token; header/cookie/body placements; `LoadTree`/`files` actions). Reason: they key off a
`secure.backblaze.com` web session (`bz_sso`/`JSESSIONID`) that the app bootstraps via the SSO page
`user_signin.htm` (binary: `SsoHelper`, local `sso_http_server` callback) — and `GET
user_signin.htm` **`403`s this datacenter IP** (`cf-mitigated: challenge`, `server: cloudflare`). So
the create/vault path was **not** completed to a `200` from here.

**Correction to earlier notes:** "web-only / needs a browser past Cloudflare" and the later "the
`api2` path is not Cloudflare-gated" were both half-right. Precisely: the `api2` *endpoints* are not
edge-gated, but they require a web session that is **only mintable behind Cloudflare** (`user_signin.htm`
SSO). So every create path — web Struts (§8g) and app `api2` (§8h) — bottlenecks on a
Cloudflare-passing web sign-in, which needs a real (residential) IP. This is an IP/edge limit of the
cloud container, not a protocol gap: the native app does the full flow on a normal machine. The
*backup* client never creates restores; the *Restore* client does. Once a job exists, the rest —
`restoreinfo` list → `b2_url` / `restorezipdownloadex` / vault-chunk download — is client-token API,
verified live.
