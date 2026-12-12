# Local-scale benchmark

Scan, index, status and watch costs of `bzclient` on a synthetic home folder of about 1,000,000
files, against the local emulator. It measures Glaze only. Nothing private is read.

```sh
cargo build --release -p bzclient
node bench/local-scale/run.ts            # builds the tree on first use, then measures
BZCLIENT_BIN=/path/to/other/bzclient BENCH_LABEL=other node bench/local-scale/run.ts
```

Needs macOS (`/usr/bin/time -l`, APFS clones), node 24 or later, `python3` (standard library only,
for `clonefile`), and a free port. Environment variables are listed at the top of `run.ts`.

## The tree

`gen-tree.ts` builds it under `BENCH_DIR` (default `~/glaze-ls-bench`), deterministically:

- 1,000,000 regular files in 50,000 directories, up to 16 levels deep, with four directories of
  20,000 to 40,000 files. 87% under 4 KB, 3% empty, a few hundred of 2 to 15 MB, two of 150 MB.
  11 GB by `stat`.
- File contents are APFS clones of about 80 template files, so the tree takes well under 1 GB of
  disk. Each clone is its own inode with its own mtime, which is all a scan reads.
- About 10,000 symlinks (to files, to directories, broken ones, and a loop to the root), unicode
  names (NFC and NFD), spaces, quotes, dotfiles, 200-character names, and the paths the official
  exclude rules prune (`Library/Caches`, `.Trash`, `.DS_Store`: about 85,000 entries).

It must not sit under `/tmp`, `/private/tmp` or `/var/tmp`: the official macOS exclude rules prune
those, and a scan there sees nothing.

## Steps

| Step | What |
|---|---|
| A | first scan, fresh index |
| B | rescan, nothing changed; rows are awaiting upload (median of 3) |
| P | `backup --dry-run`: plans the upload of every pending file, sends nothing |
| C | setup, not timed: every row is set to "uploaded" with its content's SHA-1, directly in SQLite. A shortcut, because uploading 1M files takes hours. It gives the state of a finished backup |
| D | rescan, nothing changed; rows are uploaded, so every file is a dirty-gate hit (median of 3) |
| S1, S2 | `status` and `status --all --json` on the 1M-row index |
| E | rescan after a 1% change: 5,000 touched (mtime only), 4,000 modified, 500 deleted, 500 new |
| H | another 1% change, then a real `backup` against the emulator (about 4,500 files uploaded) |
| I | `backup` with nothing to do |
| G1-G4 | `watch`: start (its initial scan), idle CPU for 30 s, one file change until its upload is accepted, a burst of 10,000 modified files until accepted |

Wall, CPU (user plus sys) and peak RSS come from `/usr/bin/time -l`; G2 samples `ps`. Index size is
the SQLite file plus its WAL. Syscalls are not counted (`dtruss` and `fs_usage` need root); the
hotspots below come from `sample`. The run is deterministic apart from the machine: the changed
files are chosen with a fixed seed.

The emulator runs on the same machine, so H and G include its CPU contention. A run started from a
background shell is niced, which stretches wall time but not CPU time: compare CPU.

## Results

Apple M1 Pro, 10 cores, 16 GB, macOS 27.2, release build, 949,000 files after exclusions. Before is
commit 46e1daf; after is the commit that adds this directory.

| Step | Before wall / CPU (s) | After wall / CPU (s) | Before / after peak RSS (MB) |
|---|---|---|---|
| A first scan | 224 / 101 | 72 / 57 | 346 / 44 |
| B rescan, rows pending | 217 / 94 | 64 / 50 | 36 / 46 |
| P `backup --dry-run`, 950k pending | 422 / 130 | 68 / 47 | 341 / 344 |
| D rescan, rows uploaded | 192 / 91 | 64 / 50 | 36 / 42 |
| S1 `status` | 1.08 / 0.47 | 0.81 / 0.43 | 12 / 12 |
| S2 `status --all --json` | 0.59 / 0.35 | 0.34 / 0.32 | 12 / 12 |
| E rescan after 1% change | 211 / 92 | 67 / 45 | 41 / 50 |
| H backup after 1% change (4.5k uploaded) | 392 / 139 | 196 / 90 | 200 / 373 |
| I backup, nothing to do | 199 / 88 | 55 / 43 | 36 / 47 |
| G1 `watch` start | 209 / 92 | 53 / 42 | 30 / 39 |
| G2 `watch` idle, 30 s | 0.01 s CPU | 0.01 s CPU | 11 / 14 |
| G3 one change to accepted upload | 9.6 s | 5.1 s | |
| G4 burst of 10,000 changes to accepted | 11.4 s | 4.4 s | |

The index is 465 MB with 950,000 pending rows and 520 MB with them uploaded, before and after.
A rescan is mostly kernel time now: about 32 s of its 50 s CPU is system time (`stat`, directory reads).
H's peak RSS varies from run to run with the sealing queue (160 to 373 MB seen); it is upload work,
not scan work.

## Where the time went, and what is left

Sampled during a first scan, main thread, before the changes:

- 51%: `stat` of each file (`std::fs::metadata`). Still the largest cost, now spread over four
  threads.
- 26%: `Excludes::is_excluded`, almost all of it building a substring searcher for every
  `contains` clause of every rule for every path.
- 6%: the per-file `INSERT` of new rows; 3%: the per-file index lookup.
- A second `stat` per file, to find its volume (`DriveCache`), and in upload planning a third
  lookup per pending file (78 s of sys time in P).
- Every new file's path was held in memory until the walk ended.

Not done:

- `getattrlistbulk` (macOS) or `fstatat` against a directory fd would replace the per-file
  path-walking `stat`, the one cost still above 50% of the walk. It needs a platform-specific
  walker with unsafe code in place of `walkdir`. Worth doing; it is its own change.
- `backup` plans an upload by loading every pending file into memory and sorting it (344 MB at
  950k files, P). It lives in the upload planner, which another change owns.
- Each pass on a Glaze (not Backblaze) destination re-reads every uploaded row to seal the
  catalog: about 1.1 s of a 3 s one-file pass at 950k files.
- `Index::counts` scans the whole `files` table (about 0.1 s per call at 950k rows, 3 calls per
  pass). A covering index on `(state, deleted_at)` would fix it, at the price of a schema change.
