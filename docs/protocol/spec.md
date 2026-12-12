# Protocol spec (normative)

The shared batch and chunk framing and the payload formats used by Backblaze
and Glaze. Evidence is in [capture-log.md](capture-log.md). Implementation and
verification status are in [coverage.md](coverage.md). The canonical framing
codec is `packages/protocol-ts`.

Conventions: **hex** = lowercase ASCII hex digits. **raw** = binary bytes.
All lengths are in bytes. CONFIRMED = observed on the wire; ASSUMED = inferred;
REPORTED = described by the official client's author (`u/brianwski`), not observed.

## 1. Identifiers

- **hguid** — 24 lowercase hex, client-generated at registration (CONFIRMED).
  It identifies one *backup*, not a machine. The author says "host" is a
  misnomer: uninstalling and reinstalling creates a second hguid, and both stay
  restorable. When B2 was built, the hguid concept became the bucket (REPORTED,
  [source](https://www.reddit.com/r/backblaze/comments/plj4ah/_/hcb6iuu/),
  [source](https://www.reddit.com/r/backblaze/comments/83ebom/_/dvi3clf/)).
- **fguid** — 83 ASCII chars:
  `4_h<hguid:24>_f<fileId:16hex>_d<YYYYMMDD>_m<HHMMSS>_c<cluster>_v<vault>_t<target>`.
  The batch header uses fileId `0`. No content hash is embedded.
  The date and time are the batch's own (each batch, each large-file part): a pod refuses an fguid
  it already accepted with other bytes, so two batches to one target never share one (CONFIRMED,
  [Batch timestamps](#upload-targets-retries-and-speed-tests)).
- **cvt** — `c<cluster>_v<vault>_t<target>`, from `sync_host_info` / `get_b1_upload_urls`.
  The client's author calls the last part the **tome**: the physical location
  inside a vault. `ca` hosts are "cluster authorities". Clusters 000–002 are US-West
  (datacenters near Sacramento and Phoenix) and 003 is EU Central (near Amsterdam).
  An account is bound to one cluster for life, and the cluster fixes the region
  (REPORTED, [source](https://www.reddit.com/r/backblaze/comments/pl5t6z/_/hc8jj1y/),
  [source](https://www.reddit.com/r/backblaze/comments/mhf5ut/_/gt0fxu4/)).
  A customer log from 2024 shows `ca004.backblaze.com`, so there are more clusters
  now ([source](https://www.reddit.com/r/backblaze/comments/1boaghv/_/kwus2xy/)). Vault `v0312009` uploads to pod host `pod-031-2009-XY` (REPORTED,
  [source](https://www.reddit.com/r/backblaze/comments/pl5t6z/_/hcc9xi8/)).
- **fileId** — 64-bit. Glaze assigns consecutive IDs to its own file chunks.
  The official client maps persistent 16-hex `fileId`s to paths in `bzfileids.dat`
  and records single-part uploads (`k0_n00000`), 10 MB large-file chunks
  (`k5_nXXXXX` with chunk-specific `cf<16hex>` IDs), and final reassembly rows
  (`!` with `k1_n<count>`) in `bz_done_YYYYMMDD_0.dat` (§4).
  The author calls this the **Short BzFileId**. It only ever increases, is unique
  within one backup, and stays tied to one path. `bzfileids.dat` exists to keep
  that tie: an edited file "must ALSO have" its old fileId, and the history of a
  file is every upload that shares its fileId. The file costs about 80 bytes per
  path, and the client loads it into RAM while it assigns IDs. The 32-bit-era
  "bzfileids too large" stop came from capping that at 1 GB of RAM (REPORTED,
  [source](https://www.reddit.com/r/backblaze/comments/885gey/_/dwlq1ct/)). The server prunes old versions by
  seeing that a fileId's contents were replaced, without knowing the filename
  (REPORTED, see §4 server-side consumers). Glaze's Backblaze uploads follow
  this. The index keeps a `file_ids` table, its `bzfileids.dat`, mapping each
  path and chunk position to one fileId for life, and every later version of the
  path reuses it, on both destinations. A whole file's chunk uses the path's id. Part `i` of
  a large file uses its own stable id (CONFIRMED, 10.0.4.1081 capture: header, fguid and `cf`
  column all carry the part's own id). The Glaze server stores a chunk by fileId plus
  the header's 14-digit timestamp, so a new version reuses the id. Whether Backblaze actually
  links and ages out Glaze versions is unverified: its pruning reads the uploaded `bz_done`,
  which Glaze writes locally (§4) but does not yet publish
  ([destinations open questions](../apps/destinations.md#open-questions)). Glaze now splits
  files as the stock client does (below).

## 2. `bz_many_files_2` batch

| Field | Len | Type | Notes |
|---|---|---|---|
| magic | 15 | ASCII | `bz_many_files_2` |
| lead | 1 | ASCII | constant `0` |
| fguid | 83 | ASCII | §1 (fileId `0`) |
| count | 4 | hex | number of chunks |
| totalSize | 8 | hex | full batch length; MUST equal the buffer length |
| index[count] | 44 each | — | `fileId(16 hex) + chunkLen(8 hex) + contentSha1(20 raw)` |
| indexSha1 | 20 | raw | SHA-1 of bytes `[0 .. end of index]` |
| chunk[count] | chunkLen each | — | a `bzff32x` chunk (§3) |

`contentSha1` is the SHA-1 of the **whole** chunk (header + payload + `qbzend` + trailer).
Decoders MUST bounds-check every field, reject a `count` that exceeds the buffer
before allocating, require `totalSize == bufferLength`, and reject trailing bytes.

## 3. `bzff32x` chunk

```
header  80  ASCII  "bzff32" <typeDigit> "_" <hguid:24> <fileId:16hex> <timestamp:14> <flags:18>
payload  n  raw    §4
qbzend   6  ASCII  "qbzend"   (end marker; the leading 'q' = 0x71)
trailer  4  raw    JAMCRC (little-endian) over header..qbzend
```

- **typeDigit** — CONFIRMED (10.0.4.1081 capture, 28 decrypted chunks): it is not "first entry
  of the batch". `1` chunks hold a zlib stream (`78 9c`); `0` chunks hold the same record
  uncompressed. All 12 parts of a random 120 MiB file and the 1 MiB random file are `0`; text
  and compressible files are `1`; a batch can hold both, in any position. OPEN: the rule for
  choosing (the empty file, whose record is 325 bytes, is `0`; a 12-byte file is `1`). Glaze
  still writes `0` first and `1` after, and the self-hosted server now accepts either digit.
- **timestamp** — `YYYYMMDDHHMMSS` (14 digits).
- **flags** — 18 chars, constant `000000-------_n___` in all captures; carries no
  offset/index/total.
- **JAMCRC** = CRC-32 (poly `0xedb88320`, init `0xffffffff`) **without** the final
  inversion, stored little-endian.

### Requests as the official client sends them (CONFIRMED, 10.0.4.1081 capture, 2026-12-10/11)

Windows client, mitmproxy flows with full bodies. Values below are shapes; no token, key or
account id is recorded here.

| Request | Official form |
|---|---|
| `sync_host_info` (`ca`) | multipart, no `Authorization`. 24 fields in order: hguid, version, bzchk=1234, cluster_num, is_speed_test, recommend_server_skip_write, ibs_code, nqhost_hex, nqhost_dirty, try_to_use_license, try_to_use_prepaid_code, top_level_drive_name_hex, num_bzcvt_requested, totfiles, curbytes, totbytes, lastbackup, last_file_uploaded_gmt, plat, speedthrottle, kbitspersec, backup_stage, previous_bzstorageid, bzauthenticatemethod=actualkey; then the file `bzpostp` (`bzdatap.zip`, host public key as SPKI PEM). Production rejects the older form (token, no key) with `empty_bzpostp`. |
| `get_b1_upload_urls` (`api`) | no `Authorization`. Body is JSON laid out as `{\n  "hguid": "…", \n  "numberOfUrlsNeeded": 4, \n  "authToken": "…"\n}\n` (note the space before each newline) under `Content-Type: application/x-www-form-urlencoded` (sic). Reply: `uploadTargets` of `{cvt, url}`, four of them, on different vaults. |
| `upload_batch_of_files` (pod) | raw `bz_many_files_2`, `Content-Type: text/xml`, `Authorization: <bz_auth_token>`. The batch fguid's date and time equal the chunk headers' timestamp (51 of 51 batches), and every batch has its own (see "Batch timestamps" under upload targets). |
| `upload_to_vault` (pod) | one 10 MiB part per POST, multipart, no `Authorization`. Fields in order: `bz_auth_token`, `fguid`, `bz_sha1` (SHA-1 of `bzdata`, hex), then the file `bzdata` (`bzdataz.zip`). `bzdata` is one bare `bzff32x` chunk, not a `bz_many_files_2` batch. The fguid carries the chunk's own fileId and its date and time equal the header timestamp (12 of 12). The reply is the usual `<response result="true" reason="none"/>`. Every part of a file may use a different target: the cvt differed between parts. |
| every file part | `Content-Type: binary` |
| hguid | even characters: Unix ms timestamp, low 6 bytes little-endian, high nibble first; odd characters: 12-digit node id (MAC, or the installer's decimal fallback); character 1 random. Production returns HTTP 400 at `at_install_time_add_host` for a random hguid. |

**Inner record (CONFIRMED, 28 chunks decrypted; Glaze matches it).** The data inside the envelope
is not the raw file. It is `<8 lowercase hex: byte length of everything up to the NUL>_<the file's
own bz_done "+" line>`, no newline, a `0x00`, then the file bytes: 278 to 330
bytes of text before the data. For a large-file part the line is the part's `k5` line (part size,
`cf` id). The line is the one logged for that chunk: same fguid, SHA-1 of the bytes after the
`0x00`, and size. Checked on all 28 chunks: the line equals the chunk's `bz_done` line, except that its first
column (the version `5`) has the length prefix and an underscore in front of it (`0000012d_5`). Type digit `1` chunks hold `zlib(record + data)`,
type `0` chunks hold `record + data` stored.

Type digit rule (CONFIRMED on a probe of 0 to 200,000-byte files, text and random bytes, `.txt` and
`.bin`; the code is `bzkit::native::compresses`):

| content | digit |
|---|---|
| any `.txt` file, whatever it holds (random 200,000 bytes too, where zlib makes it larger) | `1` |
| other: 0 to 8 bytes, text or random | `0` |
| other: random bytes of 12 to 800 | `1` (the record compresses) |
| other: random bytes of 1,000 or more (1,000, 1,024, 2,000 ... 5 MiB, every 10 MiB part of a random 120 MiB file) | `0` |
| other: text of 16 bytes to 15,600 | `1` |
| the first empty file | `0` |

So the choice is made from the file's extension, its size and a quick compressibility estimate,
not from "zlib made it smaller". **ASSUMED** where the probe leaves a gap: only `.txt` is a
text extension (no other was probed); 9 to 11 bytes compress; random data under 900 bytes
compresses and from 900 up is stored (the edge lies between 800 and 1,000); "text-like" means zlib
shrinks the first 64 KiB of the file to under 90% (no ratio was measured). Anything compressible
and large is compressed, which every captured case agrees with.

A tab or newline in a path can't sit in a line. How the official client records such a path is
**unknown**; Glaze writes the path with each such character as a space in the record only.

Production accepts any plaintext (it validates framing only), so this matters to whatever reads
the record later (View/Restore, USB restore). On a self-hosted server in `backblaze` mode the
local emulator opens the chunk when the data key is the registered key, and refuses a record whose
length, columns, SHA-1, size or fileId disagree with the bytes. A chunk that is not a record that checks out is refused on restore.

## 4. Payload formats and pod acceptance

### Backblaze default-account payload

The payload the pod stores is opaque to the pod — it validates framing only (see
below). Glaze now writes the same layout as the real client, to Backblaze and to a
self-hosted server. An older layout still exists in stored chunks (see
[Glaze payload](#glaze-payload-legacy-read-only)).

**Real Backblaze client (recovered & verified, see capture-log §7):**

```
sealed_FEK(256) + AES-128-CBC ciphertext
```

- **sealed_FEK(256)** — exactly one RSA-2048 block, the per-file key sealed with
  **PKCS#1 v1.5 (type 2)** to the account's **escrowed** public key
  (`at_install_time_add_host`; on a passphrase account, to the `set_pek` key
  instead). It unseals to 32 bytes = **AES-128 key(16) ‖ IV(16)**.
- **ciphertext** = `AES-128-CBC( zlib( inner data ) )`, PKCS#7-padded (the
  plaintext begins with the zlib header `78 9c`).
- There is **no leading flag byte and no plaintext IV** in real chunks; the IV
  rides inside the sealed block, and the chunk's leading byte is just byte 0 of the
  random RSA block (hence the varied `0x77`/`0x86`/… leading bytes earlier mistaken
  for a "flag").
- **Privacy consequence:** on a no-passphrase account the key is sealed to the
  escrowed key that Backblaze holds, so **Backblaze can decrypt every non-PEK
  backup** (proven by decrypting real captured chunks with the escrow key alone).
- **How the author describes the key model (REPORTED).**
  - The client keeps only the public key, as `userPub.pem` in the install folder.
  - The RSA-2048 private key lives on Backblaze's servers in PEM form.
  - What the UI calls the "Private Encryption Key" is the OpenSSL *passphrase*
    on that server-side PEM. It is never written to disk.
  - Without one, the passphrase is a random 50-character value that Backblaze
    holds and rotates.

  That matches the captured escrow and the server-side decryption above
  ([source](https://www.reddit.com/r/backblaze/comments/1b8vhdt/_/ktx40v3/),
  [source](https://www.reddit.com/r/backblaze/comments/1b8vhdt/_/ktxowub/)).

**glaze client (today):** the same layout. Each chunk is
`sealed_FEK(256) + AES-128-CBC(zlib(slice))`, with a fresh IV per chunk and one AES key
per file version. On a self-hosted server the key and IV are sealed to the backup's data
key, which only the client holds, so the server can store the chunk and can't read it.
The index keeps no file key for these versions: restore unseals the first 256 bytes of
each chunk with the private key.

The payload is immediately followed by the chunk's `qbzend` end marker (§3).

- **end marker** — the real client writes `qbzend`, not `bzend`; the `q` (`0x71`)
  is the marker's first byte. The pod requires it: a chunk whose encrypted region
  is **not** terminated by `q` before `bzend` is rejected with `interrupted`
  (CONFIRMED). This is what earlier notes called "the last payload byte must be
  `0x71`" — it is the marker's `q`, not a ciphertext byte.
- The payload body and length are otherwise opaque to the pod: it validates the
  framing, `indexSha1`, each chunk's `contentSha1`, the header, and the `qbzend`
  marker + JAMCRC trailer — nothing else. It does not decrypt or verify the payload.

[Capture evidence](capture-log.md#encryption-key-backblazes-own-format--recovered-a-per-chunk-rsa-sealed-fek-solved)

### Official-client sizing, `bz_done` v5, and `bz_comb` catalog

**What Glaze uses (step 2 of [protocol-parity.md](../approach/protocol-parity.md)).** The
capture of the 10.0.4.1081 client (2026-12-11) replaced the reported figures below. Sizes are
plaintext bytes; files go in ascending size order.

- **Whole files, `m--` or `---` (CONFIRMED, INFERRED rule).** A file up to **15,000,000** bytes
  joins the open batch (`upload_batch_of_files`, one chunk per file, `k0_n00000`, flags `m--`).
  A batch is sent as soon as its plaintext reaches **10 MiB** (10,485,760), the file that crossed
  it included (all 6 full batches of a 2,000-file run), or holds **999** files (a 1,200-file run
  sent 999 and 201). If a file would take a non-empty batch past 15,000,000 bytes, the batch is
  sent and that file goes alone by `upload_to_vault` (8 MiB after a 9 MiB batch; 10 MiB after a
  9 MiB batch). A file **above 15,000,000 bytes** always goes alone by `upload_to_vault`: one
  POST, flags `---`, no splitting up to 99 MiB (15,728,640 B, 25 MiB, 60 MiB and 99 MiB seen).
  The rule is INFERRED from 20 sizes; "3 MiB + 6 MiB in a batch, then 4 MiB joins (13.6 MB)"
  was not run. A single batch of 15,000,825 bytes was accepted. Production refused a
  26,219,065-byte batch with `content_length_greater_than_maximum`; the limit between those is not
  known.
- **Large files, `---`/`u--` (CONFIRMED).** A 120 MiB and a 130 MiB file went in **10 MiB**
  parts, one part per `upload_to_vault` (up to four in flight). Where the cutoff lies between
  99 MiB (whole) and 120 MiB (parts) is not known: Glaze keeps 100 MiB (REPORTED by the author in
  2019, 2022, 2025).
- The `thread` column of a whole-file `+` line is a number per upload request (`u00` to `u19`
  seen), not the worker index and not per file. Glaze always writes `u00` (an accepted difference: production accepted it, P13).
- A request that fails (HTTP 500 on `upload_batch_of_files`, 503 `tome unavailable` on
  `upload_to_vault`) is retried once with the same body on the fallback pod; the line's fguid
  carries the cvt of the pod that accepted it.
- The constants are in `packages/bzkit/src/pack.rs`, one comment each. The sealer's memory is
  bounded by the pipeline depth times the largest batch (at most one 100 MiB file), about 700 MiB
  at worst.

The figures in the next list are older REPORTED ones (2.5 MiB, 15 MB, 30 MB) that the capture
contradicts; they stay as history.

The 2020 client architecture notes (`ski-epic.com`) describe historical
upload sizing and catalog behavior. Current production enforcement of these
sizing rules remains unverified. Public parsers provide evidence for the v5
record layout:

- **Size tiers and upload ordering:**
  - **Small files (`< 15 MB`):** batched up to 999 files or 30 MB total into a
    single `bz_many_files_2` HTTPS POST.
  - **Medium files (`15 MB – 100 MB`):** compressed, encrypted, and uploaded as
    one single-part unit (`k0_n00000`) per HTTPS POST.
  - **Large files (`> 100 MB`):** split into **10 MB (`10,485,760`-byte)**
    plaintext chunks (`k5_nXXXXX`) staged in `bzcurrentlargefile/`.
  - **The author's own figures differ (REPORTED).** In 2022 he described files
    under **2.5 MB** batched up to 999 files or 2.5 MB per POST, then one file per
    POST up to 100 MB, then 10 MB chunks. In 2023 he called anything over **30 MB**
    a large file. The thresholds have probably moved between releases, so treat
    every cutoff as version-specific
    ([source](https://www.reddit.com/r/backblaze/comments/uwusam/_/i9z5af0/),
    [source](https://www.reddit.com/r/backblaze/comments/10mjbcg/_/j655jry/)).
  - **`bz_todo_YYYYMMDD_0.dat`** is the queue written during "Producing File
    List": one file, dated today, one line per file to send, smallest first:
    `1 + <fileId:16hex> <mtimeMs:16hex> <sizeBytes> <path>`. The GUI's
    pending list shows only its first 1,000 lines (REPORTED,
    [source](https://www.reddit.com/r/backblaze/comments/gqju21/_/frtyydz/),
    [source](https://www.reddit.com/r/backblaze/comments/ljuxil/_/gnhd3k4/)).
  - **Queue order:** unfinished multi-chunk large files resume first, then the
    smallest file from each attached volume (so every drive records immediate
    activity), then remaining files in ascending size order (`size ASC`).
- **`bz_done_YYYYMMDD_0.dat` (version 5, 14 tab-separated columns):**
  `5` | `action(+/=/-/x/!)` | `flags(m--/d--/---/dp-/b--)` | `timestamp(14d)` |
  `fguid(83c)` | `thread(uNN/u--)` | `fileId(16hex)` |
  `chunkInfo(k0_n00000 / k5_nXXXXX / k1_nXXXXX / k-_n-----)` |
  `plaintextSha1(40hex)` | `createTimeMs(16hex)` | `modTimeMs(16hex)` |
  `chunkFileRef('-' or cf<16hex>)` | `sizeBytes(dec)` | `path(utf8)`.
  When all 10 MB `k5_nXXXXX` parts of a large file finish uploading, the client
  appends a `!` reassembly record with `k1_n<total_chunks_hex>` and the total
  reassembled byte size.
- **`bz_comb` (`.bzcf`) catalog:** the web `View/Restore` tree is built by
  reading the uploaded `bz_done` logs. A `bz_comb` upload (`upload_bzcomb`,
  `bzcf_vr1`) holds the `bzff`-encrypted `bz_done` file (with the file paths) and a zip of an
  index of it without the paths. Byte layout, index rule and sequence: [section 9](#9-what-the-client-publishes-after-a-pass)
  (CONFIRMED; an earlier version of this paragraph called the layout unverified, and wrote
  `bzx<7 digits>`: the fields are 9 hex digits).

#### What Glaze writes locally (step 3)

Glaze keeps the `bz_done` log for every upload, to both destinations. The code is
`bzkit::bzdone` (the line codec, checked by `conformance/vectors/bzdone-v5.json` in TypeScript,
Rust and Swift) and `bzengine::bzdone` (the log).

**Where.** `bzdata/bzbackup/bzdatacenter/bz_done_YYYYMMDD_0.dat` inside the profile's directory,
the official layout (CONFIRMED on a real client, capture-log §7). The date is the day the lines
were written (UTC, from the upload's fguid). Plain UTF-8, one line per record, `\n` at the end.

**Which lines.**

| Event | Line | chunkInfo | fileId | chunkFileRef | SHA-1 |
|---|---|---|---|---|---|
| a file uploaded whole, in a batch | `+` (flags `m--`, thread `u<NN>`) | `k0_n00000` | the path's fileId | `-` | plaintext of the file |
| a file uploaded whole, alone by `upload_to_vault` | `+` (flags `---`, thread `u<NN>`) | `k0_n00000` | the path's fileId | `-` | plaintext of the file |
| each part of a large file | `+` (flags `---`, thread `u--`) | `k5_n<part, 5 hex>` | the path's fileId | `cf<the part's id>` | plaintext of the part |
| all parts accepted | `!` | `k1_n<part count, 5 hex>` | the path's fileId | `-` | none (dashes) |
| a file deleted locally | `-`, written by the daily check (see below) | `k-_n-----` | the path's fileId | `-` | none (dashes), size `0`, both times dashes |

- Every line carries the plaintext size (a part line carries the PART's size, 10,485,760 for all
  but the last part, CONFIRMED; the `!` record carries the whole file's), the file's
  create and modification time in ms (16 hex), the path, and the fguid that locates the uploaded
  file or part: the batch's hguid and cvt with the chunk's own fileId and the chunk header's date
  and time. The author describes each line as a map from "the fguid ... that locates your file in
  the Backblaze datacenter" to its path (REPORTED,
  [source](../plan/brianwski/archive/2020.md)). The timestamp is that fguid's date and time.
- A large file's part lines are staged (`bz_done_for_chunks.dat` in the client) and merged into the
  master log when the file's pass ends or resumes, in the order the parts **finished**, followed by
  the `!` line (CONFIRMED: parts finished before an interruption were not in the master log until
  the resumed pass). They go into the log file named when the file was **prepared**, even after
  midnight (CONFIRMED: a 120 MiB file started at 23:44 has its parts and its `!` in the earlier
  day's file, the `!` timestamped 00:05). Glaze stages the lines in its index (`done_parts`) and
  releases them into the day of the first part's line. The `!` line is `k1_n<part count, 5 hex>`
  (`k1_n0000d` for 13 parts), size the whole file's, dashes for SHA-1 and chunkFileRef, the `r_h`
  fguid, and the time the last part finished. A file abandoned half-way leaves no line.
- An upload of a large file that was interrupted continues after its last accepted part when
  the file's stat is unchanged. CONFIRMED for the official client: it keeps `currentlargefile.xml`
  and the per-part chunk ids, re-reads from the first unsent part and does not resend accepted
  parts; a resumed part keeps its chunk id (the `cf` and the fguid's fileId) with a new fguid
  date and time. Glaze does the same (index `partial_uploads`); its parts carry the later pass's
  header time. See
  [engine-design.md](../approach/engine-design.md#resumable-large-file-uploads).
- A second version of a path is a second `+` line with the same fileId.
- **`=` (CONFIRMED, capture; written by Glaze).** A whole file whose bytes (SHA-1 and size) were
  uploaded before is not uploaded again. Captured: a file at the same path with only a new mtime
  (`=`, flags `dp-`, the same fileId, the fguid of the path's own earlier upload); a copy at a new
  path (`=`, flags `d--`, a NEW fileId, the fguid of the source's **latest** chunk, the file's own
  mtime); a second and later empty file (`=`, `d--`, against the first empty file ever uploaded,
  not against each other); two identical new files in one pass (one `+`, the other `=` against
  it). Whole files of 27 KB to 60 MiB qualified. Thread `u--`; the time is the pass's, the SHA-1 and
  size the file's. Glaze's rule (the same as the capture's, otherwise unknown): at seal time a
  whole file (not a large file) is hashed, and an earlier completed version in the official
  envelope with the same SHA-1 and size, one chunk, is looked up, the path's own first, then the
  most recent. A hit sends nothing: a new version of the path points at that chunk (the index
  copies its chunk row under the path), and the `=` line is written. A same-path mtime-only change
  is seen by the scan, which hashes a touched file anyway, and writes `dp-` without queueing it;
  a change of attributes alone writes nothing (CONFIRMED). **Open:** the capture's `=` examples
  show one time column where a `+` line shows two (create, modify), so which one is dashed is not
  known (Glaze writes the file's mtime in both, as on `+`); two identical files in the same
  batch are both uploaded (the second could point at the first); the official client's `=`
  against a source whose path was deleted is not tested; and one pass wrote a second `= dp-` line
  for 76 files 4 s after their `+` lines (unexplained, not copied).
- Glaze never writes `x` (an expired version: no source says when the client writes one).
- `-` is written by a once-a-day check (CONFIRMED, capture). Every pass asks the client's
  `UpdateBzDoneRegardingFilesDeletedFromLocalDisk`, which logs "already ran within the last 24
  hours, so skip" while the Unix-ms stamp in `bzlastcheckfordeletedfiles.dat` is under a day old.
  The stamp's first value is the first pass after install. Deletions seen meanwhile (8 hours)
  got no line; with the stamp forced 25 hours back the next pass wrote seven `-` lines at once,
  into the **current** day's file, in no particular order, all timestamped at the check, then
  rewrote the stamp. No request is made for them; they travel with the next `bz_comb`. A path
  counts as deleted when its fileId has no entry in the volume's current file list. A deleted
  file whose bytes are still under another path still gets its line. The line is
  `5 - --- <time> r_h<hguid>_f----------------_d--------_m------_c003_v-------_t---- u-- <fileId>
  k-_n----- <40 dashes> <16 dashes> <16 dashes> - 0 <path>`: the `!` form of fguid, size **0** and
  both times dashes. Glaze differs on
  timing (accepted, P21): it keeps no stamp and writes one `-` per tombstoned, uploaded path
  that has none since its last upload, once the tombstone (made at the scan, so restore and `ls`
  are unaffected) is 24 hours old, timestamped at the write. A file that comes back before then
  never gets a line. Not copied: the client also skips the check when there is a single
  `bz_done` file younger than a day or the per-volume file list is missing. `x` lines
  (expiry, 30 days, a separate 24-hour stamp `bzlastcheckforexpiredfiles.dat`) were not seen.
  A scan may say a file is gone only as described in
  [engine-design.md](../approach/engine-design.md#deleted-files): a full scan that met no error,
  or a watcher event for the path, with its source present, its volume mounted, the path not
  unreadable and not excluded, and a `stat` that says not found.
- **Back again (ASSUMED).** A path that reappears gets a new `+` line with its old fileId, even if
  its content and stat are unchanged since the last `+`: the log says `-`, no source shows an
  "undelete" record, and the old version's line is not reused. The next upload writes a new
  version.
- **Open question: exclusion changes.** When a rule change excludes files that were backed up,
  what the official client writes (a `-`, an `x`, nothing) is unknown. Glaze writes nothing and
  keeps such files as they are. Capture it from the stock client: back up a file, add an
  exclusion for it, and watch the next `bz_done`.
- A path holding a tab or newline can't be written without breaking the line. It is skipped and
  counted, and the count is the `bzdone` health condition. How the official client escapes such
  paths is unknown.

**REPORTED values.** Real lines the client's author quotes from logs (a 2019 `+ k5` part line and
2022–2023 `!` records, [2022](../plan/brianwski/archive/2022.md),
[2023](../plan/brianwski/archive/2023.md)) settle three columns, and Glaze writes them so:
- thread: `u--` on every upload line seen (`+ k5` and `!`); Glaze writes it on every line
- a `!` record's fguid: `r_h<hguid>_f----------------_d--------_m------_c<cluster>_v-------_t----`,
  dashes everywhere but the hguid and cluster; its timestamp is still the upload's time
- a part line's fguid: `4_h<hguid>_f<the part's cf id>_d…_m…`, with the date and time of the
  upload (within a second of the line's timestamp)

**ASSUMED values** (no source shows them; all are in `bzkit::bzdone` and the TypeScript codec,
nowhere else):
- flags and thread: CONFIRMED by the capture: `+ k0` in a batch is `m--` and alone by vault is
  `---`, both with thread `u<NN>` (`u00` to `u19`, equal on every line of one request, different
  between requests; what NN counts is unknown, Glaze always writes `u00`); `+ k5` and `!` are
  `---` / `u--`; `=` is `d--` or `dp-` with `u--`; `-` is `---` / `u--`. A `#` line (`b--`, an `r_h` fguid, a `g<40 hex>` SHA-1
  column, `0123456789abcdef` in the fileId column) also exists; Glaze neither writes nor parses it.
- timestamp: the official line's time is the fguid's `m` time, which is the batch's own time
  (below). Glaze writes the chunk header's time, which is the batch's own (R9, 2026-12-11; until
  then one time per pass, which production refused).
- the filler of a column that doesn't apply: dashes to the column's width (83 for the fguid, 40
  for a SHA-1, 16 for a time), as `k-_n-----` and the `-` chunkFileRef suggest
- timestamp: `YYYYMMDDHHMMSS` in UTC; chunk numbers: lowercase hex, counted from 0
- a `-` line: no fguid, the last uploaded size and modification time, no create time
- create time: the file's birth time, or its modification time where the platform has none

`bzclient inherit --dry-run` reads an official client's real `bz_done` files and reports, for each
value above, whether the log matches, differs or never shows it
([protocol-parity.md](../approach/protocol-parity.md#inheriting-a-backup-from-the-official-client)).

**Source of truth, and crashes.** The index holds every line (`done_log`), appended in the same
transaction that marks the file uploaded. The daily file is written from those rows. A crash
before the append loses nothing: the next sync appends the missing rows. A crash during the
append leaves a half line, which the sync completes from its row. A crash after the append but
before the sync recorded it adds nothing twice, because the sync compares the file with the rows
instead of trusting a counter. A file that is not a prefix of the rows is left untouched and
raises the `bzdone` health condition. Lines a file holds beyond the index (an older index
snapshot restored) are adopted into the index.

**Never shrinking.** The files only grow and the sync never truncates. Before any publication,
the log for each published day must be at least as long as what was published and must start with
the same bytes (SHA-1 compared). What was published is kept in the index and in
`bz_published.json` next to the logs, so a client whose index was restored from an older snapshot
still refuses. A failure is the `bzdone` health condition.

**Upload.** After each pass `bzengine::publish` sends the changed days as `bz_comb` files, the
state extras, the testimony and the file check, in the official order (section 9), on a Backblaze
destination and on a self-hosted one run in `backblaze` mode. The never-shrink check above runs
first and stops the publication when it fails. The emulator validates every one of these requests.

### Server-side consumers of the catalog (REPORTED)

Source: the client's original author, `u/brianwski`, on r/backblaze. His
knowledge stops around 2023. None of this is observed on the wire. It explains
why the uploaded `bz_done` is a contract and not a private client file.

- **Several systems read it.** The uploaded log is read by:
  - web View/Restore, which builds the tree from it
  - version-history pruning on the server
  - USB drive restores
  - the mobile apps

  A format change has to land in all four, which is why Backblaze never broke the
  format ([source](https://www.reddit.com/r/backblaze/comments/1ybg7og/_/19tmin61wbn8h/)).
  A client that publishes a catalog must produce lines these readers accept.
- **Line versions `4` and `5` coexist.** The first field sets the grammar for the
  rest of that line. Backups started before the v5 switch hold both kinds of line,
  and every reader handles both. There was no migration
  ([source](https://www.reddit.com/r/backblaze/comments/1ybg7og/_/19tltol4uspk2/)).
  The v4 grammar isn't documented here yet.
- **Append-only, never shrinking.** Lines are never removed. A delete or expiry
  appends a `-` or `x` line. If a backup's log gets *shorter*, Backblaze **safety
  freezes** it, so a rolled-back log can't delete files on the server. A client
  must never publish a log shorter than the last one it published, not even after
  restoring its own state from an older snapshot
  ([source](https://www.reddit.com/r/backblaze/comments/q3n535/_/hfucg2e/),
  [source](https://www.reddit.com/r/backblaze/comments/tto3ky/_/i2zkvqk/)).
- **2 GB limit per daily file.** The client pauses with `bz_done_too_big` when a
  daily `bz_done` passes 2 GB, because its zip library can't handle more. Unzipping
  is also kept under 2 GB of RAM. The `_0` in `bz_done_YYYYMMDD_0.dat` was reserved
  for `_1`, `_2`… splits, which were never implemented
  ([source](https://www.reddit.com/r/backblaze/comments/k80bi5/_/gevjcow/)).
- **No whole-file hash for large files.** A slot for a whole-file SHA-1 is
  reserved but unused. Integrity is per 10 MB chunk
  ([source](https://www.reddit.com/r/backblaze/comments/veab0f/_/icu5qpc/)).
  Chunks uploaded for a large file that was then abandoned (because it changed
  mid-upload) are never recorded. The server cleans them up later
  ([source](https://www.reddit.com/r/backblaze/comments/ofl3el/_/h8jdp7s/)).
- **When a vault acknowledges.** A pod accepts an upload, splits it into 17 data
  shards plus 3 parity shards, and writes them to 20 storage servers. It replies
  only after all 20 are written, which limits one connection to about 10 Mbit/s.
  Clients reach vault hosts directly, with no load balancer, so parallel uploads
  scale almost linearly
  ([source](https://www.reddit.com/r/backblaze/comments/sbl40u/_/hu1hfoc/)).
- **The original sizing split.** The author describes two classes, split at
  100 MB:
  - Files under 100 MB are read into RAM once, compressed, encrypted and POSTed
    whole.
  - Files over 100 MB stream in 10 MB chunks.

  That matches the medium/large boundary above. The 15 MB batching tier isn't
  mentioned in his accounts
  ([source](https://www.reddit.com/r/backblaze/comments/opvc2t/_/h6hhs7k/)).

### Glaze payload (removed)

Earlier self-hosted test builds used a one-byte flag `0x7d`, a 16-byte plaintext IV, and
AES-128-CBC ciphertext over the raw slice (no zlib). Glaze neither writes nor reads it any more
(removed 2026-12-12: no such build ran outside test hosts). The capture log's early sections
describe it.

### Pod acceptance

Both layouts share the six-byte `qbzend` marker and the JAMCRC trailer.
The codec represents the first marker byte `q` at the end of its internal
payload slice. The tested production pod accepted opaque payloads with
valid outer framing and rejected the altered marker. The successful pod
response establishes upload acceptance. Restore requires a separate check
that the new file appears in Backblaze's restore tree and downloads byte for
byte.

## 5. Control plane (summary)

`b2_create_session` → `b2_present_credentials` (password, then `sms` or `totp` 2FA) → registration
`at_install_time_add_host` (self-generated hguid + escrowed RSA key, **no**
groupToken) → `sync_host_info` (mints `bz_auth_token`, `bz_upload_url`, `bz_cvt`;
carries no user secret, so a registered host refreshes a write token without
re-running 2FA) → `get_b1_upload_urls` (rotating pod targets, primary + fallback)
→ `upload_batch_of_files`. Full detail and endpoint matrix in
[capture-log.md](capture-log.md) and [api-verification.md](api-verification.md).

**`filecheck` is a backup-state health check, not upload dedup.**
- **Request.** The client sends values from its local stats file (`numbytesbzcf`,
  `numbytesorig`, the last completed backup).
- **Reply.** The server sends XML attributes, matched by substring in the client:
  - `file_check_is_clean` (true or false)
  - `failure_reason`
  - `bzcomb_shrunk` lines
  - `remove_from_all_bzdone` lines, naming short fileIds to strike from the
    `bz_done` logs
- **Handler.** The client acts on the reply in `_RunFileCheckThenSelfHealIfNeeded`
  (binary evidence, [client-revisions.md §4.4–4.5](client-revisions.md)).
- **What the author says.** It is the "healing" path: the server tells the client
  how to clean errors out of its backup state. A server-side bug in late 2021 sent
  floods of these instructions, logged as
  `SelfHealBzDoneFiles … remove_from_all_bzdone` (REPORTED,
  [source](https://www.reddit.com/r/backblaze/comments/rq41jn/_/hq88k4x/)).
- **Why self-heal exists.** The heaviest instruction is a "Self Healing Purge".
  The client's `bz_done` lists a file the datacenter can't find, so the entry is
  struck. The code dates from before vaults, when one failed server filesystem
  could lose a file. The author says healing requests arrive slowly, over about
  three months, then loop once more for anything that failed (REPORTED,
  [source](https://www.reddit.com/r/backblaze/comments/qb78vd/_/hj2c18c/),
  [source](https://www.reddit.com/r/backblaze/comments/qb78vd/_/hmxgrmz/)).
- **Where dedup really happens.** On the client, against its own table of SHA-1s it
  has already sent. Dedup covers all drives of one backup, but never other backups
  or accounts (REPORTED,
  [source](https://www.reddit.com/r/backblaze/comments/tgmy51/_/i13f41t/)).
- **The request is now known** (CONFIRMED, 24 captured): see [section 9](#9-what-the-client-publishes-after-a-pass).
  It names every comb the client sent. A non-clean reply **was** captured (2026-12-11, three
  machines): `file_check_is_clean="false"` with `<verify_failed ... reason="wrong_size_bz_comb_<n>"/>`
  lines; see [section 9, `filecheck`](#filecheck). The two instruction kinds above
  (`bzcomb_shrunk`, `remove_from_all_bzdone`) were never seen on the wire. What the client does
  with each is read from the Windows 10.0.4.1081 binary in section 9; in short, the client acts on
  any non-clean reply **only in a safety-freeze healing pass**, never in an ordinary pass.
- **`remove_from_all_bzdone`** (static analysis of `bztransmit.exe` 10.0.4.1081,
  `_RunFileCheckThenSelfHealIfNeeded`; never seen on the wire).
  - *Shape* (CONFIRMED in code). One line per fileId, with two attributes: `bzfileid_short`
    (16 hex characters, the fileId as in `bz_done` column 7) and `backupdatetime` (14 digits,
    `YYYYMMDDHHMMSS`). Anything else is logged as `bad remove_from_all_ idlen` /
    `datetimelen` and skipped.
  - *When the client sends it:* it never does. It is a **server to client** instruction inside
    the `filecheck` reply. When the server sends it is UNKNOWN; REPORTED: when its bz_done
    entry names a file the datacenter cannot find (the "Self Healing Purge" above).
  - *What the client does* (CONFIRMED in code; the exact effect on each file is INFERRED from
    the log strings): it logs `WARNING: during self healing datacenter told me (hguid=...) to purge out
    this bzfileid_short=... from all my bz_done files, including large files that reference it`,
    writes the ids to `bzreports/bzlist_bzdone_remove_fileids.txt`, and removes those fileIds from
    every local `bz_done_*.dat` file (`BzTransmitToFix.cpp`: "found %d bz_done_ files, will remove
    %d bzFileIds from them"). Files that still exist on disk are queued to be uploaded again
    (`bz_tofix`), the others go to a to-be-deleted list (`Count of Self Healing Files :
    countRequested countToFix countToBeDeleted`). It then reports what it could not fix with
    `POST api2/upload_healing_report` (`ReportSelfHealingFailedFileIdList`).
  - *Gate* (CONFIRMED in code): the handler is reached only from `DoSafetyFreezeHealingPass`,
    which `bztransmit -fixsafetyfreeze` runs when `sync_host_info` returns a `safety_frozen` value
    other than `not_frozen`, or when the client's own bz_comb sanity check fails. In every capture
    `safety_frozen` was `not_frozen`, so no instruction was ever acted on.
  - *Glaze:* never apply it. See R22 in [protocol-parity.md](../approach/protocol-parity.md).
  - *To settle:* experiment E1 in [capture-log.md section 9](capture-log.md#9-catalog-volume-and-restore-unknowns-2026-12-11).
- **What this means for Glaze.** A client must not skip uploads because `filecheck`
  said "clean", and must not apply `remove_from_all_bzdone` to state it doesn't
  keep as `bz_done`. The Rust engine sends the check after a comb and only reads the
  reply (clean, or a safety freeze, which it reports). The TypeScript reference
  engine (`packages/protocol-ts/src/engine.ts`) still models it as content dedup.

**The API families are close relatives.** The client's author says the B2 API is
the Personal Backup ("B1") API cleaned up, with JSON where B1 uses XML. He expected
porting the client to B2 calls to be easy (REPORTED,
[source](https://www.reddit.com/r/backblaze/comments/pw821b/_/hfjt9ue/),
[source](https://www.reddit.com/r/backblaze/comments/l9yr6y/_/glpvnay/)).

That fits the captures:
- B1 sign-in already uses the B2 session calls (`b2_create_session`,
  `b2_present_credentials`).
- The client binary carries `b2api/v1/*` endpoint names
  ([client-revisions-facets.md](client-revisions-facets.md)).
- Newer calls such as `set_pek` and
  `create_account_in_group_and_add_backup_client` already answer in JSON
  ([api-verification.md](api-verification.md)).

For Glaze, a B2-bucket destination is a cleaner protocol, not a different one. It is
the route the author himself favoured for an open client.

## 6. Restore (read direction)

Backblaze decrypts server-side and returns cleartext: a ZIP for web restores, and a zip of
plain files for the native Restore App's vault download (CONFIRMED for a Glaze upload, see the
last bullet).

**Server-side decryption is deliberate.** The client's author says each file
gets its own AES-128 key and IV, wrapped by the backup's RSA-2048 key pair.
Setting a private encryption key only re-wraps the RSA private key.

Web, ZIP and USB restores need the server to decrypt filenames and contents, so
the user hands over the private key for that session. The restore server keeps it
in RAM only and wipes it once the restore is prepared. The in-app restore didn't
change this model.

(REPORTED, [source](https://www.reddit.com/r/backblaze/comments/mncrsn/_/gu0dvf7/),
[source](https://www.reddit.com/r/backblaze/comments/t86kun/_/hzp27m7/),
[source](https://www.reddit.com/r/backblaze/comments/1ajjvmd/_/kp7tb1b/))

(REPORTED, and consistent with the capture: a host with no private encryption key is
decrypted by the server and needs no key on the client.)

- **Auth gate + poll/list:** `restoreinfo` on `ca{cluster}.backblaze.com` with the
  legacy form (`hexemailaddr`, `bzsanity = sha1(hexemailaddr)[1,3,5,7]`,
  `bz_v5_auth_token`, `hexpassword=none`). With no prepared restores it returns a bare
  `result="true"`; once restores exist it lists each as `<restore rid serverhost
  state b2_url enc_pass_key …/>` with a **freshly re-minted** signed `b2_url` — so a
  client discovers and downloads restores on the client token alone (verified live).
  `bz_comb_inventory` lists `.bzcf` catalog objects. Their full file mapping
  still needs to be decoded.
- **Create Restore (web-session only):** `POST /user_restore.htm` on the tree host
  (`baseURL`/`tree-*.secure.backblaze.com`) — a Struts2 form (`restore=restore`,
  `restoreMethod=zip`, `hguid`, `restoreFileName`, `hexTopLevelDriveName`, the
  `begin`/`last`/`endBackupTime` window) carrying a page-scoped **Struts2 CSRF token**
  minted by a prior `GET` of the restore page. Authorized by the signed-in session
  (`JSESSIONID` + CSRF token + Cloudflare `cf_clearance` + 2FA-verified `bz_2fv`), **not**
  by the `bz_v5` token as a bearer — so it is reproducible only by driving the full web
  session, not from the client token. The desktop client never creates restores.
- **Restore servers (REPORTED).** ZIP and USB restores are prepared on
  "restore servers" with large SSDs. They predate B2, which is why ZIP restores
  have their own download path. B2's Snapshots are the same thing stored in a
  normal B2 bucket. ZIP downloads went from 20 to 100 threads in 8.0
  ([source](https://www.reddit.com/r/backblaze/comments/jy1oqr/_/gd6fajv/),
  [source](https://www.reddit.com/r/backblaze/comments/t86kun/_/hzngrfo/)).
- **ZIP restore (verified for an official-client upload):** *Create Restore* writes a server-side-decrypted
  ZIP to B2 and returns a signed URL
  `https://f{NNN}.backblazeb2.com/file/b2-zipRestoreStorage-{NNN}/{hguid}/{restoreId}/{name}.zip?Authorization=3_…_dnld`
  (a `3_`-prefix B2 **download** capability token). Download = HTTPS GET + unzip.
- **bzftp downloader:** `restorezipdownloadex` on a per-restore `restore-*` host with
  `{hguid, rid, request_firstbyteindex, request_numbytes}`, framed with a 24-byte
  prelude `bzftp001t_aaaaaabzftp002` and a 56-byte postlude
  `bzftpsha<40-hex-sha1>bzftpend`. Decoder: `packages/protocol-ts/src/bzftp.ts`.
- **Native Restore App (CONFIRMED, Windows `bzrestore.exe` 10.0.4.1081, restore of a Glaze
  upload, 2026-12-11; flows 90-119 of the machine 3 capture).** The vault returns a **zip of
  files the server already decrypted**, not chunks. Hosts without a private encryption key
  (`has_private_encryption: 0`) need no key on the client. Everything below was decoded from the
  capture and is implemented by `bzclient restore-account` (`packages/bzkit/src/live_client/
  restore.rs`, `packages/bzkit/src/restore.rs`) and modelled by the emulator
  (`apps/emulator/src/routes/restoreapp.ts`). All requests send `User-Agent:
  backblaze_agent/10.0.4.1081`. Request bodies are JSON text labelled
  `Content-Type: application/x-www-form-urlencoded` (sic); replies are JSON.

  1. **Sign in** (hosts: `api.backblazeb2.com` for the first call, then the `apiUrl` it returns).
     - `POST /b2api/v1/b2_create_session` `{"clientInfo":{"clientType":"com/backblaze/backup/win",
       "deviceName":"restoreclient"},"identity":{"email":..,"identityType":"accountEmail"}}` gives
       `authToken`, `apiUrl`, `challenge:{challengeType:"password"}`.
     - `POST /b2api/v1/b2_present_credentials` `{"authToken","credentials":{"credentialsType":
       "password","password"},"infoRequested":["accountProfile","legacyTreeRestore","b2Profile",
       "marketing"]}` gives a new `authToken` and `challenge:{challengeType:"totp",
       smsFallbackAllowed:false}`.
     - The same call with `credentials:{"credentialsType":"totp","code":"<6 digits>",
       "enableTrustedClient":false}` gives the final `authToken`, a `clientToken` (`ct_1_...`),
       `isAuthenticated:true`, `scope:[{scopeType:"signedIn"}]` and `info.accountProfile`
       (`accountId`, `clusterNum`, `authSetting`) and `info.legacyTreeRestore`:
       `treeBrowsingUrl` (the tree host, `tree-ams5-0002.secure.backblaze.com`), `restoreInfoUrl`
       (`https://ca003.secure.backblaze.com/api/restoreInfo`) and `restoreUrl`
       (`.../api/restore_proxy`).
     - Every later call sends the final session `authToken` bare in `Authorization` and
       `Account-Id: <accountId>` (not on `upload_restore_stats`). The `clientToken` is not used.
   - Body encoding (CAPTURED, R11): the official apps send JSON bodies labelled
     `Content-Type: application/x-www-form-urlencoded`, with their own key order. Glaze labels
     them `application/json` and sorts keys; production accepts both (P1, P17).
  2. **`POST https://ca003.secure.backblaze.com/api2/list_b1_computers?cluster_num=003&
     bz_device_id=restoreclient&bz_user_id=<accountId>`**, body `{}` (CAPTURED; Glaze sent no body until `15da14b`). Reply: an array, one object
     per computer: `display_name` (`<host>_YYYY_MM_DD`), `hguid`, `host_os`, `license_state`,
     `has_private_encryption`, `num_files_backed_up`, `num_bytes_backed_up`,
     `num_files_selected_for_backup`, `num_bytes_selected_for_backup`, `num_files_remaining`,
     `num_bytes_remaining`, `last_backup_date_milllis` (sic), `oldest_deleted_file_date`,
     `mime_type`, `volume_id`, `fully_qualified_file_name`, `volatile_file_id`, `dot`, `dot_dot`,
     `size_in_bytes`.
  3. **`POST <treeBrowsingUrl>/api2/user_b1_build_file_tree`** (23 calls in the capture), the
     first of which makes the server set `JSESSIONID`; **the app sends that cookie back on every
     later call and the selection lives in that server session**. Common body fields: `action`,
     `beginBackupTime:"begin"`, `lastBackupTime:"now"`, `clusterNum`, `hguid`, `dataType:"json"`,
     `hexTopLevelDriveName:""`.
     - `load_tree` (+ `folderId`, `loadingNumOfFiles:"0"`, `reload`; the first call is `folderId:
       "0"`, `reload:true`): `{clusterNum, displayLimit, folderList:[{folderId:"fd6", folderName,
       isHidden}], hguid, nextFolderId, overLimit}`. The root of a Windows host is the drive
       (`C:`), then `users`, and so on. Folder ids are `fd<N>`.
     - `folders_and_files` (same fields): `{b1FileInfoForDisplayTable:{displayLimit,
       displayLimitMsg ("more..." on a long list), fileList (null or an array), lastFileInfo, msg,
       overLimit}, userB1FolderResponse:{as above}}`. A `fileList` item: `fid` (16 hex fileId),
       `filename`, `rawFilename`, `path`, `displayPath` (`C:\users\...`), `parentId`, `sizeLong`,
       `sizeMBStr`, `modTimeMs`, `userModTimeStr`, `userTimeZoneOffsetMs`, `contentType`,
       `status`, `canDownload`, `canPreview`, `canShare`, `isHidden`, `readyToStream`, `msg`.
     - `update_folder` (`folderId`, `checked`) and `update_file` (`fileId`, `checked`): `{
       checkBoxInfoList:[{id,status}], msg, selectedBytes, selectedBytesStr, selectedFiles,
       selectedFilesStr}`. (What the `status` numbers mean is not settled: a ticked file showed 2.)
     - `assign_restore_id_and_create_candidate_list` (no `hexTopLevelDriveName`): `{clusterNum,
       hguid, hunkInfo:{hunks:{},size:0}, lastModifiedDateTime, reason:"initializingCandidateList",
       restoreId, status:false}`. `restoreId` is `v1_c003_h<hguid>_scr_d<date>_m<time>_t<16 hex>`.
     - `user_b1_candidate_list_status` (`restoreId`; no `dataType`, no `hexTopLevelDriveName`),
       polled; `reason:"uploadingHunk"`, `status:false` until `reason:"uploadedHunk"`,
       `status:true`, `hunkInfo:{hunks:{"001":{id,sizeBytes,url}},size:1}`.
  4. **Candidate list: `GET <hunk url>`** (`https://f003.backblazeb2.com/file/
     b2-restoreCandidateList-003/<hguid>/<restoreId>/bzhnk000.dat?Authorization=3_..._dnld`;
     only Host, User-Agent and Accept are sent; the query token authorises it). Framing:
     `bzhnk001t_aaaaaa`, `bzhnkZZA` + 16-digit decimal total length, `bzhnk001` + 16-digit decimal
     zip length, `bzhnkZZB`, the zip, `bzhnksha` + 40 hex SHA-1 **of the zip alone**, `bzhnkend`.
     The zip holds `candidate_list.txt`: one line per file, 11 tab-separated columns: `1`, `5`,
     `s--`, fileId (16 hex), `k0_n<5 hex>`, fguid (83 chars), SHA-1 (40 hex), create (16 hex),
     modification (16 hex), size, path. The two times are Unix milliseconds (CONFIRMED: the captured value is the file's mtime to the millisecond). A macOS host's tree has one top folder named `/`, and file names in tree replies are HTML-escaped (`-` as `&#45;`); folder names were not (production, 2026-12-11).
     **A large file (uploaded in parts)** is 1 + n lines under one path, all with the path's
     fileId (CONFIRMED, production list of a 200 MiB file, 2026-12-12): a header, column 3 `!--`,
     chunk `k1_n<n, 5 hex>`, empty fguid and SHA-1, and the **whole file's** size; then n lines,
     column 3 `c--`, chunk `k5_n<part, 5 hex>` from 0, each with the part's own fguid, the SHA-1 of
     the part's bytes (equal to the source's 10 MiB slices) and **the part's own size** (10,485,760
     for each of the 20 parts of the 200 MiB file). No whole-file SHA-1 is listed. The size of a
     last part shorter than 10 MiB is not yet seen (ASSUMED: its own byte count). `restore-account`
     requires the complete set, checks each part's SHA-1 and size and that the parts add up to the
     header's size, and publishes the file only then.
  5. **`POST https://api003.backblazeb2.com/api/download_b1_files_from_vault`**: `{"accountId",
     "clusterNum","hguid","listOfFileIdsToRestore":[{"fguid","sha1"}],"version":"10.0.4.1081"}`.
     Reply `application/zip`: `<fguid>.dat` holding **the plain file bytes** (SHA-1 equal to the
     candidate line's) and `response.json` `{"listOfFileIdsToRestore":[{"aesIv":null,"aesKey":
     null,"code":"ok","fguid","reason":"ok","result":true}]}`. The `aesKey`/`aesIv` members
     are null for a host without a private encryption key.
  6. **`POST https://api003.backblazeb2.com/api2/upload_restore_stats`** `{accountId, restoreId,
     hguid, os, method:"app", startTimeMillis, finishTimeMillis, restoreSuccess,
     filesSelectedForRestore, filesSuccessfullyRestored, filesFailedToRestore,
     bytesSelectedForRestore, bytesSuccessfullyRestored, bytesFailedToRestore, corruptedFiles,
     corruptedBytes, missingChunks, systemInfo:{exe.arch, exe.version, hw.cpu.brand_string,
     hw.memsize, hw.model, os.type, os.version, storage:[...]}}` gives `{"successful":true}`.
  - **A host with a private encryption key (PEK), CONFIRMED in code, not on the wire.** The
    Windows Restore App (`bzrestore.exe` 10.0.4.1081, `HandleResponseChunk` and the hunk request
    builder) behaves as follows:
    - The request gets one more member, `"passphrase":"<the PEK>"`, added only when the user has
      entered a key (the app shows `CEnterPrivateEncryptionKeyDlg`, "Private Encryption Key is
      required" and "Invalid Private Encryption Key").
    - In the reply, each file's `code` is `ok`, `retry` or `unavailable`; anything else is
      logged as `Unrecognized chunk code`. For `ok` the app reads `aesKey` and `aesIv`; if **either
      is non-empty it stops with `Can't decrypt the chunk.`** The app contains no code that uses them.
    - So the app **does not decrypt locally.** For a PEK host the datacenter decrypts with the
      passphrase it was sent and returns plaintext, as it does for a host without a key
      (`aesKey`/`aesIv` null). INFERRED from this, not seen on the wire: that the reply is a zip
      with the plain file exactly as for a no-key host. The members `aesKey`/`aesIv` look like a
      leftover of an older design in which the client decrypted.
    - Consistent with this: the file tree request also carries the PEK (REPORTED, section 6 below).
    - UNKNOWN: the reply to a **wrong** passphrase (`code`/`reason` strings), and whether the
      macOS Restore App differs (same transport since 9.0.1.778, ASSUMED same).
    - To settle: experiment E4 in [capture-log.md section 9](capture-log.md#9-catalog-volume-and-restore-unknowns-2026-12-11).
  - **Still not known (UNKNOWN or ASSUMED).** How many files the app puts in one
    `listOfFileIdsToRestore` (one seen; Glaze sends one per request, ASSUMED to be accepted),
    whether the app downloads several parts of a large file in one request (Glaze asks for one per request),
    a macOS host's tree root and path spelling, the `os` value for macOS,
    the Mac Restore App's `clientType`, and whether the candidate list ever has several hunks.
    The `has_private_encryption` field and the stats `systemInfo` keys beyond `exe.*` and
    `os.type` are filled only as far as `restore-account` knows them.
  - The transport has shipped since 9.0.1.778; earlier restore apps used `bzftp`.
  - The tree request carries the PEK when the account has one, and `beginDate` / `endDate`
    must be sent in a fixed, locale-independent format (REPORTED).
  - History in [client-revisions.md](client-revisions.md) §4.10.

Full detail in [capture-log.md](capture-log.md) §8.

## 8. The official client's local state

What `bzclient inherit` reads. Source: two Windows installs of 10.0.4.1081 (machine 1: `bzdata`
snapshots; machine 2: a live install, read only), 2026-12-10/11. CONFIRMED means seen on at least
one machine; ASSUMED means inferred. No value is recorded here, only the shape.

| Item | Where | Shape | Status |
|---|---|---|---|
| hguid | `bzdata/bzreports/bzhost_testimony_x.xml` `hguid`; `<install>/bzinstall.xml` `<bzuniqueid hguid>`; `new_hguid.txt`; every `bz_done` fguid (`4_h<hguid>_`, `r_h<hguid>_`) | 24 lowercase hex | CONFIRMED (equal across sources) |
| cluster | testimony `cluster_num`; `bzinstall.xml` `<bzcluster cluster_num bzcaurl>`; `bzdc_synchostinfo.xml`; fguid `_c003` | 3 digits | CONFIRMED |
| host name (nqhost) | testimony `nqhost_hex` = hex of `bzinfo.xml` `myidentity online_hostname`; registered as `<computer name>_YYYY_MM_DD` (the registration date, UTC). CONFIRMED form (a name with a dash, then the date, in the registration and every sync); ASSUMED: the name is the OS computer name unchanged. Glaze registers the same form, and production lists it that way (P19: `--host glaze-r5` shows as `glaze-r5_2026_12_11`) | hex | CONFIRMED |
| host public key | `<install>/userPub.pem` (not in `bzdata`) | SPKI PEM, 451 bytes, ends with a newline; byte-identical to the `bzpostp` part sent in `sync_host_info` | CONFIRMED |
| `ibs_code` | `bzreports/bzhost_testimony_x.xml` `ibs_code=`; `ibs_` + 24 hex on a host that used Inherit Backup State, `none` otherwise (the install dir name `bzinherit/unpack_<ts>_ibs_<code>` carries it too) | sent as the `ibs_code` field of every `sync_host_info`. `none` from a host that has a code: `ibs_err=incorrect_ibs_code`, `bz_cvt=no_cvt`, `bz_upload_url=no_url` in the reply (CONFIRMED, Glaze run 2026-12-11, flows). The reply's `ibs_hint` names the nqhost it expected | CONFIRMED |
| host private key | not on disk | the only PEM in the install is `userPub.pem`; binaries mention `set_pek`, `has_pek`, `lock_PEK`, `/api/hostkey` | absent CONFIRMED; Backblaze-side escrow ASSUMED |
| sign-in or client token | not on disk | none found | ASSUMED (absence) |
| cached write token | `bzdata/bzdc_synchostinfo.xml` | last `sync_host_info` reply: `bz_auth_token` (82 chars), `bz_cvt`, `bz_upload_url`, `hexAccountId`, `bzuserid`, `emailaddr`, `bzlogin`, `safety_frozen` | CONFIRMED; short-lived, not imported |
| account id | `hexAccountId` above (12 hex) | used only for display | ASSUMED to be the account id |
| fileIds | `bzdata/bzbackup/bzfileids.dat` | text lines `<16hex id>\t<path>`; a large file's part: `x<16hex>_5_<5hex part index>\t<path>` (the `5` is ASSUMED a format version). Holds ids of paths scanned but not yet uploaded | CONFIRMED |
| id counter | `bzdata/bzbackup/bzlastassignedfileid.dat` | hex of the highest assigned id, no padding, no newline (`3e` = 62); equals the maximum over plain and part ids | CONFIRMED (two machines) |
| log | `bzdata/bzbackup/bzdatacenter/bz_done_YYYYMMDD_0.dat` | §4; the day in the name is not the day of the line timestamps (lines stamped two days later were in a file named for the earlier day), so days are imported by file name | CONFIRMED |
| marker line | same files | first column `#`, action `+`, flags `b--`, fguid `r_h<hguid>_...`, fileId `0123456789abcdef`, path under `zzz_bloat_yyy`. Not file state: ignored, and it never feeds the id counter | CONFIRMED |
| running signal | `bzserv_heartbeat.txt` (unix ms) | written about every 10 minutes (603 s deltas), so it can't say "stopped" | CONFIRMED; process names are used instead |

**Authentication needs only the public key.** `sync_host_info` with `bzauthenticatemethod=actualkey`,
the key as `bzpostp`, and no Authorization header returns a fresh write token (CONFIRMED in the
capture). So taking over a host needs no password, sign-in or stored token.

**Paths.** The official client records and logs plain paths (`C:\users\...`). Rust's `canonicalize`
returns `\\?\C:\...` on Windows; Glaze strips that prefix (`profile::simplify_verbatim`) so its
index keys and its `bz_done` lines spell a path the way the official log does. An inherited index
is keyed by the log's spelling, so a different spelling made every inherited row an orphan and
re-uploaded the backup under new fileIds (found 2026-12-11).

**What `inherit` does with it** is in
[protocol-parity.md](../approach/protocol-parity.md#inheriting-a-backup-from-the-official-client).
macOS locations (`/Library/Backblaze.bzpkg`) of `userPub.pem` and `bzinstall.xml` are ASSUMED.

## 9. What the client publishes after a pass

Everything here is **CONFIRMED** unless marked otherwise: it was read from the official 10.0.4.1081
Windows client's traffic (two machines, 2026-12-10/11: 12 `bz_comb` uploads, 3 extras pushes,
55 testimonies, 24 file checks, 59 inventories) and its `bztransmit`/`bzserv` logs, and each
`bz_comb` was decrypted and re-derived (the index, both SHA-1s, the trailer, the record) by
Glaze's own code (`bzkit::catalog`). **ASSUMED** marks what only a Windows client showed and Glaze
fills in. **UNKNOWN** marks what no capture shows. Hosts and paths: the control host
(`ca<cluster>.backblaze.com`, user agent `backblaze_agent/10.0.4.1081`) for everything except
the inventory, which goes to the storage host (`api<cluster>.backblazeb2.com`) with the user
agent `BzCombInventory/10.0.4.1081`. All paths are `/api/<name>`.

### When

Per pass, `bzserv` runs three steps about 10 seconds apart:

1. **prepare:** `bz_comb_inventory`, `sync_host_info`, `get_b1_upload_urls`, `host_testimony`,
   the uploads, `host_testimony` again (with the new `latest_file_on_computer_uploaded_gmt`),
   then a comb is built locally for each `bz_done` file that changed since its last comb.
   Nothing is built when nothing changed.
2. **transmit:** `upload_bzcomb` per changed comb, then the extras if the last push was 24 hours
   ago or more (`bzstat_lastpush_bz_extras.dat`, ms epoch; set only by this step).
3. **verify:** `bz_comb_inventory` (twice, about 1 s apart), `filecheck`, `sync_host_info`.

Hourly, apart from passes: `host_testimony` with no upload, then `clientversion.xml` (an update
check; multipart with `hguid`, `version`, `bzchk=1234`, `ibs_code` and a `bzpostinfo` file named `bzdatap.zip`; answered with the version document; 7 requests in the machine 3 capture, gaps 352 s at the start, then 3620 s median, 3629 s at most, so about hourly and **not per pass**: CONFIRMED). The `bzpostinfo` blob is decoded in [`clientversion.xml` and its `bzpostinfo`](#clientversionxml-and-its-bzpostinfo): an encoded 114-attribute `<info/>` XML, not the testimony text. Glaze sends the host testimony text there once at start and then hourly, and production accepts it (P18, 2026-12-11; whether the server reads the blob is UNKNOWN; R27); a refused check never fails a pass but prints a warning. A capture of the official client decoding that blob would settle it. At install: `sync_host_info`, the first
extras push, `clientversion.xml`, all before the first backup. `filecheck` answered HTTP 429 to
bursts, so a client retries it slowly. A pass with nothing to send was never seen.

Glaze (`bzengine::publish`) follows this with one deliberate difference: its pass runs
`sync_host_info`, `bz_comb_inventory`, one `host_testimony`, the combs, the extras when due, then
the inventory, the check and a last sync, after its own uploads (which happen in the engine's
own sequence). It sends nothing when no day changed and neither the extras (24 h) nor the
testimony (1 h) is due.

### `upload_bzcomb`

Multipart, no `Authorization`. Fields in order: `dstfilename` (`bz_comb_YYYYMMDD_1.bzcf`; the
date is the one of the `bz_done_YYYYMMDD_0.dat` file), `hguid`, `version`, `cluster_num`,
`bzsanity` (characters 1, 3, 5, 7 of the SHA-1 hex of the hguid), `bz_auth_token` (the token from
the pass's `sync_host_info`), `ibs_code` (`none`), then the file part `bzdata`
(filename `bzdataz.zip`, `Content-Type: binary`). Reply: `<content><response result="true" reason=""/></content>`.

The file (`bzcf_vr1` container):

| Bytes | Content |
|---|---|
| 8 | `bzcf_vr1` |
| 24 | hguid |
| 8 | date `YYYYMMDD` |
| 12 | `bzx` + 9 hex digits: length of the chunk |
| 12 | `bzy` + 9 hex digits: length of the zip |
| 8 | `bsbsbsbs` |
| bzx | the chunk |
| bzy | the zip |
| 48 | `bzcf_end` + 40 hex: SHA-1 of every byte before those 40 characters (`bzcf_end` included) |

The **chunk** is a `bzff32` chunk (section 3) of type digit `1` (zlib level 6) with a dashed
header, `bzff321_<hguid>` + 43 dashes + `_n___`: no fileId, no timestamp, flags `-------------_n___`.
Sealed key (RSA PKCS#1 v1.5, 256 bytes) and AES-128-CBC as for any chunk; `qbzend` and JAMCRC at
the end. Its plaintext is `<8 hex: length of the line + 1>_<record line>`, a NUL, then **the whole
`bz_done` file, byte for byte, `#` bloat lines included**. The record line has the 14 columns of
a `bz_done` `+` line with every identity column dashed: `5 + --- <creation time 14 digits>
r_h<hguid>_f----------------_d--------_m------_c<cluster>_v-------_t---- u-- ---------------- k-_n-----`
then 40, 16 and 16 dashes, `-`, the size of the `bz_done` file, and its local path (on Windows
with the `\\?\` prefix; Glaze writes its real local path: ASSUMED).

The **zip** has one entry, `bz_index_<date>.dat`, raw deflate (level 6), local header version 20,
flags 0, no data descriptor, no extra field; central directory made-by 0, internal attributes 1,
external 0, no comment; the entry time is the comb's creation time (UTC; the zone is ASSUMED). The
entry is `# bzindex_sha1_<SHA-1 of the body>__bz_done_sha1_<SHA-1 of the whole chunk>` and a
newline, then the **body**: every line of the `bz_done` file, in order, cut from 14 columns to 12
(drop the creation and modification times; replace the path with its extension, the text after
the last `.` of the last path component, else `.`); `#` lines are left out; every line ends in a
newline. Checked on 2,000 files with unicode names and `-`, `!`, `=` lines.

**The extension column (static analysis of `bztransmit.exe` 10.0.4.1081, function at RVA `0x168570`
that builds the index; no wire sample has an upper-case or dot-first name, so every rule below is
CONFIRMED in code, ASSUMED on the wire):**
- The client scans the path **backwards from its end** for a `.`, and stops at a tab, `/` or
  `\`. A name with no `.` in its last component gets the extension `.` (this one is also
  CONFIRMED on the wire: `codesigningrootr45[0]` gives `.`).
- The text after the `.` is the extension, **lower-cased by a 256-entry table that maps only ASCII
  `A`-`Z`** to `a`-`z` (bytes of 128 and above are untouched). `FILE.TXT` gives `txt`.
- A name that starts with a dot (`.bashrc`) gives `bashrc`: the scan finds the leading dot and
  takes what follows. `archive.tar.gz` gives `gz`.
- A name that ends in a `.` (empty extension) gives `.`, as a missing one does.
- The scan has a bound (a `0x64` = 100 constant is compared against the scan position); its exact
  meaning is UNRESOLVED. In practice: an extension further than about 100 bytes from the end of
  the path was not examined, and probably gives `.`.
- Glaze follows this rule since 2026-12-12 (`bzkit::catalog::index_extension`, R20 in
  [protocol-parity.md](../approach/protocol-parity.md)); on the wire it is still ASSUMED until E8.

**A comb is never smaller than the last one sent for its day** (the client's log: "the final
bz_comb (N bytes) is same or larger than previous bz_comb (M bytes)"). If the new comb would not be
larger, the client appends **one** `#` bloat line to the `bz_done` file and rebuilds ("NOW_BLOATING"):
`# + b-- <time> r_h<hguid>_f----------------_d--------_m------_c<cluster>_v-------_t---- u-- 0123456789abcdef k-_n----- g<39 hex> <ms hex16> <same> - 1 C:\zzz_bloat_yyy\0000000000000000\<32 hex>`.
The previous size is kept in `bz_sent/bz_done_<date>_1_stats.xml` (`numbytesbzcf`) and the event
is listed in `bzreports/bzlist_bzdone_bloat.txt`, one line per event:
`<YYYYMMDDHHMMSS> bz_done_<date>_0.dat_bloated_<n>_lines`.

Glaze does the same since 2026-12-12 (`bzengine::publish::build_not_smaller`, R25): the floor is
the larger of the last comb it sent for the day and the size the server's `bz_comb_inventory`
reports (a failed inventory fails the pass rather than risk a smaller comb); while the rebuilt comb
is smaller, one bloat line is appended to the payload and the comb rebuilt, at most 50 times, then
the pass fails with an error and sends nothing. After the comb is accepted the bloat lines are
added to the day's log (they are `#` rows of the index, written to the local `bz_done` file in
the place they were added, as the official client has them), so the next comb carries them where
they were put. Earlier Glaze builds kept them in the index and always put them at the end; those
lines are moved into the log once, which leaves the bytes of that comb unchanged. UNKNOWN: whether
the 50th rebuild is still tried or the loop stops after 49 (the code compares the iteration count
with `0x32`); Glaze tries 50 bloat lines. Not written: `bzreports/bzlist_bzdone_bloat.txt` (a local
report no server reads) and the stats file (Glaze keeps the sent comb's numbers in its index).

**Why a smaller comb happens (CONFIRMED on the wire and in logs; machines 1 and 3, 2026-12-10/11).**
All four captured cases (`NOW_BLOATING` in `bztransmit` logs) were **a rebuild that came out 1 to 3
bytes smaller**: 1322 to 1321, 185306 to 185305, 188069 to 188066, 1737 to 1736. In the first
case `bz_done` was 934 bytes before and after. The comb holds a zlib-compressed copy of the whole
file plus a record line stamped with the build time, so rebuilding the same content can give a
slightly smaller output. The client's fix was one bloat line each time: +95, +161, +82 and +96
bytes (one iteration, "WARNING_MODERATE_iterations"). The bloat loop stops with an error after 50
iterations (CONFIRMED in code, `cmp iteration, 0x32`). A genuinely shorter `bz_done` (lines
removed by a self-heal, an inherit from an older state, a restored snapshot) takes the same path.

**What the server does with a smaller comb (INFERRED from the client binary, never seen on the
wire):** it refuses it. `TransmitBzCombInstanceToDataCenter` compares the `reason` of the
`upload_bzcomb` reply with `bzcf_shrunk_on_client`; on a match it logs "Safety freeze pending: the
bzcomb on the client is smaller than in the data center" and reports the transmission as failed
because the bz_done shrank. The client's own check (`SanityCheckBzCombInventories`, run against
`bz_comb_inventory`) uses the same words: "Server bzcombs larger than client
(bzcf_shrunk_on_client)", "Server bzcombs smaller than client", "bz_combs on server but not client
(bzcf_missing_on_client)", "Client bz_dones without stats files". Whether the refused comb
is dropped or stored, the exact reply text, and whether the host is then reported
`safety_frozen` by `sync_host_info` are UNKNOWN. Experiment E2 in
[capture-log.md section 9](capture-log.md#9-catalog-volume-and-restore-unknowns-2026-12-11).

**When a new catalog day starts (CONFIRMED on the wire for the first 15 days; the rule after day 15
is CONFIRMED in code only).** The day in `bz_done_YYYYMMDD_0.dat` and `bz_comb_YYYYMMDD_1.bzcf` is
**not** the date of the lines. The client names the file for today's UTC date, then runs
`RoundDownBzDoneFileNameToReasonableOddDayInPlace` on the name:
- **Up to 15 days after installation** (`days since install <= 15`): an even day-of-month is
  rounded down to the odd day before it (`RoundDownBzDoneFileNameToNearestOddDayInPlace`). Observed:
  2026-12-10 gave `bz_done_20261209_0.dat` ("rounded_down_a ... from 20261210 to 20261209", on every
  pass that day; the first pass, 23:06 UTC on the installation day, already created `20261209`
  for lines stamped `20261210`) and 2026-12-11 stayed `20261211` ("did_not_round_down_a"). So a
  catalog "day" lasts **two days** in the first fortnight.
- **After 15 days:** a 31-entry table maps the day of the month to a bucket start: days 1-4 give
  1, 5-8 give 5, 9-12 give 9, 13-16 give 13, 17-20 give 17, 21-24 give 21, 25-28 give 25 and
  29-31 give 29 (table read from the binary at RVA `0x756370`; the formula is
  `4*floor((day-1)/4)+1`). So a day lasts **four days**, about eight files a month, always named
  with an odd day. Then (CONFIRMED in code, UNVERIFIED on the wire): if the file for today's own
  name already exists, it is used unchanged ("WOULD have rounded down ... not modifying because
  origBzDoneFileNameAlreadyExists"); otherwise the client walks from today's day down to the
  bucket start, and if a `bz_done` file of one of those days exists it uses it, unless it is
  300 MiB (`0x12c00000`) or more, in which case it keeps today's name ("TOO_BIG"); with no
  existing file it creates the bucket-start name. The same rounding runs when `x` lines
  (rollback) and `-` lines (deleted files) are appended. The hard stop remains the 2 GB
  `bz_done_too_big` pause.
- Every captured file name agrees with this (machine 1: `20261209`, `20261211`; machines 2 and 3
  after inheriting machine 1: the same two names, and a pass on the inheriting machine keeps
  appending to `20261211`).
- Glaze names the file by the date of each line, so its combs differ in name and number: R21.
- To settle the after-day-15 rule: experiment E3.

### `bz_comb_inventory`

`POST /api/bz_comb_inventory`, `Authorization` = the pass's `bz_auth_token`,
`Content-Type: application/x-www-form-urlencoded` (sic), body `{"accountId":"<hexAccountId from the
sync_host_info reply>","hguid":"<hguid>"}`. Reply JSON: `{"asOf":ms,"bzcombFiles":[{"filename":
"bz_comb_<date>_<hguid>.bzcf","lastModified":ms,"sha1":"<SHA-1 of the whole file>","sizeInBytes":n}],"hguid":".."}`;
the list is empty before the first comb. The sha1 and size equal what was uploaded. Glaze reads
the server's size as a floor for the never-smaller rule and compares the SHA-1 after uploading.

### `filecheck`

Multipart, no `Authorization`. Fields: `version`, `bzchk` (`1234`), `hguid`, `bz_auth_token`,
`ibs_code`, file `bzdata` (`bzdataz.zip`, plain XML, not zipped):

```
<?xml version="1.0" encoding="UTF-8" ?>
<filecheck>
<metainfo hguid=".." version="10.0.4.1081" bzlogin="<account email>" />
<verify filename="bz_done_<date>_1.bzff" crcbzff="<chunk's JAMCRC, decimal>" sha1_bzff="<SHA-1 of the chunk>" numbytesbzcf="<comb size>" sha1_bzcf="<SHA-1 of the comb>" numbytes_bzindex="<zip size>" sha1_bzindex="<SHA-1 of the index body>" numbytesorig="<bz_done size>" />
</filecheck>
```

One `verify` for every day that has a sent comb (earlier days too). `crcbzff` is the chunk's own
trailer value (CONFIRMED against the capture: 4275245238 for a chunk whose last four bytes read
back to the same number). The same numbers are in `bz_sent/*_stats.xml`. Reply: `<filecheckresponse><metainfo bypass="false" hguid=".."
file_check_is_clean="true" safety_frozen="not_frozen" /></filecheckresponse>`.

**A reply that is not clean (CONFIRMED on the wire: machine 2 once, machine 3 on 6 passes between 11:26 and 15:14
UTC, 2026-12-11; 429 replies to bursts are a different thing).**
```
<filecheckresponse>
<metainfo bypass="false" hguid=".." file_check_is_clean="false" safety_frozen="not_frozen" />
<verify_failed filename="bz_done_<date>_1.bzff" reason="wrong_size_bz_comb_<n>" />
</filecheckresponse>
```
- `<n>` is the **size the server holds** for that day's comb (its `bz_comb_inventory`
  `sizeInBytes`; the captures show 3424 and 4752). The client's `numbytesbzcf` for that day was different (4733 and 5982): so
  **the server compares the `verify` numbers with its stored comb, at least the size**, and names
  the first day that does not match, with one `verify_failed` per failing day (only one day
  failed in every capture). Whether it also compares `sha1_bzcf`, `numbytes_bzindex`,
  `sha1_bzindex` and `crcbzff`, and which other `reason` strings exist, is UNKNOWN. There is no
  `failure_reason` attribute; the client code looks for one but takes `none` when it is missing.
- **How it happened.** Both machines had just inherited a backup (the official Inherit Backup
  State). The inherit step appends two fake bloat lines to each inherited `bz_done`
  (`BzHttp_AddFakeBloatLinesToBzDoneFile`, "added 2 bloat lines"), so the local `bz_done` of the old
  day grew (7772 to 10230 bytes on machine 2) and its stats file now claims a larger comb than
  the server holds. The next passes "reviewed 1 bzdone files" (today's only) and never rebuilt or
  re-sent the old day, so the mismatch stayed. The `numbytes_bzindex` value in the request was an
  implausible 46372610 (the same number is in machine 1's stats file for another day; INFERRED a client
  artefact of the inherit); the server named only the size.
- **What the client does: nothing.** No retransmission, no `safety_frozen`, no log line beyond the
  XML; machine 3 sent the same non-clean check on every pass from 11:26 to 15:14 UTC and kept
  re-sending the other day's comb and the extras on schedule. The reason is CONFIRMED in code:
  the `verify_failed` and `bzcomb_shrunk` handlers exist only inside
  `_RunFileCheckThenSelfHealIfNeeded`, which is reached only from `DoSafetyFreezeHealingPass`
  (a safety freeze). In the ordinary `-verify_bzcombs` step the reply is only logged. What the
  handlers do when they run (INFERRED from the strings; never executed in a capture):
  - `verify_failed` lines: for each `filename` the client logs "because we modified a bz_done_",
    writes `bzreports/bzlist_bzdone_retransmit.txt`, then runs
    `IfWeHaveLocallyModifiedBzDoneThatHaveNotBeenSent_SendThem` and, when that reports "fully
    synced", clears its `CurrentBzCombs` and `UploadedBzCombs` tables so every comb is rebuilt.
  - `bzcomb_shrunk` lines (`filename` is `bz_done_..._1.bzff` or `bz_comb_..._.bzcf`): the client
    downloads the server's copy of that day's `bz_done`
    (`AttemptToDownloadFromServerOneBzDoneFile_AndUseItToRepairLocalBackupState`) and uses it as
    its own, then reports "unfrozen" or "in safety freeze". A host with a private encryption key is
    skipped ("cannot yet auto fix Safety Frozen hguids with PrivateEncryptionKeysSet").
  - `age_bzstorageid_out_in_all_bzdone` and `age_bzcvt_out_in_all_bzdone` lines (`instruction_datetime`,
    `bzstorageid` or `bz_cvt`): purge every `bz_done` line that points at a retired storage id
    or vault (`HealingDoOnlyOnce_Age_bzstorageid_OutFromBzDoneFiles`).
  - `remove_from_all_bzdone` lines: see section 5.
- **The "compaction" or "clean" pass** that section 5 expected is, as far as the binary and the
  captures show, **not a separate request**: the clean-up of a client's state is exactly the
  instruction kinds above, delivered in the `filecheck` reply and acted on in the healing pass.
  The client has no endpoint for "compact the catalog". No such instruction was ever delivered:
  every captured reply was clean, an HTTP 429, or the single `verify_failed` shape above.
- **For Glaze (R22, built 2026-12-12):** a non-clean reply is information, not an order. Glaze
  parses `verify_failed` lines and the names of any other element (so a log line can name them),
  prints `note: file check not clean ...` with the file names and reasons (never an instruction's
  fileId), sends its closing `sync_host_info` as always and changes nothing: no comb is rebuilt,
  no `bz_done` line is removed, no `remove_from_all_bzdone`, `bzcomb_shrunk` or `age_*` instruction
  is applied (no code reads their attributes). A `safety_frozen` value other than `not_frozen` is
  reported as a pass error after the closing sync, with nothing changed. Glaze has no healing
  pass: what the official client does in one is INFERRED only (above), so it is not copied. What
  the server does later with a stale comb, and whether it ever freezes a host for one, is UNKNOWN
  (E2).

### `upload_backup_state_extras`

Multipart, no `Authorization`. Fields: `cluster_num`, `hguid`, `version`, `bzchk` (`123456789`),
`bz_auth_token`, file `bzdata` (`bzdataz.zip`). Reply `<content><response result="true" reason="none"/></content>`.
`bzdata` = `bzx` + 9 hex (chunk length) + `bzy000000000` + `bsbsbsbs` + the chunk (same dashed header
as the comb, **no** `bzcf_end` trailer). The chunk's record line is the comb's, with the size of
the zip and the path `...\bzdata\bzbackup_state_extras.zip`; after the NUL comes a zip of ten
files, in this order: `bzinfo.xml` (identity, preferences, file-set definitions, global excludes,
mount points, drives to back up, `do_backup` and its folder filters), `bzexcluderules_editable.xml`
(the client's platform-universal rule file, about 24 KB), `bzvolumes.xml`, `bzlastassignedfileid.dat`
(the highest assigned fileId in lowercase hex, no padding), `bzdc_synchostinfo.xml` (the last
`sync_host_info` reply, token included), `bzgeo_in_backupstate_extras.dat`
(`t_backupstate_extras_sent_<time>_wifi_seen_none`), `bzstat_endfirstbackupmillis.txt`,
`bzstat_totalbackup.xml`, `bzstat_lastbackupcompleted.xml`, `bzserv_heartbeat.txt`. The inheriting
client takes `bzinfo.xml`, the exclude rules, the last fileId and the sync reply from it. Glaze
fills the shapes with its own values (Windows-only capture: the Mac values are ASSUMED); the
exclude rules and file-set definitions are the official ones.

Production shows `support_inherit="false" reason_not_supported="no_bzbackup_state_extras.bzff"`
for a computer that never pushed the extras (CONFIRMED, `inherit_backup_state_info_secure`).

### `host_testimony`

Multipart, no `Authorization`. Fields: `hguid`, `version`, `cluster_num`, `bzchk` (`0123456789`),
`bz_auth_token`, `ibs_code`, `bzpost_data_numbytes` (the file's length), file `bzpostinfo`
(filename `bzdatat.zip`, **plain XML**): `<?xml ...?><content_testify><host_testimony hguid version
bzchk cluster_num ibs_code nqhost_hex nqhost_dirty top_level_drive_name_hex
tot_sel_for_backup_numfiles tot_sel_for_backup_numbytes tot_remaining_files_numfiles
tot_remaining_files_numbytes latest_file_on_computer_uploaded_gmt plat backup_stage/>
<zbytes_history></zbytes_history><per_volume_testimony><bzvolume bzVolumeGuid mountPointNameHex
vol_is_included_in_backup latest_file_on_this_vol_uploaded_gmt pervol_sel_for_backup_numfiles ...
numBytesTotalOnVolume/>...</per_volume_testimony><mountpoints><mountpoint .../>...</mountpoints></content_testify>`
followed by `_zxqj_end_sha1_<SHA-1 of the XML before this marker>_zxqk_end_testify_`
(verified on all 55). Reply: `<content><response result="true" reason="none" ... bzserver_time="<ms>" .../></content>`.

**Volumes (R3).** Glaze reports the volumes as the official client's code does (static analysis of
macOS 10.0.4.1082 and Windows 10.0.4.1081; there is no macOS wire sample, so every value below is
CONFIRMED *in code* but ASSUMED on the wire unless marked):

| value | what Glaze sends | label |
|---|---|---|
| `bzVolumeGuid` | `v` + 3-hex short id + a 24-character id made like an hguid (the id is made once per volume and kept) | format CONFIRMED (Windows sample `v0006207041630016326a4230111`); that the id is not derived from the disk CONFIRMED |
| short id | the boot volume is `000`; the next volume `001`, then up (the official counter skips `999` and wraps to `001` above `ff9`; Glaze just counts up, an accepted difference) | CONFIRMED in code |
| `mountPointNameHex` | hex of the mount path with a trailing separator: `2f` for `/`, hex of `/Volumes/Photos SSD/` for a drive | CONFIRMED in code. **When the user has a private encryption key (PEK) the official client sends hex(`Drive_<n>`) instead, for every volume, included or not, with `<n>` a decimal counter from 1 in list order** (CONFIRMED in code: `DoHttpPostHostTestimony` in `bztransmit.exe`, the same predicate as "user has a passphrase set"; never seen on the wire, no PEK host was captured). Reason, INFERRED: the datacenter must not see the folder or drive names of a host whose file names it cannot read. Glaze has no PEK support and does not do this (R23). Without a PEK the hex of the mount path is sent (`C:\\` on Windows, CONFIRMED on the wire) |
| `typeOfVolumeTwoCharCode` | `gm` for every volume Glaze reports (`em` empty, `tm` Time Machine, `bc` Boot Camp are not sent) | CONFIRMED for `gm`; others not built |
| `top_level_drive_name_hex` | testimony: hex of the boot volume's name. `sync_host_info`: the same hex, or `none` when the name is empty or `none`. macOS: `Macintosh HD` unless exactly one entry of `/Volumes` holds a `System` folder, which names it. Windows: `none` | CONFIRMED in code; Windows `none` CONFIRMED on the wire. Glaze sent `none` on every platform before |
| `<mountpoint>` on macOS | `type` `Internal` for the boot volume, `Network` when `statfs` says not local, else `External`; `filesystem` the real name from `statfs` (`apfs`, `exfat`); `user_readable_name` the volume's own name; `boot_drive`; real total and free bytes | shape INFERRED from the writer. Calling every local non-boot volume `External` is ASSUMED (the client asks the OS whether it is internal) |
| `<mountpoint>` on Windows | `type="Fixed"`, `user_readable_name="C:"`, `filesystem` empty | `Fixed` and `C:` CONFIRMED (capture); the empty filesystem is ASSUMED |
| unselected volume | listed with `vol_is_included_in_backup="false"`, zero counts and `latest="never"` | CONFIRMED |
| detached volume | stays listed in `bzvolumes.xml` and in the testimony; its last-seen time and sizes stay as last seen (`lastTimeVolumeWasSeenAttachedGmtMillis`, `numBytesFreeOnVolume`, `numBytesUsedOnVolume`, `numBytesTotalOnVolume`). The client also tracks it in `bzreports/bzdefcon.xml`: per volume `vol_defcon_level` (5 = healthy), `vol_last_seen_in_days`, `vol_last_filelisted_in_days`, `vol_last_file_pushed_in_days`, `mountPointPathHex` | CONFIRMED client side (code and the files on machine 3). What the server does with it (dashboard wording, any warning mail after N days, whether it keeps the volume's files) is UNKNOWN; experiment E5 |

Where the ids live: the official client writes `bzdata/bzvolumes.xml`,
`bzdata/bzvol_system_volume/bzvol_id.xml` (boot) and `<mount>/.bzvol/bzvol_id.xml` on every other
drive. Glaze **does not write into the user's drives**. It keeps each id in its own state,
`bzdata/glaze_volumes.json` in Glaze's own profile, keyed by the volume's identity from the OS
(UUID where there is one). It writes none of the official files: the server sees the ids only in
the testimony and in the extras zip, whose `bzvolumes.xml` is built from that state. The
difference: an id is not on the drive, so a reformatted drive, or the drive read on another
computer, gets a new id. Which volume a file belongs to is its path: a file
under a drive's mount point is that drive's, every other file is the boot volume's. The
official client writes `bz_done` paths for other drives as absolute `/Volumes/<name>/...` paths
(INFERRED). **How the client log names a volume.** Windows, CONFIRMED in logs (machine 3, 2026-12-11): by its mount path, `mountPointPath=C:\`, `mountName=C:\`, `defcon_volume_index=0`, the per-volume list file `bzfilelists/<bzVolumeGuid>_c____filelist.dat`, and "Connected and selected hard drive state: YesBackedUp_con,gm,t3u2,C:\__NotBackedUp_..." (the type code `gm` is in it). The `bz_done` paths use the same `C:\...` spelling. macOS: UNKNOWN (no macOS capture); experiment E6. Glaze's guids changed on 2026-12-11: before
that it sent `v` + 27 hex derived from the hguid, which the dashboard listed as `Drive_Unknown`.
Whether the new values change that label is the production check; the findings rank the
`<mountpoint>` name and filesystem and `top_level_drive_name_hex` as the likely causes.

### `sync_host_info`: the progress fields

The official client sends real values: `totfiles`, `curbytes`, `totbytes`, `lastbackup` (ms of the
last completed backup, equal to `gmt_millis` in `bzstat_lastbackupcompleted.xml`),
`last_file_uploaded_gmt` (`YYYYMMDDHHMMSS`) and `backup_stage` (`steady_state` after the first
backup, `initial_backup` before). The relation between them and the testimony beside them is **CONFIRMED** (machine 3, 89 of 90 steady-state syncs; the last had no testimony next to it): `totfiles` = `tot_sel_for_backup_numfiles` - `tot_remaining_files_numfiles`, `totbytes` = selected bytes - remaining bytes, `curbytes` = 0 (the non-zero `curbytes` on machine 2 came from Glaze's older `99916a1` binary, which the benchmark still ran; see below). Glaze follows this from `70ef4a5` (R4). Before that it sent selected files, remaining bytes and selected bytes, and before that the install values (`totfiles=1`,
`curbytes=0`, `totbytes=1`, `lastbackup=0`, `never`, `initial_backup`) on every pass, which is
the likely reason production listed its computer with `last_backup_date_gmt="0"`. **INFERRED**:
on production `last_backup_date_gmt` of both captured machines equalled the `lastbackup` of a
sync (the one after the last pass that uploaded data). One later sync of a machine whose pass
sent only `=` lines and a comb was not reflected: UNKNOWN which condition the server applies.

**What the official client does (CONFIRMED on the wire, machines 2 and 3, 2026-12-11).** `lastbackup`
is the end time of the last **completed pass**, not of the last upload. It advances on every
hourly pass, including passes that uploaded nothing and only re-sent the comb (machine 3, 12:27 UTC
sync: `lastbackup` about 12:27:09 UTC with no `upload_batch_of_files` in the window, only
`get_b1_upload_urls`, `host_testimony` and `upload_bzcomb`). The value the server returns as
`last_backup_date_gmt` in `inherit_backup_state_info_secure` equalled the most recent sync's
`lastbackup` in all five comparisons (three hosts, two machines). So the server reflects the last
sync it accepted; the "not reflected" case above is therefore more likely a Glaze-side difference
(the sync was sent with an older `lastbackup`, because Glaze only moved it after a pass that
uploaded data: R24) than a server rule. That reading is INFERRED; the server's own condition, if
any, stays UNKNOWN until experiment E7 is done.

**Glaze (R24, built 2026-12-12).** The index records a completed pass whenever a pass ends with
nothing waiting, rejected or refused, including a pass that found nothing to upload
(`record_if_complete`; the daemon's hourly idle heartbeat also runs a pass). The pass's
publication is due when that time is newer than the one the last sync carried, so a pass that
uploaded nothing and changed no day still sends `sync_host_info` (with the new `lastbackup`) and
`host_testimony`, as the official pass does; with nothing newer, nothing is sent. Tested against a
mock control plane (`bzengine/tests/publish.rs`) and in the `native-upload` scenario. Still
UNKNOWN (E7): the server's own condition for `last_backup_date_gmt`.

**What the three counters mean (found 2026-12-11).** Static analysis of `bztransmit.exe` 10.0.4.1081
(`DoHttpPostSyncHostInfo`, VA `0x1400d3ae0`, which calls the form writer `0x1402d8cf0`) and 153
syncs in four captures agree:

- `totfiles` and `totbytes` are **done, not selected**: the function reads
  `bzstat_totalbackup.xml` (selected files and bytes) and `bzstat_remainingbackup.xml`, and sends
  `selected - remaining` for each (VA `0x1400d4076`..`0x1400d40ab`). If that difference is 0 or
  negative it sends `1` when the selected count is non-zero and `0` otherwise. That is why an
  install that has uploaded nothing sends `totfiles=1 totbytes=1` (CONFIRMED, 9 syncs of non-Glaze hosts) and why a
  running first backup shows rising values (machine 3: 3,346, 7,343, 15,335, 19,331, 22,328,
  23,351 files over one backup; the bytes track `selected - remaining` to within the amount that
  changed between the two reads). CONFIRMED by code and capture.
- `curbytes` is the constant string `0`. The function assigns `"0"` once (VA `0x1400d3fad`) to the
  string it later sends as `curbytes` and never changes it (no other reference to that string
  object in the function). CONFIRMED. Of the 153 syncs, the 8 with a non-zero `curbytes` are all
  **Glaze's own** (hguid `5632a1...`, the host Glaze registered in `flows-20261211-062258`
  request 180; four values, each sent twice, in that capture and in `wine-machine2/flows-20261211-201846`).
  They came from Glaze's older binary (`99916a1`), which the benchmark still ran: it sent its
  remaining bytes there and the selected totals in `totfiles` and `totbytes`. The 134 syncs of
  the other three hosts are all `curbytes=0`, including machine 3's syncs while 51 MB were still
  remaining. Glaze on main sends the official form since `70ef4a5` (R4), so there is no
  difference left.
- `kbitspersec` is `201` until the first complete speed test run, then the result of the
  **1 MB** test of the last run that reached it (see [speed tests](#upload-targets-retries-and-speed-tests)).
  Six runs: next-sync values 8184, 7296, 8536, 11800, 8120 and 10784 equal the `1MB_<kbits>` field of
  `bzperf_lastspeedtest.txt` of that run. After a run that failed before the 1 MB step it was 203,
  not 201 (origin of the 2 UNKNOWN).

### `clientversion.xml` and its `bzpostinfo`

Found 2026-12-11 by static analysis of `bztransmit.exe` 10.0.4.1081 (Windows) and by decoding all 16
`clientversion.xml` POSTs of the machine 2 and machine 3 captures. Mac build 10.0.4.1082 not
checked: **UNKNOWN** whether it uses the same table and attribute set.

| Item | Finding | Level |
|---|---|---|
| When | Once at install (352 s after the first sync), then hourly: 10 posts on machine 3 in 8.2 h, gaps of 3,614 to 3,632 s. Not once per pass. It is a separate `bztransmit -fetchclientversionxml` run started by `bzserv` (strings in `bztransmit.exe`: `-fetchclientversionxml`, `-getdatacenterclientversion`); the caller is `DoFetchClientVersionXml`, VA `0x14008d7f0`. | CONFIRMED (capture); mechanism from the strings |
| Request | `POST ca<cluster>/api/clientversion.xml`, multipart, no `Authorization`. Fields in order: `hguid`, `version` (`10.0.4.1081`), `bzchk` (`1234`), `ibs_code` (`ibs_` + 24 hex, or `none`), then the file part `bzpostinfo` (filename `bzdatap.zip`, `Content-Type: binary`). | CONFIRMED (16 of 16) |
| Reply | `200 text/xml;charset=UTF-8`, 5,504 bytes on every post (the same document the plain `GET` returns, see `api-verification.md`). The client reads self-destruct, self-heal and update fields from it. Nothing in it depended on the posted data in any capture. | CONFIRMED (reply size and content); server use of the posted data **UNKNOWN** |
| What `bzpostinfo` is | **Not a zip** (the name is a reused constant, `bzdatap.zip` at VA `0x140741ce0`). It is one XML element, `<info attr="v" ... />`, no XML declaration, no newline, no trailer, 3,067 to 3,373 bytes, run through a fixed byte substitution. | CONFIRMED (16 of 16 decode to XML) |
| The substitution | Byte `i` of the XML (counting from 0) is sent as `T[(byte + i) mod 256]`. `T` is a 256-byte permutation held in `.rdata` at VA `0x140712b70`; the loop is function `0x14021ca30`, called at `0x140092194` after the string is built and before the POST helper `0x1402a2bc0`. There is **no key, no IV and no compression**, so the same text always gives the same blob. That is why the captured blobs share their first 49 to 52 bytes. Decode: `plain[i] = (T_inverse[b] - i) mod 256`. | CONFIRMED (code, and the decode of every capture) |
| The table | SHA-1 `819d8a45ee01d1ac9b3d9974753ab3e176604f4f`, 256 distinct values; hex below (read from the official binary at that address) | CONFIRMED |

```text
1d8c7d6b19f441e35aac3cdee0494caf15e908d2286e4217833622026d551882
52c8c523ed625909d7ca2a8675d89c3b1b8db838e48a1f91a6278021a1d554fd
4346896795e651792e5601bb0ee1263d60e568bf740f44b3885f9f2bb2d6bcb4
69322d0aa077047ea7f1fbabc625344797dfae65eb05d300f2ffdbb6a8ad338b
dd5b9e90a50770f36cb05df9292cfa7cfef8c9f67b306687cfcd6a857ab53953
eef772f0a41e78370cef039658ce71eaa3e7c0cbc294e84d1cbe4e57d1a21114
cc451312482050c7d9934f98b10d35401ada3fd48f313a3e64769aa9d0ba9d16
b98ec1817399c44b63844af50b24bd5cdcc3fc5eb79baa6f61107fec2f06e292
```

**What goes in (114 attributes, in this order; 113 on the install post).** Attribute names are
fixed; values are text. Shapes only, with synthetic examples:

| Group | Attributes (values) |
|---|---|
| identity | `account` (the account e-mail address, plain), `datetime` (`YYYYMMDDHHMMSS`, UTC), `aonlinename` (the computer's online name), `version`, `plat` (`win32`), `osdetail` (`WinTen64`), `hguid`, `ahguid` (24 hex; meaning UNKNOWN, equal to `hguid` on the captured hosts), `ahguidcreated` (`YYYYMMDD`), `bzstorageid`, `rotating_host_id` (`<24 hex>_<24 hex>`), `ibs_code`, `cluster_num` |
| selected data by type | `zz_docsnum` / `zz_docstotbytes`, then the same pair for `spreadsheets`, `presentations`, `financial`, `pict`, `music`, `video`, `email`, `zips`, `browserfavorites`, `other`, `everything` (`everything` is the selected total). Integers. |
| backup state | `backupsummary` (`Selected_23,351_files_/_767_MB__Remaining_0_files_/_0_KB`), `backup_stage`, `last_file_uploaded_gmt`, `gmt_firstbackupend` (ms), `bigfiles1to4`, `bigfiles4to8`, `bigfiles8plus`, `bigfiles1plusSizes`, `bigfiles9plusSizes` (all `_` when none), `bzduplicates_size`, `drives` (`YesBackedUp_con,gm,t3u1,C:\\__NotBackedUp_con,gm,t3u1,Z:\\`), `drive_abuse` (`no_1_s<bytes>_v<volume bytes>`), `uploadreport_worst` / `_recent` / `_all`, `backupsched` (`continuously`), `warn_after` (`7`) |
| speed and threads | `speedtest` (`10KB_184__100KB_1736__1MB_10784__10MB_42200`, the content of `bzperf_lastspeedtest.txt`, kbit/s; `none` before the first run), `speedtest_kbits` (the unthrottled-upload measure of `bzperf_measured_upload.xml`), `speedthrottle` (`auto_throttle`), `speedthrottle_recommend` (50 to 100), `speed_num_threads` (`4`), `speed_num_thr_before_tweak` (`0`) |
| local health flags | `bprogs`, `blocked_network`, `bzserv_read_prob`, `bzgeo`, `bzgeoloc` (`t_backupstate_extras_sent_<time>_wifi_seen_none`), `bzgeoloc_status` (`win_enabled`), `ipaddr_local` (the LAN address), `bzdone_line_vers_4`, `history_rollback`, `history_z_numbytes`, `history_z_err`, `uilang`, `group_id`, `group_name_hex`, `family_plan`, `size_bzfileids`, `compress_saves`, `size_fileids_is64bit`, `size_ram_gb`, `sig_verify`, `silent_install`, `last_bzfileid`, `last_bzfileid_dupfound`, `last_bzfileid_bzdone_dupfound`, `last_bzcf_mem_diff_found`, `last_bz_todo_err`, `last_bz_done_consistent`, `cluster_plus_consistent`, `fossil`, `proc64bit`, `dc_millisoffset` (`ok_<ms offset to the server clock>`), `defcon_vol`, `days_since_reboot`, `bz_cvt`, `bz_cvt_podmember`, `programid`, `privencryptkey` (`f`), `lastselfheal_*` (five), `last_bloat`, `last_repair_bzfileids_dat`, `version_bzserv`, `bzlicensed_prob_start`, `aalicense_state` (`active_trial`, `licensed_current`), `bzvolumeid_prob`, `bzmax_verifymounts`, `arch`, `istranslated`, `ui_t` (`ui-win32`), `last_fix_dedupe_files`, `last_fix_invalid_hguid_files` |
| optional | `last_fix_dedupe_files` and `last_fix_invalid_hguid_files` are missing on the install post and present (`YYYYMMDD_0_0_0_0`, or `None`) after. `upgrade_actions="[{&quot;action&quot;:...}]"` (JSON, XML-escaped) is added last, before ` />`, when the update dialog has history (3 of 16 posts). |

The source of each value is a file under `bzdata` (`bzreports/*`, `bzinfo.xml`, the strings in
`DoFetchClientVersionXml` name them: `bzstat_progs.txt`, `bzgeo_in_backupstate_extras.dat`,
`bztrack_uilang.txt`, `bzduplicates.dat`, `bz_zlines_purge.txt` and so on). Per-attribute rules are
**UNKNOWN** except where a value equals a file that was read (`speedtest`, `backupsummary`).

Glaze does post `clientversion.xml` since `70ef4a5` (`LiveClient::clientversion`, called from
`bzengine/src/publish.rs`; production accepted it, P18), but its `bzpostinfo` part is the plain
host-testimony XML (as `bzdatap.zip`), not the encoded `<info/>` above. The part has the right name, file name and kind
only. This is R27. Whether the server reads the blob, or reacts to an install that never sends
the official form, is **UNKNOWN**. To send the official form, Glaze needs the table above, the
encoder, and a real source for each of the 114 attributes. It must **not** invent values or send
a partial `<info/>`: that would be a Glaze-only format on a Backblaze destination. Several
attributes are personal (`account`, `ipaddr_local`, `drives`, `aonlinename`) and need the user's
consent. Experiment that settles the server side: run an official install with `clientversion.xml`
blocked at the proxy for 48 hours and watch the dashboard and `sync_host_info` replies for changes.

### Upload targets, retries and speed tests

All of this is from machine 3 (`flows-20261211-110926`, 399 requests over 8.2 h; its `bztransmit`
log, 11,056 lines) and the machine 2 flows, plus static reading of `bztransmit.exe` 10.0.4.1081.
The log is read as UTC.

**When targets are fetched (CONFIRMED).**

| Question | Answer | Evidence |
|---|---|---|
| Before every batch? | **No.** Once per transmit process (one pass), after the pass's `sync_host_info` and before its first batch. A pass sent 13 batches (`708`, 15:48:38) and another 9 over 6 minutes (`992`) on a single fetch. | log `DoHttpPost_ToApiServersToRefreshUploadUrls_GetMany_bz_cvt_Back`, 22 `cache_miss` entries; flows: 21 non-speed fetches against 51 batch POSTs |
| Even with nothing to send? | **Yes.** Passes that sent no batch still fetched (machine 3 requests 20, 53, 68, 81). | flows |
| How many? | `numberOfUrlsNeeded: 4` (the reply has 4 targets, all different pods). The count is the number of upload threads (`num_bzcvt_requested=4`, `speed_num_threads=4`). Up to 4 batches are in flight, one per slot. | request body; `global_numThreadsWeAreUsingToSend=4` |
| By time or count? | **Neither.** No expiry or batch limit was seen: the oldest target list in use was 6 minutes and 13 batches old. The refetch below is the only second fetch. | logs |
| Is a target used more than once? | **Yes, many times.** A slot keeps its target for every batch of the pass (one target took 5 batches in 6 minutes; machine 3 batches 177-180 alternate between two targets). The 4 targets of one fetch took 3 to 5 batches each. | flows 160-180, log `Using BzVaultManyUploadFormat` |
| After a failure? | Only when **both** attempts of one batch fail (below): one more `get_b1_upload_urls` (4 new targets, without `sync_host_info`), then the pass ends. Once, in 22 passes (flow 373). One failed first attempt that the fallback fixes causes no fetch (flow 382-383). | flows 358, 361, 373; log process 1072 |
| Speed tests | One extra `get_b1_upload_urls` per test step, 1 target each (below). They make 42 of the 63 fetches in the capture. The pilot's 28 fetches for 22 batches are consistent with about 20 passes plus the tests of one or two passes. | flows |

**How a batch is retried (CONFIRMED for the order and the 2-attempt limit; the exact fallback rule is INFERRED).**

1. Every batch is posted to the primary target of its slot. If it fails, **one** more POST goes to the
   slot's fallback target, a **different** target of the same four. Which one is **UNKNOWN**: the log's
   primary/fallback pairs fit a simple rule (next target on a different pod) in only 3 of 9
   passes checked. There is no
   delay between the two (flows 358 and 361: same second; flows 159 and 161: the fallback goes
   out as soon as the first refusal arrives). Strings: `bztrans_thread_push`,
   `failed to upload first_attempt ... about to attempt fallback`, `FAILED_BOTH_FIRST_AND_FALLBACK_attempt`.
2. The failure is classified only for statistics (`FirstHttpsRequestReturnedNothing`, `crc_failed`,
   `sha1_mismatch`, `web_api_error: ... is too busy`, `not enough space`, and any other reason). The
   fallback is tried for **every** kind, unless the fallback cvt equals the first one or is not
   well formed. A 500 `interrupted`, a 503 `tome unavailable` and a connection error are treated
   alike.
3. The fallback body is the same batch with the target's cvt rewritten in the fguid and in every
   `bz_done` line of the batch (`failed to overwrite CVT in 6_6_6 many_file_batch`; the line keeps the
   cvt of the pod that accepted it). No resealing.
4. If the fallback accepts, the slot **swaps** primary and fallback for the rest of the pass (log
   `BEFORE_SWAP` and `AFTER_SWAP ... failed_first_succeeded_second_so_swapping`, 14:50:00): later
   batches of that slot go to the working target first.
5. If both fail, the batch is not retried in this process: the log has `failed_A_pod_parcel to
   PodParcelCompletedDelivery_ProcessResults ... bailing`, the pass stops sending, refreshes the
   targets once, builds the comb and exits normally. The files of that batch are sent again by a
   later pass (the same 37,211-byte batch failed on both targets at flows 358/361 and went through
   on the fallback in the pass 33 minutes later, flows 382/383). **No delay or back-off is coded
   between passes**: `bzserv` starts the next pass on its own schedule (about every 3 to 6 minutes
   while a backup runs on this machine).
6. Counts on machine 3: 4 of 51 batch POSTs got HTTP 500 with reason `interrupted` (all within
   0.2 s of the request), 1 pass in 22 lost a batch, 0 passes gave up on more than one batch.
7. `speed_test_to_vault` is the exception: a 503 `tome unavailable` ends the whole test run, with
   no fallback and no retry (5 of 42 steps got 503; the log shows the run ending at each); one repost is coded for a CRC failure only
   (`U_F_F attempting repost once because crc_failed`).

What Glaze does (R26, `bzengine::targets` and `bzengine/src/backup.rs`, 2026-12-11; before it tried
**every** target in order for each batch and went on to the next batch until `max_failures`
batches in a row failed): one `get_b1_upload_urls` (4 targets) per pass, on the pass's first batch; 4
slots, a batch takes the next free slot, and up to 4 batches are in flight (see "Batches in flight" below); a refused batch goes at once to the slot's fallback (the
same batch with that target's cvt in the fguid and every `bz_done` line), and a working fallback becomes
the slot's primary; when both refuse, the pass fetches targets once more, rejects the batch (it
waits for the next pass) and ends (`--max-failures`, default 1). Known versus assumed: the
one fetch, the two tries, the swap, the refetch and the end of the pass are CONFIRMED official behaviour;
the fallback (next target with another URL) and the slot rule (the next free slot after the last one
taken) are ASSUMED. A fallback is skipped when its cvt equals the first
one, as officially. Diagnostics: `BZCLIENT_UPLOAD_TRACE=1` prints one stderr line per attempt
(batch, slot, attempt, the target's host, files, bytes, seconds since the fetch, sealing and send times,
accepted or refused) and one per pod answer (status and body, token-like runs replaced).

**Batches in flight (R29, built 2026-12-12; CONFIRMED official behaviour, Glaze's mechanism is its own).**
The official client has up to 4 batches in flight, one per upload slot (above). Glaze does the same
(`bzengine::flight`, `--batches-in-flight`, default 4, 1 to 4). What is fixed, and what Glaze chose:

| Question | Glaze |
|---|---|
| Who gets which stamp | Every batch is stamped when it is prepared, on one reading thread, in batch order (`StampClock`): the earlier batch always has the earlier stamp, however the sends finish. A resend to the fallback keeps its body and its `m`. The stamp is saved (`Index::note_upload_stamp`) when the batch is dispatched, not when it is recorded, so a crash after a pod accepted a batch never lets the next pass reuse its stamp. |
| Who gets which slot | A batch takes the next free slot after the last one taken. A slot holds one batch at a time, so no target gets two batches from one slot at once. With one batch in flight the slots go round (`n % 4`), as before. ASSUMED (the official rule is unknown). |
| When the index records a batch | Only after every earlier batch is resolved (accepted or refused). A finished batch waits, without its payload, and is recorded in batch order, one transaction each. So the `bz_done` lines, the large-file part bookkeeping (a file is complete only when its last part is, and parts are recorded in order) and the `failed` set see batches in the order a sequential pass would. |
| Order of the `bz_done` lines | In batch order. Whether the comb or the server cares about the order of lines within a day is **UNKNOWN**. The official client appends part lines in the order the parts **finished** (CONFIRMED above, for the parts of a large file). Glaze keeps batch order because it cannot be wrong where finish order might be; if a production check shows the official order matters, record in finish order instead. |
| fileIds | Allocated when the pass is planned, one per path for life (and per part), so the order batches finish in never changes them. |
| After a crash | Batches accepted by a pod but not yet recorded (at most the ones in flight) are uploaded again by the next pass, under new stamps: nothing is half recorded, no stamp or fguid repeats, and the server may hold a duplicate copy that nothing refers to. The same window existed with one batch in flight. |
| Double failure | Both tries of a batch fail: no new batch starts (with `--max-failures` 1), the pass fetches targets once more, the batches already in flight finish and are recorded, and the pass ends `NOT FINISHED`. Whether the official client lets the other slots finish is **UNKNOWN**; finishing them loses nothing. |
| Pause, stop | The daemon's pause and stop wait for the batches in flight, record them, and end the pass. |
| Memory and CPU | Planned bytes of batches read, sealed or in flight together are capped at 192 MiB (one batch always goes, so a 100 MiB file still does, with fewer others beside it), and at most 2 batches are compressed and encrypted at once on the shared rayon pool. Ordinary batches (up to 15 MB) always fit four in flight. |

**UNKNOWN, for the production check.** (1) Whether the official spacing of batch times (at least 9 s
apart) is required: Glaze stamps a second apart and four batches go out within seconds; the 6,000-file
run of P20 accepted batches 4 to 6 on the same targets at that spacing, one at a time, but four at once
is new. Look for HTTP 500 `interrupted` on first sends to targets never used before (it also
happens officially, 4 of 51). (2) Whether a pod refuses a second connection from one client, or
more than N uploads per account at once: the official client sends 4. (3) The effect of four
uploads on the pod's `sync_host_info`/comb handling: none seen in the emulator. Use
`BZCLIENT_UPLOAD_TRACE=1` (one line per attempt, with slot and target host) and look at the answers.

**Cause of the production refusals (R9, found 2026-12-11).** Glaze gave every batch of a pass the
same time (one `next_upload_stamp` per pass), so every batch to one target had the same fguid
(`..._m<time>_c<cluster>_v<vault>_t<tome>`), and a pod answers HTTP 500 `interrupted, version:
10.0.4.1081, fguid: <fguid>` to an fguid it already accepted. Evidence, Glaze flows on machine 2
(`flows-20261211-062258` 117-132 and 187-202, `flows-20261211-201846` 5-43): in each pass all
batches carry one `m` time; every target accepted its first batch and refused every later one,
and the refused fguid in the reply is the one it accepted before. The official
client never repeats it (below). Glaze now stamps every batch itself. A byte-identical
resend of an accepted fguid is accepted again (official, flows 123 and 124 of
`flows-20261210-233013`: one body, 3 s apart, both 200; three vault parts too, same fguid twice, bodies not compared), so the pod may key
on the body, not only the fguid (INFERRED); a different body under a taken fguid is refused (CONFIRMED).

**One first send is not explained by this.** A batch whose first send went to a target that had
never been used was refused with `interrupted`, and the fguid in the reply was its own, which no
target had accepted: machine 2 `flows-20261211-201846` flow 8 (the 4th target of a pass, after
three accepted), and the production trace of the 6,000-file run (pod `2034-13`, batch 1). The
official client gets the same on first sends: all 4 of its 500s in machine 3 (flows 160, 359, 362,
383, 4 of 51 batch POSTs) went to a target that had not been used before in the capture, and the
fallback took the batch. So a pod can refuse a first batch for a reason unrelated to the fguid.
The cause is **UNKNOWN** (a busy or unhealthy pod, or a vault-level check; nothing in the
captures separates them). The retry policy above (one fallback, then end the pass) handles it as
the official client does. To find out: `BZCLIENT_UPLOAD_TRACE=1` on a clean run with unique times,
and note which pods refuse a first send and whether they refuse again after a pause.

**Batch timestamps (CONFIRMED, machine 3 flows `flows-20261211-110926`, 51 `upload_batch_of_files`
requests; machine 2 and 3 official flows for `upload_to_vault`).**

| Question | Answer | Level |
|---|---|---|
| Does each batch have its own `m<time>`? | **Yes.** The batch fguid's `d<date>_m<time>` equals the time in every chunk header of that batch (51 of 51, one distinct header time per batch). The 48 distinct batches (51 requests) carry 48 distinct times, to 1 s. The only repeats are the same batch sent again to its fallback target (3 pairs: flows 160/162, 359/362, 383/384). | CONFIRMED |
| Unique and increasing? | **Unique per batch, not ordered by send time.** No two distinct batches share a time (nor an (`m`, cvt) pair) in the capture; times at least 9 s apart. In send order the time goes down twice in 50 steps, because up to four batches are in flight and a batch is stamped when it is built, not sent. | CONFIRMED (this capture); a rule that forbids two batches built in one second is **UNKNOWN** (two official batches in one second could not occur at 9 s apart; a 1 s resolution suggests the official client cannot tell them apart either) |
| Relation to send time | The time is when the batch was put together, before it waited for a free upload slot: the POST came 1 to 216 s later (median 30 s), so a batch sent well into a pass can carry a time from before it waited. | CONFIRMED for the lag; "built" is INFERRED |
| On the fallback | The same batch, the same `m` time, the cvt rewritten (flows 160/162, 359/362, 383/384: same time, other cvt, same size). A later pass re-sends the files in a new batch with a new time (383 is 33 min after 359). | CONFIRMED |
| `_t<nnnn>` | The tome: the last part of the target's cvt (`c<cluster>_v<vault>_t<tome>`) exactly as `get_b1_upload_urls` returned it. All 51 batch cvts are in the replies (120 targets). It does not vary by batch, only by target. | CONFIRMED |
| Large-file parts | Each `upload_to_vault` part has its own time (the part's header time equals its fguid's). Parts sealed one after the other have different times (3 s apart in flows 10-18 of `flows-20261210-233013`); parts sealed together share one (the parts of one file, 12 in flows 138-150 of machine 2's `flows-20261211-062258`, one time, 12 different chunk ids). Their fguids differ by fileId. | CONFIRMED |

What Glaze does (R9): `bzengine::upload::StampClock`. Each batch is stamped when it is built
(`UploadJob::prepare`): the time (the job's start time plus the seconds since), or one second
past the previous batch's stamp when that is later, so stamps are unique and strictly increasing
within a pass. The first stamp of a pass comes from `Index::next_upload_stamp` (past every
earlier pass), and each committed or rejected batch raises the saved mark
(`Index::note_upload_stamp`), so a pass whose batches ran ahead of the clock does not collide with the
next. The stamp goes into the chunk headers, the batch fguid, every file's own fguid, the
`bz_done` lines and the index records, all from the one batch stamp. A large file's parts are
batches of their own, each with its own stamp (with several batches in flight they are still stamped in
order, at preparation, not at send); the reassembly (`!`) line has the time of the part
that finished the file. A fallback keeps the batch's stamp (as officially). A resumed upload
takes new stamps like any other batch. A self-hosted server also keys chunks by (fileId,
timestamp), so it sees fewer clashes than before.

**Speed tests (R10).**

| Question | Finding | Level |
|---|---|---|
| What | A run of 5 uploads of `speed_test_to_vault` bodies of about 10 KB, 10 KB, 100 KB, 1 MB and 10 MB (request sizes 10,954; 10,954; 103,114; 1,049,290; 10,486,474 bytes), each to a different pod. Each step is: `sync_host_info` with `is_speed_test=true`, `get_b1_upload_urls` (reply: 1 target), `POST <pod>/api/speed_test_to_vault`. Multipart with the `fguid` `4_h<hguid>_f9999999999999999_d<YYYYMMDD>_m<HHMMSS>_<cvt>` (the fileId `f9999999999999999` marks a test) and the bytes; the reply is `<response result="true" reason="none"/>`. | CONFIRMED (42 requests) |
| Result use | The client logs kbit/s per step, writes `bzperf_lastspeedtest.txt` (`10KB_184__100KB_1736__1MB_10784__10MB_42200`), copies it into the `speedtest` attribute of the `clientversion.xml` post, and sends the **1 MB** result as `kbitspersec` in later `sync_host_info` posts (6 of 6 runs; `201` before the first run). | CONFIRMED |
| Trigger | Once per `bztransmit` process, in the success path of a batch (`PodParcelCompletedDelivery_ProcessResults`, VA `0x1400f1800`, test at `0x1400f3edb`): when the process has uploaded at least **50 files** (a counter at `0x1407f3360`, plus the file count of each accepted batch), the flag "already done" at `0x1407b6835` is clear, and the setting `allow_network_tests` of `bzinfo.xml` is on. Otherwise the log says `NOT doing speedtests because customer has specified in GUI they do not want network tests`. Runs happened in passes that sent many batches (about 10 of the 22 passes); passes of one batch or a few files had none. | Code CONFIRMED; the 50-file threshold INFERRED from the code and the log (the file counts per pass were not all listed) |
| Not the trigger | The "unthrottled upload measure" (`WeShouldMeasureUnthrottledUploadPerf`, `bzperf_measured_upload.xml`, `recommended_auto_throttle`) is a separate thing that times the first big upload of a process; it happened with and without tests. | CONFIRMED |
| Failures | A 503 `tome unavailable` on a step (5 of 42 steps) ends the run; the next process tries again. | CONFIRMED |
| Server-side effect | **UNKNOWN.** The `sync_host_info` reply is the same for `is_speed_test=true` and `false` (same 33 attributes; only `bzserver_time` differs), and `get_b1_upload_urls` returned 1 target. No capture shows throttling, `choke_level` or target choice changing after a run: `choke_level="9"` and `num_bzcvt_requested="0"` in every reply. The `speedthrottle=50` field of the sync did not change either. | UNKNOWN |

Glaze sends none of this, so it keeps `kbitspersec=201`; the sync field is a client report, and
production never answered differently to the two values in the captures. To settle the server side:
on a throw-away official account, run 3 days with `allow_network_tests=f` (`bzinfo.xml`) and 3 days
with it on, and compare the `choke_level` and `num_bzcvt_requested` of the replies and the
upload speed reached.

### Large files that move (R7)

The official client has a **chunk-level dedup for large files** (static, INFERRED): when it
splits a file over the large-file size into 10 MiB parts it hashes each part ("about to loop
through the 10 MByte chunks"), looks the SHA-1 up in a table built from the existing large-file
chunk ids (`LoadExistingLargeFileBzChunkFileIds`, "building cache of SHA1") and logs `PRE_DEDUP:
... the best kind of dedup (pre_dedup) for chunk` when it finds one; the part is then written as
a "no copy" chunk record (`bzlargefilechunknocopy_`, with `sha1ofMyChunkInOrigFile` and
`originalLargeFileName`) and not uploaded, and the `bz_done` line is a dedup reference (`parse_e_dedup_ref`
and `f_dedup_ref` strings). So a large file moved to a new path should cost a **full read and
hash but no upload**. No capture contains a moved large file, so this is not observed. Experiment: on an official install
with a 130 MiB random file already uploaded, move it to a new folder and capture the next two
passes; expect 0 `upload_to_vault` calls and 13 dedup lines. Glaze today re-uploads
(R7); small and medium files are already deduplicated by SHA-1 (`=` lines, P8).

### What "Inherit Backup State" is built from (structure CONFIRMED)

`inherit_backup_state_info_secure` (`bzsanity`, `cluster_num`, `hexemailaddr`, `version`) lists the
account's computers, `<computer hguid onlinename bzlicense has_private_encryption_key
last_backup_date_gmt plat support_inherit reason_not_supported/>`; then `download_request`
(twice) and `download_commit`. The download is `bzibs001..bzibs004<zip>bzibssh<sha1>bzibsend` and
holds `userPub<hguid>.pem`, the latest `bzbackup_state_extras.zip` as uploaded and the
`bz_done_YYYYMMDD_0.dat` files, each the plaintext of the latest comb for its day. The inheriting
client rebuilds its `bzfileids` from those logs and takes the rest from the extras.

## 7. Conformance

Changes land in `packages/protocol-ts` first, then `node conformance/generate.ts`
regenerates [`../../conformance/vectors`](../../conformance/vectors). Every
implementation reproduces those bytes exactly; CI enforces it.
