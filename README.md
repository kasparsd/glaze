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
│   ├── bzclient-swift/    Swift — CLI over BackblazeKit (macOS)
│   └── mocks/             Svelte + Vite — interactive UI mocks (macOS, Windows, Linux, iOS)
├── packages/
│   ├── protocol-ts/       TypeScript — CANONICAL codec + validator + reference engine
│   ├── bzkit/             Rust — protocol codec, crypto, HTTP client
│   ├── bzengine/          Rust — SQLite index, scan, upload/restore, native watcher
│   └── BackblazeKit/      Swift — protocol + engine library for Apple apps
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

# Swift library + CLI (macOS)
cd packages/BackblazeKit && swift build && swift test
cd ../../apps/bzclient-swift && swift build
```

Each app has its own README with details:
[emulator](apps/emulator/README.md) ·
[Rust client](apps/bzclient/README.md) ·
[Swift](packages/BackblazeKit/README.md).

## The engine (why rebuild it)

The real protocol is fixed, but the stock client's CPU cost is its control loop —
periodic full-tree walks and scheduled re-hashing. The engine here is
event-driven (native filesystem watchers), dirty-gated (a SQLite
`(inode,size,mtime,ctime)` index decides "changed?" before reading a byte), and
bounded-parallel. Design: [`docs/approach/engine-design.md`](docs/approach/engine-design.md).

## Protocol status

The full install → register → session → upload chain is reproduced and verified
against production, including the one payload rule the pod enforces (the trailing
`0x71` byte — see [`docs/protocol/spec.md`](docs/protocol/spec.md) §4). An
independent client uses its own encryption keys and owns its restore path.
