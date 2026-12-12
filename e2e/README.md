# End-to-end scenarios

Each scenario is one file in `e2e/scenarios/`: a seed (accounts, computers, earlier uploads, an
official install on disk), optional faults, and expectations. It runs against its own emulator
(`BZ_DEBUG=1`, own port, own state), so scenarios run alone or in parallel. Each names the capture
its expected request shapes come from (`source`), or says why none applies.

## Commands

| What | Command |
|---|---|
| Everything, nothing installed on the host (Docker) | `e2e/run-docker` (or `docker compose -f e2e/docker-compose.yml run --rm tools`) |
| One scenario in Docker | `e2e/run-docker <name>` |
| Everything with a host `bzclient`, Toxiproxy in Docker | `e2e/run-native` |
| One scenario with a host `bzclient` | `e2e/run-native <name>` |
| The CI entry point (same as `all`) | `node e2e/bzclient-emulator.ts` |
| List scenarios and their capture sources | `node e2e/run.ts list` |
| Official request shapes from the captures | `e2e/fixtures/make-fixtures.sh` (mitmproxy from the host, else from Docker) |
| Request-shape snapshots (insta) | `E2E_SHAPES_OUT=target/e2e-shapes e2e/run-native` then `cargo test -p glaze-request-shapes`, review with `cargo insta review` |

`E2E_JOBS` sets how many scenarios run at once (default 4). `BZCLIENT_BIN` picks the binary.

## What is in Docker

- **tools** (`e2e/docker/Dockerfile.tools`): Node 24, Rust (the version in `rust-toolchain.toml`),
  `cargo-insta` and `mitmdump`, all pinned. It builds a Linux `bzclient` into the `cargo_target`
  volume and starts one emulator per scenario inside the container. Cargo and npm caches are named
  volumes, so reruns are fast.
- **toxiproxy** (`ghcr.io/shopify/toxiproxy`, pinned tag): the runner puts a proxy between
  `bzclient` and each scenario's emulator when `E2E_TOXIPROXY_API` is set, and adds latency,
  bandwidth or connection-cut toxics from the scenario (`network-faults`). Without it that
  scenario reports itself skipped and passes.
- **emulator** (profile `manual`): an emulator with the debug routes, for poking at by hand. The
  runner starts its own per scenario, so it does not use this one.

The Wine capture machines (`tools/capture/wine`) are separate and not part of this setup.

## Fault layers

- Protocol faults (HTTP 500 from the first N upload targets, `distinctTargets` (one pod and cvt per issued target, so a fallback and a re-seal are testable), 429 from `filecheck`,
  `incorrect_ibs_code`, a refused vault upload) are emulator routes, only with `BZ_DEBUG=1`:
  `POST /debug/faults`, `POST /debug/seed`, `GET /debug/requests`, `POST /debug/reset`
  (see `apps/emulator/src/routes/debug.ts`).
- Transport faults are emulator faults too (`POST /debug/faults` with `mode`): `drop` closes the
  connection before an answer, `dropAfter` handles the request in full and then closes it (a lost
  acknowledgement: the server has the batch, the client does not know), `truncate` sends half of the
  answer's body, `delay` answers `delayMs` late. `POST /debug/expire-tokens` forgets every write
  token (a laptop that slept past its session).
- Network faults (latency, slow link, a connection cut mid-upload) are Toxiproxy toxics.
- Process, disk and clock faults are **failpoints** in debug builds of the client
  (`packages/bzengine/src/failpoint.rs`; a release build has none). `BZCLIENT_FAILPOINTS=name=action[@n]`
  with `kill` (SIGKILL itself, the Nth time the point is reached), `sleep:<ms>` or `enospc`. The
  points: `scan.walked`, `scan.before_commit`, `seal.batch`, `seal.done`, `batch.accepted` (the pod
  has the batch, the index does not), `commit.before` (the index transaction is open),
  `batch.committed`, `comb.before`, `comb.sent` (the server has the comb, the client has not
  recorded it), `bzdone.write` (`enospc`). `BZCLIENT_FAILPOINT_LOG=<file>` lists the points a run
  reached. `BZCLIENT_DB_MAX_PAGES=<n>` caps the SQLite index (`database or disk is full`) and
  `BZCLIENT_REQUEST_TIMEOUT_SECS=<n>` shortens the per-request timeout (debug builds only).
  `run-native` and `run-docker` build the debug binary; a release `BZCLIENT_BIN` makes the
  failpoint checks fail with "the process died there" rather than pass silently.

## Resilience

Two scenarios break the client and then check that it converges. They share `e2e/lib/chaos.ts`.

| Scenario | What it does |
|---|---|
| `resilience` | One fault at a time, then the next pass: server 500/503 and cut or lost answers on sync, targets, upload, inventory, comb, testimony and file check; slow and timed-out answers; DNS failure, refused port, TLS to a non-TLS port and to an untrusted certificate; `kill -9` at each failpoint; a full index and a full `bz_done` log; a zero-byte tail in the log; a read-only data directory; a permission-denied file; files that grow, shrink, vanish or are replaced mid-read; odd names; clock jumps; a laptop asleep mid-batch with an expired session; the daemon paused and resumed mid-batch, killed, and started twice; a manual `backup` during the daemon's pass; two `backup` processes at once |
| `chaos` | Seeded (`E2E_SEED`, default 20261212; `E2E_CHAOS_ROUNDS`, default 15). Each round changes the tree (new, rewritten, grown, deleted files, a 16 MiB file) and kills the client at a random failpoint or after a random delay; every third round a clean pass must converge |

After a crash the checks are: the index passes `integrity_check`; no fguid names two batches with
different stamps (client index and server); no comb on the server shrank; nothing the index calls
uploaded is missing on the server. After the clean pass: every file on disk is recorded as uploaded
and the server holds its chunk, each day's comb on the server has the size the client recorded, and a
further pass sends nothing. At the end the files are restored through the account and compared byte
for byte. The comb checks need macOS (a Linux client reports no volumes, so it never gets that far).
A failed run keeps its state directory; rerun with the same `E2E_SEED`.

What these runs found is listed in `docs/approach/resilience.md`.

## Request shapes

`e2e/fixtures/shape.py` is a mitmproxy addon. It reads a capture and writes `e2e/fixtures/official/<capture>.json`:
per endpoint the field names and order, value formats (hex length, digits, enums), multipart parts
and headers, plus call order per flow and timings. No value is kept; `check-secrets.ts` fails on
anything that looks like a token, key, email, id or password (the `fixtures-clean` scenario runs it).

Two comparisons use them:

- `official-shapes`, `restore-seeded`: Glaze's requests against the official shapes, in the
  runner, where the scenario that produced the requests lives. Known differences are named in the
  scenario and in `docs/approach/protocol-parity.md`.
- `glaze-request-shapes` (Rust, `insta`): the runner writes the redacted shapes of every request
  Glaze sent per scenario (`E2E_SHAPES_OUT`); the test snapshots them. The comparison with the
  official shape stays in the runner because the scenarios, the emulator and the client
  orchestration are there; the Rust side gives review (`cargo insta review`) of any change in what
  Glaze sends. Without runner output the Rust test does nothing, so `cargo test --workspace` stays
  green on its own.

## Platforms

A scenario runs everywhere unless it sets `platforms` (then the runner reports it skipped on
other systems). `node e2e/run.ts list` names every scenario, what it checks and the capture its
expected shapes come from.

| Scenario | Linux container | macOS host |
|---|---|---|
| backup-restore-recovery | yes | yes |
| chaos | yes, without the comb checks | yes |
| batch-timestamps | not restricted | yes |
| clientversion | not restricted | yes |
| computer-name | not restricted | yes |
| daemon (watcher, pause, SIGTERM) | yes (inotify) | yes (FSEvents) |
| faults | yes, except the 429-from-filecheck check (needs a testimony) | yes |
| fixtures-clean | yes | yes |
| inherit (takeover and restore-account) | yes | yes |
| native-upload (testimony with volumes, catalog pass) | skipped: a Linux client reports no volumes and the emulator refuses its testimony (HTTP 400) | yes |
| network-faults | yes, with Toxiproxy | yes, with Toxiproxy |
| official-shapes | skipped, same reason | yes |
| resilience | yes, without the comb checks and the macOS-only ones | yes |
| restore-seeded | yes | yes |
| signin-json | yes | yes |
| sizes | yes | yes |
| takeover-totals | skipped, same reason | yes |
| upload-targets | not restricted | yes |

"Not restricted" means the scenario sets no `platforms` and the runner will run it on Linux; it was
not listed per OS when the earlier scenarios were last counted.

macOS-only behaviour (volumes from `statfs`, FSEvents, Full Disk Access) is exercised by the macOS
host path only (`e2e/run-native`); the Linux run proves the rest on a clean machine. The runner
prints the number of checks. The request-shape snapshots are kept per OS
(`e2e/request-shapes/tests/snapshots/<scenario>@macos.snap`, `@linux.snap`).

The official client is not run against the emulator yet. The emulator keeps that possible: it
answers by path and `Host`, and TLS with a CA installed in a Wine prefix can sit in front of it.
