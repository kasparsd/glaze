# glaze

A monorepo for an independent, interoperable implementation of the Backblaze
Personal Backup protocol, reverse-engineered from the official client
(v10.0.4.108x) and verified against production:

- a **1:1 emulator** of the datacenter API for offline development, and
- **backup clients** (cross-platform Rust, native Swift) with a modern,
  event-driven, low-CPU sync engine.

> Not affiliated with or endorsed by Backblaze. For interoperability and
> research. See [`docs/`](docs/) for the protocol spec and how it was recovered.

## Layout

```
glaze/
├── apps/
│   ├── emulator/          TypeScript, Node 24 — the 1:1 datacenter API emulator
│   ├── bzclient/          Rust — cross-platform CLI (Windows/macOS/Linux)
│   └── mocks/             Svelte + Vite — interactive UI mocks (macOS, Windows, Linux, iOS)
├── packages/
│   ├── protocol-ts/       TypeScript — CANONICAL codec + validator + TS client
│   ├── bzkit/             Rust — protocol codec, crypto, HTTP client
│   ├── bzengine/          Rust — THE engine: index, scan, upload/restore, recovery, watcher
│   └── BackblazeKit/      Swift — protocol library for Apple apps (engine via Rust)
├── conformance/           byte vectors shared across all implementations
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
[Swift](packages/BackblazeKit/README.md).
The engine exists once, in Rust: [docs/approach/one-engine.md](docs/approach/one-engine.md).

## The engine (why rebuild it)

The real protocol is fixed, but the stock client's CPU cost is its control loop —
periodic full-tree walks and scheduled re-hashing. The engine here is
event-driven (native filesystem watchers), dirty-gated (a SQLite
`(inode,size,mtime,ctime)` index decides "changed?" before reading a byte), and
bounded-parallel. Design: [`docs/approach/engine-design.md`](docs/approach/engine-design.md).

## Protocol status

Production testing reached pod acknowledgement for a Glaze upload and restored a
separate official-client file byte-for-byte. Glaze implements the recovered
Backblaze default-account encryption envelope. Native file and catalog records
and Backblaze restore of a Glaze upload remain unverified. See the [wire
specification](docs/protocol/spec.md#4-payload-formats-and-pod-acceptance) and
[coverage](docs/protocol/coverage.md). The wire format is the same in every macOS client
from 8.5.0.686 (2023) to 10.0.4.1082 (2026); the [client revisions](docs/protocol/client-revisions.md)
doc covers what changed around it.
