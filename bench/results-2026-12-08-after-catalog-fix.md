bench: 100000 files (subset 5000), scratch /var/folders/04/jrtgb0qj6y31v4qyqdxxdkc80000gn/T/glaze-bench/run-aEduXm
tree: 100000 files, 8317 dirs, depth <= 9, 1380 MB, built in 10s
a    initial scan, 100000 files                   wall 1.37s  cpu 1.34s  rss 49 MB  100000 queued; 72993 files/s
b    rescan, nothing changed (median of 3)        wall 0.95s  cpu 0.93s  rss 12 MB  9 ms CPU per 1k files; cpu range 0.93-0.98s; 100000 awaiting upload
c    rescan, 100 touched + 100 modified (not yet uploaded) wall 0.91s  cpu 0.89s  rss 12 MB  queued 200, touched-same-content 0; files were still pending, so no rehash
d    first backup, 5000 files / 143 MB            wall 12.55s  cpu 6.73s  rss 80 MB  user 5.86s sys 0.87s; 398 files/s, 11.4 MB/s, 48.1 CPU-s per GB; wire 145 MB; emulator CPU 11.7s
e    incremental backup, 10 files modified        wall 0.35s  cpu 0.27s  rss 27 MB  catalog line: 5000 files re-published
c'   rescan of 5000 uploaded files, 100 touched + 100 modified wall 0.05s  cpu 0.06s  rss 13 MB  queued 100, touched-same-content 100 (rehash path)
f    idle watch: ps %cpu mean 0.01 max 0.30; cumulative CPU 0.01s = 0.016% of one core; RSS mean 10.9 MB max 13.3 MB
g    watch latency: 2579 ms total
h1   first backup of the whole tree, 100000 files / 1380 MB wall 287.21s  cpu 90.54s  rss 144 MB  user 67.5s sys 23.1s; 348 files/s, 4.8 MB/s, 67.2 CPU-s per GB; emulator CPU 253.5s
h2   backup, nothing changed, 100000 files all uploaded wall 2.04s  cpu 1.18s  rss 12 MB  11.8 ms CPU per 1k files (dirty gate on uploaded rows)
h3   incremental backup, 10 files modified, 100000 files indexed wall 4.25s  cpu 3.63s  rss 95 MB  catalog line: 100000 files re-published

# Glaze client benchmark 2026-12-08

Machine: MacBookPro18,3, Apple M1 Pro, 10 physical / 10 logical cores, 16 GB RAM, macOS 27.2.1, node v26.14.0.

Tree: 100000 files in 8317 directories (max depth 9 under the top directory), 1380 MB, 5 big files. Size histogram: <4K: 78151, 4K-32K: 17875, 32K-256K: 3426, 256K-1M: 543, big: 5.
Subset uploaded: 5000 files, 143 MB. Index (SQLite, 100000 rows): 50.3 MB. Emulator data after the run: 1618 MB.

| Step | What | Wall (s) | CPU user+sys (s) | Peak RSS (MB) | Notes |
|---|---|---:|---:|---:|---|
| a | initial scan, 100000 files | 1.37 | 1.34 | 49 | 100000 queued; 72993 files/s |
| b | rescan, nothing changed (median of 3) | 0.95 | 0.93 | 12 | 9 ms CPU per 1k files; cpu range 0.93-0.98s; 100000 awaiting upload |
| c | rescan, 100 touched + 100 modified (not yet uploaded) | 0.91 | 0.89 | 12 | queued 200, touched-same-content 0; files were still pending, so no rehash |
| d | first backup, 5000 files / 143 MB | 12.55 | 6.73 | 80 | user 5.86s sys 0.87s; 398 files/s, 11.4 MB/s, 48.1 CPU-s per GB; wire 145 MB; emulator CPU 11.7s |
| e | incremental backup, 10 files modified | 0.35 | 0.27 | 27 | catalog line: 5000 files re-published |
| c' | rescan of 5000 uploaded files, 100 touched + 100 modified | 0.05 | 0.06 | 13 | queued 100, touched-same-content 100 (rehash path) |
| f | idle watch, 60s, no changes | 60.68 | 0.01 | 13 | ps %cpu mean 0.01 max 0.30; cumulative CPU 0.01s = 0.016% of one core; RSS mean 10.9 MB max 13.3 MB |
| g | watch: one-file change to upload accepted | 2.58 | - | - | event+debounce(2s default) to queued 2.40s; queued to accepted 0.18s; status poll 16 ms |
| h1 | first backup of the whole tree, 100000 files / 1380 MB | 287.21 | 90.54 | 144 | user 67.5s sys 23.1s; 348 files/s, 4.8 MB/s, 67.2 CPU-s per GB; emulator CPU 253.5s |
| h2 | backup, nothing changed, 100000 files all uploaded | 2.04 | 1.18 | 12 | 11.8 ms CPU per 1k files (dirty gate on uploaded rows) |
| h3 | incremental backup, 10 files modified, 100000 files indexed | 4.25 | 3.63 | 95 | catalog line: 100000 files re-published |

Wall, CPU and RSS for steps a-e come from `/usr/bin/time -l` on a fresh `bzclient` process. Step f samples the long-running `watch` process with `ps`; its row shows the window length, CPU consumed in the window and max RSS. The emulator runs on the same machine, so steps d, e and g include its CPU contention.

Step h3 minus h2: 2.21 s wall and 2.45 s CPU for 10 changed files plus the catalog re-publication.

