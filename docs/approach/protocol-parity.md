# Protocol parity: what Glaze uploads vs. the official client

**Rule** ([AGENTS.md](../../AGENTS.md#protocol-upload-exactly-what-the-official-client-uploads)):
the data Glaze uploads, and the metadata that goes with it, match the official client, for
Backblaze and for a self-hosted Glaze server alike. Glaze improves only client-side logic:
deciding what to upload, scheduling, the local index, resource use and the interface.

This page lists where Glaze still differs, how sure we are of the official behaviour, and the order
to close the gaps. Evidence labels follow [spec.md](../protocol/spec.md): CONFIRMED (seen on the
wire), REPORTED (the client's author said so), ASSUMED.

## Gaps today (2026-12-08)

Gap 1 is closed (step 1 below). It stays in the table with its evidence.

| # | Area | Official client | Glaze today | Evidence for the official side |
|---|---|---|---|---|
| 1 | Payload envelope | `sealed_FEK(256) ‖ AES-128-CBC(zlib(data))`, key and IV sealed with RSA PKCS#1 v1.5 to the account key ([spec §4](../protocol/spec.md#backblaze-default-account-payload)) | **Closed.** Both destinations write it (`native::build_bzff_chunk_with_key`). The key travels inside each chunk and the index keeps none. The old Glaze payload (`0x7d ‖ IV ‖ AES-CBC(data)`) is read-only | CONFIRMED (decrypted real chunks) |
| 2 | Chunk and batch sizing | small files whole, batched (up to 999 files); medium files one unit (`k0_n00000`); large files in 10 MiB parts (`k5_nXXXXX`). Cutoffs vary by release | both destinations: every file cut into 62,096-byte chunks | REPORTED, version-specific ([spec §4](../protocol/spec.md#official-client-sizing-bz_done-v5-and-bz_comb-catalog)) |
| 3 | fileIds | one 16-hex short fileId per path for life (`bzfileids.dat`); large-file parts carry their own `cf<16hex>` ids; every version reuses the path's id | Backblaze: one id per path and 62 KB chunk, reused across versions (`Index::backblaze_file_ids`). Self-hosted: fresh ids every upload | REPORTED ([spec §1](../protocol/spec.md#1-identifiers)) |
| 4 | Catalog | `bz_done_YYYYMMDD_0.dat` v5 lines, uploaded as `bz_comb` (`upload_bzcomb`). Read by View/Restore, version pruning, USB restore and the mobile apps | Glaze's own catalog: deflated JSON segments sealed with AES-256-GCM, stored through `/glaze/v1/blobs` (self-hosted only); nothing on Backblaze | v5 line layout from public parsers; `bz_comb` byte layout unverified |
| 5 | Server endpoints | the datacenter API only | self-hosted adds `/glaze/v1/get_chunk` (fetch by fileId), `blobs`, `hosts`, `max-file-id` ([recovery.md §3](recovery.md#3-server-api-glaze-extension-under-glazev1)) | the restore direction (`download_b1_files_from_vault`) is unverified |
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
   - The tag's length no longer says which destination a row is for. The chunk row says whether its
     fileId is shared across versions (`chunks.shared_file_id`), and the unique-fileId index covers
     the rest. Self-hosted fileIds stay unique, as the server fetches by fileId alone.
   - The encrypted catalog is unchanged. It lists the tag as the version key, and recovery restores
     from the chunks with the data key. Old versions still carry their sealed key there.
   - Chunk size (62,096 bytes) and fresh self-hosted fileIds are untouched. Step 2 changes them.
2. **Official sizing and fileIds (gaps 2, 3).** Whole small files batched, single-unit medium files,
   10 MiB large-file parts, one fileId per path for life and `cf` ids for parts, on both
   destinations. The cutoffs need a decision: the 2020 notes and the author's 2022 and 2023 figures
   differ, so pick one release's values and capture the current client to confirm. Needs the
   self-hosted server to key stored chunks by upload (fileId plus the fguid's date and time), as an
   fguid does, instead of fileId alone. Today it refuses a fileId it already holds with different
   content.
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
  is never pruned, so a re-created file gets its old fileId back.
- **Issue #2, resumable uploads.** With step 2, resume applies only to 10 MiB large-file parts, as
  in the official client, and each part keeps its fileId.
