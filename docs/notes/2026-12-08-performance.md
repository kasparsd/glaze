# Glaze client performance, measured 2026-12-08

What this note is: numbers for the Glaze client (`bzclient`, release build) against the local
emulator, from `bench/run.ts`. Everything in the measured sections is Glaze only. The Backblaze
app is not installed here and was **not** measured; the comparison section only quotes what the
repo docs say about the stock client's design.

Reproduce: `cargo build --release -p bzclient && node bench/run.ts` (add `BENCH_FULL=1` for the
whole-tree upload step). Raw output: `bench/results-2026-12-08.md` (default run) and
`bench/results-2026-12-08-full.md` (default plus step h). Both runs agree within a few percent on
every step they share.

## Machine and tree

- MacBookPro18,3, Apple M1 Pro, 10 cores (10 physical / 10 logical), 16 GB RAM, macOS 27.2.1,
  internal SSD, node v26.14.0. Release build of `bzclient` at the time of this branch.
- Tree: 100,000 files in 8,317 directories, up to 9 levels deep, 1,380 MB, built from a fixed seed.
  Sizes are skewed small: 78,151 files under 4 KB, 17,875 at 4-32 KB, 3,426 at 32-256 KB,
  543 at 256 KB-1 MB, plus 5 big files (4 x 20 MB, 1 x 15 MB).
- The uploaded subset is one top-level directory: 5,000 files, 143 MB (it holds the four 20 MB
  files, so over half its bytes are in four files).
- Every file was written moments before the run, so the page cache is warm. A cold rescan after a
  reboot will be slower; that was not measured.
- Emulator and client share the machine, so upload timings include the emulator's CPU use.

## Results (default run, `bench/results-2026-12-08.md`)

| Step | What | Wall (s) | CPU user+sys (s) | Peak RSS (MB) | Notes |
|---|---|---:|---:|---:|---|
| a | initial scan, 100,000 files (index build, no upload) | 1.30 | 1.06 | 47 | about 77k files/s |
| b | rescan, nothing changed (median of 3) | 0.85 | 0.84 | 12 | 8 ms CPU per 1k files; no file content read |
| c | rescan, 100 touched + 100 modified, files not yet uploaded | 0.89 | 0.87 | 12 | all 200 queued; see the note on touch detection below |
| d | first backup of the 5,000-file subset (143 MB) | 12.98 | 6.83 | 72 | 385 files/s, 11.0 MB/s, 48.8 CPU-s per GB (user 6.04 s, sys 0.79 s); emulator used 12.1 s CPU |
| e | incremental backup, 10 files modified | 0.69 | 0.51 | 34 | the whole 5,000-file catalog was re-published |
| c' | rescan of the 5,000 uploaded files, 100 touched + 100 modified | 0.05 | 0.05 | 13 | 100 touched files rehashed, found identical, not re-uploaded; 100 queued |
| f | idle `watch` on the subset, 60 s, no changes | 60.59 | < 0.01 | 13 | `ps %cpu` mean 0.00, max 0.00; RSS mean 10 MB, max 13 MB |
| g | `watch`: one-file change until the upload is accepted | 2.49 | - | - | 2.04 s to "queued" (the 2 s debounce), then 0.45 s to "accepted" |

Extra step, whole-tree upload (`bench/results-2026-12-08-full.md`, `BENCH_FULL=1`):

| Step | What | Wall (s) | CPU user+sys (s) | Peak RSS (MB) | Notes |
|---|---|---:|---:|---:|---|
| h1 | first backup of all 100,000 files / 1,380 MB | 304.95 | 88.21 | 249 | 328 files/s, 4.5 MB/s, 65 CPU-s per GB; emulator used 265 s CPU |
| h2 | backup, nothing changed, 100,000 uploaded files | 1.14 | 1.07 | 12 | 10.7 ms CPU per 1k files |
| h3 | incremental backup, 10 files modified, 100,000 files indexed | 6.61 | 5.99 | 225 | catalog of 100,000 files re-published; h3 minus h2 is 4.9 s CPU |

How the numbers were taken: steps a-e, c', h use `/usr/bin/time -l` on a fresh process (wall, user
plus sys, maximum resident set size). Step f samples the long-running `watch` process once a second
with `ps` and also reads its cumulative CPU time at the start and end of the window. macOS `ps %cpu`
is a decaying average, so the cumulative figure is the honest one; `ps` reports CPU time in 10 ms
steps, so "< 0.01 s in 60 s" is the resolution limit, not a measured zero (that bounds idle CPU
below roughly 0.02% of one core). Step g timestamps lines the `watch` process prints, then confirms
with `bzclient status` (15 ms per call).

## What the numbers mean for a family Mac

- **Looking for changes is cheap.** Checking 100,000 unchanged files costs about 0.85 s of CPU and
  12 MB of memory, about 8-11 ms of CPU per 1,000 files, whether the rows are pending (b) or
  uploaded (h2). It reads no file content: each file costs one `stat()` and one indexed SQLite
  lookup. A 100k-file home folder is therefore a sub-second, single-core, 12 MB job. Extrapolating
  linearly (not measured), 500k files would be about 5 s.
- **Building the index the first time** is about 1.1 s CPU per 100k files, 47 MB RSS, and a
  31.5 MB SQLite file (about 315 bytes per file).
- **Touched but unchanged files do not re-upload.** In c', 100 files with a new mtime were
  rehashed, found identical, and only their stat was refreshed. The 100 modified ones were queued.
  Touch detection applies only to files already uploaded (`examine` in
  `packages/bzengine/src/scan.rs:180-212` only carries a previous SHA-1 for `Uploaded` rows), so in
  step c, where nothing had been uploaded, touched and modified files were both simply queued.
  That is correct behaviour, not a missed optimisation.
- **Idle watching is effectively free.** 60 s of watching a 5,000-file tree used under 10 ms of CPU
  and 8-13 MB of memory. The caveat: the watch covered the 5,000-file subset, not the 100k tree.
  FSEvents cost on a very large watched tree and during bursts (a `git checkout`, an app update)
  was not measured.
- **Change to uploaded is about 2.5 s end to end for one file**, of which 2.0 s is the debounce
  (`--debounce-ms`, default 2000). The upload itself, including the catalog, took 0.45 s with 5,000
  files indexed. That number grows with the index; see the first anomaly.
- **Upload throughput here is a lower bound.** 11 MB/s and 385 files/s is what this client got from
  this emulator on one machine. In d the emulator burned 12.1 s of CPU against 6.8 s for the client
  and wall time was 13 s, so the emulator is probably the bottleneck. A real network or server
  will differ. Do not read these as a statement about the client's ceiling or about any real
  service.

## Comparison with the stock Backblaze client: documented design, not measured

Nothing below was measured. It is what the repo says, and the repo's claims about the stock client
are thin.

- `docs/approach/engine-design.md` (lines 4-14) says the cost of the stock client is its control
  loop rather than the wire, and that Glaze's dirty gate "replaces the stock client's periodic full
  re-hash and its single flat `bzfileids.dat` that grows until it fails". That is the repo's
  statement of the stock design: periodic full re-hash, flat id file. No measurement or capture is
  cited for the re-hash period or for the file "failing".
- `docs/protocol/spec.md` (line 19) and `docs/protocol/capture-log.md` (around lines 334-336)
  confirm that the stock client keeps `fileId` to path mappings in `bzdata/bzbackup/bzfileids.dat`
  and a completed-upload record in `bz_done_YYYYMMDD_0.dat`. They say what the files are, not how
  they perform.
- `docs/approach/macos-app.md` (line 4) states the goal of "far less CPU". That is a goal.
- `packages/BackblazeKit/README.md` and `docs/protocol/*` contain no CPU, memory or timing figures
  for the stock client. "Periodic full walks" and "scheduled rehash" appear only as the one
  phrase in `engine-design.md` above.

So the supportable claim today is design-level and narrow: Glaze's rescan reads no file content
(measured above: 0.85 s CPU for 100k files), and its idle path is a kernel change feed with no
polling (measured above: under 10 ms CPU per minute). Whether that is faster or lighter than the
stock client needs the stock client run on the same tree with the same instrumentation. Until that
happens, "faster and lighter" is a hypothesis, not a result.

## Anomalies

### 1. Every upload pass re-publishes the entire catalog (linear in indexed files)

Measured: modifying 10 files and backing up costs 0.41-0.51 s CPU with 5,000 files indexed (e,
0.48-0.69 s wall) and **5.99 s CPU / 6.61 s wall with 100,000 files** (h3). Subtracting the
unchanged-state pass (h2) leaves 4.9 s CPU, about 49 us per indexed file. Peak RSS rose from 12 MB
(nothing to do) to 225 MB for those 10 files. The output line `catalog: 100000 file(s) recoverable`
confirms the whole catalog was rebuilt and re-sent.

Suspicion:
- `packages/bzengine/src/backup.rs:190` publishes whenever `ix.catalog_pending()` is true, which is
  true after any completed upload.
- `publish_catalog` (`backup.rs:51-81`) calls `catalog::build` (`backup.rs:64`) and then seals and
  `put_blob`s every segment (`backup.rs:67-74`), so the unit of work is the whole index, not the
  change.
- `catalog::build` (`packages/bzengine/src/catalog.rs:122-170`) loads every completed file row and
  runs one `catalog_version` query per file (`catalog.rs:125-126`, an N+1 pattern), hex- and
  base64-encodes every chunk, and holds all segments in memory. That explains the RSS.

Consequence: in `watch` mode (`watch()` in `apps/bzclient/src/main.rs` runs `pass()` after each
debounced batch with queued changes) every debounced save of one file costs about 5 s of CPU on a
100k-file index. A user editing documents all day in a large backup keeps one core busy in bursts,
which undercuts the "idle is ~0" story whenever anything changes. I did not measure the catalog's
byte size or upload time. Not fixed; options are delta or per-directory segments, republishing only
dirty segments, or publishing on a timer instead of per pass.

### 2. Client CPU per byte uploaded looks high, and I could not attribute it

d: 6.7-6.8 CPU-s for 143 MB (about 48 CPU-s per GB, 6.0 s user, 0.8 s sys). h1: 88 CPU-s for 1.38 GB
(65 CPU-s per GB). With about 28 KB average file size this is roughly 1.3 ms CPU per file in d and
0.9 ms per file in h1, so it may be per-file cost, not per-byte cost. It was not profiled, so this is
a lead, not a finding. Places to look: the producer thread reads and SHA-1s every chunk
sequentially before the parallel seal (`packages/bzengine/src/upload.rs:327`, hashers at
`upload.rs:329`), per-file key sealing (`upload.rs:266`), and one SQLite commit path per batch. A
`sample` or `xctrace` run of step d would settle it. Note the doc comment at the top of
`apps/bzclient/src/main.rs` says memory stays bounded to a few batches; the 249 MB peak at 100k
files (h1) shows per-file planning state (`UploadJob::plan_format`, `upload.rs:232`) grows with the
number of pending files, even though batch payload memory is bounded.

### 3. Emulator cost grows faster than the client's (a measurement caveat, not a client bug)

Emulator CPU per GB uploaded was about 85 s at 143 MB (d) and 190 s at 1.38 GB (h1: 265 s). Upload
throughput fell from 11.0 MB/s to 4.5 MB/s. The client's own CPU per GB rose less (48 to 65). The
slowdown is most likely emulator-side (storage layout or per-file bookkeeping in `apps/emulator`).
I did not look at its source. For anyone quoting these numbers: they measure the client plus this
emulator, and the large-upload figures are emulator-limited.

### Not anomalies, but worth knowing

- First scan RSS is 47 MB at 100k files because `scan` collects every new file as a candidate
  before the single index transaction (`scan.rs:87-140`, `settle` at `scan.rs:224`). Fine at this
  size; scales linearly with the number of new files.
- The `watch` command's debounce default (2 s) dominates single-file latency. It is a flag, so this
  is a tuning choice, not a defect.
- `bzclient daemon` was not in the binary this benchmark used (other work in this branch is adding
  one), so idle cost was measured on `bzclient watch`.

## Limits of this benchmark

One machine, one run of the whole matrix at default size (plus the repeat inside the full run,
which agrees), warm cache, synthetic data with random contents (so it says nothing about
compression behaviour), a local emulator rather than a network, an SSD, and no concurrent user
activity. Step b is the median of three; other steps are single runs. Do not generalise the
absolute numbers to other hardware.

## After the catalog fix

Anomaly 1 is fixed in two parts that matter in different places: publication is throttled in
`watch`/`daemon`, and building a segment is cheap. Same machine, tree and commands as above, release
build, `BENCH_FULL=1` at the default size. Raw output: `bench/results-2026-12-08-after-catalog-fix.md`.
`backup`, `push` and `recovery setup` still publish at once, so steps e and h3 (which use `backup`)
still pay for one publication; that is the cost being measured.

| Step | What | Before: wall / CPU / RSS | After: wall / CPU / RSS |
|---|---|---|---|
| e | 10 files modified, 5,000 indexed | 0.69 s / 0.51 s / 34 MB | 0.35 s / 0.27 s / 27 MB |
| h3 | 10 files modified, 100,000 indexed | 6.61 s / 5.99 s / 225 MB | 4.25 s / 3.63 s / 95 MB |

Other steps are unchanged within noise (a 1.37 s, b 0.95 s, h2 2.04 s wall / 1.18 s CPU). A first
run with only the per-drive gate and the set-based query gave h3 = 6.48 s / 5.85 s / 95 MB, so
those two changes saved memory (225 to 95 MB) and almost no CPU.

What the CPU was. A synthetic 100,000-file, one-chunk-each segment built and sealed in 3.1 s in a
release build, of which the SQLite query was 0.22 s. The rest was serde writing about 100 small
fragments per entry straight into the deflate encoder. Serializing each entry into a buffer and
writing it once takes the same seal to 0.62 s (default compression level kept; size 1.6 MB).

What did not get faster, and why:

- **Per-drive gating does nothing on a one-volume Mac.** The benchmark tree, like a typical home
  folder, is on one drive, so every change dirties the only segment. The gate helps multi-volume
  setups (an external photo disk that did not change is not re-sent). The segment format is one
  blob per drive, so a smaller unit would be a format change; not done.
- **h3 still costs about 2.4 s of CPU above the nothing-changed pass** (h2). Build and seal is
  about 0.6 s of that; the rest was not broken down (the 1.6 MB upload to the emulator, the
  catalog and index statements, process start). It is paid once per one-off command.

Where the user-visible win is: in the daemon, a debounced save no longer publishes. Publication
happens at most once per `BZCLIENT_CATALOG_INTERVAL_MIN` (default 15) minutes and on clean
shutdown, so an all-day editing session costs one 3.6 s publication per 15 minutes instead of one
per save (about 6 s per save before). That was verified functionally in `npm run e2e` (the daemon
leaves the catalog pending after an upload, reports `catalog_pending` without a health condition,
and a SIGTERM publishes it). It was not timed over a long session. At 300k-1M files the publication
cost scales roughly linearly (extrapolated from 100k, not measured): about 11 s of CPU per publication at 300k.

Not measured: peak RSS of a publication at 300k+ files, and the daemon's behaviour over a full
interval on the 100k tree.
