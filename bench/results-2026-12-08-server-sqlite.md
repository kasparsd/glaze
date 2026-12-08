# Server metadata on SQLite with pack files: load-test results, 2026-12-08

What changed: the live server's metadata moved from a whole-file `live.json` rewrite on every
batch to SQLite (WAL, `synchronous=FULL`), and chunk bytes moved from one file per chunk to one
pack file per batch (one fsync per batch). An acknowledged batch survives power loss in every row
below except the one marked "relaxed".

Method: `apps/emulator/scripts/load-test.ts` spawns a real server, signs in, registers a host and
POSTs synthetic `bz_many_files_2` batches of 100 chunk records to `/api/upload_batch_of_files`:
the same decode, validate, conflict-check and store path as real clients. Throughput excludes batch
generation; RSS and CPU are the server process's (`ps`). One Mac, APFS, Node 26, 300,000 records
per run, machine otherwise quiet for these runs. The "first window" is the first 10,000 records
and includes server and JIT warm-up (it is low in every run).

## Before and after, 300,000 records

Same payloads (4-8 KB per chunk, 1.87 GB):

| Store | First window | Steady / last window | Average | Server time | RSS start to end | Metadata |
|---|---|---|---|---|---|---|
| **old: JSON rewrite per batch, no fsync** | 1,691 rec/s | **384 rec/s** | 677 rec/s | 443 s | 104 to **465 MiB** | `live.json` 106 MiB, rewritten every batch |
| **new: SQLite + packs, durable** | 1,915 rec/s | **3,855 rec/s** | 3,677 rec/s | 82 s | 105 to 138 MiB | `live.db` 72 MiB |
| new, relaxed (`BZ_VAULT_FSYNC=none BZ_SQLITE_SYNC=normal`) | 2,174 rec/s | 4,654 rec/s | 4,587 rec/s | 65 s | 105 to 99 MiB | 72 MiB |

Full-size payloads (4-62 KB, mean 34 KB, 10.16 GB of chunks), new store, durable:

| First window | Steady / last window | Average | Server time | RSS start to end | Server CPU |
|---|---|---|---|---|---|
| 441 rec/s | 1,252 rec/s (about 40 MiB/s) | 1,132 rec/s | 265 s | 106 to 103 MiB | 255 s |

The old store was not run at full size (it was already too slow at 4-8 KB).

## The trend

- **Old store: throughput falls steadily as the store grows.** Per 10,000-record window it ran
  at about 1,830 rec/s up to 40k records, 975 at 70-100k, 700 at 160k, 507 at 220k and 384 at 300k, while
  RSS grew to 4.5x. Server CPU per record rose from about 0.6 ms to about 2.6 ms. That is the
  quadratic whole-database rewrite: 3,000 batches each re-serialising a file that grew to
  106 MiB.
- **New store: flat.** From 40k records to 300k the durable run stays at 3,850 to 3,960 rec/s and
  the full-size run at 1,190 to 1,270 rec/s, with RSS within 93 to 183 MiB and no trend. First-to-last
  slowdown is none (the first window is the warm-up). Per-batch cost no longer depends on how many
  records exist. At full size the server is CPU-bound (255 s CPU in 265 s: decode, two SHA-1
  passes, JAMCRC over every byte), not I/O-bound.
- The new durable store is about 2x the old store's *starting* speed and about 10x its speed at
  300k, even though the old store never fsynced anything.

## I/O breakdown and what fixed it

An earlier version of the new store wrote one file per chunk with a per-file fsync, and ran at
about 130-160 rec/s. Per 100-record batch of 6 KB chunks on this Mac (isolated micro-measurement):

| Phase | ms per batch |
|---|---|
| 100 temp-file writes plus renames, no fsync | 16 |
| one directory fsync | 6.9 |
| one SQLite commit, `synchronous=FULL` (WAL fsync) | 0.4 |
| the same, with an fsync on each of the 100 files | 607 |
| the 100 file fsyncs done afterwards, as a group | 473 |

The cost was the per-file fsync: about 5-6 ms each, serialised by APFS (4 or 16 parallel workers
only got to 4.7 ms per file), so durable ingest was capped near 150-200 chunks/s however many
batches were in flight. Fsyncing the files in a group after writing them does not help (473 ms).
The directory fsync and the WAL commit were not the problem.

The fix is one pack file per batch: write once, fsync once, rename, fsync the directory, commit
one transaction. Per batch that is about 7 ms (pack fsync) + 7 ms (directory) + under 1 ms (commit),
independent of the number of chunks, which is why the durable run is within 20% of the relaxed one
(3,677 against 4,587 rec/s on small chunks) and at full size is limited by CPU. The earlier "no
fsync" 50k run in this note's first draft was invalid: the harness stripped `BZ_VAULT_FSYNC`
from the server's environment, so it ran the durable per-chunk mode. It now forwards
`BZ_VAULT_FSYNC` and `BZ_SQLITE_SYNC`.

## Reproduce

    npm run -w @glaze/emulator load-test                                         # 300k records, ~10 GB, durable
    LOAD_MIN_KB=4 LOAD_MAX_KB=8 npm run -w @glaze/emulator load-test             # the small-chunk rows
    LOAD_MIN_KB=4 LOAD_MAX_KB=8 LOAD_SERVER=<checkout of the old commit>/apps/emulator \
      LOAD_LABEL=old-json npm run -w @glaze/emulator load-test                   # the old store

Options are listed at the top of `apps/emulator/scripts/load-test.ts` (`LOAD_MAX_SECS` caps a
run). Numbers are from one machine and one run each; expect them to shift on other disks (Linux
SSDs fsync in well under 1 ms, so the durable-versus-relaxed gap there is smaller).
