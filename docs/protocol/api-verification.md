# Backblaze Production API — Live Verification Report

Target: real test account `<test-account-email>` against **production** (`*.backblaze.com`,
`*.backblazeb2.com`). All calls over TLS through the session proxy. Tokens/passwords
redacted in all captured output.

Date of capture: 2026-12-07.

> **UPDATE (same day): registration + upload later completed end-to-end.** By running the
> genuine Windows client under Wine behind a capturing proxy, the full install→register→
> upload flow was captured against production, and a real file was stored. §6 and §7d below
> (the "registration blocked / groupToken wall") are **superseded**: the personal client
> self-registers at install time with **no groupToken** via `at_install_time_add_host`. See
> **`capture-log.md`** for the authoritative wire capture.

---

## 1. Authentication — FULL SUCCESS (incl. 2FA)

Flow: `b2_create_session` → `b2_present_credentials` (password → sms).

| Step | Endpoint (host) | Result |
|---|---|---|
| 1 | `POST api.backblazeb2.com/b2api/v1/b2_create_session` | **200** · `challenge:password` · `apiUrl=api000.backblazeb2.com` |
| 2 | `POST api000…/b2api/v1/b2_present_credentials` (password) | **200** · `credentialProblem:null` · advanced to `challenge:sms` |
| 3 | same (sms `resendCode:true`) | **200** · code texted |
| 4 | same (sms `code`) | **200** · **`isAuthenticated:true`** · `clientToken` issued · `scope:[{signedIn}]` |

Schema corrections vs. the reverse-engineered binary strings (now confirmed live):
- `b2_create_session` **requires `clientInfo`** (object) and **rejects `infoRequested`**.
- Challenge progression is server-driven; `credentialProblem` is the per-step error slot.
- Session TTL observed: ~44h (`sessionExpires`).

**Conclusion:** the reconstructed B2 session protocol is correct against real production,
end-to-end through SMS second factor.

---

## 2. Datacenter topology — CONFIRMED

| Probe | Result | Meaning |
|---|---|---|
| `GET api000.backblazeb2.com/api/clientversion.xml` | **500** | B2 storage tier does **not** serve the control plane |
| `GET ca000.backblaze.com/api/clientversion.xml` | **200**, byte-identical to our stored copy | Control plane = **caNNN.backblaze.com** |
| `GET ca001.backblaze.com/api/clientversion.xml` | **200**, identical | CA cluster is multi-node |

Our two-tier split (CA control cluster `caNNN.backblaze.com` + B2 storage
`apiNNN.backblazeb2.com`) is correct. `clientversion.xml` matches our verbatim mock
(version gate: mac 10.0.4.1082, win32 10.0.4.1081, linux placeholder 1.0.0.16, EOL 1.0.0.1).

---

## 3. Control-plane endpoint matrix (ca000.backblaze.com)

| Endpoint | Status | Body style | Finding |
|---|---|---|---|
| `/api/restoreinfo` | 200 | form | Real. XML envelope `<content><response .../></content>`. Gate chain: `empty_hexemailaddr` → (with hex email) `passwd`. Uses **legacy website-restore auth** (`hexemailaddr`+`hexpassword`); that credential path is **closed for this (2FA) account**. |
| `/api/sync_host_info` | 200 | form | Real. Rich XML: `emailaddr bzlogin bzuserid bzlicense bzserver_time cluster_num bzlicense_status`. `reason=exception_thrown` without host identity. |
| `/api/hostkey` | 200 | form | Real. Same rich XML. `reason=exception_thrown`. |
| `/api/host_testimony` | 200 | form | Real. Same rich XML, `reason=none`. Keys off a **signed host credential**, not email (email field ignored → `emailaddr=none`). |
| `/api/set_pek` | 400 | **JSON** | Real. Requires **`cluster_num`**. |
| `/api/create_account_in_group_and_add_backup_client` | 400 | **JSON** | Real. First required field **`backupClientVersion`** (registration entry point). |
| `/api/filecheck` | 504 | (payload) | Real; empty body times out — expects a real state-check payload (stats-file values). A health and self-heal check, not dedup ([spec §5](spec.md#5-control-plane-summary)). |
| `/api/get_fguids` | 404 | — | Not a CA path. |
| `/api/get_hguids` | 404 | — | Not a CA path. |
| `/api/authquery` | 404 | — | Not a real prod path (reconstruction guess). Real auth = B2 session flow. |
| `/api/bz_comb_inventory` | 404 | — | Not a CA path (likely B2-side or renamed). |

`bzserver_time` is live epoch-ms server clock.

---

## 4. Schema drifts to fold back into the emulator

1. **Remove `/api/authquery`** — not real; auth is the B2 session flow (§1).
2. **Host-identity responses** (`sync_host_info`/`hostkey`/`host_testimony`) must carry the
   7 attributes `emailaddr bzlogin bzuserid bzlicense bzserver_time cluster_num bzlicense_status`
   (emulator only emitted `result`/`reason`).
3. **Mixed body encoding on CA**: form-encoded for `restoreinfo`/`sync_host_info`/`hostkey`/
   `host_testimony`; **JSON** for `set_pek`/`create_account_in_group_and_add_backup_client`.
4. **`restoreinfo`** authenticates with the **`bz_v5` token in an `Authorization` header**
   plus `bz_v5_auth_token` + `bzsanity` in the form body, with dummy
   `hexpassword/twofactorverifycode/hexsecondfactor/bz_auth_token = "none"` fields present
   (omitting them 500s the backend). The legacy `hexpassword` path is a separate, disabled
   mode. **`bzsanity = sha1(hex(email))` taking hex chars at indices [1,3,5,7]** (confirmed
   live). The emulator must accept the token-header form and emit `<restore .../>` child
   elements with `serverhost display_filename hguid rid state zipsize`.
5. **`get_fguids`/`get_hguids`/`bz_comb_inventory`** are not CA endpoints — relocate to B2 tier
   or rename per further capture.
6. **`set_pek`** requires `cluster_num` (the account's storage-cluster number, surfaced by
   `sync_host_info`/registration).

---

## 5. Authenticated control-plane READ — SUCCESS (no license consumed)

Using the signed-in `authToken` from §1 (SMS 2FA completed), a correctly-formed
`restoreinfo` call returned **`result="true"`** — a genuine authenticated, authorized
read against production.

```
POST https://ca000.backblaze.com/api/restoreinfo   (ca001 identical)
headers: User-Agent: backblaze_agent/8.0.1.567 · Authorization: <authToken>
form:    version=8.0.1.567 · hexemailaddr=<hex(email)> · bz_v5_auth_token=<authToken>
         · bzsanity=8d47 · hexpassword=none · twofactorverifycode=none
         · hexsecondfactor=none · bz_auth_token=none
-> 200  <content><response result="true" reason="none"/></content>
```

Empty restore set (fresh account, no backups) — the point is `result="true"`: full auth
surface reached **without registering a host or consuming the free license**. The signed-in
session token alone authorizes the control-plane read API.

`bzsanity` was computed by the reverse-engineered rule `sha1(hex(email))[1,3,5,7]` and
accepted by production on the first attempt.

## 6. Registration schema (mapped) — ⚠️ SUPERSEDED, see `capture-log.md` §2

> This section probed the **Groups/business** enrollment endpoint and wrongly concluded the
> personal path needed a `groupToken`. The live capture shows the personal client registers
> with a single `at_install_time_add_host` call (client-generated hguid + inline-escrowed RSA
> key), **no groupToken**. Kept below for the record.

`create_account_in_group_and_add_backup_client` (JSON) is the **Groups/fleet enrollment**
endpoint. Full required-field chain discovered via non-mutating missing-field errors:

```
backupClientVersion → bzSanity → computerName → emailAddress
  → groupId → groupToken → hguid → password → privateKey
response envelope: {accountId, clusterNum, emailAddress, license,
                    licenseStatus, reason, serverTime, result}
```

With a placeholder password it returned `result:false, reason:"invalid_password"` (so nothing
registered). It requires a `groupToken` (fleet-admin provisioning credential) and a `privateKey`
(account RSA/PEK material) that a personal account does not hold — i.e. this is the
**business/Groups** path, not personal-backup host registration. The license was therefore
never consumed; §5 shows the authenticated surface is reachable without it.

## 7. Independent corroboration — public GitHub reverse-engineering

`kyl191/bzdownloader` ("Reverse Engineered implementation of the Backblaze Personal Backup
Downloader", mitmproxy-captured) independently confirms our findings:

- Auth: identical `b2_create_session` → `b2_present_credentials` flow; `clientInfo` with
  `deviceName` + `clientType:"com/backblaze/backup/win"`. **`infoRequested:["accountProfile"]`
  belongs on `present_credentials`, not `create_session`** — which is exactly why our
  `create_session` rejected it. Challenge types: `password`, `totp`, `sms`.
- `clusterNum` read from `info.accountProfile.clusterNum` → the `cluster_num` our `set_pek`
  demanded.
- `restoreinfo` on `https://ca{cluster}.backblaze.com/api/restoreinfo`, token in
  `Authorization` header + the dummy `"none"` fields, `bzsanity` byte-for-byte as above.
- Restore download: `POST https://{serverhost}.backblaze.com/api/restorezipdownloadex`
  (`serverhost` e.g. `restore-sac0-0004`) with `hguid`, `rid`, `request_firstbyteindex`,
  `request_numbytes`; chunked. **bzftp download framing** (distinct from our bzff/bzcomb
  upload containers): 24-byte prelude `bzftp001t_aaaaaabzftp002`, 56-byte postlude
  `bzftpsha<40-hex-sha1>bzftpend`.
- Real client UA `backblaze_agent/8.0.1.567`; dates `d%Y%m%d_m%H%M%S` UTC.

### 7a. Additional public sources (surveyed)

Scope finding: **no public project documents the upload/backup wire protocol or any bz
file-format byte layout.** Public reverse-engineering covers only *auth* and *restore*. Our
upload-side map (`bzff`/`bzcomb`/`upload_to_vault`/`filecheck`) — derived from the binaries —
is therefore not duplicated anywhere public.

On-disk corroborations gathered:
- `kyl191/bzdownloader` wiki *Auth API notes* (Dec 2021): token format `5_001-<guid>_<ts>_…`,
  `clientToken` = `ct_1_<blob>`, `present_credentials` goes to the `apiUrl` host (e.g.
  `api001…`), `info.accountProfile.clusterNum` example `"001"`, timestamps `d20211224_m140000`,
  `scopeType:"signedIn"`. All match our live capture.
- `YourMJK/bzfilelist_diff`: the scan index lives at `Backblaze.pzpkg/bzdata/bzfilelists/`,
  files like `v0000_root_filelist.dat`, plain text with `#` comment lines. (Byte layout only in
  the tool's Swift source, not published as docs.)
- `JonathanTreffler/backblaze-personal-wine-container`: `bz_done*` operation logs under
  `…/ProgramData/Backblaze/bzdata/bzbackup/bzdatacenter`; a `.bzvol` directory at each backed-up
  drive root stores **"a full copy of files >100M split into 10M parts"** — corroborates our
  large-file 10 MB chunk-splitting model.
- `danlsn/bzbee`: tools for parsing `bz_done` logs / `bztransmit` logs (30-day local history);
  no protocol or format documentation.

---

## 7b. Upload/registration gate (mapped against live, writes attempted)

`accountProfile` (fetched live, no extra SMS): `accountId=<redacted-account-id>`, `clusterNum="000"`,
`enabledServices=["backup"]`, `memberOfGroupId=null`, `authSetting=smsSevenDays`, `oauth=not_found`.

The production upload path bottoms out on a crypto/provisioning bootstrap this account can't satisfy:

```
upload_to_vault / speed_test_to_vault
   ⇧ needs bz_upload_url + vault targets (bz_cvt)
sync_host_info  ⇧ returns them — but needs a REGISTERED HOST (hguid); unauth → exception_thrown
set_pek         ⇧ requires hguid + `data` = hybrid-encrypted, "Base74"-encoded blob whose
                  decrypted JSON is {public_key, auth_token, old_key, group_id, group_token},
                  sealed to a Backblaze key that is NOT a plaintext PEM in the binary
host registration = create_account_in_group_and_add_backup_client (JSON), required chain:
   backupClientVersion · bzSanity · computerName · emailAddress · groupId · groupToken ·
   hguid · password · privateKey   (privateKey uses the same encrypted-envelope scheme)
```

Live findings driving this:
- `set_pek` request class `com.backblaze.www.api.account.PekRequest` = `{cluster_num, version, data}`,
  auth via `Authorization` header (body `auth_token` rejected as unknown field). With a `data` blob it
  advances to **`required field hguid is missing`** → set_pek is post-registration.
- `bzSanity = sha1(hex(email))[1,3,5,7]` confirmed live (`restoreinfo` accepted it).
- `sync_host_info`/`hostkey`/`host_testimony` resolve identity from the host credential (`emailaddr`
  echoes `none` for any email field) → unusable until a host exists.
- `create_account_in_group…` is Groups-only; `memberOfGroupId=null` + no exposed `groupToken`
  means the personal provisioning token is server-side (website "add a computer"), not derivable here.

Conclusion: a live production chunk upload is **gated behind the PEK encryption envelope + personal
provisioning bootstrap**, neither reproducible without (a) locating the Backblaze key the PEK `data`
is sealed to and reversing the hybrid+Base74 scheme, and (b) the server-side provisioning token.
Attempting it blind risks a `set_pek` "safety freeze". The chunk-upload pipeline itself is proven
end-to-end against the 1:1 emulator (`packages/protocol-ts/src/chunk-upload-demo.ts`): encrypt → bzff → bzcomb
`bz_many_files_2` batch → `upload_to_vault` → `filecheck` (modelled in the emulator as dedup; production uses it as a state check, see [spec §5](spec.md#5-control-plane-summary)) → decrypt round-trip.

### 7c. set_pek data structure (recovered via disassembly)

Static RE of the `set_pek`/`set_pek_group` builder (x86_64 slice, radare2; strings at
`0x5bca39` `api/set_pek`, `0x5bcaa2` `hexoldprivkey`, `0x5bcabc` `hexnewprivkey`,
`0x5bcad6` `public_key`, `0x5bcb38` Base74 error; handler `BzHttp::HttpPostToUrlSetPEK`):

```
PekRequest (JSON)   = { cluster_num, version, hguid, data }   // auth via Authorization header
data = base64( JSON{ "hexoldprivkey": <hex>, "hexnewprivkey": <hex>, "public_key": <pem/hex> } )
```

- The account RSA **private key is hex-encoded and escrowed to Backblaze** (default mode, no custom
  passphrase) — old+new present for key rotation.
- "Base74" is **not** a 74-symbol alphabet: the only alphabets in the binary are standard base64
  (`A-Za-z0-9+/`) and a crypt-style `./` variant. No embedded Backblaze RSA key seals the blob
  (the `BEGIN PUBLIC KEY` literals are empty templates) — the transport protection is TLS.
- `set_pek` with a well-formed `data` advances to **`required field hguid is missing`** → `hguid`
  (a registered host) is mandatory and precedes `set_pek`.
- **Version history** ([client-revisions.md §4.2](client-revisions.md)): `set_pek`/`set_pek_group`
  first appear in the **10.0.0** client. 9.1–9.2.2 changed the PEK by posting `hexoldprivkey` /
  `hexnewprivkey` as form fields to **`api/hostkey`**, fed by `bztransmit -setprivkeyfromfiles_hex`
  reading plain hex key files. 10.x replaces that with `-setprivkeyfromfiles_enc`. In 10.x
  strings the builder reads `pubKeyFile` (`userPub.pem`) and has `Failed encryption to set PEK
  Data` before the Base74 step, which suggests `data` may be sealed to the account public key
  rather than plain base64 JSON. This is unresolved: confirm with a captured `set_pek` request.

### 7d. ⚠️ WRONG — "groupToken wall" disproven by live capture (`capture-log.md` §2)

> This was incorrect. `hguid` is **client-generated**, and the personal client claims its
> license via `at_install_time_add_host` (auth = the `clientToken` from sign-in) with **no
> groupToken and no prior website provisioning**. The RSA key is generated client-side and
> escrowed inline in that same call. Everything below is the mistaken prior reasoning.

`hguid` is issued only by `create_account_in_group_and_add_backup_client`, whose required
`groupToken` (+ `groupId`) is **provisioning state Backblaze mints when a computer is added** to the
account. It is a server-issued secret, **not an algorithm derivable from the binary**. Disassembly
therefore cannot and does not yield it. `accountProfile.memberOfGroupId = null` confirms this account
has no group/token yet.

**Only unblock for a live upload:** add this computer once via the Backblaze website/app (mints
`groupId`/`groupToken`, sets `has_pek`), after which the reconstructed client can drive
`register → set_pek → sync_host_info → upload_to_vault` with real credentials. Pure client-side
reverse engineering cannot bypass this step.

## 8. Net result

- Reconstructed **auth protocol verified live end-to-end, including SMS 2FA** → authenticated token.
- **Datacenter topology confirmed** (CA control `caNNN.backblaze.com` + B2 storage `apiNNN.backblazeb2.com`).
- **Authenticated control-plane read (`restoreinfo`) returned `result="true"`** against production,
  using the reverse-engineered `bzsanity` — no host registration, no license consumed, no account mutation.
- **7 endpoints confirmed real** with exact body styles/fields; 4 reconstruction-guess paths disproved (404).
- **Independent public corroboration** of auth + restore; upload side remains our original work.
- Emulator schema drifts catalogued in §4 for a faithful 1:1 mock.
- **Official-client install, registration, and upload were captured live.** The
  later capture analysis recovered the default-account RSA envelope inside the
  `bzff32x` payload. Production separately acknowledged a Glaze upload.
  The verified ZIP restore was for an official-client file.
  [Updated capture log](capture-log.md#backblaze-chunk-encryption)
