# Payload capture plan: official apps, fresh test vault

Status: plan, nothing run yet. Written 2026-12-08 on branch `claude/vault-download-capture`.

Purpose: close the gaps in [protocol-parity.md](../approach/protocol-parity.md) with evidence from the
official clients, not guesses. Every scenario below says which gap it settles and what we record. Where
the official behaviour is unknown, the plan captures it; it does not assume.

The account is new and holds only test data. That lets us plant **known plaintext** (files we generate
with fixed seeds and hash) so every captured chunk can be checked byte for byte, and lets us vary the
account's key mode, which a single long-lived account can't do.

## 0. Ground rules

- Test data only: generated files, no personal data. Fixture hashes (sha256) are committed; the files are not.
- Never commit passwords, SMS codes, session tokens or cookies, `authToken`/`clientToken`, private keys,
  decrypted plaintext, or raw chunk bytes from any account. Commit redacted shapes plus decoded
  summaries (lengths, offsets, header fields, hashes of fixtures).
- Raw captures (`flows*.mitm`, trace logs, chunk dumps) live under `captures/` outside git
  (`.gitignore` it) or in the scratchpad. The app's trace log writes the password and SMS code in plain
  text; scrub or delete it after each run.
- Restore to a scratch folder only. No destructive actions on the account except the deletion scenarios
  in phase E, which touch only the fixture.
- Record the exact client build for every run (`bztransmit --version`, app 10.0.4.1082 for the Restore app).

## 1. Capture methods (what we have, what each can see)

| Method | Sees | Status |
|---|---|---|
| **Restore app tracing** (`bzrestore.cfg` → `05:tracing`, `data_sent` / `data_received` / `curl_command`) | request and response bodies of the `b2api/*` login, `api2/list_b1_computers`, `api2/user_b1_build_file_tree` (all actions), `api/download_b1_files_from_vault`, `api2/upload_restore_stats` | **Works** (login calls verified). Restore calls untested. The app's HTTP client ignores the system proxy, so this is the primary route for the app. |
| **mitmproxy, bridge** (wildcard DNS → SNI forwarder → mitmdump upstream, as in [capture-log "How it was captured"](capture-log.md#how-it-was-captured)) | everything the macOS backup client sends, including `upload_batch_of_files` bodies | Used before with the Wine client. Needs a fresh check on the macOS client: the daemon ignores `HTTP(S)_PROXY`, and its libcurl has its own CA store. |
| **mitmproxy `--mode local:<process>`** (macOS 12 or later) | same, per process, no DNS tricks | Untried. Try first for `bztransmit`; fall back to the bridge. |
| **Official client's own state files** | `bz_done_*.dat`, `bzfileids.dat`, `bzdata/` logs on disk; server-independent | Free, local. Read-only copy before each phase. |
| **Web restore** (signed-in browser) | Zip restore path, `restoreinfo`, `myrestore_download`, tree browse | Captured once (§8g). Re-run for versions and deletions. |
| **Network Link Conditioner / pause** | resume behaviour of large-file parts | For phase C. |

**Gate 0 (do first, one hour): can we see a macOS backup upload in cleartext?** Install the official
backup client on a clean macOS account or VM, sign in with the new account, back up one 1 KB file, and
try `local:bztransmit`, then the bridge, until `upload_batch_of_files` appears with a readable body. If
neither works (CA pinned or bundled), stop and decide between the Wine client route that already worked
and instrumenting the client (`SSL_CERT_FILE` for the daemon via the launchd plist). Nothing below runs
until Gate 0 passes. The Restore app (sign-in, tree, download) does not depend on it.

## 2. Fixture (deterministic)

Generate with a script (`tools/capture/make_fixture.py`, to write) from a fixed seed. Content types matter
because the client compresses before encrypting: compressible text, incompressible random bytes, and
zero-filled. Sizes bracket every cutoff the notes disagree on (the 2020 notes versus the 2022 and 2023
figures; see [protocol-parity gap 2](../approach/protocol-parity.md)).

| Set | Files | Why |
|---|---|---|
| `tiny/` | 0 B, 1 B, 100 B, 4 KB | smallest chunk, empty file handling |
| `small/` | 1,000 files, 0.5–60 KB, text | batching: the "up to 999 files" boundary (1,000 forces a second batch) |
| `bound/` | files at N−1, N, N+1 bytes for N in 62,096; 1 MiB; 5 MiB; 10 MiB; 10 MiB+1; 20 MiB; 100 MiB | every candidate chunk, medium and large-part cutoff |
| `kind/` | text 1 MiB; random 1 MiB; zeros 1 MiB; already-zipped 1 MiB | compression and `zlib` behaviour, JPEG/zip skip rules if any |
| `names/` | unicode (NFC vs NFD), emoji, 255-byte name, spaces, leading dot, very deep path (40 levels) | path encoding in the catalog and tree |
| `mac/` | file with resource fork and xattrs, symlink, hard link, alias, package directory, 0-permission file | `IsRsrcFork` rows, what is skipped |
| `big/` | one 2 GiB random file | many large-file parts, resume |

Record `sha256` and size of every file in `fixture-manifest.json` (committed, no contents).

## 3. Scenarios

Each row: do it with the official app, capture, and record the listed facts. Phases are ordered so a
failure early doesn't waste the later ones.

### Phase A: account and keys (settles gap 6)

| # | Scenario | Capture | Record |
|---|---|---|---|
| A1 | New account, default (escrow) key, install client, first backup of `tiny/` | install-time calls (`at_install_time_add_host`, `hostkey`, `set_pek` absent) | what the public key looks like, where the escrow private key comes from, account id |
| A2 | Same account: turn on **Private Encryption Key** (PEK) in the client, back up a second fixture file | `set_pek` request and response | PEK blob format (the part marked partial in coverage), whether the chunk envelope changes, or only who can unseal |
| A3 | Restore both files by web zip and by the Restore app, with and without entering the PEK | trace logs, `restoreinfo`, `fetchRootFolder…privateEncryptionKey` call | whether the PEK is sent to the server (server-side decryption) or used on the client |
| A4 | Remove the PEK (return to default) | the matching call | whether old chunks are re-sealed |

Key question A3 answers: when is the vault byte stream raw sealed chunks, and when is it plaintext? Run it
**both** with default and PEK so the answer isn't specific to one mode.

### Phase B: first-upload payloads (settles gaps 1, 2, 3)

| # | Scenario | Capture | Record |
|---|---|---|---|
| B1 | `tiny/` alone | `upload_batch_of_files` bodies | one chunk per file? header fields, the fileId assigned, `qbzend` + JAMCRC trailer |
| B2 | `small/` (1,000 files) | all batches | files per batch (the 999 boundary), batch bytes, index layout, ordering, fileId allocation order |
| B3 | `bound/` one file at a time, backing up after each | bodies | for each size: number of chunks, chunk sizes, `k0_n…` versus `k5_n…` file naming, `cf…` ids, which sizes go whole, medium, or in 10 MiB parts |
| B4 | `kind/` | bodies | stored versus deflated, whether the header flags compression, zlib level (compare ratios on a known input), skip rules for already-compressed files |
| B5 | `names/`, `mac/` | bodies and catalog | path encoding, fork records, what the client refuses to upload |
| B6 | Decrypt every B-phase chunk offline with the escrow key: unseal 256 B, AES-128-CBC, inflate | local, script | confirm envelope per scenario; hash result against the manifest |

### Phase C: large files and interruption (settles gap 2, issue #2)

| # | Scenario | Record |
|---|---|---|
| C1 | `big/` 2 GiB | part size, part count, part naming, upload order, parallelism, `cf` id per part |
| C2 | Pause the client mid-file, resume | which parts are re-sent, whether a part restarts or continues, whether the fileId is reused |
| C3 | Kill the network (Link Conditioner) during a part, then restore it | retry logic, the error the pod returns, backoff |
| C4 | Back up two identical copies at different paths | whether the server dedups (the notes say it does not); fileIds differ? |

### Phase D: versions and fileId life (settles gap 3)

| # | Scenario | Record |
|---|---|---|
| D1 | Modify a small file (change one byte), re-back up | new fguid? same fileId? new chunk bytes (new key/IV each time?) |
| D2 | Modify only the mtime (touch) | does it re-upload? |
| D3 | Append to a medium file, and edit the middle of a large file | whole-file re-send or changed parts only |
| D4 | Rename and move a file and a folder | re-upload or catalog-only change; fileId survives? |
| D5 | Delete a file, back up, re-create it with the same path | does the old fileId come back (`bzfileids.dat`) |
| D6 | Restore point-in-time: the version between two edits | tree window (`beginDate`/`endDate`), which version the zip contains |

### Phase E: catalog and server state (settles gap 4)

| # | Scenario | Record |
|---|---|---|
| E1 | After each of the above: copy `bz_done_*.dat` and capture `upload_bzcomb`, `bz_comb_inventory`, `upload_backup_state_extras` | v5 line format, one line per chunk or per file, the order of lines, how `bz_comb` wraps `bz_done`, commit semantics (does the server reject a chunk no catalog line names?) |
| E2 | Upload chunks, then **interrupt before the catalog uploads** | whether the files show up in restore; cleanup timing ("the server cleans up chunks no `bz_done` records") |
| E3 | `filecheck` and self-heal after deleting `bz_done` locally | what the client re-sends, how it learns state from the server |
| E4 | Keep-version setting: 30 days versus 1 year versus forever; after the window, check pruning | when and how old versions disappear, and whether `bz_done` is rewritten |
| E5 | On a second Mac, sign in to the same account and inherit the first Mac's backup ("inherit backup state") | every `inherit_backup_state_*` request and response in order, plus the local files written | what `download_one_bzdone` returns (a day at a time?), what `download_commit` and `client_unfreeze` change, whether the new Mac then dedups and continues. Settles recovery from the official catalog (step 4) |
| E6 | Copy `bzdata` from a test macOS client (and from the Wine client) after a few backups, a change, a delete and a re-create, then read it with `bzclient inherit --dry-run --json --verify-sha1 --from <copy>` | the official client's own files (a read-only copy, as in the capture methods table above); no network | the census in capture-log.md (the dry-run no longer prints one, read the log by hand): flags, thread, filler widths, fguid shape against the fileId and `cf` ids, hex case, how `-` and `x` lines fill columns, what `=` lines look like, part numbering. Which Glaze ASSUMED values match or differ. Whether `4` and `5` lines coexist and what the `4` lines look like |

### Phase F: restore transports (settles gap 5 and the key question)

| # | Scenario | Capture | Record |
|---|---|---|---|
| F1 | Restore app, 3 small files, narrow window | tracing: `list_b1_computers`, `user_b1_build_file_tree` (`assign_restore_id_and_create_candidate_list`, `candidate_list_status`), `download_b1_files_from_vault`, `upload_restore_stats` | full request and response shapes; whether the response is a zip, raw chunks, or plaintext; `listOfFileIdsToRestore` format; `Fguid`/`Sha1Hash` meaning |
| F2 | Restore app on the PEK account, correct PEK, and wrong PEK | same | where the PEK goes; what decryption looks like on the wire |
| F3 | Restore app, one multi-chunk file (a `bound/` size) | same plus the local `restore.sql` / `FileChunks` rows | reassembly order (`SeqNum`, `FileOffset`), hunk size, `max_mbytes_per_dl_request` batching |
| F4 | Restore app after a modify (version) and after a delete | same | which version it picks, how deleted files show |
| F5 | Web zip restore of the same selection | HAR + `restoreinfo` | compare zip contents with F1 byte for byte |
| F6 | Restore app: unreachable vault, expired session, wrong password (error shapes) | tracing | error codes, retry intervals (`download_candidate_list.retry_interval_sec`) |
| F7 | Restore app, account with two backed-up computers (one renamed), then the same call after SMS 2FA | tracing: `list_b1_computers` | the response array's fields (hguid, name, last backup, cluster), order, deleted computers. Settles the host-listing half of step 4 |

For F1: if the app's `download_b1_files_from_vault` returns plaintext, the "escrow key is enough to
restore from raw chunks" claim doesn't apply to this path and Glaze keeps `get_chunk`-style retrieval
only as a self-hosted matter. If it returns sealed chunks, run the decoder from phase B6 on them.

### Phase G: mobile and other front doors (optional, last)

The Backblaze mobile app and the web "View/Restore" tree read the same catalog. After phase E, open the
tree for the test host in the web UI and in the mobile app and confirm they list exactly what `bz_done`
says. This is the acceptance test for gap 4: it shows the official catalog is sufficient.

## 4. Deliverables per phase

1. `captures/<phase>/` (not in git): raw flows, trace logs, `bz_done` copies, chunk dumps.
2. `docs/protocol/capture-log.md` new section per phase: redacted request and response shapes, tables of
   what was observed (sizes, counts, header fields). Use the evidence labels CONFIRMED / REPORTED / ASSUMED.
3. `tools/capture/decode.py` (to write): chunk decoder (header, unseal, AES, inflate, trailer check),
   `bz_many_files_2` splitter, `bz_done` v5 parser, `FileChunks` reassembler. Runs on local captures with
   the key supplied via an argument; has tests against fixture hashes; committed without data.
4. Update `docs/protocol/coverage.md` rows and the gap table in `protocol-parity.md` as each gap closes.

## 5. Order and effort

| Order | Work | Why this order |
|---|---|---|
| 1 | Gate 0 (cleartext view of a macOS upload) | everything in B–E depends on it |
| 2 | F1, F3 with Restore app tracing, default account | already working path; answers the key question first, cheap |
| 3 | A1, then A2–A4 on a **second** new account | determines whether restore captures are sealed or plaintext, without changing the key mode of the account used for B–E |
| 4 | B1–B6 | unblocks parity steps 1 and 2 |
| 5 | D1–D5, E1 | unblocks fileId reuse and the catalog |
| 6 | C, E2–E4, F2, F4–F6, G | edge behaviour and acceptance |

## 6. Risks and open choices

- **Gate 0 may fail** on the macOS daemon (bundled CA, pinning). The Wine route worked before and remains the fallback, but its client build may differ from current macOS builds; record both versions and don't generalise across them without a check.
- **2FA coverage.** The bearer-auth finding (`list_b1_computers`) holds for no-2FA and TOTP logins. SMS 2FA is untested on the new account's cluster; one run closes it.
- **SMS 2FA on a new account** every sign-in until a trusted client is enabled (`enableTrustedClient` exists in the sign-in request). Decide whether to enable it for the test account to cut the number of codes you type.
- **Backup client version.** Cutoffs vary by release. Pin one version for phases B–E and capture it; repeat B3 on a second version only if the numbers look unstable.
- **Account hygiene.** One account cannot test both key modes at the same time. A2 and A4 change the key mode; run them on a second new account so the B–E account stays on the default key.
- **Quota and time.** `big/` plus `bound/` is about 3 GiB of upload; a 100 MiB boundary file isn't needed if 20 MiB shows the same part size.
