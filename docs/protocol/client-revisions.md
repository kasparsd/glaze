# Backblaze client revisions: how the protocol evolved (macOS 8.5 → 10.0.4)

Static diff of **27 consecutive macOS builds** of the Backblaze Computer Backup
client, from **8.5.0.686** (Jun 2023) to **10.0.4.1082** (Oct 2026, the build
the [capture log](capture-log.md) was recorded against). That is every Mac build Backblaze still
serves. The question was whether and how the wire protocol changed. Short answer:

> **The data-plane wire format did not change at all across these three and a half years.**
> `bz_many_files_2`, `bzff32`, the `qbzend` tail marker, the JAMCRC trailer,
> `bzcf_vr1` with its `bzx`/`bzy` markers, `bz_done` lines, the storage
> endpoints and the `sync_host_info` → `get_b1_upload_urls` →
> `upload_batch_of_files` loop are the same in all 27 builds. Everything in
> the [wire spec](spec.md) and [capture log](capture-log.md) hold for every client in this range; a client
> built from it is not tied to 10.0.4.

## Summary

What changed is **around** that core:

1. **Login got more steps.** SMS fallback for TOTP arrived in 9.1, email codes
   became mandatory in 9.2.2, and from 9.2.1 the client follows whichever
   challenge the server asks for next (`challengeType`) instead of a fixed
   order. A compatible client has to handle `email` and follow the server's
   challenge (§4.1).
2. **PEK changes were redesigned in 10.0.** Changing the private encryption
   key used to post the old and new keys as hex form fields to `api/hostkey`.
   Since 10.0 it posts a single JSON `data` blob to `api/set_pek` /
   `api/set_pek_group`. Whether that blob is encrypted is unresolved; a
   captured request would settle it (§4.2).
3. **Registration moved from the uploader to the installer in 9.1.** Before
   9.1 the installer ran `bztransmit -at_install_time_*` subcommands that
   called `api/at_install_time_*`. From 9.1 the installer calls
   `api2/at_install_time_add_host` itself. Install flows have to be versioned
   by client, even though uploads don't (§4.9).
4. **Repair authority shifted from the server to the client.** The client
   validates bzff/bzcomb data itself (9.0.1.778), the server lost its "blank
   this `bz_done` file" instruction (9.2.1), the client reports what it could
   not repair via `api2/upload_healing_report` (9.2.2) and reconciles its
   catalogs against the server via `api/bz_comb_inventory` (10.0.2)
   (§4.3, §4.5, §4.6).
5. **The client got stricter.** HTTPS is enforced, so `http://` overrides no
   longer work (10.0). Responses are parsed with XPath, so missing
   `sync_host_info` attributes now fail loudly (10.0.2). Suspended hosts are
   checked across a 32-endpoint table (10.0.1). An emulator or proxy must use
   trusted TLS and return the full response envelope (§4.4, §4.8).
6. **Code was removed.** Before 9.0.2.790 `bztransmit` contained a complete B2
   command-line tool and four old pod/vault download endpoints, all removed in
   that release. Debug commands went in 9.2.0, the old single-file upload
   paths (`api/ul`, `api/upload_to_vault`) in 10.0. Only
   `upload_batch_of_files` remains on the upload path (§4.3, §4.9).
7. **Libraries split into two tracks.** Since 9.0.1 `bztransmit_legacy` has
   kept OpenSSL 1.1.1p and curl 7.65.3 (2022) for macOS versions Backblaze no
   longer supports; its application code matches the main uploader's. The
   main uploader moved from OpenSSL 1.1.1w to 3.4.5 and curl 8.4 to 8.15
   (§4.8).

8. **The restore app moved to native vault restore in 9.0.1.778, not 10.0.** Since 10.0.1 it
   carries no bzff decoder and sends the PEK to the server, which points to server-side
   decryption for native restores too (§4.10).

Two side results:

- **The `0x71` byte is explained.** The pod's "trailing `0x71`" check
  ([capture log](capture-log.md) §7) is the `q` of the 6-byte tail marker
  `qbzend` (§3).
- **The file-key slot is in every build.** The encoder's 256-byte RSA-sealed
  file-key slot, which the capture log later found at payload offset 0 of real
  chunks, is present unchanged from 9.1 on; 10.0.3 only added logging (§4.7).

---

## 1. Method

| Step | Detail |
|---|---|
| Source | 9.1.0.818+: Backblaze's own public B2 bucket, `https://f000.backblazeb2.com/file/b2-computer-backup-public/macos/computerbackup/bzinstall-mac-<ver>.zip`. That URL prefix is hard-coded in `bzdoinstall` (it is what `%B2_HOST%` in `clientversion.xml` expands to). 8.5.0.686 → 9.0.2.806: `https://secure.backblaze.com/api/install_backblaze?file=bzinstall-mac-<ver>.zip` (also `.dmg`). It serves any build from 8.5.0.686 on (rate-limited, HTTP 429 when hit too fast); older versions redirect to `download_error.html`. |
| Versions | Version numbers come from the Homebrew `backblaze` cask's git history (`Casks/backblaze.rb`, later `Casks/b/backblaze.rb`), which also records a sha256 per release. Every Mac build from 8.5.0.686 to 10.0.4.1082 downloaded. **7.0.0.392 → 8.5.0.678 are no longer served** by either source, and the Wayback Machine was offline. |
| Authenticity | The `.dmg` downloads for 9.0.1.768, 9.0.2.784, 9.0.2.790, 9.0.2.802 and 9.0.2.806 match the cask's sha256. Every one of the 27 installers passes `codesign --verify --deep --strict` as `Developer ID Application: Backblaze (G4K4BQ7S8J)`. |
| Unpack | 9.1+: `unzip` → `pkgutil --expand-full` on `modernPayload.pkg` and `legacyPayload.pkg`. Before 9.1 the installer app carries nested zips instead (`instfiles.zip` holds `bztransmit` and `bzfilelist`, `backblaze11.zip` the app, plus `bzbmenu.zip`, `BackblazeRestore.zip` and the prefpane zips). Stock macOS tools only (`7z` from Homebrew for the `.dmg` variants). |
| Binaries compared | `bztransmit` (modern + legacy), `bzserv`, `bzfilelist`, `bzcli` (10.x only), `bzdoinstall`, `bzinstall_mate`, `bzbmenu`, `Backblaze` app, `BackblazeRestore`. |
| Diff basis | `strings` of the **arm64 slice**, sorted and unique. Build stamps (`x.y.z.nnnn`, dates, times) are masked, then consecutive versions are diffed. The binaries are mostly stripped (about 80 exported C++ symbols), but they are full of assert, log and format strings, which name functions, JSON templates, XPaths and endpoints. |
| Reproduce | `tools/client-revisions/process_version.sh <installer> <workdir> <version>` unpacks one installer the same way every time, picks binaries by a fixed priority, and writes `str/<ver>/*.txt` plus a `manifest/<ver>.json` (archive sha256, signature, per-binary source path, sha256, archs, anomalies). It is safe to run in parallel, one version per process. `analyze.py <workdir>/str <out>` then diffs every consecutive pair. Interpreting the diffs follows a fixed brief, [`client-revisions-interpret-brief.md`](client-revisions-interpret-brief.md) (same grep filters, categories and output template for every range), and each claim is checked against the full strings files. `run.sh <workdir>` is the original one-shot pipeline for the 9.1+ bucket builds. Committed outputs: [`client-revisions-endpoint-matrix.tsv`](client-revisions-endpoint-matrix.tsv) (endpoint × version × binary) and [`client-revisions-facets.md`](client-revisions-facets.md) (endpoints, hosts, formats, auth, crypto and source modules, version to version). The raw string diffs (≈5 MB, extracted from proprietary binaries) stay out of git. |

Limits: string-level only, with no disassembly of control flow. A request body
built entirely at runtime with no literal template would not show up. Every
claim below cites a literal string present in or absent from a binary. Where
something is an inference, it is labelled as one.

---

## 2. Versions examined

Build dates for 8.5–9.0 are the newest file date inside each installer zip
(the same method gives 2024-11-21 for 9.1.0.818). Headlines are paraphrased
from Backblaze's [Mac release notes](https://www.backblaze.com/computer-backup/docs/backup-client-release-notes-mac),
checked against every build on 2026-12-08. The page starts at 9.0.1.768 and
skips 9.0.2.806, so "–" means there is no entry. §2.1 compares the notes with
the binaries.

| Version | Build date | Release-note headline (paraphrased) | Wire-relevant change found |
|---|---|---|---|
| 8.5.0.686 | 2023-06-12 | – | **oldest available**; OpenSSL 1.1.1p, curl 7.65.3; no `bztransmit_legacy`, no Restore app |
| 8.5.0.694 | 2023-07-11 | – | none (one new curl error log inside the existing `CurlEasyPerformWithRetryRevokeError`) |
| 9.0.0.742 | 2023-09-26 | – | Separate **BackblazeRestore.app** first ships (installer step 12.5, macOS > 10.15); PEK-required prompts in the app |
| 9.0.0.748 | 2023-10-20 | – | `bz_done` duplicate-reference cleanup pass removed (self-heal only) |
| 9.0.0.750 | 2023-11-03 | – | none |
| 9.0.1.764 | 2024-01-20 | – | **`bztransmit_legacy` appears**; modern uploader to OpenSSL 1.1.1w / curl 8.4.0; OS hospice/EOL mode from `clientversion.xml`; `bz_tofix.dat` |
| 9.0.1.768 | 2024-02-09 | Wi-Fi block list without Location Services, command-line installer fixes | none (strings identical) |
| 9.0.1.778 | 2024-04-12 | End-of-life handling, resource-fork backup fix (listed as "9.01.778") | Client-side bzff/bzcomb sanity checks (`No bzx marker`, `VerifySHA1ofBzDone`); direct restore-zip download removed, restore reads `b2_url`; zlib 1.3 |
| 9.0.2.784 | 2024-05-24 | `.git` files no longer excluded, `.xip` excluded, end-of-life notifications | none on the wire (Wi-Fi SSID lookup, EOL check rebuilt) |
| 9.0.2.790 | 2024-07-22 | **Critical**: "enhanced security", installer error messages | **Embedded B2 CLI toolkit removed** (~750 strings) along with `api/get_file_from_vault`, `get_bzff_backup_file_from_pod`, `get_userpriv_…`, `get_bz_comb_for_date_…` and plain `b2api/v1` calls |
| 9.0.2.802 | 2024-09-06 | **Critical**: files expunged before the license expired | none (strings identical) |
| 9.0.2.806 | 2024-09-20 | – | none (strings identical) |
| 9.1.0.818 | 2024-11-21 | Installer "groundwork for a future installation", OpenSSL 3.3.2, curl 8.9.1 | `api/at_install_time_check*`/`addhost` removed; registration moves to the installer (`api2/at_install_time_add_host`, `api2/get_server_time`); installer gets its own B2 login with `smsFallbackCode`. Upload path unchanged |
| 9.1.0.832 | 2025-01-27 | 2FA backup-code fix, SSO install fix | Group/partner account-creation JSON taken **out of `bztransmit`** (installer only now) |
| 9.2.0.836 | 2025-02-07 | Missing-chunk auto-repair, large-file limits removed | Debug CLI verbs stripped; dedupe/expunged-chunk self-heal |
| 9.2.1.852 | 2025-04-22 | B2 sessions explicitly closed, multi-HGUID bzdone repair | `b2_close_session` in the installer; `clientversion.xml` **revision gating** |
| 9.2.1.860 | 2025-05-28 | Installer follows server-defined auth challenge flow | Server-driven `delete_bzdone` self-heal instruction **removed** |
| 9.2.2.878 | 2025-08-20 | Mandatory **Email MFA**, NAS and cloud-mount exclusions, installer `payload.pkg` integrity check, "OpenSSL 1.1.1za"² | `credentialsType:"email"`; **`api2/upload_healing_report`**, **`api2/upload_restore_stats`**; OpenSSL 3.4.0 |
| 9.2.2.884 | 2025-09-05 | Upgrade no longer reinstalls with a new HGUID; email shown during upgrade | none on the wire; installer only (+8/−5 strings): caches the previous installation's HGUID (`Found the previous HGUID…`, `CachePreviousInstallationInfo`) |
| 9.2.2.888 | 2025-09-11 | "No new fixes", version bumped for parity with Windows | none (strings identical) |
| 9.2.2.896 | 2025-09-30 | `bz_tofix` list no longer generated after successful uploads | none (only `bzserv`'s build-machine macOS tag `22G720` → `22H730`, plus 3 binary-noise strings in `bztransmit_legacy`) |
| 9.2.2.898 | 2025-10-10 | Expunged-chunk cache fix that could block uploads | none (strings identical) |
| 10.0.0.1030 | 2026-02-20 | New `bzCLI`, hardening of logging and network schemes, 2FA SMS-fallback and PEK/SSO login fixes | **`api/set_pek`, `api/set_pek_group`** (JSON with a `data` blob) replace `hostkey`-based PEK change; TOTP+SMS fallback; `EnforceHTTPSForUrl`; legacy `/api/ul`, `/api/upload_to_vault` code removed from `bztransmit` |
| 10.0.1.1038 | 2026-03-25 | Suspended-account messaging | `hguid_suspended` / `unauthorized` check over a 32-endpoint table; transmit code split into modules |
| 10.0.2.1048 | 2026-05-02 | bz_done metadata validation, bzfilelist memory, PEK safety-freeze recovery | **`api/bz_comb_inventory`**; SQLite-tracked bzcombs; XPath response parsing; new `sync_host_info` attributes; OpenSSL 3.4.5, curl 8.15.0 |
| 10.0.3.1076 | 2026-08-26 | Safety-freeze repair for PEK users | `-fixsafetyfreeze[pek]`; bzff encoder logs its key parameters (reveals the FEK slot) |
| 10.0.4.1082 | 2026-10-06 | Symlink paths, Continuous-schedule fix, macOS 27 menu bar fix; known issue: silent 10.0.3 installs stuck on `ca900/bzlicensecheck`³ | Nothing on the wire; >20 GB file read path reworked |

² The binaries contradict this: 9.2.2.878's modern binaries link OpenSSL 3.4.0 and `bztransmit_legacy` still links 1.1.1p. No 1.1.1za string is in any binary. The note may describe the Windows client.

³ `ca900.backblaze.net` is the `STAGING_1` datacenter in the strings (§3, Hosts). The note suggests some production installs reached the staging stack. The release notes also name a build **10.0.3.1075** that is not among the 27 diffed here.

Diff sizes (strings added/removed in `bztransmit`): the large jumps are
9.0.0.750→9.0.1.764 (+2130/−1025, mostly curl 8.4), 9.0.2.784→9.0.2.790
(−752, the CLI toolkit), 9.0.2.806→9.1.0.818 (+3714/−1411, OpenSSL 3 and the
install-time move), 9.2.1.860→9.2.2.878 (+665/−235), 9.2.2.898→10.0.0 (+659/−422) and
10.0.1→10.0.2 (+2214/−552, mostly the curl 8.15 upgrade). Full table:
`strdiff_counts.tsv` in the workdir.

### 2.1 Release notes against the binaries

**Where they agree.** The notes confirm several string-level findings:
- 9.0.2.790 is marked critical for "enhanced security". The strings show that release removed the embedded B2 toolkit and four pod/vault download endpoints (§4.9).
- 9.2.1.860 fixes self-healing that "incorrectly modified" backup metadata. That is the release that removed the server-driven `delete_bzdone` instruction (§4.6).
- 9.2.2.884's HGUID upgrade fix matches its only string change, the installer's new previous-HGUID cache.
- 9.2.2.888 is a parity bump and its strings are identical. 9.0.2.802's fix is code-only and its strings are identical too.
- 9.1.0.818's installer "groundwork" is the move of registration from `bztransmit` into the installer (§4.9).

**What the notes leave out.** None of the protocol changes appear in the notes:
- `bztransmit_legacy` (9.0.1.764, no entry at all)
- client-side bzff/bzcomb validation and the switch of restore to `b2_url` (9.0.1.778)
- the PEK redesign onto `api/set_pek` / `set_pek_group` (10.0.0)
- `api2/upload_healing_report` and `upload_restore_stats` (9.2.2.878)
- `api/bz_comb_inventory` and XPath response parsing (10.0.2)
- the curl 8.15 / OpenSSL 3.4.5 upgrade (10.0.2)

So the release notes cannot stand in for the binary diff when tracking the protocol.

---

## 3. What stayed constant (all 27 builds)

All of these markers are present, unchanged, in `bztransmit` of every version:

| Item | Evidence |
|---|---|
| Batch magic | `bz_many_files_2` (plus legacy `bz_many_files_1` and `bz_many_files_g` parsers) |
| Chunk header | `bzff32`, sanity check `BzVault_CheckSanityBzffFormatInRam` |
| **Tail marker `qbzend`** | `No Bzff tail marker - ` checks for the literal `qbzend` |
| Catalog | `bzcf_vr1` (all builds); the sanity checks `No bzx marker - `, `No bzy marker - ` (`BzVault_CheckSanityBzCombFormatInRam`) are added in 9.0.1.778 |
| Batch sanity | `Different Global Header SHA1`, `Duplicate file id found`, `Invalid file id - not all hex digits` |
| fguid / cvt shape | 83-char fguid (`fguid83char arg does not seem to be 83 chars long`), 19-char cvt (`bz_cvtStr correct length, not formatted correctly`). The example in `ERROR: bz_cvt is not 19 digits long like c001_v0000681_t0005:` is present through 9.1.0.832 and dropped in 9.2.0.836 with the debug verbs |
| Thread-push IPC | `-threadpush <instruction_xml_file>` with the `api="upload_batch_of_files"`, `fallback_url`, `fallback_cvt`, `bz_auth_token`, `hex_encoded_aesKey128`, `hex_encoded_aesIV128`, `hex_encoded_encryptedFEK` attributes |
| Session token mint | `api/sync_host_info` → `bz_auth_token` / `bz_cvt` / `bz_upload_url`, `api2/get_b1_upload_urls` (`numberOfUrlsNeeded`, `uploadTargets`) with the same fallback-to-sync_host_info-cvts logic |
| Registration | 9.1+: installer `api2/at_install_time_add_host`; group path: `api/create_account_in_group_and_add_backup_client`. Before 9.1: `bztransmit -at_install_time_*` verbs calling `api/at_install_time_checkuser|checkauth|checkhguid|addhost` (§4.9) |
| B2 auth | `b2api/v1/b2_create_session`, `b2api/v1/b2_present_credentials`, `clientInfo {deviceName:"bzclient", clientType:"com/backblaze/backup/…"}`, `identityType:"accountEmail"` |
| User agents | `backblaze_agent/`, `BackblazeInstaller` |
| Hosts | `caNNN.backblaze.com`, `apiNNN.backblazeb2.com`, `pod-…` via upload URLs, plus dev/staging stacks `backblaze.xyz` (`ca100`/`ca101`) and `backblaze.net` (`STAGING_1` = `ca900`) |

### The "trailing `0x71`" is the tail marker

The [capture log](capture-log.md) §7 found that the pod accepts any payload whose **last byte is `0x71`**. The
binary explains this: `0x71` is ASCII **`q`**, and the sanity checker's tail
marker is the 6-byte literal **`qbzend`**, not `bzend`. So the pod is not
checking a ciphertext byte. It checks that the chunk ends `qbzend` + JAMCRC,
and the earlier "`payload … + 0x71` then `bzend`" layout is the same bytes
read as `payload` then `qbzend`. This holds in all 27 versions. The capture log
and [spec](spec.md) now describe the marker this way; the codec bytes did not
change.

---

## 4. What changed, by area

### 4.1 Authentication (B2 session layer)

| Version | Change | Evidence |
|---|---|---|
| 8.5 → 9.0.2 | password / sms / totp / oauth (SSO via a local webserver, `-ssowebserver`) credential JSON lives in `bztransmit`; the installer shells out to `bztransmit -at_install_time_*` | `"credentialsType":"password"`, `"sms"`, `"totp"`, `"oauth"` in `bztransmit` only |
| 9.0.2.790 | Compromised-credentials probe removed | `BzHttp::BzTestForCompromisedCredentials` gone |
| 9.1.0.818 | Installer does B2 login itself; **TOTP with SMS fallback** added there; SSO file-watch hand-off removed | `b2api/v1/b2_create_session` and the credential templates in `bzdoinstall` / `bzinstall_mate`; `"smsFallbackCode"`, `smsFallbackAllowed`, `clientToken`, `credentialProblem*`; `SsoWatchFile`, `bzsecondtouchurl.txt` removed |
| 9.2.1.852 | Installer closes B2 sessions explicitly | `b2api/v1/b2_close_session` first appears in `bzdoinstall` / `bzinstall_mate` (before this it was only in the Restore app) |
| 9.2.1.860 | Auth sequence driven by the server's `challengeType` instead of a fixed client order | new `BzAuthType.c`; `B2_present_credentials_new(…, BzAuthType, …, BzAuthType *, …)` takes the current challenge and returns the next one |
| **9.2.2.878** | **Email MFA** | `"credentials": { "credentialsType":"email", "code":"…" }` and `{ "credentialsType":"email", "resendCode":true }`; `secondFactor_Email` |
| **10.0.0** | Transmit-side TOTP with SMS fallback; B2 session code in `bztransmit` | `"credentialsType":"totp", "smsFallbackCode"` in `bztransmit`; `B2Session.cpp`; `b2_close_session` now in every daemon |
| 10.0.4 | SSO token plumbing reworked | `SsoAccessToken`, `SsoTokenResult`, `SsoHelper` |

For a compatible client: add `email` to the `present_credentials` state
machine, and follow `challengeType` from each response rather than assuming
password → sms.

### 4.2 Private Encryption Key (PEK) management: the one real control-plane redesign

**9.x:** the UI wrote the old and new keys **hex-encoded into plain files**
(`Read old key from file, hexLength=…`) and ran
`bztransmit -setprivkeyfromfiles_hex`. That called
`DoHttpPostSetPrivateEncryptionKey` → `BzHttp::HttpPostToUrlSetPrivateEncKey`,
posting multipart form fields `hexoldprivkey` / `hexnewprivkey` (next to the
`sync_host_info`-style fields) to **`api/hostkey`**, with the reply saved as
`bzdc_setprivkey.xml`. 9.x also reads `pubKeyFile` on this path, so whether the
hex values were RSA-wrapped on the wire cannot be told from strings.

**10.0.0+:** that path is gone (`-setprivkey*`, `-setprivkeyfromfiles_hex` and
the plaintext-file mode were all removed):

```
UI  ──writes──►  {"timestamp","auth_token","old_key","new_key"}    (encrypted param file)
    ──runs────►  bztransmit -setprivkeyfromfiles_enc   (or _group for business)
bztransmit ─►  POST ca…/api/set_pek          JSON body:
                 { hguid, "cluster_num", "version",
                   "data": <"Base74"( encrypt?(userPub.pem,
                        {"timestamp","hexoldprivkey","hexnewprivkey","public_key"}) )> }
           ─►  POST ca…/api/set_pek_group    + "groupId", "groupToken"
```

Evidence: `bool DoHttpPostSetPrivateEncryptionKey(…)`, `api/set_pek`, the JSON
template `"timestamp" / "hexoldprivkey" / "hexnewprivkey" / "public_key"`,
`Too big JSON data to set PEK Data`, `Failed encryption to set PEK Data`,
`Failed encode Base74 to set PEK Data` (sic), `could not read pubKeyFile` next
to `userPub.pem`, and `Not Elevated. return fail to set PEK`.

- **Is `data` encrypted?** Unresolved. The 10.x builder reads `pubKeyFile`
  (`userPub.pem`, the account key whose private half is escrowed by
  `at_install_time_add_host`, [capture log](capture-log.md) §2) and logs `Failed encryption to set
  PEK Data` before the Base74 step, which points to sealing. The earlier
  disassembly in [api-verification.md §7c](api-verification.md) read it as plain
  base64 JSON protected only by TLS. Either way Backblaze can read it
  server-side. A captured `set_pek` request would settle it. What 10.0 clearly changes is that
  the UI→`bztransmit` handoff is no longer plain hex files, and that the request
  is a single JSON `data` blob instead of form fields. This is hardening, not
  end-to-end secrecy from Backblaze.
- `api/hostkey` stays in the binaries only as an entry in the 10.0.1
  suspension table and as the XPath `/content/response/@hostkey`.
- `set_pek` (which `api-verification.md` probed as "wants a JSON body") is a
  10.0 addition, which explains why it did not appear in older-client analyses.
- 10.0.3 adds safety-freeze repair for PEK users: `-fixsafetyfreezepek` reads
  an encrypted `{"timestamp","pek"}` parameter file (`bzfsfp_*.tmp`) and the
  state lives in `bzstats_fix_safetyfreezepek.dat`.

### 4.3 New endpoints

| Endpoint | First seen | Notes |
|---|---|---|
| `api2/upload_healing_report` | 9.2.2.878 | JSON `{accountId, failures:[{filenameId, backupDateTime, error:{code:"NOT_FOUND", details:{message}}}], clientVersion, clientOs, systemInfo}` → reply `{successful}`. Reports fileIds the client could not repair |
| `api2/upload_restore_stats` | 9.2.2.878 | `ApiUploadRestoreStats.cpp` (Restore app) |
| `api/set_pek`, `api/set_pek_group` | 10.0.0 | §4.2 |
| `api/inherit_backup_state_info_secure` | 10.0.0 | "secure" variant of inherit-info (UI/installer) |
| `api/bz_comb_inventory` | **10.0.2** | `https://api%s.backblazeb2.%s/api/bz_comb_inventory` (the TLD is a parameter, for prod/staging/dev). This is the call seen in the protocol.md capture |

**Removed** from `bztransmit`: `api/get_file_from_vault`,
`api/get_bzff_backup_file_from_pod`, `api/get_userpriv_from_central_authority`,
`api/get_bz_comb_for_date_from_central_authority` and the plain `b2api/v1`
calls (9.0.2.790, §4.9); `api/at_install_time_checkuser|checkauth|checkhguid|addhost`
(9.1.0.818); `api/at_install_time_create_account_and_addhost`
(9.1.0.832, older one-shot create+add), `/api/ul` and `/api/upload_to_vault`
(10.0.0, older single-file upload paths). Only `upload_batch_of_files` remains
on the transmit path.

**Not new, despite appearing in 10.0.1:** `cluster_restore`,
`myrestore_download`, `ul_backup_state_extras`,
`upload_batch_of_files_to_server_chosen_vault`, `user_b1_shared_files` and
`version_history_estimate_*` appear only in an alphabetical table inside
`IsSuspendedHGUID.cpp`: the list of endpoints whose responses are checked for
`hguid_suspended` / `unauthorized`. They are server endpoints the developers
know about, not new client calls.

### 4.4 Server responses: new attributes and stricter parsing

- **10.0.1:** `hguid_suspended` handling (`is_suspended_hguid.txt`, a
  notification dialog) and `curl_easy::IsAccessDenied`.
- **10.0.2:** responses parsed with **pugixml XPaths** instead of substring
  search, so missing nodes fail loudly (`XML node at XPath '%s' is missing`).
  The XPaths spell out the `sync_host_info` schema the client relies on:
  `/content/response/@bz_auth_token`, `@bzgeoloc`, `@bzlicense`,
  `@bzlicense_status`, `@bzlogin`, `@emailaddr`, `@hexAccountId`, `@hostkey`,
  `@nqhost`, **`@renewal_fail_datetime_gmt`**, **`@renewal_fail_reason`**,
  **`@safety_frozen`**. `host_testimony` gains
  `/content_testify/host_testimony/@tot_remaining_files_numbytes|numfiles`
  and `@tot_sel_for_backup_numbytes|numfiles`. The local config is read via
  `/bzinstall/bzcluster/@cluster_num`, `/bzinstall/bzdatacenter/@bzurl`,
  `/bzinstall/bzuniqueid/@hguid`.
- **10.0.2 / 10.0.3:** the client's **local** stats file is read via
  `/contents/verify/@numbytesbzcf` (10.0.2), then also `@filename` and
  `@numbytesorig` (10.0.3), alongside `/contents/lastbackupcompleted/@gmt_millis`
  and `/contents/pauseinfo/@pauseuntil_reason` (`Couldn't get numbytesbzcf value
  from stats file %s`). Those values feed the `filecheck` request. The server's
  `filecheck` **reply** is still matched by substring for `file_check_is_clean`,
  `failure_reason`, `bzcomb_shrunk` and `remove_from_all_bzdone` lines, so the
  reply format did not change.
- **9.2.1.852:** `clientversion.xml` `<revision num>` gating
  (`clientversion.xml doesn't support end of life (rev %d)` and the same for
  hospice mode). The `<revision num="4"/>` in today's live XML enables
  `<endoflife>` and `<hospice>`.

Emulator impact: `sync_host_info` must emit the `/content/response/@…`
attributes above, or a 10.0.2+ client logs XPath errors. Done in
`apps/emulator/src/routes/control.ts` (§5).

### 4.5 Commit catalog (bzcomb) pipeline: 10.0.2 rewrite, same format

The `bzcf` container format is unchanged, but how it is produced and sent was
rebuilt:

- SQLite state: `CREATE TABLE CurrentBzCombs (BzDoneFilename, BzIndexSha1,
  BzffSha1, BzIndexSize, BzffCrc32, BzDoneSize, BzCombData)` and
  `UploadedBzCombs (Confirmed_UTC_Time, Filename, SizeInBytes, Sha1Hash)`.
- Three phases: `-prepare_bzcombs` → `-transmit_bzcombs` → `-verify_bzcombs`,
  with file names `bz_comb_%s_%s.bzcf` and `bz_done_%s_1.bzff`.
- Reconciliation against `bz_comb_inventory`, plus a new safety-freeze trigger:
  `Safety freeze pending: the bzcomb on the client is smaller than in the data center`.
- 10.0.3 folds the server's `bzcomb_shrunk` lines (in the filecheck XML) into
  `_RunFileCheckThenSelfHealIfNeeded`, and stops parsing their
  `ca_numbytes_bzcomb` / `client_numbytes_bzcomb` size fields. The size
  comparison now comes from the client's own inventory reconciliation.

### 4.6 Server → client instructions removed

- 9.2.1.860: the `delete_bzdone` instruction in the datacenter's self-heal XML
  (`per datacenter's instruction, fully commented out all contents of …`) was
  removed, so the server can no longer tell a client to blank a `bz_done`
  file.
- 10.0.3: `bzcomb_shrunk` lines are still honoured, but the server-reported
  byte counts in them are no longer parsed (§4.5).

The direction is to move repair authority from the server to the client
(`CheckInvalidHGUIDonFGUIDofBzDones…`, `CheckExpungedChunksOfDedupe…`,
`Function_AnalyzeLargeFilesForMissingChunks`), which then reports what it
could not fix via `upload_healing_report`.

### 4.7 Key material in bzff: the sealed file-key slot

10.0.3 added a parameter dump to `BzOpenSSL::EncodeFileInRamToBzffFormat`,
naming its inputs: `optionalPublicKey`, `optionalAesKey128bit`,
`optionalAesIV128bit`, **`optionalEncryptedFEKwhichIs256Bytes`**, followed by
`Storing optionalEncryptedFEKwhichIs256Bytes` or else `Storing
aesKey128andIVallInOne` → `BzEncryptWithRSAPubKeyInPlace`. The decoder side
has `TestPrivKeyWithFirst400BytesOfBzffFile`. The encoder itself is the same
from 9.1 on (only the logging is new), so this is not a format change.

The [capture log](capture-log.md#backblaze-chunk-encryption) has since
confirmed the slot on the wire. Every real chunk payload starts with a 256-byte
RSA-2048 PKCS#1 v1.5 envelope holding the AES-128 key and IV, sealed to the
account's escrowed public key; the AES-128-CBC ciphertext follows. An earlier
scan missed it because it tried OAEP padding and analysed Glaze's own chunks.
The strings above are the encoder side of that envelope, and since the encoder
did not change, every build in this range writes it. A Glaze upload that Backblaze's
own restore must read has to write the same envelope.
Compressible-type skip list next to it: `.html .doc .docx .lrcat .hds`.

### 4.8 Transport and libraries

| Component | 8.5.0.686 → 9.0.0.750 | 9.0.1.764 → 9.0.2.806 | 9.1.0.818 | 9.2.2.878 | 10.0.2.1048 → 10.0.4 |
|---|---|---|---|---|---|
| `bztransmit` (modern) | curl 7.65.3, OpenSSL 1.1.1p | curl 8.4.0, OpenSSL 1.1.1w (zlib 1.3 from 9.0.1.778) | curl 8.9.1, OpenSSL 3.3.2 | curl 8.9.1, OpenSSL 3.4.0 | curl 8.15.0, OpenSSL 3.4.5 |
| `bzdoinstall` | no HTTP stack (calls `bztransmit`) | same | curl 7.65.3 (system TLS) | curl 8.9.1, OpenSSL 3.4.0 | curl 8.15.0, OpenSSL 3.4.5 |
| **`bztransmit_legacy`** | does not exist | **curl 7.65.3, OpenSSL 1.1.1p (Jun 2022)** | unchanged | unchanged | **unchanged** |

- `bztransmit_legacy` first ships in 9.0.1.764, in the same release that
  moved the modern uploader to curl 8.4.0. It is the pre-9.0.1 TLS stack kept
  as-is: its application strings are identical to `bztransmit`'s, only the
  libraries differ, and both are x86_64+arm64. The installer picks one by OS
  version (`selectBzTransmit:major:minor:`). From 9.1 it ships in
  `legacyPayload.pkg` for hospiced OS versions
  (`Auto-update disabled, OS has been hospiced (legacy mode)`). Its TLS stack
  has been frozen at OpenSSL 1.1.1p and curl 7.65.3 through 10.0.4. Note that
  the 9.2.2.878 release note "OpenSSL 1.1.1za" does **not** match the
  `OpenSSL 1.1.1p  21 Jun 2022` string in the Mac legacy binary.
- 10.0.0: `bzutils::curl_easy::EnforceHTTPSForUrl` ("use of 'http://' is not
  supported … Are you meddling with config urls?") means `http://` overrides
  in `bzinfo.xml` no longer work. Any MITM or emulator setup must use TLS with
  a trusted CA, as the Wine capture already does.
- 10.0.0: the networking and utility layer (`BzHttp`, OpenSSL, JSON, pugixml)
  is linked into `bzserv`, `bzfilelist`, `bzcli` and `bzbmenu`. `bzserv` grew
  from 2.6 MB to 8.7 MB, then 14.5 MB in 10.0.3, so more processes can talk to
  the datacenter. `bzcli` (new in 10.0.0) adds a JSON settings schema:
  `installation{…}`, `settings{num_backup_threads, net_throttle,
  blocked_networks_add, lock_PEK, max_filesize_mb, …}` plus
  `--createaccount_or_signinaccount -groupId … -groupAuthToken …`.

### 4.9 Before 9.1 (8.5.0.686 → 9.0.2.806)

The upload path is the same as in §3 throughout. The protocol-relevant changes:

- **9.0.1.764: two uploaders.** `bztransmit_legacy` appears (§4.8), and
  `clientversion.xml` gains OS hospice and end-of-life handling (`hospice_list`,
  `hospiced_os`, `hospice_mode`, `endoflife`,
  `BZTRANSMIT - client version has reached End-Of-Life, exiting`). Local repair
  moves from scanning `bz_done` files to checking `bzfileids.dat`
  (`CheckSanityAndRepairBzFileIds`) and a new `bz_tofix.dat` list.
- **9.0.1.778: the client validates what it sends and receives.**
  `BzVault_CheckSanityBzCombFormatInRam` (`bzcomb_sanity_failed`), bzff marker
  checks (`No Bzff head marker`, `No bzx marker`, `No bzy marker`,
  `No end marker`), `VerifySHA1ofBzDone` (SHA1 of each `bz_done` line against
  the unencrypted data) and phased xLine validation. No new marker bytes. The
  same release drops the direct restore-zip download (`directRestoreServerUrl`,
  `DownloadNamedZipFileRestore - …`, 44 strings) in favour of the auth-token
  path, which now reads a `b2_url` field from the restore reply.
- **9.0.2.790: embedded B2 toolkit and old pod/vault calls removed.** Until
  then `bztransmit` contained a complete B2 command-line tool: `-b2_sync`
  (with a built-in tutorial), `-b2_upload_folder`, `-b2_split_file`,
  `-b2_list_buckets`, `-b2_hide_file`, `-b2_purge_*` and more, using
  `api.backblazeb2.com/b2api/v1/b2_authorize_account`, `b2_get_upload_url`,
  `b2_list_file_names`, `b2_download_file_by_id` and the `X-Bz-File-Name` /
  `X-Bz-Content-Sha1` upload headers. All of it goes, with debug verbs such as
  `-uploadbzff`, `-encodebzff`, `-makebatch`, `-genpubprivkeypair`,
  `-restorelist` and `-ssowebserver`. Removed from both `bztransmit` and
  BackblazeRestore at the same time: **`api/get_file_from_vault`,
  `api/get_bzff_backup_file_from_pod`, `api/get_userpriv_from_central_authority`,
  `api/get_bz_comb_for_date_from_central_authority`**. No replacement appears
  in the strings (`bz_comb_inventory` is 10.0.2). The B2 upload protocol was
  only ever used by that toolkit, never by the backup path. Session minting via
  `b2api/v1/b2_create_session_with_credentials` stays. bz_comb posts gain a
  timeout retry (`**** TIMEOUT - Retry post bz_comb - left count %d`).
- **9.1.0.818: install-time registration leaves `bztransmit`.** The
  `-at_install_time_checkuser|checkauth|checkhguid|addhost` verbs and their
  `api/at_install_time_*` endpoints (all still in 9.0.2.806) are removed.
  `bzdoinstall` / `bzinstall_mate` instead link curl and call
  `api2/at_install_time_add_host` and
  `https://secure.backblaze.%s/api2/get_server_time` themselves, with their own
  copy of the B2 login (`b2_create_session`, `b2_present_credentials`) plus the
  new SMS-fallback fields (§4.1). The second-touch cluster-authority URL file
  (`bzsecondtouchurl.txt`) is dropped; `bzfirsttouchurl` remains. 818 is
  half-migrated: `api/at_install_time_create_account_and_addhost` is still in
  `bztransmit` and goes in 832. Also new: `lock_PEK` (later a `bzcli` setting),
  skipped-files tracking (`##BZSKIP##`), `bzinstall.cfg`. Removed:
  `hexEncodedUserPriv.pem`.

**So 9.1.0.818 is a fair baseline for the upload protocol, not for
installation and registration**, which changed on both sides of it.

---

### 4.10 The restore app (`BackblazeRestore.app`, 9.0.0.742 → 10.0.4.1082)

Every installer since 9.0.0.742 bundles the restore app, so it has the same 21-build history as the
client. Its endpoints and restore mechanics were tracked per build and compared with the
[restore app release notes](https://www.backblaze.com/computer-backup/docs/restore-app-release-notes-mac).
This is the native transport in [capture log §8h](capture-log.md#8h-the-standalone-restore-app--a-third-transport-direct-vault-chunk-download).

| Builds | Transport | Evidence |
|---|---|---|
| 9.0.0.742 – 9.0.1.768 | **Downloader-style**: `api/restoreinfo` + `api/restorezipdownloadex` byte ranges with `bzftp` framing | `bzftp` strings present; no `api2/` restore calls |
| **9.0.1.778** | **Native vault restore arrives**: `api2/list_b1_computers`, `api2/user_b1_build_file_tree` (with `AssignRestoreId` / candidate list), `api/download_b1_files_from_vault`, hunk download and a SQLite chunk database, `b2_close_session`, `b2api/v2/b2_authorize_account` | `bzftp` gone; hunk strings rise from 50 to 156 |
| 9.1.0.818 | Candidate-list handling extended (`AssignRestoreId` references 4 → 7) | release notes: only "distribution files" |
| 9.2.2.878 | Email MFA (`credentialsType:"email"`); calls `api2/upload_restore_stats` | release notes: email MFA, chunk ordering, temporary files in a hidden folder at the destination |
| 10.0.0.1030 | Swift UI layer (`BZFoundationSwift`); also published as a standalone app | release notes: "new standalone Restore App" |
| **10.0.1.1038** | **Trimmed to a restore-only set** of 9 endpoints: four B2 session calls, `list_b1_computers`, `user_b1_build_file_tree`, `download_b1_files_from_vault`, `upload_restore_stats`, `inherit_backup_state_info_secure`. The bzff codec (`qbzend`, `TestPrivKeyWithFirst400BytesOfBzffFile`) and `restorezipdownloadex` are gone | string count 38,891 → 32,054 |
| 10.0.2 – 10.0.4 | Auth rate-limit handling (`RATELIMITING`) | release notes agree |

**What can be learned:**
- **The native transport is older than the notes suggest.** The notes present it as new in 10.0.0,
  but the vault-chunk restore path has been in the bundled app since 9.0.1.778 (April 2024).
  10.0.0 only repackaged it as a standalone app.
- **Restore no longer parses bzff.** Since 10.0.1 the restore app contains no bzff frame or
  RSA-envelope code. It still checks each downloaded chunk by `Fguid` and `Sha1Hash` (the
  `Chunks` table), has a `Can't decrypt the chunk.` error, and stores hunks as numbered `.zip`
  files (`%018jd.zip`, `RestoreProcessorZipArchive`). This points to
  `download_b1_files_from_vault` returning server-packaged hunks rather than raw vault bzff
  chunks. That fits the server-side decryption already seen for ZIP restores
  ([capture log §8b](capture-log.md#8b-zip-restore--official-client-file-verified)), but a captured
  response is still needed to confirm it.
- **The PEK goes to the server for browsing.** The tree call has always taken it as a parameter
  (`fetchRootFolderForHguid:folderId:privateEncryptionKey:beginDate:endDate:`).
- **Tree dates are server-sensitive.** The 9.2.2.878 notes fix a bug where locale-formatted
  dates, such as 12-hour AM/PM, made the server fail to load the tree. A client must send
  `beginDate` / `endDate` in a fixed format, not the user's locale.
- **The Downloader app cannot be diffed.** The Backblaze Downloader (the `bzftp` path, §8c) is not
  in any installer and has no public per-version download; it arrives only inside a prepared
  "downloader" restore. The standalone restore DMG on the B2 bucket is served only as the latest
  build.

## 5. Implications for this repo

1. **Nothing in the Glaze codecs (`packages/protocol-ts` and its ports) needs
   to change for version compatibility.** The batch, bzff and bzcf codecs and the session loop match
   every client from Jun 2023 to Oct 2026. Clients can report any `version` in
   that range.
2. **Trailing `0x71` = the `q` of `qbzend`.** Now described this way in the
   capture log, the spec and `packages/protocol-ts/src/bzmany2.ts` (§3 above).
3. **Emulator: done.** `apps/emulator` now has:
   - `sync_host_info`: the real `<content><response result="true" …/></content>`
     envelope with every §4.4 attribute, and hguid-only authentication like
     production. `renewal_fail_*` and `bzgeoloc` values are placeholders.
   - `set_pek`: accepts the 10.x JSON `{hguid, cluster_num, version, data}`,
     stores `data` opaquely per host, and returns production-style
     `400 {code:"bad_request", message:"required field … is missing"}`. The
     `{"result":"true"}` success body is an assumption. The emulator-only
     `{pek}` shorthand still works for the Glaze clients.
   - `set_pek_group`: same, plus required `groupId` / `groupToken`.
   - `bz_comb_inventory`: accepts the real `{accountId, hguid}` body and 500s on
     an empty `accountId`, as production does.
   - `api2/upload_healing_report` (validates `accountId` + `failures[]`,
     replies `{successful:true}`) and `api2/upload_restore_stats` (body shape
     unknown, stored as-is). Both are on the B2 tier, which is an assumption.
   - Covered by `npm run smoke`. `filecheck` needed no change (see §4.4).
4. **Auth**: support `credentialsType:"email"` and follow server `challengeType`.
5. **Capture next**: a 10.x `set_pek` request, to see whether its `data` blob
   is sealed (§4.2), and a PEK account's chunk envelope (§4.7).

## 6. Not covered

- **Windows**: the same bucket serves `windows/computerbackup/bzinstall-win32-<ver>.exe`
  (e.g. 9.2.2.897 and 10.0.4.1081 return 200). Not diffed here. Windows has one
  build with no Mac counterpart, **10.0.1.1069** (symlink / CVE fix), and moved
  to a 64-bit client in 10.0.1.1037.
- **10.0.3.1075**: named in the 10.0.4.1082 release notes but not served; only 10.0.3.1076 was diffed.
- **Builds before 8.5.0.686** (7.0.0.392 → 8.5.0.678 per the Homebrew cask) are
  no longer served by `secure.backblaze.com` or the B2 bucket.
- **Request shapes of the pre-9.1 install-time endpoints and the four
  pod/vault endpoints removed in 9.0.2.790**: only names and log lines are in
  the strings. Whether the server still answers them is untested.
