<p align="center">
  <img src="docs/assets/glaze-logo.svg" width="128" height="128" alt="Glaze logo: a glazed muffin in a cup">
</p>

<h1 align="center">glaze</h1>

<p align="center"><b>A faster, lighter client for Backblaze Personal Backup.</b></p>

A monorepo for an independent, interoperable implementation of the Backblaze
Personal Backup protocol, reverse-engineered from the official client
(v10.0.4.108x) and verified against production:

- a **1:1 emulator** of the datacenter API for offline development, and
- **backup clients** (cross-platform Rust, native Swift) with a modern,
  event-driven, low-CPU sync engine.

> Not affiliated with or endorsed by Backblaze. For interoperability and
> research. See [`docs/`](docs/) for the protocol spec and how it was recovered.

## Why Glaze

Same Backblaze account, same encrypted upload format: files Glaze uploads restore from
Backblaze's own website and Restore App. What changes is everything on your computer.

| | Official client | Glaze | |
|---|---:|---:|---|
| First upload, 20,000 small files (51 MB) | 54 min | **5 min 45 s** | **9× faster** |
| Check for changes when nothing changed | 100 s | **10 s** | **10× faster** |
| Speed-test uploads per run | about 26 MB | **0 MB** | **no wasted upload** |
| Hourly update check and computer report | sent | **not sent** | **less traffic, less shared** |

Measured with the Windows build of each client under Wine in Docker, on the same machine, both
against production Backblaze,
2026-12-11 ([benchmark harness](bench/windows/README.md); the full write-up is in progress). The
Glaze build measured still had a since-fixed bug that made it resend batches, so today's Glaze is
faster than the table shows.

How it gets there:

- **It notices changes instead of hunting for them.** Glaze listens for file-system events and
  keeps a local index, so a quiet computer costs almost nothing and a rescan only checks what could
  have changed.
- **It uploads what changed, and nothing else.** No speed tests, no hourly report about your
  computer.
- **It shows you the truth.** A pass that leaves files waiting says "NOT FINISHED" and exits with
  an error, instead of looking done.
- **It's checked against production.** 12,000 files in one test run, 0 refused; uploads, deletions
  and restores all confirmed on a real account ([parity log](docs/approach/protocol-parity.md)).

## What it looks like

Design mocks of the Glaze client: the menu bar or tray menu, the app window and Settings on one desktop per platform.
On macOS the menu bar extra, the setup window, the Restore Files window and a first Settings window (backups and their
folders) are built; the app-wide Settings panes are Future. The Windows and Linux apps are not built yet. Every surface, state and setup step is in [docs/mocks.md](docs/mocks.md); the
interactive mocks are in [`apps/mocks`](apps/mocks/README.md).

**macOS**: menu bar extra, Restore Files window, Settings window (app-wide panes are Future)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/mocks/showcase/macos-dark.png">
  <img src="docs/mocks/showcase/macos-light.png" alt="Glaze on macOS: the menu bar extra open, the Restore Files window and the Settings window">
</picture>

**Windows** (not built yet): tray flyout and Settings window

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/mocks/showcase/windows-dark.png">
  <img src="docs/mocks/showcase/windows-light.png" alt="Glaze on Windows: the tray flyout open above the taskbar and the Settings window">
</picture>

**Linux / GNOME** (not built yet): top bar indicator and Preferences window

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/mocks/showcase/linux-dark.png">
  <img src="docs/mocks/showcase/linux-light.png" alt="Glaze on Linux: the top bar indicator menu open and the libadwaita Preferences window">
</picture>

## Layout

```
glaze/
├── apps/
│   ├── emulator/          TypeScript, Node 24 — the 1:1 datacenter API emulator
│   ├── bzclient/          Rust — cross-platform CLI and daemon (Windows/macOS/Linux)
│   ├── glaze-macos/       Swift — the macOS menu bar app; runs the bundled bzclient
│   └── mocks/             Svelte + Vite — interactive UI mocks (macOS, Windows, Linux, iOS)
├── packages/
│   ├── protocol-ts/       TypeScript — CANONICAL codec + validator + TS client
│   ├── bzkit/             Rust — protocol codec, crypto, HTTP client
│   ├── bzengine/          Rust — THE engine: index, scan, upload/restore, recovery, watcher
│   └── BackblazeKit/      Swift — protocol library for Apple apps (engine via Rust)
├── conformance/           byte vectors shared across all implementations
├── e2e/                   named end-to-end scenarios against the emulator (see e2e/README.md)
├── tools/                 capture and analysis scripts
├── bench/                 benchmarks against the official client
└── docs/                  architecture, protocol spec, methodology, notes
```

See [`docs/architecture.md`](docs/architecture.md) for the app/package matrix,
the parity matrix, and how a protocol change flows from the canonical TS codec
out to the ports.

## Quick start

```bash
# Node packages + emulator (npm workspaces at the root)
npm install
npm run emulator           # starts the emulator from apps/emulator
npm run emulator:smoke     # account → PEK → fguid → filecheck → upload → restore
npm run conformance        # TS reproduces the shared vectors
npm run e2e                # bzclient against the emulator (build bzclient first)
npm run mocks              # UI mocks for every platform at http://localhost:5173

# Rust workspace (Cargo workspace at the root)
cargo test --workspace
cargo build --release -p bzclient      # cross-platform client

# Swift protocol library (macOS)
cd packages/BackblazeKit && swift build && swift test

# Glaze for macOS (see `make help` for all targets)
make mac-run               # build build/Glaze.app and launch it
make mac-test              # Swift tests for the macOS app
```

Running a glaze server for a family (durability, backing the server up, systemd/launchd):
[docs/apps/server.md](docs/apps/server.md).

Each app has its own README with details:
[emulator](apps/emulator/README.md) ·
[Rust client](apps/bzclient/README.md) ·
[macOS app](apps/glaze-macos/README.md) ·
[Swift](packages/BackblazeKit/README.md) ·
[end-to-end tests](e2e/README.md). The full index is [docs/README.md](docs/README.md).
The engine exists once, in Rust: [docs/approach/one-engine.md](docs/approach/one-engine.md).

## The engine (why rebuild it)

The real protocol is fixed, but the stock client's CPU cost is its control loop —
periodic full-tree walks and scheduled re-hashing. The engine here is
event-driven (native filesystem watchers), dirty-gated (a SQLite
`(inode,size,mtime,ctime)` index decides "changed?" before reading a byte), and
bounded-parallel. Design: [`docs/approach/engine-design.md`](docs/approach/engine-design.md).

## Protocol status

On a Backblaze destination Glaze uploads what the official client uploads: the same payload
envelope, batch and part sizing, fileIds and `bz_done` / `bz_comb` catalog. Checked on production
with a test account (2026-12-11): the uploads are accepted, Backblaze's web restore lists the files
and returns them byte for byte, so does the official Restore App, and so does `bzclient
restore-account`. An official install can inherit a computer whose files Glaze uploaded, and Glaze can take
over an official install. Gaps that remain are in
[protocol-parity.md](docs/approach/protocol-parity.md); the wire rules are in the
[spec](docs/protocol/spec.md) and the scoreboard in [coverage](docs/protocol/coverage.md). The wire
format is the same in every macOS client from 8.5.0.686 (2023) to 10.0.4.1082 (2026); the
[client revisions](docs/protocol/client-revisions.md) doc covers what changed around it.
