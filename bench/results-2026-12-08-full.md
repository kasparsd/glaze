# Glaze client benchmark 2026-12-08

Machine: MacBookPro18,3, Apple M1 Pro, 10 physical / 10 logical cores, 16 GB RAM, macOS 27.2.1, node v26.14.0.

Tree: 100000 files in 8317 directories (max depth 9 under the top directory), 1380 MB, 5 big files. Size histogram: <4K: 78151, 4K-32K: 17875, 32K-256K: 3426, 256K-1M: 543, big: 5.
Subset uploaded: 5000 files, 143 MB. Index (SQLite, 100000 rows): 31.5 MB. Emulator data after the run: 1618 MB.

| Step | What | Wall (s) | CPU user+sys (s) | Peak RSS (MB) | Notes |
|---|---|---:|---:|---:|---|
| a | initial scan, 100000 files | 1.15 | 1.12 | 47 | 100000 queued; 86957 files/s |
| b | rescan, nothing changed (median of 3) | 0.92 | 0.91 | 12 | 9 ms CPU per 1k files; cpu range 0.90-0.94s; 100000 awaiting upload |
| c | rescan, 100 touched + 100 modified (not yet uploaded) | 0.98 | 0.97 | 12 | queued 200, touched-same-content 0; files were still pending, so no rehash |
| d | first backup, 5000 files / 143 MB | 12.77 | 6.70 | 84 | user 5.95s sys 0.75s; 392 files/s, 11.2 MB/s, 47.9 CPU-s per GB; wire 145 MB; emulator CPU 11.6s |
| e | incremental backup, 10 files modified | 0.48 | 0.41 | 32 | catalog line: 5000 files re-published |
| c' | rescan of 5000 uploaded files, 100 touched + 100 modified | 0.05 | 0.07 | 13 | queued 100, touched-same-content 100 (rehash path) |
| f | idle watch, 60s, no changes | 60.47 | 0.00 | 13 | ps %cpu mean 0.00 max 0.00; cumulative CPU 0.00s = 0.000% of one core; RSS mean 7.8 MB max 13.0 MB |
| g | watch: one-file change to upload accepted | 2.63 | - | - | event+debounce(2s default) to queued 2.18s; queued to accepted 0.45s; status poll 15 ms |
| h1 | first backup of the whole tree, 100000 files / 1380 MB | 304.95 | 88.21 | 249 | user 69.6s sys 18.6s; 328 files/s, 4.5 MB/s, 65.4 CPU-s per GB; emulator CPU 265.3s |
| h2 | backup, nothing changed, 100000 files all uploaded | 1.14 | 1.07 | 12 | 10.7 ms CPU per 1k files (dirty gate on uploaded rows) |
| h3 | incremental backup, 10 files modified, 100000 files indexed | 6.61 | 5.99 | 225 | catalog line: 100000 files re-published |

Wall, CPU and RSS for steps a-e come from `/usr/bin/time -l` on a fresh `bzclient` process. Step f samples the long-running `watch` process with `ps`; its row shows the window length, CPU consumed in the window and max RSS. The emulator runs on the same machine, so steps d, e and g include its CPU contention.

Step h3 minus h2: 5.47 s wall and 4.92 s CPU for 10 changed files plus the catalog re-publication.
