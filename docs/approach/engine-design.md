# Backup engine design

The protocol is fixed; the cost in the stock client is its control loop, not the
wire. The engine (reference in `packages/protocol-ts/src/engine.ts`, production in
Rust `packages/bzengine`) is rebuilt around event-driven, low-CPU sync.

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

Each file gets its own AES-128-CBC key. The engine seals that key to the host RSA
public key and stores it in the index (the client owns restore — spec §4). Upload
payloads are framed `flag + IV + ciphertext + 0x71`.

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
stored SHA-1 before writing.
