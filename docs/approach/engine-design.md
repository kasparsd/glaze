# Backup engine design

The protocol is fixed; the cost in the stock client is its control loop, not the
wire. The engine (Rust, `packages/bzengine`; the only one — see
[one-engine.md](one-engine.md)) is rebuilt around event-driven, low-CPU sync.

## Change detection — the dirty gate

A SQLite index row per file stores `(size, mtime, inode, ctime)`, the content
SHA-1, the sealed per-file key and the upload state. A scan compares `stat()`
against the row **before reading any bytes**: unchanged files are never hashed. A
file whose stat changed is re-hashed (touch detection); genuinely new/changed
content is queued. This replaces the stock client's periodic full re-hash and its
single flat `bzfileids.dat` that grows until it fails.

## Watching

A native watcher (Rust `notify`: ReadDirectoryChangesW / FSEvents / inotify;
Swift: FSEvents) reports only what changed, debounced, so idle CPU ≈ 0. A one-time
`scan`/`reconcile` seeds the index; after that the watcher drives work, including removals (see
[Deleted files](#deleted-files)).

## Deleted files

A file deleted from disk is tombstoned, not forgotten. `files.deleted_at` holds the time a scan
(or a watcher event) found it gone. The row, its versions and its chunks stay, so `ls` still lists
the file and restore still works. The `bz_done` `-` line is not written at the scan: the official
client checks once in 24 hours and writes the lines of every file gone by then, and so does Glaze
(`Index::log_due_deletions`, spec §4).

- **When.** After a full scan that walked every present source and met no error
  (`scan::tombstone_missing`). A watcher event for a removed file or directory does the same for
  the paths under it (`scan::scan_events`); the periodic rescan catches anything the watcher missed.
- **Safe by default.** Weak evidence never deletes: a source that is absent or not scanned, a
  volume that is no longer mounted under its mount point, a partial or errored scan, an unreadable
  path, a path now excluded. A final `stat` must say "not found". Each rule is in the doc comment
  of `tombstone_missing` and has a test (`tests/deletion.rs`).
- **No memory cost.** The scan keeps a 64-bit hash per seen path, not the path. A collision can
  only delay a deletion to the next scan.
- **Back again.** A scan that sees a tombstoned path clears `deleted_at` and queues it as a new
  version, even if it is unchanged, so the log gets a new `+` after the `-` (ASSUMED, spec §4).
  The fileId is the path's own for life.
- **Counters.** Deleted files leave `pending` and `rejected`. They stay in `files` and `uploaded`,
  and `deleted` counts them. A file that never finished uploading just leaves the index.
- **Not here.** Retention, pruning and server-side deletes (issue #1, steps 2 to 6).

## Keys and encryption

Every upload, to Backblaze or to a Glaze server, uses the recovered RSA envelope:
`sealed_FEK(256) + AES-128-CBC(zlib(slice))`. The file key and IV are sealed to the host
RSA public key inside each chunk, so the index keeps no key for a version and names it with
a random 16-byte tag. Restore unseals the first 256 bytes of each chunk with the private key.
Versions uploaded before this keep a sealed file key in the index and the old
`flag + IV + ciphertext` payload. Restore still reads them. Restore of a Glaze upload from
Backblaze is verified ([production results](protocol-parity.md#production-results-2026-12-11)). [Payload specification](../protocol/spec.md#4-payload-formats-and-pod-acceptance)

## Uploading

- fileIds are reserved persistently from a monotonic counter. Both destinations reuse
  each path's fileIds (the index's `file_ids` table, like the stock client's
  `bzfileids.dat`), because Backblaze ties a file's versions together by fileId. A
  large file's parts each keep their own id. The self-hosted server keys a stored chunk
  by fileId plus the upload's timestamp, so a new version of a path does not clash.
- Files are planned as the official client does: small files whole and batched, medium
  files whole, large files in 10 MiB parts (`pack::plan_official_records`). The sealer's memory
  is at most queue depth times the largest batch (about 700 MiB at worst); the depth is
  2, or 1 when a batch could pass 16 MiB.
- Chunks are planned, sealed and batched into `bz_many_files_2`; sealing is
  pipelined (a producer thread feeds a bounded channel) so hashing/encryption
  overlap network I/O.
- A batch commits **all-or-nothing**: a partial batch never advances a file's
  stored version, so a crash cannot leave a file marked uploaded with missing
  chunks.
- Targets follow the official client's policy (`bzengine::targets`): one fetch of four
  targets per pass, a primary and a fallback per slot, a refused batch goes at once to the
  fallback, and a batch refused by both ends the pass (`--max-failures`, default 1). A pass
  that ends with files waiting says `NOT FINISHED` and exits 1; the daemon retries after 120 s.
  Every batch has its own timestamp. Up to four batches are in flight, one per slot
  (`bzengine::flight`): stamps are issued in batch order, a batch is recorded only after every
  earlier one is resolved, and a byte budget bounds memory. Details:
  [protocol-parity.md](protocol-parity.md) (R9, R26, R29).

### Resumable large-file uploads

A crash, a stop or a refused part no longer sends a large file back to part 0 (issue #2).
The code is `bzengine::resume` and `UploadJob::plan_format`.

- **What is saved.** Each accepted part commits its chunk row, its staged `bz_done` part line
  and a `partial_parts` row (its plaintext SHA-1) in one transaction. `partial_uploads` holds the
  unfinished version's tag and the file's stat when it started.
- **What resumes.** A pass resumes a file only if its stat is identical (size, mtime, inode,
  ctime) to the one the version started at. It skips the unbroken run of accepted parts from
  part 0, and always leaves the last part to send, so the file completes in that pass. The
  remaining parts keep the file's fileIds and the version's tag, and get the pass's new
  stamp. A part accepted out of order (after an earlier one was refused) is dropped from the
  index and sent again.
- **No key to save.** Each chunk carries its own sealed AES key (the official envelope), so
  resumed parts use a fresh key. The version tag only names the version in the index.
- **Hashes.** The index keeps a whole-file SHA-1 for restore. Before sealing the first remaining
  part, the sealer re-reads the skipped prefix, checks each part against its saved SHA-1 and
  hashes it into the whole-file SHA-1. This costs one read of the prefix, with one part in memory
  at a time, and needs no hasher state. It does not check the stop signal, so a stop during a
  very large prefix waits for the read.
- **Torn files.** A different stat, or a prefix part that hashes differently, drops the saved
  progress. The file starts a new version from part 0, with the same fileIds. Parts of two
  versions are never mixed. The change check before each read is unchanged.
- **Log.** Part lines stay staged until the last part is accepted, so the log gets one `+` per
  part and one `!` per version, whatever the number of interruptions. The lines are appended to
  the day of the last part. Each part line carries its own part's fguid and timestamp.
- **Cleanup.** A version that can never finish (the file changed, was deleted, or failed the
  prefix check) is marked `abandoned_at` in `partial_uploads`, and its held part lines and SHA-1
  rows are dropped. Its `chunks` rows stay, because the server still holds those chunks.
  Removing them is retention work ([#1](https://github.com/kasparsd/glaze/issues/1)).
- **Refusal.** A refused part keeps the file's earlier parts. The file is retried each pass and
  resumes after them.

## Backups and drives

A **backup** (CLI: `--profile`) is an isolated unit: its own hguid, key, index and destination,
the equivalent of a Backblaze computer. A **drive** is a volume inside one backup. Default: one
backup per machine with all its drives; a second backup only for a different trust boundary,
destination or lifecycle. Evidence, mapping and the proposed index and catalog changes are in
[backups-and-drives.md](backups-and-drives.md).

## Restore

Restore re-downloads, unseals the file key (from each chunk, or from the index for an
old version), decrypts, inflates and verifies against the stored SHA-1 before writing. Decryption happens on the user's machine. That is the
privacy gain over Backblaze's web, ZIP and USB restores, which by design need the
private key on Backblaze's servers ([author](https://www.reddit.com/r/backblaze/comments/t86kun/_/hzp27m7/)).

## The `bz_done` log

Every completed upload also appends to the official backup log, `bz_done_YYYYMMDD_0.dat`,
under `bzdata/bzbackup/bzdatacenter/` in the profile's directory. The format and the values that
are still assumed are in [spec.md §4](../protocol/spec.md#what-glaze-writes-locally-step-3).

- **The index is the source of truth.** Lines are rows of `done_log`, written in the transaction
  that marks a file uploaded (`upload::commit_batch`). The daily file is written from those
  rows (`bzdone::sync_files`), at the start of a pass and after every committed batch.
- **Crash safe.** A crash between the commit and the append loses nothing, a crash during the
  append leaves a half line that the next sync completes, and a crash after the append adds
  nothing twice. The sync compares the file with the rows instead of keeping a counter it must
  trust.
- **Never shrinking.** Files only grow. Before any publication the log must be at least as long
  as, and start with the same bytes as, the last published one. The published length is kept in
  the index and in `bz_published.json` beside the logs, so a restored index doesn't forget it. A
  failure raises the `bzdone` health condition.
- **Published after each pass.** `bzengine::publish` sends each changed day as `bz_comb`, then the
  state extras, testimony and file check, as the official client does
  ([spec §9](../protocol/spec.md#9-what-the-client-publishes-after-a-pass)). Production
  lists the files and restores them byte for byte (P9, P10 in
  [protocol-parity.md](protocol-parity.md#production-results-2026-12-11)).
- **Not a replacement for the index.** The index still drives dirty checks, restore and the
  encrypted catalog. The log is what Backblaze's own readers need.

## Lessons from the official client

Brian Wilson (`u/brianwski`) wrote most of the Backblaze client, starting in 2007.
He explained its design on r/backblaze until 2026. His knowledge stops around 2023,
when he retired, so treat these as *reported*, not observed. Wire-level constraints
are in [spec.md §4](../protocol/spec.md#server-side-consumers-of-the-catalog-reported).

**What the stock client does, and why it costs so much:**

- **Hourly log replay.** `bz_done` is an append-only log and also the local
  database. Once an hour the client rebuilds an in-RAM set of
  (8-byte fileId, mtime) pairs by replaying the whole history. That set takes about
  16 MB per million files. A 25 GB history means 25 GB read every hour
  ([source](https://www.reddit.com/r/backblaze/comments/1hbatqq/_/m1i33o7/)).
  The SQLite dirty gate above replaces this.
- **State that only grows.** RAM use and disk I/O rise with history. A fresh
  backup without Inherit is the only way to shrink `bzdata`
  ([source](https://www.reddit.com/r/backblaze/comments/1kuh3f1/_/mu2izto/)).
  Glaze's index should compact deleted and superseded rows, so no user has to
  "repush to fix it".
- **Dedupe table in RAM.** The main process keeps every SHA-1 it has ever sent in a
  RAM hash table, about 1.5 GB on big backups
  ([source](https://www.reddit.com/r/backblaze/comments/sy7jft/_/hy2nnqi/)).
  Keep dedupe lookups in the indexed store.
- **One large file at a time.** Files over 100 MB are split into 10 MB chunks sent
  in parallel. The next large file waits until the last chunk of the current one
  finishes, so bandwidth "sawtooths" at the end of every file. The author's
  unshipped fix was to prepare the next file early and overlap two or three large
  files. He expected that to roughly double throughput
  ([source](https://www.reddit.com/r/backblaze/comments/rclm1l/_/hny7cpq/),
  [source](https://www.reddit.com/r/backblaze/comments/opeahi/_/h695gy8/)).
  The bounded sealing channel should keep chunks of more than one file in flight.
- **Workers are processes.** Each worker is a renamed copy of the executable
  (`bztrans_thread07`), about 30 MB each. They hand data over through shared memory
  and coordinate through polled files
  ([source](https://www.reddit.com/r/backblaze/comments/nqhccc/_/h0efl25/)).
  Glaze uses threads in one process.

- **No idea of a rename.** Renaming a folder of 100,000 files looks like 100,000
  new files. Each is read in full, then deduped at the last moment by SHA-1, so no
  bandwidth is spent but every byte is read
  ([source](https://www.reddit.com/r/backblaze/comments/o9imsw/_/h3oo9oo/)).
  The watcher sees renames as events. Glaze can carry the index row across instead
  of re-hashing, as long as the stat matches.
- **One reading thread.** File contents are read in one main thread, and only
  `bzfilelist` is deliberately throttled. If a full listing hasn't finished in a few
  days, it removes its own throttle
  ([source](https://www.reddit.com/r/backblaze/comments/w5reim/_/ihbd1le/)).

**What to keep:**

- **Files that change during upload.** Hash every 10 MB chunk before uploading,
  then re-hash each chunk just before sending it. If any chunk changed, drop the
  partial upload and treat the file as volatile next time: snapshot it, then send
  the snapshot. Otherwise a restore can return a file mixed from several moments
  (Outlook `.pst` is the classic case)
  ([source](https://www.reddit.com/r/backblaze/comments/ofl3el/_/h8jdp7s/)).
- **Smallest files first.** Each small file costs an HTTPS round trip and a disk
  seek on the server. Sending them first gets the most files protected soonest,
  and throughput climbs as the files get larger.
- **Many parallel connections.** The server's vault acknowledges only after all
  20 shards are written, so one connection tops out around 10 Mbit/s. Uploads
  scale by parallelism, not by connection speed
  ([source](https://www.reddit.com/r/backblaze/comments/sbl40u/_/hu1hfoc/)).
  On slow links, keep each connection at roughly 500 kbit/s or more so uploads
  don't time out ([source](https://www.reddit.com/r/backblaze/comments/18fjjhj/_/kcxga92/)).
- **Scan gently.** `bzfilelist` sleeps every few thousand files, because reading
  file contents, not listing them, takes ~99% of the I/O
  ([source](https://www.reddit.com/r/backblaze/comments/w5reim/_/ihcnn8y/)).
  The watcher already removes most rescans. Reconcile passes should still yield.
- **Pause cleanly.** State should be durable within a second of Pause, and a killed
  process must recover. In the stock client, recovering after a kill costs more
  RAM and time than pausing does
  ([source](https://www.reddit.com/r/backblaze/comments/16iokyb/_/k0mzwy4/)).

- **Portable by default.** The author kept settings in files rather than the
  Windows registry, and avoided resource forks and other platform-only features, so
  one code path runs everywhere. That is also why hard links get no special handling
  ([source](https://www.reddit.com/r/backblaze/comments/nqhccc/_/h0ftc6f/)).
- **A background service that runs without a signed-in user.** `bzserv` runs as
  SYSTEM or root and reads config files the GUI writes. The author says backups run
  best with nobody signed in, because no app is holding files open
  ([source](https://www.reddit.com/r/backblaze/comments/p8srvj/_/h9t582g/),
  [source](https://www.reddit.com/r/backblaze/comments/njkxdh/_/gz8dqnt/)).
  That matches the daemon plus app split.
- **Exclusions in two tiers.** The *mandatory* rules cover what the OS can rebuild.
  The *editable* rules are defaults the user owns. Deleting either file restores it
  from the client's built-in copy
  ([source](https://www.reddit.com/r/backblaze/comments/1lyh3tf/_/n2uupfl/),
  [source](https://www.reddit.com/r/backblaze/comments/qqafqs/_/hz6g1rs/)).
  Glaze uses the same list and tiers ([exclude-rules.md](exclude-rules.md)). Keep the split visible, so a user can tell
  "Glaze refuses" apart from "Glaze suggests".

**Ideas the author had that Glaze can build:**

- **Silent-corruption check.** Re-hash files the backup already holds and compare
  with the stored SHA-1. A mismatch with an unchanged mtime means bit rot, or an
  edit that kept the timestamp. Either way it is actionable: back up the new
  content, or restore the old
  ([source](https://www.reddit.com/r/backblaze/comments/1imvg0p/_/mc84m8y/)).
  `bzclient verify --check-sha1` already does the comparison. Scheduling it and
  telling the two cases apart is the missing part.
- **Locked files without VSS.** Backblaze never used Volume Shadow Copy because
  of its complexity, its performance cost, and the risk that Microsoft drops it.
  The author preferred other ways to read locked files
  ([source](https://www.reddit.com/r/backblaze/comments/ppjrpu/_/hd5y1ha/)).
  APFS snapshots are the macOS equivalent, and the same question is open there.

**Policies of the stock client that Glaze doesn't have to copy:**

- **Symlinks and reparse points are never followed or stored.** The rule started
  as a business decision against network mounts. It now also guards against
  junction loops and library-hijack exploits. The author admits that not even
  recording the link itself was never thought through
  ([source](https://www.reddit.com/r/backblaze/comments/oaihpo/_/h3ss7cz/),
  [source](https://www.reddit.com/r/backblaze/comments/1br6pvo/_/n39gjxg/)).
  Glaze can record a link as a link without following it. Today the scan skips
  links (`walkdir` with `follow_links(false)`), the same as the official client.
  Recording them is an open decision.
- **Change detection before sending.** Glaze re-checks each file's stat before every
  read. The official client goes further and compares each chunk's SHA-1 with the
  hash taken at planning. Glaze now saves each accepted part's SHA-1 and checks the skipped
  prefix of a resumed file against it (see Resumable large-file uploads). It does not yet
  compare each part with a hash taken at planning.
- **No Linux client.** That was a pricing decision (Linux users store more than
  the ~1.3–1.5 TB break-even). The Linux build itself works and runs in the
  datacenter ([source](https://www.reddit.com/r/backblaze/comments/jsrqoz/_/gc1peyh/)).
  That pricing reason doesn't apply to a Glaze server. It still applies when the
  destination is a Backblaze account.
