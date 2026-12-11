# Windows benchmark: Glaze vs the official Backblaze client

Measures what `bzclient.exe` and the official Backblaze client (10.0.4.1081) cost to back up the
same bytes on Windows (time, CPU, memory, disk I/O, network bytes, requests) and what each costs
while idle. Results and caveats: [docs/approach/windows-benchmark.md](../../docs/approach/windows-benchmark.md).

Both clients run under Wine in Docker (Rosetta on Apple Silicon), one per container, with the
same CPU and memory limits, sequentially and interleaved. Read the caveats before quoting an
absolute number: Wine and Rosetta distort them; ratios are the useful output.

## Parts

| File | What it does |
|---|---|
| `gen-dataset.py` | Deterministic data sets (same seed, same bytes, tar sha-256 recorded): `tiny` 20,000 files of 1-4 KiB, `docs` 1,500 compressible documents, `media` 30 incompressible files, `large` 40 MB (one vault upload) + 130 MB (10 MiB parts), `incr` (a change/add/delete overlay). `-rN` is the repetition (a new seed, so nothing dedups). |
| `sampler.py` | Runs inside the container once a second (every 5 s when idle). Reads `/proc` per process (CPU ticks, RSS/PSS, `io`), the container cgroup (CPU, storage bytes, memory) and `eth0`/`lo` counters. Counters of processes that exit are kept, so a short `bztransmit.exe` is still counted. Stdlib only. |
| `flowsum.py` | Runs inside the container: counts and sizes of the mitmproxy flows in a time window (requests, request/response body and header bytes, endpoints, status codes). No URLs with queries, headers or bodies are printed. |
| `bench.py` | Driver on the Mac: `setup`, `run`, `rescan`, `incr`, `idle`, `matrix`. Stages a data set, drops the page cache, starts the sampler, triggers a pass, waits for completion and quiet, collects everything into `results/<session>/<client>-<name>/`. |
| `summarize.py` | Turns a results folder into numbers (per run, medians and ranges per data set). |
| `glaze-signin-win` | The one command the account owner runs to sign Glaze (Windows) in as a new computer. |

## Method

* **Machines.** Official client: `glaze-bzwine3` (installed, signed in). Glaze: `glaze-bzwine2`
  with its own data directory `C:\glaze-bench` (a new computer on the test account; the older
  profile in `C:\glaze-data` is never used). `docker update --cpus 2 --memory 3g` on both.
  The third machine is paused.
* **Same bytes.** Each data set is one tar made by `gen-dataset.py`; both containers get the same
  file, extracted to `C:\bench\<set>-rN\`, mtimes fixed. The tar's SHA-256 is in each `run.json`.
* **Triggering.** Glaze: `bzclient backup C:\bench` (scan + upload, to exit). Official: in
  "Continuously" mode `bzfilelist.exe` scans about hourly and `bzserv.exe` starts a pass only after
  `bztransmit.exe -updatebackupstats` (also hourly) sees new files, so the driver runs both by hand
  right after the data lands. The wait for the official clock is not counted (it is reported as
  latency, not cost). The official client's own scheduling is untouched.
* **Done.** Official: all expected files appear as new lines in `bz_done_*.dat`, then its
  `bz*` programs use under 0.04 cores for 20 s, twice (45 s minimum). Glaze: the process exits.
  CPU, I/O and network are counted from the trigger to that moment.
* **What is counted.** "Engine" = `bzserv`, `bzfilelist`, `bztransmit`, `bzfclean` (official) or
  `bzclient` (Glaze). "Wine" = Wine's own processes for the same container (wineserver,
  services.exe, ...), reported apart because on real Windows that work is the kernel's. The GUI
  (`bzbuitray.exe`, and `bzbui.exe` when its window is open) is apart again. mitmproxy, Xvfb,
  VNC and the sampler are counted separately and never added to either client.
* **Network.** Bytes on the container's `eth0` (what leaves the machine: TLS and TCP framing
  included) and, from mitmproxy, request count and HTTP body/header bytes per endpoint.
* **Repetition.** Each data set is run three times with a new seed (two for `large`), the two
  clients alternating who goes first, so network drift is spread over both.
* **Emulator run (extra, labelled).** A Glaze-only run against `apps/emulator` started inside
  the same network namespace (`docker run --net container:glaze-bzwine2 ...`), which removes
  network variance and shows the client's own cost. The official client can't be pointed at the
  emulator: it needs a sign-in the emulator doesn't have.

## Running it

```bash
python3 bench/windows/gen-dataset.py ~/.cache/glaze-bench-windows          # once
# build bzclient.exe (git archive HEAD into a scratch dir, rust:1-bookworm + mingw, target
# x86_64-pc-windows-gnu) and: docker cp bzclient.exe glaze-bzwine2:/opt/bzclient-bench.exe
bench/windows/glaze-signin-win                    # the account owner, once
BENCH_SESSION=2026-12-11 python3 bench/windows/bench.py setup
BENCH_SESSION=2026-12-11 python3 bench/windows/bench.py matrix          # hours; unattended
python3 bench/windows/summarize.py bench/windows/results/2026-12-11 --json summary.json
```

Single steps: `bench.py run official tiny-r1`, `bench.py idle glaze --minutes 15`,
`bench.py incr official`, `bench.py rescan glaze --tag after-r1`. Environment: `BENCH_OFFICIAL`,
`BENCH_GLAZE` (container names), `BENCH_GLAZE_DATA` (`C:\glaze-bench`), `BENCH_CPUS`, `BENCH_MEM`,
`BENCH_DATA`, `BENCH_SESSION`.

## Things to know

* Uploads go to the real Backblaze test account: roughly 1 GB per client for the whole matrix.
* Captures (`captures/wine-machine*`) hold tokens, keys and the account email, and the mitmproxy
  flow files grow by about the upload size on the Mac's disk. Only names, sizes and counts leave
  the containers through this harness.
* `bzbui.exe` (the control panel window) burns about 0.15 cores while open under Wine (its
  animated GIF); it is closed for every run, as on a normal Windows PC.
* `results/*/*/samples.jsonl.gz` are the raw samples; the numbers in the doc are reproducible from
  them with `summarize.py`.
