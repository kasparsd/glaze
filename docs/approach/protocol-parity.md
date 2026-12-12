# Protocol parity: what Glaze uploads vs. the official client

**Rule** ([AGENTS.md](../../AGENTS.md#protocol-on-backblaze-upload-exactly-what-the-official-client-uploads)):
on a Backblaze destination, the data Glaze uploads, and the metadata that goes with it, match the
official client. Glaze improves only client-side logic: deciding what to upload, scheduling, the
local index, resource use and the interface.

**Changed 2026-12-10.** Parity is required on Backblaze connections. Glaze ships first as a
Backblaze client replacement; the self-hosted server is for local testing and an alternative
destination. A self-hosted destination supports both protocols, chosen per destination
([AGENTS.md](../../AGENTS.md#self-hosted-destinations-both-protocols-chosen-per-destination)):
`backblaze` sends exactly what Backblaze gets and is what the e2e tests use; `glaze`, the planned
default for self-hosted, uses a modern authenticated envelope. Only `backblaze` exists today:
step 1 below made self-hosted uploads use the official envelope. Gaps 1–3 below are Backblaze
requirements, and also hold for a self-hosted destination in `backblaze` mode.

This page lists where Glaze still differs, how sure we are of the official behaviour, and the order
to close the gaps. Evidence labels follow [spec.md](../protocol/spec.md): CONFIRMED (seen on the
wire), REPORTED (the client's author said so), ASSUMED.

## Production results (2026-12-11)

Run against a **test account** with three Docker Wine machines running the official Windows client
10.0.4.1081 (machine 1 `glaze-bzwine`, machine 2 `glaze-bzwine2`, machine 3 `glaze-bzwine3`), a
macOS Glaze host, and the Windows `bzclient.exe` under Wine on machine 2. Traffic was captured
with mitmproxy; captures and `bzdata` snapshots stay under `captures/` (git-excluded: they hold
tokens and keys). Every result below was seen on production, not on the emulator.

| # | Check | Result | Evidence | Commit |
|---|---|---|---|---|
| P1 | Register a Glaze host (`at_install_time_add_host`) | **Pass** after the fix. Random 24-hex hguids got HTTP 400; the official layout (millisecond time in even digits, node id in odd digits, from `bzdoinstall.exe`) is accepted | Glaze sign-in on production; both captured official hguids decode to their install times | `e486dd1` |
| P2 | `sync_host_info` authentication | **Pass.** Host public key as the `bzpostp` part, no `Authorization`, the official 24 fields. The old form got `empty_bzpostp` | Glaze backup on production | `e486dd1` |
| P3 | Small-file batches (`upload_batch_of_files`) | **Pass.** 0 refused across about 4,000 files | Glaze runs, `bz_done` | `e486dd1`, `cd27c71` |
| P4 | Large-file parts (`upload_to_vault`, 10 MiB) | **Pass.** 110, 120, 130 and 200 MiB files | Glaze runs | `e486dd1` |
| P5 | Medium files (15,000,000 B to 100 MiB, alone by `upload_to_vault`) | **Pass** after the fix. A 25 MiB file sent as a batch got HTTP 400 `content_length_greater_than_maximum` (including on retry); by vault it is accepted | Glaze run, index shows 0 rejected | `cd27c71`, `1e588e9` |
| P6 | Inner record (file's own `+` line, NUL, bytes) | **Pass.** Accepted on upload and restored byte-exact by Backblaze's web restore (P10) | 28 official chunks decrypted to derive it | `e486dd1` |
| P7 | Resume an interrupted upload | **Pass.** Killed 130 MiB (3 of 13 parts accepted) and 200 MiB (8 of 20) uploads resumed without resending accepted parts | Glaze runs (batch counts and bytes) | `cc3ccdf` |
| P8 | `=` dedup lines | **Pass.** 2,008 files moved to new paths were logged `=` and not uploaded; a copy (`hello-copy.txt`) appears in the restore tree | Glaze run, web restore tree | `cd27c71` |
| P9 | Catalog publication (`upload_bzcomb`, state extras, `host_testimony`, `bz_comb_inventory`, `filecheck`) | **Pass.** First comb accepted; the dashboard lists the Glaze computer with 4,028 files / 1,549 MB, latest upload today, 0 remaining | Glaze run, secure.backblaze.com overview | `8a91054` |
| P10 | Web restore of a file Glaze uploaded | **Pass.** `small/catalog-check.txt` listed in View/Restore Files; its single-file download was byte-identical (43 B, SHA-1 `c7b72ff78c77de12c00dec0335702cd10bd73174`) | Browser download compared with `cmp` | `8a91054` |
| P11 | Official inherit, official client to official client | **Pass.** Machine 2 inherited machine 1's backup (hguid `c735…0819`); machine 2's own computer shows as `old_inactive_…(Divorced)` | Captured `inherit_backup_state_info_secure`, `inherit_backup_state_download_request` (×2, a `bzib` binary of about 115 KB) and `…_commit` | n/a |
| P12 | Glaze takes over an official install (`bzclient inherit`, machine 2, Windows) | **Pass** after the fixes. Same hguid and cluster, 3,481 log lines kept byte for byte, every inherited path matched, 2,120 mtime-only files logged `= dp-` with no upload, 29 requests (308.7 MB of changed files), 0 refused. Before the fixes: `\\?\` path spelling matched no inherited path, and `ibs_code=none` drew `incorrect_ibs_code` and HTTP 500s | Glaze run on machine 2, captured flows | `e98dd26`, `1e588e9` |
| P13 | Round trip back: an official install inherits a computer whose files Glaze uploaded (Inherit Backup State, machine 3) | **Pass.** `inherit_backup_state_info_secure` showed the computer whose files Glaze uploaded and the Glaze Mac computer with `support_inherit="true"` and today's `last_backup_date_gmt`. After inheriting, machine 3's log held Glaze's lines (including Glaze's `+` line for `roundtrip-from-glaze.txt`, thread `u00`), and its first full scan of `C:` with the payload in place (3,342 files, timestamps identical to what Glaze logged) logged nothing for them and uploaded nothing; its only uploads were its own new files (2 batches). Nothing more in the next 25 minutes. The official client writes `#` bloat lines into its local `bz_done`; Glaze puts them only in the comb, and the official client accepted Glaze's log either way | Captured flows and `bz_done` on machine 3 | `8a91054` |
| P14 | Dashboard drive name from Glaze (was R3, `Drive_Unknown`) | **Pass.** After a Glaze pass with the volume reporting of `21f727c` (boot volume name in `top_level_drive_name_hex` and the testimony's `<mountpoint>`, official-format volume guid), the dashboard's Selected Drives for the Glaze Mac computer shows `Macintosh HD`. Several drives are built but not yet checked on production | Web dashboard, 2026-12-11 | `21f727c` |
| P15 | Remaining files after Glaze hands back (was R4) | **Pass for the round trip.** The computer Glaze took over and the official client re-inherited shows "2 files / 33 KB" remaining, the official client's own count, where it showed "1,219 files / 188 MB" while Glaze ran it. Whether Glaze's own progress fields are right after a takeover is still open: Glaze no longer runs that computer, so this was not rechecked | Web dashboard, 2026-12-11 | |
| P16 | The official Restore App restores a file Glaze uploaded (Windows `bzrestore.exe` 10.0.4.1081, machine 3) | **Pass.** `roundtrip-from-glaze.txt` (uploaded by Glaze on machine 2) came back byte-identical: same SHA-1 as the source and as Glaze's `bz_done` line, 40 bytes, modification time to the second. Requests, in order: `b2_create_session` + `b2_present_credentials` (sign-in with 2FA), `api2/list_b1_computers`, `api2/user_b1_build_file_tree` (23, one per folder opened; JSON with `folderList` and `b1FileInfoForDisplayTable`), a GET of the candidate list from the `b2-restoreCandidateList-003` bucket, one `api/download_b1_files_from_vault`, then `api2/upload_restore_stats`. The official client also sends `api/clientversion.xml` on every pass (R6) | Captured flows, machine 3 | |
| P17 | Restore through Glaze from Backblaze (`bzclient restore-account`, Mac, was R2) | **Pass.** Signed in as the Restore App does (password + TOTP), listed the account's five computers, walked the Glaze Mac computer's tree and restored `small/catalog-check.txt`: byte-identical (SHA-1 `c7b72ff7…`, 43 bytes), modification time equal to the millisecond, written under `--to` at its full path. Found on the way and fixed: a Mac computer's tree has one top folder named `/`; tree replies HTML-escape file names (`&#45;`); each folder must be opened with both `load_tree` and `folders_and_files`, as the app does; the candidate list's time columns are Unix milliseconds | Production, 2026-12-11 | this commit |
| P18 | `clientversion.xml` from Glaze (was R6) | **Pass.** A Glaze pass from the Mac sent the update check (once at start, then hourly, as the official client) and production accepted it (no refusal; a refusal now prints a warning). The official `bzpostinfo` blob is now decoded (an encoded `<info/>` XML, spec); Glaze still sends the plain testimony there (R27) | Production, 2026-12-11 | `70ef4a5` |
| P19 | Registered computer name (was R5) | **Pass.** `signin --host glaze-r5` registered `glaze-r5_2026_12_11`, and production's computer list (`list_b1_computers`) shows that exact name, the same `<name>_YYYY_MM_DD` form as the official client's computers | Production, 2026-12-11 | `70ef4a5` |
| P20 | One timestamp per batch (R9 cause) and the official retry policy (R26) | **Pass.** With `BZCLIENT_UPLOAD_TRACE=1` on a new computer: before `8dd1c57`, each target accepted one batch and refused the next with HTTP 500 `interrupted` (3 of 4 batches, 3,003 files left waiting, exit 1). With it, 4 of 4 batches and then 7 of 7 were accepted, batches 4 to 6 on the same targets as 0 to 2: 12,000 files, 0 refused | Production, 2026-12-11 | `17beec0`, `8dd1c57` |
| P21 | The post-sweep build (`46e1daf`: old-format readers removed, `u00` request number, R20/R22/R24/R25) and Glaze's first `-` (deleted file) lines on production, 2026-12-12, test computer `glaze-r5` | **Pass.** 305 new and edited files in 1 batch, accepted, 0 refused, exit 0; the index written by the pre-sweep build opened without a migration. With the deletion stamp cleared, the same pass wrote 20 `-` lines into `bz_done_20261212` and published the comb; the server accepted it (no error, `comb:20261212` recorded). A second pass with no changes exited 0 and moved `lastbackup` (R24). The account's computer list then showed `glaze-r5` at 12,280 files (12,300 uploaded less the 20 deleted), so the server applied the `-` lines. Not checked: whether the 20 stay restorable as deleted versions |
| P22 | Up to 4 batches in flight (R29, `d06dbc6`), 2026-12-12, test computer `glaze-r5` | **Pass.** 6,000 new files in 7 batches, 4 on the wire at once on 4 different pods, then batches 4 to 6 on the same slots as they freed. 7 accepted, 0 refused, exit 0. Each batch had its own `m` stamp, one second apart (`m103644` to `m103650`): the official client's 9 s spacing is not needed. Not tested: whether the server minds `bz_done` lines in batch order rather than finish order (no visible effect seen) |
| P23 | Restore a large file through Glaze from Backblaze (`restore-account`, 200 MiB uploaded in 20 parts), 2026-12-12, test computer `00b61a490c27` | **Pass after one fix.** The first run refused the file: the production list gives the header `k1_n00014` the whole size and each `k5_n` part line its own 10 MiB, while the code expected the whole size on every line (fixed in `fb34f89`, emulator corrected too). Then: 20 parts downloaded, each part's SHA-1 and size checked, file published only after that. Restored file byte-identical to the source (SHA-1 `e498fac5…`, 209,715,200 bytes), modification time equal, no temporary file left. Not seen yet: the size of a last part shorter than 10 MiB | Production, 2026-12-12 | `fb34f89` |

**What these prove.** Switching works both ways: official client to Glaze (P12), Glaze's uploads visible in and
restorable from Backblaze's own web restore (P9, P10), and Glaze back to the official client
(P13).

**Learned along the way.**
- Inheriting through Backblaze sends the account email, password and private key as hex fields
  (`hexemailaddr`, `hexpassword`, `hexprivkey`) in `inherit_backup_state_download_request`, so a
  Glaze inherit *from Backblaze* (not from a local install) needs the person's sign-in.
- `inherit_backup_state_info_secure` lists each computer with `support_inherit` and
  `reason_not_supported`. Before P9 the Glaze computer showed `support_inherit="false"`,
  `reason_not_supported="no_bzbackup_state_extras.bzff"` and `last_backup_date_gmt="0"`.
- The official client also re-uploads files whose mtime lost its milliseconds (1,209 files after
  the inherited payload was copied with second-resolution times). Glaze hashes such files and logs
  `= dp-` instead, a client-side improvement.
- Glaze now excludes what the official client excludes, including `/private/tmp`
  (`ca4ba03`), so test payloads must live elsewhere (we used `~/glaze-bbtest-payload`).

**Open results.**

| # | Check | State |
|---|---|---|
| R4 | Progress Glaze reports in `sync_host_info` right after a takeover ("1,219 files / 188 MB remaining" while Glaze ran the computer) | **Built, to check on production.** Glaze's sync now carries what the official client's does (`totfiles` = selected - remaining files, `totbytes` = selected - remaining bytes, `curbytes` 0: CONFIRMED on machine 3, 89 of 90 syncs), and files the server refused count as remaining. Scenario `takeover-totals`. Production check: take a computer over again and compare the website's counts with the official client's (P15) Open, 2026-12-11: the website shows Glaze's benchmark computer (machine 2) with 13,007 of 20,000 files remaining after a pass that uploaded all of them; cause under investigation (last report too early, a report cut off by a Docker crash, or a stale rescan report) Since 2026-12-11 the non-zero `curbytes` on machine 2 is explained: they came from hguid `5632a1...` while the benchmark ran the older `99916a1` binary; all 145 official syncs carry `curbytes=0` (code: constant `"0"` at `0x1400d3fad`). |
| R7 | Large files moved to a new path are re-uploaded (no dedup over 100 MiB) | Official behaviour INFERRED from the binary only: it hashes each 10 MiB part against existing large-file chunk ids (`PRE_DEDUP`, no-copy chunks) and should not re-upload. No capture has a moved large file. Experiment written in the [spec](../protocol/spec.md#large-files-that-move-r7) |
| R8 | 30-day re-check that Glaze-only uploads don't age out or go stale | Due 2027-01-10 |
| R9 | One batch got HTTP 500 from two upload targets before the third accepted it (machine 2 Glaze pass with the catalog, 2026-12-11); on production Glaze gets about 4 accepted batches, then HTTP 500 `interrupted, version: <v>, fguid: <fguid>` from the targets | **Cause found 2026-12-11, fixed, passes on production (P20).** Glaze gave every batch of a pass one timestamp (one `next_upload_stamp` per pass), so two batches to one target carried the same fguid, and a pod refuses an fguid it already accepted. The official client gives every batch its own `m<time>` ([spec](../protocol/spec.md#upload-targets-retries-and-speed-tests), "Batch timestamps": 51 batches, 48 distinct times, header time equals fguid time; a fallback keeps the time and changes only the cvt). Glaze now stamps each batch when it is built, unique and increasing within and across passes (`StampClock`, `Index::note_upload_stamp`); the emulator refuses a reused fguid with HTTP 500 as production does; scenario `batch-timestamps` fails on the old code. Production trace, 6,000 files: each target took one batch and refused the next. **Still UNKNOWN:** why a first send to an unused pod (`2034-13`, batch 1) was refused; the official client gets the same on 4 of 51 first sends (machine 3), and its fallback takes them. Official retry policy **CONFIRMED** (R26) |
| R10 | The official client also uploads speed tests (`speed_test_to_vault`): about 25.7 MB of 57.9 MB in the Windows benchmark pilot, 2026-12-11; Glaze sends none | Trigger and format CONFIRMED (spec): one 5-step run (10 KB, 10 KB, 100 KB, 1 MB, 10 MB) per `bztransmit` process after 50 files uploaded, if `allow_network_tests` is on; the 1 MB result becomes `kbitspersec` of later syncs. Server-side effect UNKNOWN (replies identical); experiment in the spec. Glaze may skip it, but sends `kbitspersec=201` always (R28) |
| R11 | Request shapes (e2e `official-shapes`, `restore-seeded`, fixtures made from the captures by `e2e/fixtures/make-fixtures.sh`): Glaze labels the JSON bodies of `b2_create_session`, `b2_present_credentials` and the restore calls `application/json` and writes keys alphabetically; the official clients send `application/x-www-form-urlencoded` and their own key order. Restore stats from a Mac also differ in `os` and the `systemInfo.hw` / `storage` keys | Production accepted all of it (P1, P17). Pinned by the scenarios so a change shows up; bring the labels and key order to the official form when cheap (INFERRED harmless, not tested against production) |
| R20 | Catalog index extension: official lower-cases ASCII `A`-`Z`, gives `.` for no extension and for a trailing dot, and takes `bashrc` from `.bashrc` ([spec section 9](../protocol/spec.md)) | **Built (2026-12-12).** `bzkit::catalog::index_extension` implements the rule and `index_body` uses it (`FILE.TXT` gives `txt`, `.bashrc` gives `bashrc`, `a.b.` and `Makefile` give `.`, non-ASCII letters untouched); unit-tested. Rule is code-confirmed only: no wire sample has such a name, so it stays ASSUMED on the wire until experiment E8 (`FILE.TXT`, `.bashrc`, `a.b.` on the Windows client). UNKNOWN: the meaning of the scan's bound of 100 in the client (a very long path may give `.` officially; Glaze does not copy it). Combs already sent with an upper-case extension stay as they are: a comb is rebuilt only when its day gets new lines, and then the whole index is regenerated with the new rule |
| R21 | Catalog day naming: official rounds the day to an odd day for the first 15 days after install, then to a 4-day bucket (1, 5, 9, 13, 17, 21, 25, 29), and reuses an existing file under 300 MiB. Glaze names each file by the UTC date of its lines (`packages/bzkit/src/bzdone.rs`, `bzengine/src/bzdone.rs`) | Wire-confirmed for the first 15 days (`20261209`, `20261211`); the later rule is code-only (E3). Differs now: Glaze makes more and differently named combs. Match the official rule, with the install date taken from the host, before relying on the server's day handling |
| R22 | A non-clean `filecheck` reply (`wrong_size_bz_comb_<n>`, seen on three machines after an inherit) and the instructions `bzcomb_shrunk`, `remove_from_all_bzdone`, `age_*_out_in_all_bzdone` | **Built (2026-12-12): log it, take no action** (`bzkit::catalog::parse_filecheck_reply`, `FilecheckReply::describe`, `publish_pass`). The reply's failed files and any other element's name are logged (`note: file check not clean ...`, never an instruction's fileId) and the pass goes on to its closing sync. Nothing is rebuilt, re-sent or removed; no code reads an instruction's attributes, so `remove_from_all_bzdone` and the rest can never be applied. A `safety_frozen` value is reported as a pass error, changing nothing. Tests: `bzengine/tests/publish.rs` (a reply with `remove_from_all_bzdone`: the log keeps every line, no new comb, a repeat does nothing), the parser unit test, and the `faults` scenario (step 3b). **UNKNOWN:** whether the server later reports `safety_frozen` for a stale comb (E2); what the official healing pass does (INFERRED from strings only, not copied) |
| R23 | Volume name for a host with a private encryption key: official sends hex(`Drive_<n>`), not the mount path | Glaze has no PEK support, so no difference today; add it with PEK support. Code-confirmed only |
| R24 | `lastbackup` in `sync_host_info`: official moves it on every completed pass, including passes that upload nothing | **Built (2026-12-12).** `record_if_complete` already recorded a completed pass that uploaded nothing; the gap was that the publication ran only when a day changed or a testimony was due, so `lastbackup` reached the server late or not at all. Now a completed pass newer than the last one a sync carried makes the publication due (a sync with the new `lastbackup`, and the testimony, as an official pass sends), and the daemon's idle heartbeat (hourly) runs such a pass. Tests: `bzengine/tests/publish.rs` (first sync, no repeat for the same pass, a nothing-uploaded pass moves it) and `native-upload` (an idle pass moves the emulator's `lastBackupMs`). **UNKNOWN:** the server's own condition for `last_backup_date_gmt` (E7); the one unreflected sync in the R4/P9 notes may still have another cause |
| R25 | A rebuilt comb can be 1 to 3 bytes smaller than the last one; the official client then appends one `#` bloat line and rebuilds (up to 50 iterations, then an error) | **Built (2026-12-12).** `publish::build_not_smaller`: the floor is the larger of the last comb sent and the size the server's inventory holds (a failed inventory fails the pass); one `#` line per rebuild, at most 50, then an error and nothing is sent. The accepted bloat lines now go into the day's log as rows and into the local file in the position they were added, as the official client keeps them (before: kept in the index and always put at the end of the comb); old index bloat moves into the log once, the comb's bytes unchanged. Tests: `bzengine/tests/publish.rs` (server holds a larger comb: bloat added, local file equals what was sent; 50 lines not enough: error, no upload, no line written; failed inventory) and unit tests of the loop and the move. **UNKNOWN:** whether the 50th rebuild is still tried (49 or 50 lines); the server's reply to a smaller comb (`bzcf_shrunk_on_client`, E2). Not built: `bzreports/bzlist_bzdone_bloat.txt` and the `bz_sent` stats file (local reports no server reads) |
| R26 | Retry loop and target fetches. Before: Glaze tried every one of its 4 targets once for a failed batch, then went on to the next batch until `max_failures` batches in a row failed, and a pass that lost batches still exited 0 | **Built, passes on production (P20).** Glaze now does what the official client does ([spec](../protocol/spec.md#upload-targets-retries-and-speed-tests)): one fetch per pass, 4 slots with a primary and a fallback, a refused batch goes at once to the fallback (re-sealed for its cvt) and the slot swaps when it accepts, a double failure fetches once more, rejects the batch and ends the pass (`--max-failures` default 1). Fallback choice and slot rule are ASSUMED (spec). Glaze also now **fails plainly**: a pass that ends with refused or unfinished batches prints `NOT FINISHED: N file(s) still waiting`, exits 1 (`upload incomplete: ...`), and a daemon retries after 120 s instead of waiting for a file change. `BZCLIENT_UPLOAD_TRACE=1` logs each attempt for finding the cause of the production 500s, which this change does not cure: they came from one timestamp for every batch of a pass (R9, fixed). A refusal of a first send to an unused pod still happens, officially too (spec), and the fallback handles it. Batches in flight: R29. Scenarios `upload-targets` and `faults`; the emulator's `distinctTargets` fault mode models one pod and one cvt per target |
| R27 | `clientversion.xml` `bzpostinfo`: Glaze sends the plain host-testimony XML (`LiveClient::clientversion(&testimony_xml)`, `bzengine/src/publish.rs`), as `bzdatap.zip`. The official client sends a different document: one `<info .../>` element of 114 attributes (no testimony), run through the fixed substitution `out[i] = T[(in[i] + i) & 0xff]` | Official format CONFIRMED (16 of 16 decoded, [spec](../protocol/spec.md#clientversionxml-and-its-bzpostinfo)). Production accepts Glaze's post (P18) but whether the server reads the blob is UNKNOWN, so the difference may be invisible. To match it Glaze would need: the table (public in the spec) and the encoder (a few lines), and a **real source for every attribute**: file statistics by type, drive list, speed test, local address, `account`. Do **not** invent or fake values, and do not send fields Glaze has no data for: a partial `<info/>` is a Glaze-only format. Build only the attributes Glaze can compute honestly and decide per attribute (personal ones such as `account`, `ipaddr_local`, `drives` need the user's consent). **Decided 2026-12-12: Glaze does not send the update check, and so no `bzpostinfo`, unless the user passes `--post-client-info`.** This is a deliberate difference from the official client, which always sends it hourly. Glaze uses nothing in the reply, and the report is about the user's computer. With the flag, Glaze sends the plain testimony as before (not official either). Pinned by the e2e `clientversion` scenario |
| R28 | Glaze sends `is_speed_test=false` and a fixed `kbitspersec=201` and no `speed_test_to_vault`; the official client sends the 1 MB speed-test result as `kbitspersec` | Client report only; no server effect seen (R10). Keep `201` or send a rate measured from real uploads (own choice, not a wire format) |
| R29 | Batches in flight. Before: Glaze sent one batch at a time (the biggest speed gap on a large first upload); the official client has up to 4, one per slot (CONFIRMED, [spec](../protocol/spec.md#upload-targets-retries-and-speed-tests)) | **Built 2026-12-12, passes the emulator (`concurrent-uploads`, unit tests with a fake pod), not yet checked on production.** `--batches-in-flight` (default 4). Stamps are issued in batch order when a batch is prepared and a resend keeps its body and `m`; a batch takes the next free slot; the index records batches in batch order whatever order they finish in (a crash re-uploads the unrecorded ones under new stamps and repeats no fguid); memory is capped by a byte budget and sealing by a gate ([spec](../protocol/spec.md#upload-targets-retries-and-speed-tests), "Batches in flight"). **UNKNOWN:** whether the pod needs the official 9 s spacing between batch times, whether the order of `bz_done` lines matters (batch order kept), and whether the official client lets the other slots finish after a double failure (Glaze lets them). Check on production with `BZCLIENT_UPLOAD_TRACE=1` on a large first upload: every batch accepted, no `interrupted` beyond the known first-send refusals |

## Gaps today (table written 2026-12-08, statuses updated 2026-12-12)

Gaps 1, 2, 3 and 4 are closed (steps 1 to 3 below). Glaze writes the `bz_done`
log locally, `-` lines included, and publishes it as `bz_comb` after each pass with the state
extras, testimony and file check ([spec §9](../protocol/spec.md#9-what-the-client-publishes-after-a-pass)). Production lists the files and restores them byte for byte (P9, P10, P16, P17). Gap 5 was reviewed in step 4: no endpoint could be
switched or removed, and each is marked transitional. They stay in the table with their evidence.

| # | Area | Official client | Glaze today | Evidence for the official side |
|---|---|---|---|---|
| 1 | Payload envelope | `sealed_FEK(256) ‖ AES-128-CBC(zlib(data))`, key and IV sealed with RSA PKCS#1 v1.5 to the account key ([spec §4](../protocol/spec.md#backblaze-default-account-payload)) | **Closed.** Both destinations write it (`native::build_official_chunk`). The key travels inside each chunk and the index keeps none. The old Glaze payload (`0x7d ‖ IV ‖ AES-CBC(data)`) reader was removed on 2026-12-12 (no Glaze build had run outside test hosts) | CONFIRMED (decrypted real chunks) |
| 2 | Chunk and batch sizing | small files whole, batched (up to 999 files); medium files one unit (`k0_n00000`); large files in 10 MiB parts (`k5_nXXXXX`). Cutoffs vary by release | **Closed (capture 2026-12-11).** Both destinations plan as the client does (`pack::plan_official_records`): files up to 15,000,000 B batch (sent at 10 MiB plaintext or 999 files; a file that would pass 15,000,000 B sends the batch and goes alone), larger files whole and alone by `upload_to_vault` up to 100 MiB, files over 100 MiB in 10 MiB parts. Constants are in `bzkit/src/pack.rs` | CONFIRMED by the capture except the large cutoff (between 99 and 120 MiB) ([spec §4](../protocol/spec.md#official-client-sizing-bz_done-v5-and-bz_comb-catalog)) |
| 3 | fileIds | one 16-hex short fileId per path for life (`bzfileids.dat`); large-file parts carry their own `cf<16hex>` ids; every version reuses the path's id | **Closed.** Both destinations: one id per path for life, reused by every version (`Index::path_file_ids`); a large file's parts take their own stable ids. The self-hosted server keys a chunk by fileId plus the upload's timestamp | REPORTED ([spec §1](../protocol/spec.md#1-identifiers)) |
| 4 | Catalog | `bz_done_YYYYMMDD_0.dat` v5 lines, uploaded as `bz_comb` (`upload_bzcomb`), with the state extras (`upload_backup_state_extras`), `host_testimony` and `filecheck`. Read by View/Restore, version pruning, USB restore, "Inherit Backup State" and the mobile apps | **Closed (production, P9 and P10).** The log is written locally, append-only ([spec §4](../protocol/spec.md#what-glaze-writes-locally-step-3)) and, after each pass, the changed days go up as `bz_comb` with the extras, testimony and file check, in the official order (`bzengine::publish`; [spec §9](../protocol/spec.md#9-what-the-client-publishes-after-a-pass)). Glaze's own encrypted catalog (`/glaze/v1/blobs`, self-hosted only) still drives recovery until the official one is read back; nothing on Backblaze | `bz_comb`, extras, testimony and file check CONFIRMED from two machines of the official client and re-derived by Glaze's code; Mac values of the extras ASSUMED; what the server does with a shrunk comb or a non-clean check UNKNOWN |
| 5 | Server endpoints | the datacenter API only | **Reviewed, not closed (step 4).** Self-hosted still adds `/glaze/v1/get_chunk`, `blobs` and `hosts`. None has an official replacement documented well enough to implement, so each stays, marked transitional in code, with the capture that unblocks it ([table below](#glaze-only-endpoints-and-behaviours-step-4-review)) | request of `list_b1_computers` CONFIRMED, its non-empty response and the whole vault download (`download_b1_files_from_vault`) and `inherit_backup_state_*` are not captured |
| 6 | Key custody | public key on the client; private key on Backblaze's servers (escrow, or PEK-protected) | self-hosted: the private key never leaves the client (recovery key) | REPORTED |

Gap 6 is about who holds the private key, not about the bytes uploaded. Keeping the private key on
the client is allowed as long as chunks are sealed exactly as gap 1 describes: the self-hosted
server stores the public key and never needs the private one.

## Capture 2026-12-10: what it confirmed and what it left open

Source: the official Windows 10.0.4.1081 client behind mitmproxy (full bodies), plus snapshots of
its `bzdata` folder, two machines. Request shapes are in
[spec §3](../protocol/spec.md#requests-as-the-official-client-sends-them-confirmed-10041081-capture-2026-12-1011).
Nothing here was sent to production by the change that follows from it.

**Closed by this change** (Backblaze and `backblaze`-mode self-hosted):

| Item | Official (CONFIRMED) | Glaze now |
|---|---|---|
| `sync_host_info` | no `Authorization`, 24 fields, host public key as `bzpostp` | same. A self-hosted host registers an escrow key that is not its data key, so the identity stores the registered key's public half; an identity saved without it falls back to the older token form, which the server still accepts |
| hguid | timestamp and node id layout | same |
| `get_b1_upload_urls` | no `Authorization`; JSON body with the official layout, labelled form-urlencoded | same body and label (it already sent no `Authorization`; the old body was compact JSON labelled `application/json`) |
| large-file parts | `upload_to_vault`, multipart `bz_auth_token`, `fguid`, `bz_sha1`, `bzdata`; one bare chunk; fguid has the part's id and the header's time | same (`LiveClient::upload_to_vault`); the part's fguid time is its header timestamp |
| `bz_done` `+` whole file | `m--` in a batch, `---` alone by vault; thread `u<NN>` per request | `u00` always: an accepted difference (D-8). The official NN is unexplained; production accepted `u00` and the official client read it back after the round trip (P13) |
| `bz_done` `+` part | flags `---`, `u--`, size = part size | same; the size was the whole file's |
| `-` lines | one daily check (stamp, 24 h); then `-` for every gone file, `r_h` fguid, size 0, dashes for times | same: the stamp is in the index, the lines are written at the check (index tombstone and restore unchanged) |
| inner record | `<len>_<own bz_done + line>`, NUL, file bytes | same, built after the fguid and time are chosen; legacy raw chunks still restore |
| type digit | `1` zlib, `0` stored: `.txt` always `1`; else 0 to 8 bytes `0`, random under about 900 `1`, random from about 1000 `0`, text `1` | the same rule (`native::compresses`), edges ASSUMED (spec §3); the emulator accepts both |
| sizing | files up to 15,000,000 B batch (flush at 10 MiB or 999 files); above that, alone by `upload_to_vault` whole up to 99 MiB; 10 MiB parts above (cutoff 99 to 120 MiB) | the same (`pack::plan_official_records`); the cutoff stays 100 MiB (ASSUMED). The 25 MiB file production refused is now one `upload_to_vault` |
| `=` lines | copy `d--`, mtime-only `dp-`, later empty files `d--`; nothing uploaded | built: index lookup by SHA-1 and size at seal time, the scan writes `dp-` for a touched file; restore of a deduplicated path works (e2e and engine test) |
| large-file lines | staged, merged in finish order into the log of the day the file was prepared, `!` `k1_n<count>` | the same (`done_parts`, released into the first part's day) |

The local server (`apps/emulator`) accepts and checks the official `sync_host_info` (the `bzpostp`
key must be the public half of the host's registered key), `get_b1_upload_urls` and
`upload_to_vault` forms. The older Glaze forms were removed on 2026-12-12.

**Still open, in the order that matters:**

1. **Large file edited in place, and large files in general (UNKNOWN).** In the capture a 120 MiB
   file with 1 MiB overwritten (mtime changed, size the same) and a 130 MiB file with 1 MiB
   appended were **not rescheduled** in any pass up to 23 minutes later; the new mtime was in the
   file list. No rule is named in the client's strings (a delay, a once-a-day rule or size-only
   detection). The client's log mentions a per-chunk SHA-1 cache of earlier uploads, which suggests
   only changed parts would be sent, but it was never observed. Glaze re-sends all 12 parts for a
   1 MiB change, immediately. It is not copied: the official behaviour is unknown. Capture needed:
   edit a large file and run passes for a day, snapshotting `bz_todo` and `bz_done`. Medium files
   (under 100 MiB) are compared by mtime and size only: an edit is re-uploaded whole under the same
   fileId (CONFIRMED), as Glaze does.
2. **Type digit edges.** The rule is in spec §3. Unpinned: the cutoff between 8 and 12 bytes
   (Glaze: 9 to 11 compress), between 800 and 1,000 bytes for random data (Glaze: 900), whether
   extensions other than `.txt` always compress (Glaze: no), and the compressibility test (Glaze:
   zlib on the first 64 KiB under 90%). Capture: random and text files of 9, 10, 11, 850, 900, 950
   bytes with extensions `.bin`, `.log`, `.csv`, `.json`, `.jpg`, `.zip`.
4. **`=` details.** Built (spec §4). Unknown: which time column is dashed on `=` lines (the capture
   excerpts show one), two identical files in one batch (Glaze uploads both), a source path that
   was deleted, whether large files qualify, and why one pass wrote a second `= dp-` line for 76
   files seconds after their `+`.
5. **Deletion check details.** Built to the capture. Unknown: the skip conditions beyond the 24 h
   stamp (one young `bz_done` file, no volume file list), what a rule change that excludes backed
   up files writes, and `x` (expiry) lines. The deletion stamp starts at the first pass, as in the
   capture.
6. **Long paths (CONFIRMED under Wine, UNKNOWN on Windows).** A file whose full path is 272
   characters (over MAX_PATH 260) was skipped at every pass with "could not read file,
   skipping", no line, retried each pass. Glaze reads and uploads it. Whether real Windows
   reads `\\?\` paths is unknown.
7. **Day roll.** The first log was named `bz_done_20261209_0.dat` though its lines are dated
   20261210, and a new file `bz_done_20261211_0.dat` started at 00:44 UTC on 2026-12-11 after the
   older file's `bz_comb` was sent. The client has `RoundDownBzDoneFileNameToReasonableOddDayInPlace`
   with an unknown rule. Glaze names files by each line's UTC date and the `!`/part lines follow
   the first part's day. Not matched: the naming and when a new file starts.
8. **`bz_done` timestamps.** *Superseded (`8dd1c57`, R9, P20).* Official small-file lines carry the
   batch's upload time. Glaze used to write one time for every batch of a pass; it now stamps
   each batch when it builds it.
9. **fileIds.** Official: a small per-host counter (`0x08`, `0x09` … on a fresh install, one id
   per path, parts take the following ids). Glaze: a counter seeded at `unix_ms * 1000`. Both
   are accepted by production; nothing shows that the size matters. Left as is. Evidence that
   would settle it: a Glaze backup that fails or is pruned oddly because of the ids, or the
   server-side consumer's documentation.
10. **Backblaze could not inherit a Glaze backup (REPORTED from production
   `inherit_backup_state_info_secure`); fixed, passes on production (P13).** The reply lists each
   computer with `hguid`, `onlinename`, `bzlicense`, `has_private_encryption_key`,
   `last_backup_date_gmt`, `plat`, `support_inherit`, `reason_not_supported`. Glaze's said
   `support_inherit="false"`, `reason_not_supported="no_bzbackup_state_extras.bzff"`,
   `last_backup_date_gmt="0"`. Glaze now pushes the extras (at the first pass, then every 24 h),
   the combs and a testimony, and its `sync_host_info` carries `lastbackup` and `steady_state`
   (it sent the install values on every pass; INFERRED to be why the date was 0). After the
   change the official client could inherit a Glaze computer (P13). (a) `onlinename` was the plain
   `nqhost` (official `<hostname>_YYYY_MM_DD`, Glaze a random 12-hex id); fixed, P19. Still open:
   (b) which condition sets `last_backup_date_gmt` is not known (two machines suggest the
   `lastbackup` of a sync, but a later sync was not reflected); (c) the Mac values of the extras
   (`bzinfo.xml`, `bzvolumes.xml`, the volume guid) are ASSUMED, as only a Windows sample exists.
11. **Requests Glaze did not send, now sent:** `upload_backup_state_extras`, `host_testimony`,
   `bz_comb_inventory`, `filecheck`, `upload_bzcomb`. `clientversion.xml` (the update check) is
   now sent too, once at start and then hourly (P18). Its `bzpostinfo` body is still Glaze's plain
   testimony, not the official encoded `<info/>` (R27).

## Order to close them

Each step lands on its own and keeps both destinations restorable.

1. **One envelope (gap 1). Done.** The self-hosted destination uploads the official envelope too.
   The client unseals the key with its own private key on restore, so the index keeps no file keys.
   - Both destinations name a version with a random 16-byte tag.
   - The tag's length no longer says which destination a row is for. Step 2 removed the column that
     once did (`chunks.shared_file_id`).
   - The encrypted catalog is unchanged. It lists the tag as the version key, and recovery restores
     from the chunks with the data key.
   - Chunk size (62,096 bytes) and fresh self-hosted fileIds were untouched by step 1. Step 2
     changes them.
2. **Official sizing and fileIds (gaps 2, 3). Done.** Both destinations plan, batch and name files
   the way the official client does.
   - **Cutoffs** (`bzkit/src/pack.rs`, each with its evidence in the doc comment). First
     chosen from the author's reports (2.5 MiB small tier); replaced on 2026-12-11 by what the
     10.0.4.1081 capture shows: batch of files up to 15,000,000 B, flushed at 10 MiB or 999 files,
     bigger files alone by `upload_to_vault`, parts above 100 MiB (the exact large cutoff is
     between 99 and 120 MiB). See the table above and spec §4.
   - **fileIds.** The `file_ids` table maps a path and a slot to an id for life. Slot 0 is the
     path's fileId and every whole-file chunk uses it. Part `i` of a large file uses slot `i + 1`.
     CONFIRMED (capture 2026-12-10): a part's chunk header, its `upload_to_vault` fguid and its
     `bz_done` `cf` column carry the part's own id. `ChunkSpec::id_slot` decides it, in one place.
   - **Server keying.** The self-hosted server stores a chunk by `(hguid, fileId, stamp)`, where
     the stamp is the 14-digit timestamp in the chunk header. A new version of a path reuses its
     fileId under a new stamp, so nothing is refused or overwritten. `get_chunk` takes a
     `timestamp` next to `fileId`. Chunks stored before this have stamp `''` and are read when
     the request carries no timestamp.
   - **Index.** Uniqueness is per `(fileId, version)`. The catalog covers every uploaded file on a
     self-hosted backup. The destination decides that, not a per-row flag.
   - **Memory.** The sealer holds at most queue depth times the largest batch. A batch is at most
     one 100 MiB file (a medium unit), so the worst case is about 700 MiB; the depth drops to 1
     when a batch could pass 16 MiB.
   - **Order unchanged.** The queue still leads with the smallest file per drive, then size
     ascending. A resuming large file keeps its size position (the official client runs
     unfinished large files first; ASSUMED harmless, order is not on the wire). Resume of the
     10 MiB parts is built: see "Resume" below.
3. **`bz_done` catalog (gap 4). Done; checked on production (P9, P10).**
   - **Done.** Every completed upload appends v5 lines to `bz_done_YYYYMMDD_0.dat` under
     `bzdata/bzbackup/bzdatacenter/` in the profile: `+` per whole file, `+` per large-file part
     with its `cf<16hex>` id, and `!` when all parts are in. The index is the source of truth and
     the files are written from it, so a crash never loses or repeats a line. The log never
     shrinks, and a shorter one is refused before any publication (`bzdone` health condition).
     Codec in `bzkit::bzdone`, with a TypeScript original and a Swift port, checked by
     `conformance/vectors/bzdone-v5.json`. Details and every ASSUMED value: [spec §4](../protocol/spec.md#what-glaze-writes-locally-step-3).
   - **Done: the `-` line.** A scan that finds an uploaded file gone appends it, once per
     deletion, in the transaction that tombstones the row (spec §4, issue #1 step 1). Its shape
     (no fguid, last size and mtime, no create time, `u--`) is still ASSUMED. A re-created path
     gets a new `+` with the same fileId. What the official client writes when an exclusion
     rule starts to cover a backed-up file is unknown; Glaze writes nothing. `=` lines are written
     (a copy or a move is logged `=` and not uploaded, P8; the details are under "still open"
     above). `x` lines are never written: no source says when the client writes them.
   - **Done: upload.** `bzengine::publish` sends, after each Backblaze pass, a `bz_comb` for each
     day whose log changed (never smaller than the last one, with `#` bloat lines when needed),
     the state extras (first pass, then every 24 h), a testimony, and after a comb the inventory
     and the file check, then a sync with the real progress. Formats, order and evidence:
     [spec §9](../protocol/spec.md#9-what-the-client-publishes-after-a-pass). The comb was
     reverse-engineered from 12 captured combs, each decrypted and re-derived by `bzkit::catalog`
     (the index, both SHA-1s, the trailer). The emulator's `backblaze` mode (`apps/emulator`,
     `routes/catalog.ts`) checks every field, the framing, every SHA-1 and, with the host key, the
     index against the `bz_done` file; the e2e scenarios cover it.
   - **Production check. Done (P9, P10, P13).** The dashboard lists the computer, the web restore
     tree lists the files, and an official client could inherit the computer. To repeat it: run one
     Glaze pass on the test host, then call `inherit_backup_state_info_secure` (`support_inherit`
     `true`, `last_backup_date_gmt` non-zero). Before the first pass, make sure the host's
     `bz_done` days are the ones to publish: every day with a log is sent once.
   - **UNKNOWN or ASSUMED in what is sent.** The Mac `bzinfo.xml` and volume values; the zip's time
     zone (UTC); upper-case or dot-leading extensions in the index; what the server does with a
     shrunk comb or a non-clean `filecheck`; the day-roll rule of the log file name; whether the
     server counts a pass that only adds `=` lines as a backup for the last-backup date.
   - **Next check.** Compare a real client's `bz_done` with Glaze's for the same files (from the
     capture above, or by installing the stock client on the same tree). Differences in flags,
     thread, timestamps or the `-`/`!` shapes are fixed in one place, `bzkit::bzdone`.
4. **Retire the Glaze extensions (gaps 4, 5). Reviewed 2026-12-08: nothing can be retired yet.**
   Every Glaze-only endpoint and behaviour was checked against the captures and docs. None has an
   official request and response documented well enough to implement faithfully, so none was
   switched or removed, and every e2e scenario keeps its current path. Each is marked
   `TRANSITIONAL` in code with the official call it stands in for. The table says what is
   missing; the capture requests follow it. `/glaze/v1/*` goes away call by call as those
   captures land.

## Glaze-only endpoints and behaviours (step 4 review)

| Glaze-only | Official equivalent | Evidence | Action | What unblocks it |
|---|---|---|---|---|
| `POST /glaze/v1/get_chunk` (raw chunk by fileId and timestamp) | `POST api/download_b1_files_from_vault`, the Restore app's transport (since 9.0.1.778) | RE only: call names, batching constants, local `FileChunks` schema. No request or response body captured. The app has had no bzff decoder since 10.0.1, so the response is probably server-packaged, which would also mean the server decrypts, impossible for a backup whose private key it never holds | Kept, transitional | F1 and F3: one traced restore of a small and a multi-chunk file, recording the response framing and whether it is sealed `bzff` or plaintext |
| `GET /glaze/v1/hosts` (the account's backups, with `hasEnvelope` and `meta`) | `POST api2/list_b1_computers` on the account's `caNNN` host | Request CONFIRMED (bearer `Authorization` + `Account-Id`, body `{}`; no-2FA and TOTP). Response captured only as `200 []` for an account with no computer. Item fields unknown. `hasEnvelope` and `meta` have no official place | Kept, transitional. Implementing the emulator's route would mean guessing the item shape | F7: trace `list_b1_computers` for an account with two backed-up computers (one renamed), record the array's fields. Then the client can call it and the emulator can answer it; `hasEnvelope` and the backup name then need a home (see blobs) |
| `PUT/GET/DELETE /glaze/v1/blobs/catalog/<drive>` (encrypted catalog) | the uploaded `bz_done` in `bz_comb` (`upload_bzcomb`), read back by `inherit_backup_state_*` | `bz_comb` layout CONFIRMED and sent ([spec §9](../protocol/spec.md#9-what-the-client-publishes-after-a-pass)). No `inherit_backup_state_*` download captured by Glaze; the emulator's handlers for them are placeholders | Kept, transitional | E1 (the `bz_comb` capture below) and E5 (inherit flow) |
| blobs `envelope` (data and catalog keys wrapped by the recovery key) | none: Backblaze escrows the private key (or re-wraps it with a PEK via `set_pek`) | Gap 6: Glaze keeps the private key off the server on purpose | Kept. Not a protocol gap to close: no wire format is invented for the official side, and Backblaze never sees it | Nothing. It stays unless the official `set_pek` model is judged enough for self-hosting |
| blobs `meta` (name, drive counts; plaintext) | none | Lets `recover` name a backup before keys are entered | Kept, transitional (rides on `hosts`) | Same as `hosts` |
| Encrypted catalog and `recover` / `takeover` reading it (`catalog.rs`, `profile.rs`) | rebuild state from the uploaded `bz_done` via inherit | `bz_comb` is sent (`bzengine::publish`); inherit flow undocumented | Kept | E1 and E5 |
| `GET /glaze/v1/info` (proposed in `destinations.md`) | none; discovery would need an official call | Not built, not called by any client | Not built; the proposal conflicts with the rule and is withdrawn until an official call serves it | Evidence of what a Glaze server can answer with official calls alone |

**Recovery from the official catalog is blocked, confirmed.** The official model rebuilds state
from the `bz_done` the client uploaded inside `bz_comb`. Two things are missing, either of which
alone blocks it:

1. (Closed in code, not yet checked on production.) Glaze uploads `bz_comb` after each pass
   (`bzengine::publish`), so the server holds the `bz_done`; reading it back needs point 2.
2. Glaze can't read it back: `inherit_backup_state_info[_secure]`, `_download_request`,
   `_download_one_bzdone`, `_download_commit` and `_client_unfreeze` have no captured request or
   response. The emulator's handlers return placeholders, not a modelled format.

So the encrypted catalog stays the only thing that rebuilds an index. There is one faithful step
that would come before the captures, and it was not taken: `bz_done` holds, per chunk, the
fileId and the chunk's timestamp (in the fguid), the path, size, modification time and SHA-1, and
a large file's part numbers. A recovery could rebuild index rows from those bytes, using the
local file as input (a restored Time Machine copy, say). It would not help a lost machine, whose
`bz_done` is gone. The only way to put it on the server today is a Glaze-only blob of the raw log,
which is a Glaze wire format that leaks paths in the clear, so it was not built. When E1 and E5
land, recovery reads `bz_done` through inherit, for versions written with the official envelope.


### Captures that unblock step 4

Add to [capture-plan.md](../protocol/capture-plan.md) (F7 and E5 are new there):

- **F7, `list_b1_computers` with data.** Restore app tracing, account with two backed-up
  computers, one renamed. Record the response array's field names and types (hguid, name,
  last-backup time, cluster), the order, and whether a deleted computer still appears. Also the
  same call after SMS 2FA on a `caNNN` cluster.
- **F1 and F3, `download_b1_files_from_vault`.** Request and response bodies, whether the answer
  is sealed `bzff` chunks (then switch `get_chunk` to it and keep the unseal on the client) or
  plaintext or a zip (then `get_chunk` stays: an own-key restore needs the sealed bytes).
- **E1, `bz_comb`.** Done (2026-12-11 captures, [spec §9](../protocol/spec.md#9-what-the-client-publishes-after-a-pass)); the production check above is what is left.
- **E5, inherit backup state.** On a second Mac, sign in to the same account and choose to
  inherit the first one's backup. Record every `inherit_backup_state_*` request and response in
  order: the id the info call returns, `download_request` and what `download_one_bzdone` sends
  back (the whole `bz_done`, a day at a time?), what `download_commit` and `client_unfreeze`
  change, and the local files written (`bz_done_*`, `bzfileids.dat`). With the same backup,
  confirm the new Mac then dedups and continues without re-uploading.

## Inheriting a backup from the official client

Backblaze calls this "Inherit Backup State"; Glaze uses the same word. The aim is to carry on a
backup the official client started, without uploading it again: use its hguid, read in its
`bz_done` log and continue it. `takeover` (moving a Glaze backup to another Mac) and `adopt` (the
planned Glaze-to-Glaze move in [destinations.md](../apps/destinations.md)) are different things.

1. **Stage 1: `bzclient inherit --dry-run`. Done.** Reads the official client's local state and
   reports. It changes nothing: files are opened read-only, nothing is created or locked, and
   `bzfileids.dat` is never opened (its format is not documented; the client binary has
   `bzfileids_from_all_bzdone` strings, which suggests it can be rebuilt from `bz_done`, so only
   its presence and size are reported). Code: `bzengine::inherit`.
   - **Reads** `bzdata/bzbackup/bzdatacenter/bz_done_*.dat`, every day, oldest first (`_1`, `_2`
     splits too). `--from` names the `bzdata` folder (a read-only copy works); the default is
     `/Library/Backblaze.bzpkg/bzdata` on macOS and `C:\ProgramData\Backblaze\bzdata` on Windows.
   - **Parses leniently.** Real logs mix line versions (`4` and `5` coexist; the version 4
     grammar is not documented), so a bad line is counted by reason, sampled with file and line
     number, and never stops the run. A path holding a tab makes a line with more than 14
     columns; how the official client writes such a path is unknown, so the line is reported as
     not parsed, not guessed at.
   - **Folds** the lines per path in log order: fileId, current version, large files by parts
     completed with `!` (parts without `!` are an incomplete upload, not a version), `-` deleted
     locally (a later `+` revives it), `x` expired (what `x` means is not documented; the last
     lifecycle line wins), `=` kept, counted and attached to the path (spec §4 says only that it
     is a deduplicated chunk; a path with only `=` lines is reported as reference only). It also
     reports a fileId on two paths and a path with two fileIds.
   - **Compares** live paths with the disk (`stat` only: missing, same size and modification
     time, or different; `--verify-sha1` hashes matching whole files and compares with the logged
     SHA-1) and with Glaze's index (read-only, no id allocated).
   - **No census.** An earlier build also reported every distinct column shape and a verdict for
     each ASSUMED value. It was removed on 2026-12-12: those values are now accepted differences
     (see "Accepted differences" below) and nothing in takeover used it.
   - **What it already settled.** Real lines quoted in the author's archive (a 2019 `+ k5` part
     line, `!` records from 2022 and 2023 on three different hguids:
     [2022](../plan/brianwski/archive/2022.md), [2023](../plan/brianwski/archive/2023.md)) all
     carry thread `u--`, and every `!` record has an `r_h<hguid>` fguid that is dashes except the
     cluster. They agree with each other, so Glaze now writes both (spec §4 "REPORTED values").
     They also confirm that a part line's fguid carries the part's own `cf` id. A real log still
     has to settle `+ k0` and `-` lines.
2. **Stage 2: the same command without `--dry-run`. Done (passes on production,
   P12).** Glaze becomes the same Backblaze computer: same hguid, same host public key, same
   fileIds and `bz_done` log. Nothing Backblaze already has is uploaded again. Code:
   `bzengine::inherit::{state, apply}`, `bzclient inherit`. The state it reads, with the evidence
   for each item, is in [spec §8](../protocol/spec.md#8-the-official-clients-local-state).
   - **No sign-in, no token reuse.** `sync_host_info` authenticates with the host public key
     (`bzpostp`, `bzauthenticatemethod=actualkey`, no Authorization header; CONFIRMED) and mints a
     fresh write token. The official client keeps only the public half (`userPub.pem`, 451 bytes);
     the private half is escrowed with Backblaze. So `inherit` needs the public key, the hguid and
     the cluster, and stores `auth_token = ""`. The first `backup` calls `sync_host_info` and that is
     the first request Backblaze sees from Glaze. The cached `bz_auth_token` in
     `bzdc_synchostinfo.xml` is short-lived and is deliberately not imported.
   - **Command.** `bzclient --profile <name> inherit [--from <bzdata>] [--install-dir <dir with
     userPub.pem>] [--public-key <file>] [--server production|<url>] [--lenient]
     [--skip-running-check] [--json]`. Defaults come from the official install locations. It
     reads the official folders and never writes to them.
   - **What it creates.** A Glaze backup prefix with `live-identity.json` (hguid, cluster, nqhost,
     the key text verbatim, Backblaze endpoints), `keys/pek_public.pem` (so no private key is
     needed to upload; restore needs the key Backblaze holds, which is not available locally),
     the official day files copied byte for byte into the log folder and into the index's
     `done_log`, the file rows (path, stat, SHA-1, a version tag) for every path the log says is
     uploaded and unchanged on disk, every fileId claimed, and `next_file_id` set to one past the
     highest id seen in `bzlastassignedfileid.dat`, `bzfileids.dat` and the log. The imported days
     are recorded as a never-shrink floor, so a later truncation freezes the backup.
   - **After it.** A scan finds a path unchanged when size and modification time (to the
     millisecond) match the log. Same bytes with a new mtime are hashed and only refreshed. Edited,
     new, missing-then-back and previously incomplete paths are uploaded; an edited file keeps its
     official fileId, a new file takes the next id.
   - **Refuses (exit 2, nothing written)** when: an official process is running (`bzserv`,
     `bztransmit`, `bzfilelist`, `bzscheduler`, the control panel, the installer; or the process
     list can't be read); the hguid or cluster differs between testimony, `bzinstall.xml`,
     `bzdc_synchostinfo.xml` and the log's fguids; the log holds another hguid; a split (`_1`..)
     file exists; a line is not UTF-8 or the last line has no newline (a client mid-write); no
     `userPub.pem`/`--public-key`, or one that is not an RSA public key; the prefix already exists;
     no `bz_done` files. `--lenient` overrides only: a fileId on two paths, a counter that can't
     be established (no counter file and the log has large or incomplete files), and a log whose
     paths are all in the other OS's style.
   - **State Glaze can't use** stays in the log byte for byte and is reported, but is not marked
     uploaded: lines it can't parse (version 4 and others), deleted, expired and incomplete paths,
     and files that changed or are missing. Anything still on disk is uploaded again under its
     old id. Nothing is dropped from the log.
   - **Found on the first production run (2026-12-11).** (1) Paths: Glaze keyed its index and wrote
     its log with `\\?\C:\...`, the official client with `C:\...`, so no inherited row matched and
     3,341 files were uploaded again under new ids; fixed (spec §8, "Paths"; existing Windows
     indexes keep the old spelling and must be inherited again). (2) `ibs_code`: an inherited host
     sends the code from `bzhost_testimony_x.xml` in every `sync_host_info`; Glaze sent `none` and
     got `ibs_err=incorrect_ibs_code` and `bz_cvt=no_cvt`. It is now read at inherit and sent. The
     HTTP 500 `interrupted` refusals of that run (batches of 194 to 369 files, all four targets)
     came after that reply; whether the code is their cause is NOT established. The batches were
     well formed (index and chunk SHA-1s, ids unique, sorted, none zero); `f0000000000000000` in
     their fguid is the official batch form (spec §2), not a bad id. (3) An mtime-only change of
     an inherited file now logs `= dp-` with the old fguid, found in the log, and uploads nothing.
   - **Publishing `bz_comb`** (`bzengine::publish`). Glaze uploads chunks under the official ids,
     continues the log and sends it as `bz_comb` after each pass, and Backblaze's catalog lists
     what Glaze uploads (P9, P10). Glaze can't restore imported versions through its own index:
     the index has no chunk records for them. Restore them through Backblaze (`restore-account`).
   - **Unverified.** The macOS locations of `userPub.pem` and `bzinstall.xml`, and the macOS process
     names, were not seen (no macOS official install was available); pass `--install-dir`. The
     `account_id` Glaze displays is `hexAccountId` from `bzdc_synchostinfo.xml` (ASSUMED the same
     id). The first `sync_host_info` from Glaze against production is the first real test of the
     key-only path. The official client tolerates Glaze having continued its log: an official install
     inherited the computer and uploaded nothing again (P13).
   - **Tests.** `packages/bzengine/tests/inherit_apply.rs` (synthetic state, refusals, scan result,
     ids), `apps/bzclient/tests/cli.rs`, and the `inherit` scenario in `e2e/scenarios/inherit.ts` (an
     "official" state is inherited against the emulator in `backblaze` mode, and the next backup
     uploads only the new and the changed file with continued ids, sealed to the official key).

## Accepted differences

Decided 2026-12-12, under the AGENTS.md rule "Match where it matters, not every internal". In each
row production already accepts Glaze's form, or the official internal is not read by anything the
user sees, so Glaze does not copy it. **Reopen a row only if production starts refusing the form or
a visible difference appears** (the website, the restore app, or the official client after a
switch back). The review behind it is [parity-relaxation-review.md](parity-relaxation-review.md);
its row numbers are used here.

Rows that need no code (nothing built, or main already keeps Glaze's form):

| Row | Official form | Glaze form | Evidence | Reopen if |
|---|---|---|---|---|
| P9c | three publish steps about 10 s apart, two testimonies per pass, hourly idle testimony, closing `sync_host_info` | one publish step after the uploads | production accepted it (P9, P13) | the dashboard lags |
| P18, R27 | `clientversion.xml` and `bzpostinfo` posted | skipped unless `--post-client-info` | a pass without it was accepted; the reply never depends on the post | a refusal names it |
| R7 | a moved large file is found again by its part hashes | re-uploaded | resource use only; no visible difference except bandwidth | bandwidth on moved large images matters (then add Glaze's own dedup, not a copy) |
| R10, R28 | speed tests; `kbitspersec=201` after one | none | replies identical with and without; no server effect seen | `choke_level` changes |
| R11 | `application/x-www-form-urlencoded` labels and the official key order on JSON bodies, restore stats keys | `application/json`, alphabetical keys. Main keeps this form; the implementation branch is not merged | production accepted both (P1, P17); scenarios `official-shapes` and `restore-seeded` pin the known gap | a refusal, or a change in what the server shows |
| R21, D-7 | catalog days named by the official rule | days named by the UTC date of the lines. Main keeps this form; the implementation branch is not merged | production accepted Glaze combs (P9, P13); web listing unaffected (P9, P10) | the web listing or a comb is refused |
| G-3a, D-9 | fileIds count up from `0x08` | counter seeded from `unix_ms * 1000` | accepted by production and by the official client on the round trip (P13) | the official client mishandles a large `bzlastassignedfileid` |
| D-1 | a large file edited in place: unknown | all parts re-sent | official behaviour unknown; Glaze's way is correct and costs only bandwidth | bandwidth |
| D-2 | type digit at the edges | see G-2a | see G-2a | see G-2a |
| D-5b | skip conditions beyond the 24 h stamp; `x` expiry lines | not written | unknown officially; the server expires files itself | files are not expired |
| V-5 | `bzreports/bzlist_bzdone_bloat.txt`, `bz_sent` stats | not written | local reports no server reads | none seen |

Rows whose code or state was removed on 2026-12-12 (each is also an accepted difference):

| Row | Official form | Glaze form | Evidence | Reopen if |
|---|---|---|---|---|
| V-2 | `bzdata/bzvolumes.xml` and `bzvol_system_volume/bzvol_id.xml` on disk; the short-id counter skips `0x999` and wraps above `0xff9` | Glaze's own profile no longer writes the two files (the extras zip still builds `bzvolumes.xml` from memory); the counter is `last + 1` | nothing read the files; the server sees only the guid and the extras zip. The official client's own bzdata is never touched | a volume's short id is refused (needs about 4,000 volumes) |
| D-8 | request number `u<NN>` = `batch % 20` | always `u00` | Glaze's `u00` line was accepted and read back by the official client (P13) | the official client misreads a line |
| I-1b | n/a (research tooling) | the format census in `inherit --dry-run` is gone, `REPORT_VERSION` is 2; the rest of the dry-run stays | no wire effect, no state | a real official log needs comparing with Glaze's assumed values (use a capture) |
| E-3 | n/a (Glaze emulator endpoint) | `GET /glaze/v1/hosts/<hguid>/max-file-id` removed | nothing in the client called it | none |
| R25b | n/a (Glaze's own earlier state) | the `bloat:<day>` migration and the other index migrations are removed | no Glaze build ran outside test hosts (user decision, 2026-12-12) | a build ships with such state |
| D-5a (X1) | one global check per 24 h (`deletion_check_ms`), all `-` lines written together | the stamp, `force_deletion_check` and the batching are removed; a file's `-` line is written once its tombstone is 24 h old, so a file that returns sooner gets none | production applied Glaze's `-` lines and dropped the 20 files from the computer's count (P21); nothing reads the time of a `-` line. An old `deletion_check_ms` row in an index is ignored | production or the website reacts to the time of a `-` line |

Kept on purpose, although the review listed them as RELAX: the retry slot and fallback rules (R26b,
X2) and the compression type-digit rules (G-2a, X3)
in code, R20 lower-casing, the daily log files and `bz_published.json`, the drive list and the
extras push. They stay as built until the user asks otherwise.

Platform differences:

| Difference | Why it is accepted | Evidence | Reopen if |
|---|---|---|---|
| **macOS: the daemon runs as the signed-in user, not as root.** The official Mac client's `bzserv` runs as root and can read every account's home folder. Glaze's LaunchAgent, even with Full Disk Access, can't read other users' homes (decided 2026-12-12) | Most Macs Glaze replaces the client on have one user, whose files Full Disk Access covers. A file Glaze can't read is never published as deleted (`scan.rs`, "unreadable is not deleted"), so the server keeps every version the official client uploaded; it shows as "Needs attention" instead. Windows does **not** take this difference: its daemon is a LocalSystem service ([windows-app.md](windows-app.md#the-daemon-a-windows-service-decided-2026-12-12)) | The engine rule in `scan.rs`. Still to add: an e2e scenario (roadmap E21). That the official client backs up other users' homes by default is ASSUMED; confirm on a two-account Mac | A takeover finds inherited paths under another user's home (roadmap E22 warns), or users report it |

## What is not a gap

These are client-side and stay Glaze's own: the SQLite index (in place of `bzfileids.dat` and the
in-memory tables), scanning and change detection, the upload queue, sealing in parallel, health
conditions, the watcher, and the app. They must not change what goes on the wire.

## Effect on open work

- **Issue #1, index retention.** Pruning on Backblaze is the server's job and reads `bz_done`, so it
  waits for step 3's upload. Local pruning never drops rows the server may still need, and never
  touches `done_log`, which is append-only. The `file_ids` table is never pruned, so a re-created
  file gets its old fileId back. Tombstoning (step 1) is done: `files.deleted_at` marks a deleted
  file and the `-` line is written with it. Retention and pruning (steps 2 to 6) are still open.
- **Issue #2, resumable uploads.** Built for the 10 MiB large-file parts, as in the official
  client, on both destinations. See "Resume" under step 2 in
  [engine-design.md](engine-design.md#resumable-large-file-uploads).
