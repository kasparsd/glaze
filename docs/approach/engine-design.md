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
`scan`/`reconcile` seeds the index; after that the watcher drives work.

## Keys and encryption

For a Glaze destination, the engine seals each file key to the host RSA public
key and stores it in the index. Its chunk payload uses `flag + IV + ciphertext`.
Production Backblaze uploads use the recovered RSA envelope and zlib-compressed
input. Backblaze's native inner records, catalog publication, and restore of a
Glaze upload remain unverified. [Payload specification](../protocol/spec.md#4-payload-formats-and-pod-acceptance)

## Uploading

- fileIds are reserved persistently from a monotonic counter.
- Chunks are planned, sealed and batched into `bz_many_files_2`; sealing is
  pipelined (a producer thread feeds a bounded channel) so hashing/encryption
  overlap network I/O.
- A batch commits **all-or-nothing**: a partial batch never advances a file's
  stored version, so a crash cannot leave a file marked uploaded with missing
  chunks.
- Pods are tried primary → fallback; after `max_failures` consecutive refusals the
  pass stops rather than hammering.

## Backups and drives

A **backup** (CLI: `--prefix`) is an isolated unit: its own hguid, key, index and destination,
the equivalent of a Backblaze computer. A **drive** is a volume inside one backup. Default: one
backup per machine with all its drives; a second backup only for a different trust boundary,
destination or lifecycle. Evidence, mapping and the proposed index and catalog changes are in
[backups-and-drives.md](backups-and-drives.md).

## Restore

Restore re-downloads, unseals the per-file key, decrypts and verifies against the
stored SHA-1 before writing. Decryption happens on the user's machine. That is the
privacy gain over Backblaze's web, ZIP and USB restores, which by design need the
private key on Backblaze's servers ([author](https://www.reddit.com/r/backblaze/comments/t86kun/_/hzp27m7/)).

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
  hash taken at planning. Adopting that is part of resumable uploads
  ([#2](https://github.com/kasparsd/glaze/issues/2)), which needs saved chunk hashes
  anyway.
- **No Linux client.** That was a pricing decision (Linux users store more than
  the ~1.3–1.5 TB break-even). The Linux build itself works and runs in the
  datacenter ([source](https://www.reddit.com/r/backblaze/comments/jsrqoz/_/gc1peyh/)).
  That pricing reason doesn't apply to a Glaze server. It still applies when the
  destination is a Backblaze account.
