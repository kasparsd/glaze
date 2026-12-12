# Parity relaxation review (2026-12-12)

Phase 1 of the review asked for in [AGENTS.md](../../AGENTS.md#protocol-on-backblaze-match-where-it-matters-not-every-internal)
("Match where it matters, not every internal"). **Nothing in the code was changed.** This page
decides, for every item in [protocol-parity.md](protocol-parity.md) and
[spec.md](../protocol/spec.md), whether Glaze must keep copying the official client.

Glaze copies an official behaviour only when it affects:

- **C**, correctness: the server stores, lists and restores the files;
- **S**, data safety: nothing makes the server drop, age out or forget files;
- **V**, what the user sees: the website, the restore app, or the official client after a switch back.

## Verdicts

- **KEEP**: serves C, S or V. The evidence column says which, and how strong it is.
- **RELAX**: production accepts Glaze's simpler form, or would without the internal, and nothing
  visible differs. It becomes an **accepted difference**. "Removes" says what could be deleted;
  where it says "nothing built", the difference already exists and only the chase stops.
- **UNSURE**: one named check settles it.

Never relaxed here, whatever the evidence: the takeover and inherit path, the encryption
envelope, chunk and fileId formats, the `bz_done` line shapes the official client reads after a
switch back, the never-shrink rule.

**Evidence strength.** "Production, repeated" means several passes or several hosts. "Production,
once" means one run, one host or one fresh account: weaker, and said so. "Capture" means the
official client was seen doing it, not that production accepts Glaze doing it. "Code only" means
the binary was read.

## Summary

| Verdict | Rows |
|---|---|
| KEEP | 56 |
| RELAX | 24 (15 need no code change: already not built, already decided, or a pointer to another row; 9 remove code or state) |
| UNSURE | 3 (P9b, P17b, S-1a) |

RELAX rows that remove code or client state (the list phase 2 would work from):

| # | Item | Removes |
|---|---|---|
| X1 | 24 h deletion-check stamp (D-5a) | one `done_meta` key (`deletion_check_ms`), `log_due_deletions` batching, `force_deletion_check`, 3 to 5 tests |
| X2 | Slot, swap and fallback-pair rules (R26b) | the slot table in `targets.rs` (about 90 of 257 lines, 3 of 5 tests), emulator `distinctTargets` fault mode can stay |
| X3 | Type-digit rule from the capture (G-2a) | `.txt` special case, 8-byte and 900-byte cutoffs in `native::compresses`; the capture experiment |
| X4 | On-disk mirrors `bzvolumes.xml`, `bzvol_system_volume/bzvol_id.xml` and the short-id wrap rule (V-2) | two write-only files and about 25 lines |
| X5 | `bloat:<day>` migration `move_bloat_into_log` (R25b) | one function, one test, a call in every pass (only if no shipped build wrote `bloat:` keys) |
| X6 | Format census in `inherit --dry-run` (I-1b) | `inherit/census.rs` (680 lines) and its section of `report.rs` |
| X7 | `max-file-id` endpoint (E-3) | emulator route, store function, three scripts, docs |
| X8 | R20 index extension lower-casing and E8 (R20) | about 8 lines and one test; the E8 capture. Optional |
| X9 | `u<NN>` request number (D-8) | `request_thread`; constant `u00`. Optional |
| X10 | Large-file part lines logged in the day of the first part (R21 follow-on) | the "first part's day" memory in `done_parts` and `release_done_parts`; use the completion day |

Already decided, recorded only: R11 and R21 (unmerged branch, not merging), R27 (done on main).

## A. Production results P1 to P20

| Item | Verdict | What it removes | Evidence | Risk |
|---|---|---|---|---|
| P1 hguid layout | KEEP | nothing | C. Random hguids got HTTP 400, official layout accepted. Production, repeated | Relaxing breaks sign-in |
| P2 `sync_host_info` with `bzpostp`, 24 fields | KEEP | nothing | C. Old form got `empty_bzpostp`. Production, repeated | Same |
| P3 small-file batches | KEEP | nothing | C. 0 refused in about 4,000 files. Production, repeated | Same |
| P4 large-file 10 MiB parts via `upload_to_vault` | KEEP | nothing | C. 110 to 200 MiB files. Production, repeated | Same |
| P5 medium files alone by vault, 15,000,000 B cutoff | KEEP | nothing | C. A 25 MiB batch got HTTP 400 `content_length_greater_than_maximum`; the exact limit lies between 15,000,825 and 26,219,065 B. Staying on the official numbers is the safe side. Production, repeated | None to keep. Batch flush at 10 MiB or 999 files is stateless (`pack.rs`) and costs nothing to keep |
| P6 inner record (`+` line, NUL, bytes) | KEEP | nothing | C and V. Restored byte-exact by web restore (P10), Restore App (P16) and Glaze (P17). Production, repeated | Restores break |
| P7 resume of 10 MiB parts | KEEP | nothing | Not an official internal: a Glaze improvement (resource use). State: `partial_uploads`, `partial_parts`. Official keeps a per-chunk SHA-1 cache too (log, not seen working). Production, once (130 and 200 MiB) | Dropping it only costs bandwidth on flaky links |
| P8 `=` dedup lines | KEEP | nothing | V and resource use. Copies and moves cost no upload; web restore lists the copy. State: `file_versions` plus its SHA-1 index. Without it a moved folder re-uploads in full. Production, once (2,008 files) | Removing it would be a regression in what the user pays in bandwidth |
| P9a catalog: `upload_bzcomb`, state extras, `host_testimony` | KEEP | nothing | C and V. Before them: `support_inherit="false"`, `reason_not_supported="no_bzbackup_state_extras.bzff"`, last backup `0`. After: dashboard lists the files and the official client inherits (P13). Production, once on a Mac host; extras Mac values ASSUMED | Switch back and the website listing break |
| P9b `bz_comb_inventory` (second call) and `filecheck` | UNSURE | If settled as not needed: the `filecheck` request, its 429 retry loop, the `Sent` fields only it uses (`crc_bzff`, `sha1_bzff`, `bytes_bzindex`, `sha1_bzindex`, `bytes_orig`, `comb_sha1`) in `done_meta` `comb:<day>`, the emulator check, and one request per pass | Official client only logs the reply in an ordinary pass (spec section 9), so the client gets nothing from it. The server compares the numbers and names a wrong size, so it may use the check as a signal that a comb is complete (INFERRED, nothing seen). Production, once, always sent | Single check: on the test account run passes with the second inventory and `filecheck` omitted, then compare dashboard counts, `inherit_backup_state_info_secure` (`support_inherit`, `last_backup_date_gmt`) and the web tree after 24 h. If nothing differs, RELAX |
| P9c three official publish steps about 10 s apart, two testimonies per pass, hourly idle testimony, closing `sync_host_info` | RELAX (already) | nothing built. Glaze runs one publish step after its uploads | Production accepted the single step (P9, P13). Production, once | None seen. Reopen only if the dashboard lags |
| P10 web restore of a Glaze file | KEEP | nothing | V. Byte-identical, SHA-1 equal. Production, once (one 43 B file) | Weak for large and binary files; P16 and P17 add little there |
| P11 official inherits official | KEEP | nothing | Reference result, no Glaze code. Capture | n/a |
| P12 Glaze takes over an official install | KEEP | nothing | C, S, V. Same hguid, log kept byte for byte, 0 refused. Production, once (machine 2) | Never relaxed |
| P13 round trip back to the official client | KEEP | nothing | V and S. The official client inherited Glaze's computer and uploaded nothing again. Official `#` bloat lines are in its local log only; Glaze keeps them only in the comb, and the official client accepted both. Production, once | Switch back breaks |
| P14 drive name `Macintosh HD` in the dashboard | KEEP | nothing here (V-1 and V-2 below split the parts) | V. Boot volume name and official-format volume guid. Production, once: one drive only, "several drives are not yet checked" | Dashboard drive list |
| P15 remaining files after Glaze hands back | KEEP | nothing | V. Round trip shows the official count. Production, once; Glaze's own fields after a takeover not rechecked | Wrong counts on the website |
| P16 official Restore App restores a Glaze file | KEEP | nothing | V. Byte-identical, mtime to the second. Production, once | Restore fails |
| P17 `bzclient restore-account` | KEEP | nothing | Glaze's own restore. Byte-identical, mtime to the millisecond. Production, once | Restore fails |
| P17b `upload_restore_stats` after a restore | UNSURE | If not needed: the `RestoreStats` counters, `restore_id`, the request, the `systemInfo` body (a report about the user's computer, as R27) | Official sends it last; failure never undoes a restore (code and capture). No effect is documented | Single check: restore a file with and without it on the test account and compare the web account's restore history. If identical, RELAX like R27 |
| P18 `clientversion.xml` | RELAX (decided, R27) | main already skips it unless `--post-client-info`. The flagged path sends a plain testimony, which is itself not the official body | Production accepted one pass (no refusal), but the reply never depends on the post. Production, once | With the flag Glaze sends a Glaze-only body. Consider removing the flag path and `clientversion_at` too (question 2) |
| P19 computer name `<name>_YYYY_MM_DD` | KEEP | nothing | V. The website lists exactly that name. Stateless. Production, once (one host name) | Cosmetic |
| P20 one timestamp per batch; retry and fallback | KEEP | nothing | C. Reused fguid gave HTTP 500 on every second batch; with unique stamps 11 of 11 batches and 12,000 files passed. Production, repeated. See R9 and R26 for the state this costs | Batches refused |

## B. Open results R4 to R28

| Item | Verdict | What it removes | Evidence | Risk |
|---|---|---|---|---|
| R4 progress fields (`totfiles`, `totbytes`, `curbytes`) | KEEP | nothing | V. Website remaining counts. Cost is one totals query (`publish_totals`, per volume). Capture, 89 of 90 syncs. On production still "built, to check" | Website shows wrong remaining files |
| R7 large file moved is re-uploaded | RELAX | nothing built. Drops the planned experiment and a part-level SHA-1 lookup for large files | Resource use only. Official behaviour INFERRED from strings; no capture. No visible difference except bandwidth | Bandwidth on a moved 100 GB image. Glaze may add its own dedup later, as a client improvement, not as a copy |
| R8 30-day recheck that Glaze uploads do not age out | KEEP | nothing | S. Due 2027-01-10. The one open check of the safety rule | If it fails, everything else is moot |
| R9 unique stamp per batch (`StampClock`, `last_upload_stamp`) | KEEP | nothing | C. Production refusals reproduced and cured (P20). State: one `meta` row. It could be derived from the newest stamp in `done_log` instead; not worth a change | Batches refused |
| R10 speed tests | RELAX (already) | nothing built | Server effect UNKNOWN, replies identical with and without. Official sends 25.7 MB of 57.9 MB in the pilot; skipping it is a resource gain | None seen; reopen if `choke_level` ever changes |
| R11 JSON content type and key order | RELAX (decided) | nothing on main (the change is on an unmerged branch). Keep scenarios `official-shapes` and `restore-seeded` as they are, they pin the known gap | Production accepted both forms (P1, P17). Production, repeated | The same family: the `get_b1_upload_urls` body label, restore stats keys. Treat them the same |
| R20 index extension rule (lower-case `A-Z`, `.` for none, `bashrc`) | RELAX | about 8 lines (`index_extension`) and one test; the E8 capture and the "bound of 100" question. Optional: it is stateless | Index is the paths-free second view of the comb for datacenter cleanup. No consumer is documented; none of the three criteria is touched. Code only, no wire sample | Unknown cleanup job groups files by extension. Low |
| R21 catalog day naming | RELAX (decided) | nothing on main | Glaze names days by UTC date of the lines. Wire shows only the first 15 days; later rule is code only (E3). Production accepted Glaze combs (P9, P13). See X10 for the follow-on | More, differently named combs. Web listing unaffected in P9 and P10 |
| R22 non-clean `filecheck`, instructions | KEEP | nothing | S. Built to log and do nothing; no code reads an instruction's attributes, so `remove_from_all_bzdone` cannot be applied. Capture: the official client does nothing either outside a freeze | None; this is already the relaxed form |
| R23 volume name for a private-key host | KEEP | nothing | Not built; no PEK support yet. Code only | Add with PEK |
| R24 `lastbackup` moves on every completed pass | KEEP | nothing | V. Website "last backup" and `last_backup_date_gmt` after switch back. Capture: equals the last sync in 5 of 5 comparisons. State: `last_complete_pass_at`, `lastbackup_synced`, an hourly idle pass. Built, not checked on production | A stale date looks like a stopped backup |
| R25a never-smaller comb floor and `#` bloat loop (50 tries) | KEEP | nothing | S. Four rebuilds came out 1 to 3 bytes smaller officially; the server's reaction to a smaller comb is UNKNOWN (E2) and "shrunk" is the freeze trigger. The server's inventory is the floor, which also covers a taken-over backup. State: bloat rows in `done_log`. Built, not checked on production | A frozen backup |
| R25b `move_bloat_into_log` migration of `bloat:<day>` keys | RELAX | one function, one test, a call in every `publish_pass`. Only if no shipped build wrote `bloat:` keys; today's hosts are test hosts | Not an official behaviour: a migration of Glaze's own earlier state | Ask first (question 1) |
| R26a one fetch per pass, 4 targets, one retry on a fallback, refetch and end the pass on a double failure, resealing for the fallback's cvt, `NOT FINISHED` exit 1 | KEEP | nothing | C. This is what stores the batch when a pod refuses a first send, which happens officially too (4 of 51). Production, repeated (P20) | Batches lost until the next pass |
| R26b round-robin over 4 slots, primary/fallback pairs per slot, slot swap on success | RELAX | `Slot`, `assign`, `swap` and 3 of 5 tests in `targets.rs`; replace with "current target, on refusal the next other pod, stay on the one that worked". In-memory only, no database state | The slot rule and fallback choice are ASSUMED (fit 3 of 9 passes); Glaze sends one batch at a time, so the 4 slots do not model the official in-flight pattern. Production P20 ran this code, so it shows the code works, not that nothing simpler would. Weak | Pod load pattern differs. None seen |
| R27 `clientversion.xml` and `bzpostinfo` | RELAX (decided, done) | main skips it unless `--post-client-info` (confirmed in `publish.rs`, `backup.rs`, `bzclient`) | See P18 | See P18 |
| R28 `kbitspersec=201`, no speed test | RELAX (already) | nothing built | No server effect seen (R10) | None |

## C. Gaps table (rows 1 to 6)

| Item | Verdict | What it removes | Evidence | Risk |
|---|---|---|---|---|
| G-1 payload envelope `sealed_FEK(256) + AES-128-CBC(zlib)` | KEEP | nothing | C and V. Web restore and Restore App read it. Production, repeated | Never relaxed |
| G-2 sizing: 15,000,000 B batch limit, 10 MiB or 999-file flush, 100 MiB large cutoff, 10 MiB parts | KEEP | nothing | C. See P5. Stateless planner. Large cutoff 99 to 120 MiB is an accepted unknown; Glaze keeps 100 MiB | Refusals above the limit |
| G-2a type digit rule (`.txt` always `1`, 0 to 8 bytes `0`, under 900 random `1`, else sample ratio) | RELAX | the `.txt` special case and the two byte cutoffs in `native::compresses`; replace with "compress, keep it stored if not smaller". Also the open item 2 capture | Only the digit matching the payload matters. Pods cannot read an encrypted payload; the restore side reads the digit. Glaze already sends digits the official client would not at the edges, and production accepted about 4,000 files. Production, repeated. Restore of a stored `0` chunk from Glaze is untested on web restore | Low: web restore of a tiny or random Glaze file. Check once with a 5-byte and a 2 KB random file |
| G-3 fileId format, one id per path for life, parts take `cf<16hex>` | KEEP | nothing | C and V. Web restore versions group by path and id. Never relaxed. State: `file_ids` (never pruned) | Versions detach |
| G-3a fileId counter size (Glaze seeds at `unix_ms * 1000`, official starts at `0x08`) | RELAX (already) | nothing built | Accepted by production and by the official client on the round trip (P13). Production, repeated | Official client inherits a very large `bzlastassignedfileid`; seen working once |
| G-4 catalog: `bz_done` log, `bz_comb`, extras, testimony, inventory, filecheck | KEEP, with P9b UNSURE | see P9b | See P9 and P13 | See P9 |
| G-5 server endpoints | KEEP | nothing | Self-hosted only, not a Backblaze concern. Marked transitional | None for Backblaze |
| G-6 key custody | KEEP | nothing | Self-hosted choice, no wire effect | None |

## D. Items open after the 2026-12-10 capture

| Item | Verdict | What it removes | Evidence | Risk |
|---|---|---|---|---|
| D-1 large file edited in place is re-sent in all parts | RELAX | nothing built. Stop asking for the day-long capture | Official behaviour unknown (not rescheduled for 23 min). Glaze's way is correct, only costs bandwidth | Bandwidth |
| D-2 type digit edges | RELAX | see G-2a | See G-2a | See G-2a |
| D-3 `=` details (which time is dashed, identical files in a batch, deleted source, large files) | KEEP | nothing. The `=` lines themselves stay (P8); the unknowns become accepted | V. Lines already built; production accepted P8 | A `=` line the web tree reads differently. None seen |
| D-4 `-` line (once per upload, shape ASSUMED) | KEEP | nothing | S and V. A file deleted locally must leave the web tree and start retention. **No production row shows a Glaze `-` line accepted.** Code and capture only | Highest untested item. Suggest one production check on the test host before anything else here |
| D-5a deletion check at most once per 24 h (`deletion_check_ms`, `log_due_deletions`, `force_deletion_check`) | RELAX | the stamp and `force_deletion_check`; the batching of all `-` lines at one moment. Replace with a per-file grace: write the `-` once the tombstone (`files.deleted_at`) is 24 h old. Keeps the churn guard (a temp file that returns never gets a line) without a global timer. About 45 lines and 3 to 5 tests in `deletion.rs` | Official: capture shows stamp and skip rule. Nothing reads the time of a `-` line; the website and retention see only the line. D-4 applies: the line shape is not yet seen on production | `-` lines at scattered times. None known. Do it together with the D-4 check |
| D-5b skip conditions beyond the stamp; `x` expiry lines | RELAX (already) | nothing built | Unknown officially; `x` is never written | Server expires files itself |
| D-6 long paths | KEEP | nothing | V. Glaze reads files the official client skips (Wine). Improvement, stateless | None |
| D-7 day roll naming | RELAX (decided, R21) | nothing on main | See R21 | See R21 |
| D-8 `u<NN>` request number `batch % 20` | RELAX | `request_thread`; write `u00` (the value seen in P13). Optional, about 5 lines | Meaning unexplained; Glaze's `u00` line was accepted and read back by the official client (P13). Production, once | None |
| D-9 fileId counter size | RELAX (already) | see G-3a | See G-3a | See G-3a |
| D-10 `lastbackup`, `steady_state`, `onlinename`, Mac extras values | KEEP | nothing | V. Same rows as R24, P19, P9a. (b) the server's own rule for `last_backup_date_gmt` stays UNKNOWN (E7); it stops being a blocker once R24 holds on production | Wrong dashboard date |
| D-11 requests now sent | KEEP, except `clientversion.xml` | see P18 | See P9 and P18 | See P9 and P18 |

## E. Steps, inherit and the Glaze-only endpoints

| Item | Verdict | What it removes | Evidence | Risk |
|---|---|---|---|---|
| S-1 one envelope for both destinations | KEEP | nothing | C. One writer, one reader. Production, repeated | None |
| S-1a legacy Glaze payload (`0x7d`, 256-byte sealed key in the index) read path | UNSURE | If no data outside test hosts used it: the reader in `native.rs`, `upload.rs`, `restore.rs`, the sealed-key branches in `index.rs`, the `init_chunks` rebuild migration and old-format tests (about 40 references across 6 files) | AGENTS.md says data already written to a self-hosted server stays readable. The legacy payload predates the two protocol modes, so it is not obviously covered | Single check (question 1): was any self-hosted backup ever written with it that matters |
| S-2 official sizing and fileIds on both destinations | KEEP | nothing | See G-2, G-3. Self-hosted key `(hguid, fileId, stamp)` is a Glaze server rule | None |
| S-3 `bz_done` log: `done_log`, `done_parts`, daily files, `done_files`, `done_published`, `bz_published.json` sidecar | KEEP | nothing | S. The log is the website tree. The daily files and the sidecar are the copy that survives an index rolled back to an older snapshot; with only the index, a rolled-back log padded by the inventory floor (R25a) could replace the server's catalog with a shorter one, and Backblaze safety-freezes a shorter log. Cost: about 300 lines (`sync_files`, `reconcile`, sidecar). Reported by the client's author; the freeze trigger itself not seen | A frozen or shortened catalog. Not worth the saving |
| S-3a `done_parts` staging (part lines held until `!`) | KEEP, with X10 | the first-part-day rule only (X10) | V. Lines for an unfinished large file are an incomplete upload, not a version (REPORTED, three real hguids). Unknown how the web tree shows part lines without `!` | A half-written file listed |
| S-3b `done_deleted`, `-` once per upload | KEEP | nothing | See D-4 | See D-4 |
| S-4 retired extensions: nothing retired | KEEP | nothing | Review result | None |
| E-1 self-hosted `get_chunk`, `hosts`, blobs `catalog`, `envelope`, `meta`, encrypted catalog and `recover` | KEEP | nothing | Self-hosted only. No official equivalent documented, so no wire format is invented for Backblaze. These keep the catalog tables (`catalog_dirty`, `catalog_drives`, `meta` `catalog_*`) alive for self-hosted; Backblaze passes do not use them | None for Backblaze |
| E-3 `GET /glaze/v1/hosts/<hguid>/max-file-id` | RELAX | emulator route, `livestore` function, three scripts (`glaze-check`, `load-test`, `store-check`), four docs. Nothing in the client calls it | Parity doc already says "unused by the client, then delete" | None |
| E-4 proposed `GET /glaze/v1/info` | KEEP | nothing | Not built; already withdrawn | None |
| I-1a inherit `--dry-run`: read-only fold and compare against disk and index | KEEP | nothing | Part of the takeover path: the user sees what would happen before it does | Never relaxed |
| I-1b the format census: a verdict for each ASSUMED value | RELAX | `inherit/census.rs` (680 lines) and its report section. This is read-only research tooling for values that are now accepted differences. Lives in the inherit path, so **needs your explicit yes** | No wire effect; no state. The ASSUMED values it checks have no visible effect | Lose the way to compare a real log with Glaze's assumptions. Nothing in takeover depends on it |
| I-2 inherit stage 2: same hguid, key, fileIds, log copied byte for byte, `ibs_code`, plain-path spelling, refusals (running process, hguid mismatch, split files, partial line), never-shrink floor | KEEP | nothing | C, S, V. Each refusal and field came from a production failure or a captured value (P12). Production, once (one machine, one OS) | Never relaxed |
| I-3 inherit from Backblaze (needs the person's sign-in) | KEEP | nothing | Documented only; not built | Not applicable |
| W-1 "What is not a gap": local SQLite, scanner, queue, sealing pool, watcher, health conditions | KEEP | nothing | Not parity | n/a |
| W-2 issue #1 retention, issue #2 resume | KEEP | nothing | Own work; no official copy | n/a |

## F. Spec items and Glaze state that belong to no parity row

| Item | Verdict | What it removes | Evidence | Risk |
|---|---|---|---|---|
| V-1 volumes: official-format guid, `Drive_<n>` and the persistent list with last-seen time for a detached drive (`glaze_volumes.json`) | KEEP | nothing | V and S. A drive missing from the testimony could look removed, and the server's detached-drive rules may then apply to its files. E5 (server effect of a detached volume) was never run, so the safe side is to report it as the official client does. Production, once, one drive | A drive's files treated as gone |
| V-2 on-disk copies `bzdata/bzvolumes.xml`, `bzdata/bzvol_system_volume/bzvol_id.xml`, and the short-id counter's skip of `0x999` and wrap above `0xff9` | RELAX | the two files (write-only: `publish.rs` builds the extras from memory, nothing reads them) and about 25 lines; the wrap rule needs 4,000 volumes | The server sees only the guid and the extras zip. No criterion touched | None |
| V-3 extras zip with all 10 official entries, pushed at first pass then every 24 h (`extras_pushed_at`) | KEEP | nothing | V. The official client inherits from it (P13); a stale `bzlastassignedfileid` could make it reuse ids | Switch back |
| V-4 testimony hourly when idle (`testimony_at`) | KEEP | nothing | V. The hourly idle heartbeat already makes it due every hour through R24, so the interval row adds little. Could be dropped as a separate state key; not worth it | None |
| V-5 `bzreports/bzlist_bzdone_bloat.txt`, `bz_sent` stats | RELAX (already) | nothing built | Local reports no server reads | None |
| V-6 `absent_roots` and unreadable-path guards (not parity) | KEEP | nothing | S. They stop an unplugged drive or a permission error from writing `-` lines for files that still exist | Mass deletion lines |
| V-7 `files.inode`, `ctime_ns`, `drive` columns | KEEP | nothing | Not parity: Glaze's own change detection and per-drive totals | n/a |

## G. Accepted differences to record in protocol-parity.md

Phase 2 would add these to the parity doc, each with its production evidence. Items marked (done)
need no code at all.

1. R11 JSON content type and key order (decided; production accepted, P1, P17).
2. R21 catalog day naming (decided; production accepted Glaze combs, P9, P13).
3. R27 and P18 `clientversion.xml` (done on main).
4. R10, R28 speed tests and `kbitspersec=201` (done).
5. R7 large files moved are re-uploaded; D-1 large files edited in place are re-sent in full.
6. G-3a, D-9 fileId counter size.
7. P9c one publish step, one testimony, closing sync; V-5 local bloat and stats reports.
8. D-5b `x` lines, deletion skip conditions.
9. G-2a, D-2 type-digit edges (after X3).
10. R20 index extension rule, D-8 request number (optional).
11. R26b slot and fallback pairing (after X2).

## H. What I would do in phase 2, in order

1. Ask question 1 and 2 below; they decide X5, S-1a and the flag path of R27.
2. One production check on the test host: delete a file, let a pass write the `-` line, confirm the
   web tree drops it. This settles D-4 and makes X1 safe. Nothing here was run in this review.
3. X1, X2, X3, X4, X7 (no visible effect, small, independent).
4. X5, X6 only after the questions are answered.
5. Run the P9b and P17b checks, then decide those two UNSURE rows.
6. Update protocol-parity.md: move every RELAX row into one "Accepted differences" table; keep the
   open production checks (R4, R8, R24, R25a, D-4) as the only open list.

**Status (2026-12-12):** done on the cleanup branch. X4, X5, X6, X7, X9 and the legacy readers are removed; X2, X3, X8 and X10 stay as built; X1 was done afterwards (per-file 24 h grace, see protocol-parity.md). The no-code RELAX rows are recorded in protocol-parity.md under "Accepted differences".

## Questions for you

1. Has any build other than the test hosts ever written the legacy Glaze payload, the `bloat:<day>`
   keys or the pre-`stamp` chunk table? If not, S-1a and X5 can go, together with the one-time
   migrations in `index.rs`.
2. Keep the `--post-client-info` flag at all? With it Glaze sends a Glaze-only body, which the
   protocol rule does not allow on Backblaze. Removing it deletes `clientversion_at`, the hourly
   timer, the scenario `clientversion` and the update-check call.
3. May the format census go (X6)? It is the only row that touches the inherit path.
