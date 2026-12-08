# Protocol parity: what Glaze uploads vs. the official client

**Rule** ([AGENTS.md](../../AGENTS.md#protocol-upload-exactly-what-the-official-client-uploads)):
the data Glaze uploads, and the metadata that goes with it, match the official client, for
Backblaze and for a self-hosted Glaze server alike. Glaze improves only client-side logic:
deciding what to upload, scheduling, the local index, resource use and the interface.

This page lists where Glaze still differs, how sure we are of the official behaviour, and the order
to close the gaps. Evidence labels follow [spec.md](../protocol/spec.md): CONFIRMED (seen on the
wire), REPORTED (the client's author said so), ASSUMED.

## Gaps today (2026-12-08)

Gaps 1, 2 and 3 are closed (steps 1 and 2 below). They stay in the table with their evidence.

| # | Area | Official client | Glaze today | Evidence for the official side |
|---|---|---|---|---|
| 1 | Payload envelope | `sealed_FEK(256) ‖ AES-128-CBC(zlib(data))`, key and IV sealed with RSA PKCS#1 v1.5 to the account key ([spec §4](../protocol/spec.md#backblaze-default-account-payload)) | **Closed.** Both destinations write it (`native::build_bzff_chunk_with_key`). The key travels inside each chunk and the index keeps none. The old Glaze payload (`0x7d ‖ IV ‖ AES-CBC(data)`) is read-only | CONFIRMED (decrypted real chunks) |
| 2 | Chunk and batch sizing | small files whole, batched (up to 999 files); medium files one unit (`k0_n00000`); large files in 10 MiB parts (`k5_nXXXXX`). Cutoffs vary by release | **Closed.** Both destinations plan as the client does (`pack::plan_official`): files under 2.5 MiB whole and batched (up to 999 files or 2.5 MiB), medium files whole and one per POST, files over 100 MiB in 10 MiB parts, one part per POST. Cutoffs are named constants in `bzkit/src/pack.rs` | REPORTED, version-specific ([spec §4](../protocol/spec.md#official-client-sizing-bz_done-v5-and-bz_comb-catalog)) |
| 3 | fileIds | one 16-hex short fileId per path for life (`bzfileids.dat`); large-file parts carry their own `cf<16hex>` ids; every version reuses the path's id | **Closed.** Both destinations: one id per path for life, reused by every version (`Index::path_file_ids`); a large file's parts take their own stable ids. The self-hosted server keys a chunk by fileId plus the upload's timestamp | REPORTED ([spec §1](../protocol/spec.md#1-identifiers)) |
| 4 | Catalog | `bz_done_YYYYMMDD_0.dat` v5 lines, uploaded as `bz_comb` (`upload_bzcomb`). Read by View/Restore, version pruning, USB restore and the mobile apps | Glaze's own catalog: deflated JSON segments sealed with AES-256-GCM, stored through `/glaze/v1/blobs` (self-hosted only); nothing on Backblaze | v5 line layout from public parsers; `bz_comb` byte layout unverified |
| 5 | Server endpoints | the datacenter API only | self-hosted adds `/glaze/v1/get_chunk` (fetch by fileId and timestamp), `blobs`, `hosts`, `max-file-id` ([recovery.md §3](recovery.md#3-server-api-glaze-extension-under-glazev1)) | the restore direction (`download_b1_files_from_vault`) is unverified |
| 6 | Key custody | public key on the client; private key on Backblaze's servers (escrow, or PEK-protected) | self-hosted: the private key never leaves the client (recovery key) | REPORTED |

Gap 6 is about who holds the private key, not about the bytes uploaded. Keeping the private key on
the client is allowed as long as chunks are sealed exactly as gap 1 describes: the self-hosted
server stores the public key and never needs the private one.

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
   - **Cutoffs chosen** (`bzkit/src/pack.rs`, each with its evidence in the doc comment):
     small below 2.5 MiB (REPORTED, May 2022), at most 999 files and 2.5 MiB per batch (REPORTED,
     May 2022), large above 100 MiB (REPORTED in 2019, 2022 and 2025 and in the 2020 notes), 10 MiB
     parts (REPORTED 2025 and the 2020 notes). The 2020 notes say 15 MB and 30 MB for the small
     tier instead; the newest explicit figure won. A medium file is one unit per POST.
   - **Open question.** None of these is seen on the wire. Capture the 10.0.4 client with
     [B2 and C1](../protocol/capture-plan.md) to confirm the small-tier cutoff and the batch
     bytes, and whether they count plaintext or compressed bytes (ASSUMED plaintext). Change the
     constants in one place if it differs.
   - **fileIds.** The `file_ids` table maps a path and a slot to an id for life. Slot 0 is the
     path's fileId and every whole-file chunk uses it. Part `i` of a large file uses slot `i + 1`.
     ASSUMED: no capture shows whether a part's chunk header carries the file's id or its own
     `cf` id. The own-id reading is the conservative one (two parts never share a key). It is
     decided in `ChunkSpec::id_slot`, in one place.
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
     ascending, and there is no resume. Resume of the 10 MiB parts is a later step.
3. **`bz_done` catalog (gap 4).** Write v5 lines as the official client does and upload them the
   way it does. Start with what the public parsers confirm. Capture `upload_bzcomb` before relying
   on the `bz_comb` layout. Without this, Backblaze can't show, restore, or age out Glaze uploads,
   and the author says the server cleans up chunks no `bz_done` records.
4. **Retire the Glaze extensions (gaps 4, 5).** Once restore works from the official catalog and
   the official restore path, recovery reads `bz_done` instead of Glaze segments, and
   `/glaze/v1/*` goes away. Until restore is verified the extensions stay, marked transitional.

## What is not a gap

These are client-side and stay Glaze's own: the SQLite index (in place of `bzfileids.dat` and the
in-memory tables), scanning and change detection, the upload queue, sealing in parallel, health
conditions, the watcher, and the app. They must not change what goes on the wire.

## Effect on open work

- **Issue #1, index retention.** Pruning on Backblaze is the server's job and reads `bz_done`, so it
  waits for step 3. Local pruning never drops rows the server may still need. The `file_ids` table
  is never pruned, so a re-created file gets its old fileId back. Step 3 hooks in at the point the
  engine records a finished batch (`upload.rs`, `record_chunk`): each recorded chunk already
  carries its fileId, stamp and part number, which is what a `bz_done` v5 line needs.
- **Issue #2, resumable uploads.** With step 2, resume applies only to 10 MiB large-file parts, as
  in the official client, and each part keeps its fileId. Not built yet.
