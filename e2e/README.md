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
- Network faults (latency, slow link, a connection cut mid-upload) are Toxiproxy toxics.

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
