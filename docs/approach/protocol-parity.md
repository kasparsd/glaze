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

## Gaps today (2026-12-08)

Gaps 1, 2 and 3 are closed (steps 1 and 2 below). Gap 4 is half closed: Glaze writes the `bz_done`
log locally, `-` lines included, and doesn't publish it (step 3 below). Gap 5 was reviewed in step 4: no endpoint could be
switched or removed, and each is marked transitional. They stay in the table with their evidence.

| # | Area | Official client | Glaze today | Evidence for the official side |
|---|---|---|---|---|
| 1 | Payload envelope | `sealed_FEK(256) ‖ AES-128-CBC(zlib(data))`, key and IV sealed with RSA PKCS#1 v1.5 to the account key ([spec §4](../protocol/spec.md#backblaze-default-account-payload)) | **Closed.** Both destinations write it (`native::build_bzff_chunk_with_key`). The key travels inside each chunk and the index keeps none. The old Glaze payload (`0x7d ‖ IV ‖ AES-CBC(data)`) is read-only | CONFIRMED (decrypted real chunks) |
| 2 | Chunk and batch sizing | small files whole, batched (up to 999 files); medium files one unit (`k0_n00000`); large files in 10 MiB parts (`k5_nXXXXX`). Cutoffs vary by release | **Closed (capture 2026-12-11).** Both destinations plan as the client does (`pack::plan_official_records`): files up to 15,000,000 B batch (sent at 10 MiB plaintext or 999 files; a file that would pass 15,000,000 B sends the batch and goes alone), larger files whole and alone by `upload_to_vault` up to 100 MiB, files over 100 MiB in 10 MiB parts. Constants are in `bzkit/src/pack.rs` | CONFIRMED by the capture except the large cutoff (between 99 and 120 MiB) ([spec §4](../protocol/spec.md#official-client-sizing-bz_done-v5-and-bz_comb-catalog)) |
| 3 | fileIds | one 16-hex short fileId per path for life (`bzfileids.dat`); large-file parts carry their own `cf<16hex>` ids; every version reuses the path's id | **Closed.** Both destinations: one id per path for life, reused by every version (`Index::path_file_ids`); a large file's parts take their own stable ids. The self-hosted server keys a chunk by fileId plus the upload's timestamp | REPORTED ([spec §1](../protocol/spec.md#1-identifiers)) |
| 4 | Catalog | `bz_done_YYYYMMDD_0.dat` v5 lines, uploaded as `bz_comb` (`upload_bzcomb`). Read by View/Restore, version pruning, USB restore and the mobile apps | **Half closed.** The log is written locally, append-only, for both destinations ([spec §4](../protocol/spec.md#what-glaze-writes-locally-step-3)). It is not uploaded: `bz_comb`'s byte layout is unverified, so `upload_bz_comb` stops at an "unverified format" error. Glaze's own encrypted catalog (`/glaze/v1/blobs`, self-hosted only) still drives recovery, and stays until the official one can be uploaded and read back (step 4); nothing on Backblaze | v5 line layout from public parsers; `bz_comb` container start captured, inner layout unverified |
| 5 | Server endpoints | the datacenter API only | **Reviewed, not closed (step 4).** Self-hosted still adds `/glaze/v1/get_chunk`, `blobs`, `hosts` and `max-file-id`. None has an official replacement documented well enough to implement, so each stays, marked transitional in code, with the capture that unblocks it ([table below](#glaze-only-endpoints-and-behaviours-step-4-review)) | request of `list_b1_computers` CONFIRMED, its non-empty response and the whole vault download (`download_b1_files_from_vault`) and `inherit_backup_state_*` are not captured |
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
| `bz_done` `+` whole file | `m--` in a batch, `---` alone by vault; thread `u<NN>` per request | same; the NN is `batch % 20` (ASSUMED, the meaning is unexplained) |
| `bz_done` `+` part | flags `---`, `u--`, size = part size | same; the size was the whole file's |
| `-` lines | one daily check (stamp, 24 h); then `-` for every gone file, `r_h` fguid, size 0, dashes for times | same: the stamp is in the index, the lines are written at the check (index tombstone and restore unchanged) |
| inner record | `<len>_<own bz_done + line>`, NUL, file bytes | same, built after the fguid and time are chosen; legacy raw chunks still restore |
| type digit | `1` zlib, `0` stored: `.txt` always `1`; else 0 to 8 bytes `0`, random under about 900 `1`, random from about 1000 `0`, text `1` | the same rule (`native::compresses`), edges ASSUMED (spec §3); the emulator accepts both |
| sizing | files up to 15,000,000 B batch (flush at 10 MiB or 999 files); above that, alone by `upload_to_vault` whole up to 99 MiB; 10 MiB parts above (cutoff 99 to 120 MiB) | the same (`pack::plan_official_records`); the cutoff stays 100 MiB (ASSUMED). The 25 MiB file production refused is now one `upload_to_vault` |
| `=` lines | copy `d--`, mtime-only `dp-`, later empty files `d--`; nothing uploaded | built: index lookup by SHA-1 and size at seal time, the scan writes `dp-` for a touched file; restore of a deduplicated path works (e2e and engine test) |
| large-file lines | staged, merged in finish order into the log of the day the file was prepared, `!` `k1_n<count>` | the same (`done_parts`, released into the first part's day) |

The local server (`apps/emulator`) accepts and checks the official `sync_host_info` (the `bzpostp`
key must be the public half of the host's registered key), `get_b1_upload_urls` and
`upload_to_vault` forms, and still accepts the older Glaze forms.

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
8. **`bz_done` timestamps.** Official small-file lines carry the batch's upload time; Glaze writes
   the pass's chunk-header time on all lines of a pass. Not changed.
9. **fileIds.** Official: a small per-host counter (`0x08`, `0x09` … on a fresh install, one id
   per path, parts take the following ids). Glaze: a counter seeded at `unix_ms * 1000`. Both
   are accepted by production; nothing shows that the size matters. Left as is. Evidence that
   would settle it: a Glaze backup that fails or is pruned oddly because of the ids, or the
   server-side consumer's documentation.
10. **Backblaze cannot inherit a Glaze backup (REPORTED by the coordinator, from production
   `inherit_backup_state_info_secure`).** The reply lists each computer with `hguid`,
   `onlinename`, `bzlicense`, `has_private_encryption_key`, `last_backup_date_gmt`, `plat`,
   `support_inherit`, `reason_not_supported`. The official hosts say `support_inherit="true"`;
   Glaze's says `plat="mac"`, `last_backup_date_gmt="0"` and `support_inherit="false"`,
   `reason_not_supported="no_bzbackup_state_extras.bzff"`. So (a) Glaze must upload
   `upload_backup_state_extras` (`bzdata`/`bzdataz.zip`; the official client sends it right after
   `sync_host_info`) and its `bzbackup_state_extras.bzff` content is not documented; (b) the last
   backup date stays 0 although data was accepted, so some request Glaze doesn't send (probably
   `host_testimony`, `clientversion.xml` or `bz_comb`) is what sets it; (c) `onlinename` is the
   plain `nqhost`, official `<hostname>_YYYY_MM_DD`, Glaze a random 12-hex id. Not built: each
   needs its body captured (`bzbackup_state_extras.zip` is in the snapshots, unread).
11. **Requests Glaze does not send at all** (endpoint map): `upload_backup_state_extras`,
   `clientversion.xml`, `host_testimony`, `bz_comb_inventory`, `filecheck`, `upload_bzcomb`
   (gated).

## Order to close them

Each step lands on its own and keeps both destinations restorable.

1. **One envelope (gap 1). Done.** The self-hosted destination uploads the official envelope too.
   The client unseals the key with its own private key on restore, so the index keeps no file keys
   for new versions. Existing Glaze-payload chunks stay readable, found by the version key's length.
   - Both destinations name a version with a random 16-byte tag. Older self-hosted versions keep
     their 256-byte sealed file key.
   - The tag's length no longer says which destination a row is for. Step 2 removed the column that
     once did (`chunks.shared_file_id`).
   - The encrypted catalog is unchanged. It lists the tag as the version key, and recovery restores
     from the chunks with the data key. Old versions still carry their sealed key there.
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
3. **`bz_done` catalog (gap 4). Local log done, upload gated.**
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
     rule starts to cover a backed-up file is unknown; Glaze writes nothing. `=` and `x` lines are
     never written: Glaze doesn't dedup across paths, and no source says when the client writes
     `x`.
   - **Not done: upload.** `bzengine::bzdone::upload_bz_comb` checks the never-shrink rule and
     returns `Error::BzCombUnverified`. Nothing calls it. Backblaze therefore still can't show,
     restore or age out Glaze uploads, and the author says the server cleans up chunks no
     `bz_done` records. The self-hosted server has a modelled `upload_bzcomb` route that stores
     the bytes as sent, ready for when the client can produce them.
   - **What is known of `bz_comb`.** The request is `POST upload_bzcomb` (control cluster),
     multipart, the file in field `bzdata` (`bzdataz.zip`) and `dstfilename=bz_comb_YYYYMMDD_1.bzcf`.
     The container starts `bzcf_vr1`, the 24-hex hguid, the 8-digit date, `bzx<7 digits>`,
     `bzy<7 digits>`, `sbsbsbsb`, then a `bzff32` chunk with `-`-filled fileId and timestamp slots
     ([capture-log §6](../protocol/capture-log.md)). The 10.0.2 client prepares, transmits and
     verifies combs, and keeps `CurrentBzCombs(BzDoneFilename, BzIndexSha1, BzffSha1,
     BzIndexSize, BzffCrc32, BzDoneSize, BzCombData)` ([client-revisions §4.5](../protocol/client-revisions.md)).
   - **Capture still needed.** The container's inside is not documented, and a wrong guess could
     make Backblaze's readers refuse or misread the whole backup. Capture it from the stock client
     ([capture-plan E1](../protocol/capture-plan.md)), with `bz_done` copied at the same moment:
     1. Install 10.0.4 in a throwaway account, back up three files, and wait for the first comb:
        a small text file, a second file whose name is long and non-ASCII, and the same small
        file edited and backed up again.
     2. Capture the `upload_bzcomb` request body in full (the `bzdata` part, unzipped) and the
        response, and copy `bz_done_YYYYMMDD_0.dat` and `bzfileids.dat` from the same minute.
     3. Look for, in the unzipped `bzdata`: what `bzx` and `bzy` count (bytes, lines, chunks),
        what sits between `sbsbsbsb` and the first `bzff32`, whether the stripped section has its
        own marker and how it drops the path (hash, id, or nothing), the inner `bzff32` payload
        (zlib of the whole day's `bz_done`, or per line), and what `BzIndexSha1`, `BzffSha1`,
        `BzIndexSize` and `BzffCrc32` hash.
     4. Capture a second comb after one more backup the same day: does the comb carry the whole
        day's log again, or only the new lines? The file name ends `_1`, so find what `_0`/`_1`
        mean.
     5. Decrypt the inner `bzff32` with the escrowed key (as capture-log §7 does) and diff the
        plaintext against the copied `bz_done`. That settles whether the official log's flags,
        thread and filler columns match Glaze's ASSUMED ones.
     6. Run `bz_comb_inventory` before and after, to see what the server stores per day.

     With that, `upload_bz_comb` can build the container and `record_published` can store what
     it sent. Until then it must not be called.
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
| `PUT/GET/DELETE /glaze/v1/blobs/catalog/<drive>` (encrypted catalog) | the uploaded `bz_done` in `bz_comb` (`upload_bzcomb`), read back by `inherit_backup_state_*` | `bz_comb` container start captured, inner layout not. No `inherit_backup_state_*` call captured; the emulator's handlers for them are placeholders | Kept, transitional | E1 (the `bz_comb` capture below) and E5 (inherit flow) |
| blobs `envelope` (data and catalog keys wrapped by the recovery key) | none: Backblaze escrows the private key (or re-wraps it with a PEK via `set_pek`) | Gap 6: Glaze keeps the private key off the server on purpose | Kept. Not a protocol gap to close: no wire format is invented for the official side, and Backblaze never sees it | Nothing. It stays unless the official `set_pek` model is judged enough for self-hosting |
| blobs `meta` (name, drive counts; plaintext) | none | Lets `recover` name a backup before keys are entered | Kept, transitional (rides on `hosts`) | Same as `hosts` |
| `GET /glaze/v1/hosts/<hguid>/max-file-id` | the client's `bzfileids.dat`, and the state "inherit backup state" hands a new machine | No client calls it (only the emulator's checks and the load test); recover and takeover use the catalog maximum plus a gap | Kept, transitional, unused by the client | E5, then delete |
| Encrypted catalog and `recover` / `takeover` reading it (`catalog.rs`, `profile.rs`) | rebuild state from the uploaded `bz_done` via inherit | `upload_bz_comb` returns `Error::BzCombUnverified`; inherit flow undocumented | Kept | E1 and E5 |
| `GET /glaze/v1/info` (proposed in `destinations.md`) | none; discovery would need an official call | Not built, not called by any client | Not built; the proposal conflicts with the rule and is withdrawn until an official call serves it | Evidence of what a Glaze server can answer with official calls alone |

**Recovery from the official catalog is blocked, confirmed.** The official model rebuilds state
from the `bz_done` the client uploaded inside `bz_comb`. Two things are missing, either of which
alone blocks it:

1. Glaze can't upload `bz_comb`: `upload_bz_comb` stops at `Error::BzCombUnverified`, and nothing
   calls it. A lost machine therefore loses its `bz_done`, and nothing on the server holds it.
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
Versions written with the older Glaze payload (a sealed key in the index) have no official
record of their key, so the encrypted catalog would have to keep serving them, or those
versions be re-uploaded.

### Captures that unblock step 4

Add to [capture-plan.md](../protocol/capture-plan.md) (F7 and E5 are new there):

- **F7, `list_b1_computers` with data.** Restore app tracing, account with two backed-up
  computers, one renamed. Record the response array's field names and types (hguid, name,
  last-backup time, cluster), the order, and whether a deleted computer still appears. Also the
  same call after SMS 2FA on a `caNNN` cluster.
- **F1 and F3, `download_b1_files_from_vault`.** Request and response bodies, whether the answer
  is sealed `bzff` chunks (then switch `get_chunk` to it and keep the unseal on the client) or
  plaintext or a zip (then `get_chunk` stays: an own-key restore needs the sealed bytes).
- **E1, `bz_comb`.** The six-point list under step 3.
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
   - **Census.** For each action, every distinct flag, thread, chunkInfo, timestamp, filler
     width and fguid shape in the log, and a verdict for each ASSUMED value in
     [spec §4](../protocol/spec.md#what-glaze-writes-locally-step-3): matches, differs (with what
     the log shows), not seen, or unchecked where a log cannot settle it (is the timestamp UTC?).
     Run it on real logs (capture-plan E6) and then fix the differences in `bzkit::bzdone`.
   - **What it already settled.** Real lines quoted in the author's archive (a 2019 `+ k5` part
     line, `!` records from 2022 and 2023 on three different hguids:
     [2022](../plan/brianwski/archive/2022.md), [2023](../plan/brianwski/archive/2023.md)) all
     carry thread `u--`, and every `!` record has an `r_h<hguid>` fguid that is dashes except the
     cluster. They agree with each other, so Glaze now writes both (spec §4 "REPORTED values").
     They also confirm that a part line's fguid carries the part's own `cf` id. A real log still
     has to settle `+ k0` and `-` lines.
2. **Stage 2: the same command without `--dry-run`. Built (local only; not yet run against
   production).** Glaze becomes the same Backblaze computer: same hguid, same host public key, same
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
   - **Command.** `bzclient --backup <name> inherit [--from <bzdata>] [--install-dir <dir with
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
   - **Still blocked: publishing `bz_comb`** ([capture-plan E1](../protocol/capture-plan.md);
     `Error::BzCombUnverified`). Glaze uploads chunks under the official ids and keeps the
     continued log locally, but Backblaze's catalog (web restore, version pruning, mobile apps)
     does not list what Glaze uploads until `bz_comb` is captured and implemented. Until then an
     inherited backup is a safe continuation of the upload side, not a restorable one on
     Backblaze's side. Glaze can't restore imported versions either: the index has no chunk
     records for them.
   - **Unverified.** The macOS locations of `userPub.pem` and `bzinstall.xml`, and the macOS process
     names, were not seen (no macOS official install was available); pass `--install-dir`. The
     `account_id` Glaze displays is `hexAccountId` from `bzdc_synchostinfo.xml` (ASSUMED the same
     id). The first `sync_host_info` from Glaze against production is the first real test of the
     key-only path. The official client is not known to tolerate Glaze having continued its log:
     going back to it is not tested.
   - **Tests.** `packages/bzengine/tests/inherit_apply.rs` (synthetic state, refusals, scan result,
     ids), `apps/bzclient/tests/cli.rs`, and `e2e/bzclient-emulator.ts` (`checkInherit`: an
     "official" state is inherited against the emulator in `backblaze` mode, and the next backup
     uploads only the new and the changed file with continued ids, sealed to the official key).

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
