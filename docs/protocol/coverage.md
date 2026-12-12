# Protocol coverage — state of the reverse

Where the Backblaze Personal Backup protocol stands, reversed from the real macOS/Windows
client (`10.0.4.108x`) and verified against **production** with a real test account. This is the
scoreboard; the rules are in [spec.md](spec.md), the evidence in
[capture-log.md](capture-log.md) and [api-verification.md](api-verification.md).

**Production evidence.** Checked 2026-12-11 on a test account ([production results](../approach/protocol-parity.md#production-results-2026-12-11)):
Glaze registers a computer, uploads small-file batches, medium files and 10 MiB parts, and
publishes the `bz_done` log as `bz_comb`. The dashboard lists the computer, the web restore tree
lists its files, and a file restores byte for byte from the web restore, from the official Restore
App and through `bzclient restore-account`. An official install can inherit a computer whose files Glaze uploaded, and
Glaze can take over an official install. The official-client fixture also restored through a
prepared ZIP. Not yet checked: accounts with a private encryption key, and the 30-day re-check
(due 2027-01-10).

**Version range.** The formats below are unchanged in every macOS client from 8.5.0.686 (Jun 2023)
to 10.0.4.1082 (Oct 2026); what did change, mostly auth, PEK, registration and self-repair
endpoints, is in [client-revisions.md](client-revisions.md).

Legend: **LIVE** = driven against production this project · **CAPTURED** = observed on the real
client's/web wire · **RE** = reconstructed from static analysis / public RE, not yet live-driven ·
**WEB** = reachable only via the signed-in web session (not the client token).

## Formats

| Format | Status | Where |
|---|---|---|
| Identifiers (`hguid`, `fguid` 83-char, `cvt`) | **LIVE** | spec §1 |
| `bz_many_files_2` batch framing | **LIVE** byte-exact | `bzmany2.ts` |
| `bzff32x` outer framing, `qbzend`, and JAMCRC trailer | **CAPTURED** and round-tripped | `bzmany2.ts` |
| Pod acceptance of opaque payloads with `qbzend` | **LIVE** for the test uploads | spec §4 |
| Default-account RSA envelope and AES-CBC payload | **CAPTURED**, decrypted offline with the escrowed key | [Capture evidence](capture-log.md#backblaze-chunk-encryption) |
| `bzcomb` / `.bzcf` catalog | **LIVE**: container and inner records re-derived from 12 captured combs; Glaze uploads it after each pass and production lists the files | spec §9, capture-log §6 |
| `bz_done` v5 lines | Written by Glaze and accepted on production; the shapes follow real client logs (a few columns still **ASSUMED**, see spec §4) | spec §4, `bzdone.ts`, `conformance/vectors/bzdone-v5.json` |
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
| `filecheck` (backup-state health check and self-heal; not dedup, see [spec §5](spec.md#5-control-plane-summary)) | **CAPTURED** |
| `upload_batch_of_files` (pod upload) | **LIVE** through pod acknowledgement |
| `bz_comb_inventory` (catalog list) | **LIVE** |
| `upload_bzcomb` / `upload_backup_state_extras` / `ul_backup_state_extras` | **CAPTURED** and **LIVE** (sent by Glaze after each pass) |
| `upload_to_vault` (medium files, 10 MiB parts) | **CAPTURED** and **LIVE** (P4, P5) |
| `upload_metadata_archive` | **RE** |
| Glaze-format chunk (`0x7d` payload) → pod `result="true"` | **LIVE** for the historical transport test. Glaze no longer writes or reads it |
| Glaze upload with the official envelope → catalog visibility → Backblaze restore | **LIVE**: P9, P10, P16, P17 |

## Restore (read)

| Endpoint / step | Status |
|---|---|
| `restoreinfo` — auth gate **and** restore list (`rid serverhost b2_url enc_pass_key state …`) | **LIVE** |
| ZIP restore download from signed B2 `b2_url` | **LIVE**, byte-exact for an official-client upload |
| Server-side decryption on default (no-passphrase) accounts | **LIVE** (encrypted upload restored as cleartext) |
| `myrestore_download` (readiness long-poll) | **LIVE** (exists; `"timeout"` without a job) |
| `restorezipdownloadex` (byte-ranged `bzftp` on per-restore `restore-*` host) | **RE** topology; framing decoder shipped |
| **Login** — `b2_create_session` → `b2_present_credentials` ×2 (password, sms) | **LIVE** — driven end-to-end this session incl. 2FA; yields authenticated `authToken` + `clientToken` |
| **Restore-app transport** — `list_b1_computers` → `user_b1_build_file_tree` → `candidate_list_status` → `download_b1_files_from_vault` | **CAPTURED and LIVE** (2026-12-11): the Windows Restore App's whole flow was captured on machine 3 (P16), and `bzclient restore-account` restored a Mac file byte-identical from production with it (P17). The vault call returns a zip holding the plaintext file for a host without a private key; the server decrypts. Full shapes: [spec §6](spec.md). Older notes, superseded: **RE** (macOS restore app 10.0.4.1082; the path has shipped since 9.0.1.778, [client-revisions §4.10](client-revisions.md)). **`list_b1_computers` CAPTURED** (app trace, 2026-12-08, no-2FA and TOTP logins): bearer call with `Authorization: <authToken>` + `Account-Id` headers on the account's `caNNN` host, no web session ([capture-log §8h update](capture-log.md)). The tree, candidate-list and vault calls are untested with these headers; vault response bytes remain unverified |
| **Create Restore** (mint the `rid`/job) | **CAPTURED / WEB** — `POST /user_restore.htm` Struts2 form on `tree-*.secure.backblaze.com`; session + CSRF + 2FA, not a bearer-token call (capture-log §8g) |
| `cluster_restore` | **RE** |

## New-computer provisioning (distinct from restore)

| Endpoint | Status |
|---|---|
| `inherit_backup_state_*` (`_info[_secure]`, `_download_request`, `_download_one_bzdone`, `_download_commit`, `_client_unfreeze`) | `_info_secure`, `_download_request` and `_download_commit` **CAPTURED** (P11, P13, [spec §9](spec.md#what-inherit-backup-state-is-built-from-structure-confirmed)); the rest **RE**. Transfers backup **state** (`bz_done` catalog) for dedup/continuity, **not** file data to disk |

## Cryptography

| Item | Status |
|---|---|
| Chunk encryption = AES-128-CBC | **LIVE** — glaze round-trips its own key; real client uses the same cipher under a sealed FEK (below) |
| Backblaze's **own** per-file key (sealed FEK) | **RECOVERED & PROVEN** — real chunk payload = `sealed_FEK(256) + AES-128-CBC ct`. The 256-byte block is the AES key+IV sealed with **RSA-2048 / PKCS#1 v1.5** to the account's **escrowed** pubkey (modulus = `userPub.pem`); ct = `AES-128-CBC(zlib(data))`. Verified by decrypting real captured chunks with the escrow key alone → zlib → nested bz records. Earlier "not recovered (OAEP scans negative)" was wrong: the seal is v1.5 not OAEP, and OpenSSL implicit-rejection means a v1.5 decrypt never raises. **Implies Backblaze can decrypt every non-PEK backup.** See capture-log §7. |
| Official-client compression | Verified **zlib** on several decrypted samples. Compression across all record types remains open. |
| Passphrase-enabled (PEK) accounts / `enc_pass_key` | Backblaze documents passphrase protection of the stored backup key; on a PEK account the FEK is sealed to the `set_pek` key instead of the escrow key. Envelope/key selection and the role of `enc_pass_key` remain unverified (test account has no passphrase). |

## Create Restore — session-gated, with two front doors

The web flow was captured with a signed-in browser session. Static analysis
identified a separate native app flow whose authenticated create and download
steps still need verification.

**(1) The web flow — CAPTURED (capture-log §8g).** `POST /user_restore.htm` on the tree host
(`baseURL`/`tree-*.secure.backblaze.com`): a legacy **Struts2 form** (`restore=restore`, the
`begin`/`last`/`endBackupTime` window, `restoreFileName`, `hexTopLevelDriveName`, a page-scoped
**Struts2 CSRF token** from a prior `GET`). Authorized by `JSESSIONID` + CSRF token + Cloudflare
`cf_clearance` + 2FA `bz_2fv`. This is why the earlier ~20 `create`/`prepare` API-name probes
404/405'd — it is the HTML page's form action, not a JSON route. It produces a server-built **ZIP**
(§8b).

**(2) The native Restore app flow.** *Superseded 2026-12-11: the whole flow is now captured and driven live (P16, P17; [spec §6](spec.md)); the `401`/SSO wall below came from missing headers, and the vault returns a zip of the plaintext file, not chunks. The text below is kept as history.* RE, login LIVE, create blocked at the SSO wall (capture-log §8h).

The standalone macOS Restore app `10.0.4.1082` creates the restore over the **`api2` API**:
`user_b1_build_file_tree`[AssignRestoreId+CreateCandidateList] → `candidate_list_status` →
`download_b1_files_from_vault` (direct vault **chunk** download, reassembled locally from a
`FileChunks` table). This session **drove its login live, 2FA included** —
`b2_create_session` → `b2_present_credentials`×2 → authenticated `authToken` + `clientToken`. The
`api2` endpoints are reachable and not themselves edge-gated, **but** they returned an **invariant
`401 timeout`/`empty_input`** to the credentials tested. The app binary points to a
`secure.backblaze.com` web session and SSO callback. The sign-in page returned a
Cloudflare challenge from the test network, so the session handoff and vault
response could not be verified. The prepared ZIP download is the verified
client-token path.
