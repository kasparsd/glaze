# One engine: Rust

**Decision (2026-12-08).** The backup engine exists once, in Rust (`bzengine`). TypeScript
and Swift keep the protocol: wire format, crypto and API client, checked against the shared
conformance vectors. They no longer re-implement engine behaviour.

## Why

The engine was implemented three times: the TS reference engine, Rust, and Swift
(`BackblazeKit` engine plus `bzclient-swift`). Every feature (prefixes, recovery, drives,
health) would have been paid for three times. Conformance vectors only catch codec drift.
Behaviour drift (excludes, the dirty gate, retry, catalog publication) went unchecked, and it
had already happened: the Swift CLI still targeted the legacy emulator surface, with no
prefixes, no own-server destination and no recovery.

Rust already runs on Windows, macOS and Linux, has native watchers on all three, and is the
only client the end-to-end suite exercises.

## What each language owns

| | Owns | Retired |
|---|---|---|
| **Rust** (`bzkit`, `bzengine`, `apps/bzclient`) | the engine: index, scan, upload pipeline, restore, recovery, catalog, health, profile layout and flows (`bzengine::profile`) | — |
| **TypeScript** (`protocol-ts`, `apps/emulator`) | the canonical codec, conformance vector generation, protocol validation tools, the server | reference engine, CLI and watcher (`src/{cli,engine,index-store,watch}.ts`) |
| **Swift** (`BackblazeKit`) | codec, crypto and API client, checked against the vectors | `apps/bzclient-swift`, and the engine copies (`Engine/`, `Index/`, `Scan/`, `Watch/`, `Auth/`) |

## How Apple apps get the engine

Through generated bindings to the Rust engine (UniFFI → Swift, packaged as an XCFramework for
macOS and iOS), once a native app exists to consume them. The API they bind to is
`bzengine::profile` plus `bzengine::backup`. Both are plain Rust with typed results and
events and no terminal I/O; the CLI is one renderer over them.

`BackblazeKit` then becomes a thin Swift wrapper over the bindings, plus the Apple-only pieces
(Keychain, UI, optionally FSEvents). Its protocol code stays until then as a third
conformance check.

## Consequences

- New features land in Rust only. A behaviour that matters to every client goes in
  `bzengine`, not in `apps/bzclient`.
- The macOS command line is the Rust `bzclient`.
- The retired code is in git history (before this change) if a piece is ever needed again.
