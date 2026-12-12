# Architecture

A monorepo with several apps over a small set of shared packages, all speaking
one protocol. The protocol definition is code (`packages/protocol-ts`) plus a
normative prose spec ([protocol/spec.md](protocol/spec.md)); every other
implementation is checked against shared byte vectors so the apps cannot drift.

## Apps

| App | Path | Platforms | Purpose |
|---|---|---|---|
| Emulator | `apps/emulator` | Node 24 | 1:1 local emulator of the datacenter API (CA + B2 tiers) |
| Rust client | `apps/bzclient` | Windows, macOS, Linux | cross-platform CLI backup client and daemon ([README](../apps/bzclient/README.md)) |
| macOS app | `apps/glaze-macos` | macOS 13+ | menu bar app that runs the bundled `bzclient` and holds no backup logic ([README](../apps/glaze-macos/README.md), [contract](approach/macos-app.md)) |
| UI mocks | `apps/mocks` | browser | product/UX mocks of the menu bar + Settings apps on macOS, Windows, Linux and the iOS companion. Design: [apps/client-apps.md](apps/client-apps.md) |

## Packages

| Package | Path | Language | Purpose |
|---|---|---|---|
| `@glaze/protocol-ts` | `packages/protocol-ts` | TypeScript | **canonical** codec + validator + TS client |
| `bzkit` | `packages/bzkit` | Rust | protocol codec, crypto, HTTP client |
| `bzengine` | `packages/bzengine` | Rust | **the engine**: index, scan, upload/restore, recovery, catalog, profiles, native watcher |
| `BackblazeKit` | `packages/BackblazeKit` | Swift | protocol library for Apple apps; engine via Rust bindings ([one-engine.md](approach/one-engine.md)) |

## Parity matrix

| Capability | protocol-ts | bzkit/bzengine (Rust) | BackblazeKit (Swift) |
|---|---|---|---|
| `bz_many_files_2` + `bzff32x` framing | ✅ canonical | ✅ | ✅ |
| Backblaze default-account envelope writer | ✅ | ✅ | ✅ |
| Hardened/strict decoders | ✅ | ✅ | ✅ |
| Upload payload `0x71` terminator | ✅ | ✅ | ✅ |
| Conformance vectors | ✅ generates | ✅ checks | ✅ checks |
| RSA/AES crypto | ✅ | ✅ | ✅ |
| SQLite dirty-gate index | — | ✅ | — (Rust engine) |
| Native filesystem watcher | — | ✅ notify (all 3 OS) | — (Rust engine) |
| Glaze-format restore | ✅ (validator) | ✅ | — (Rust engine) |
| Backblaze upload (official envelope, sizing, `bz_comb`) | codec only | ✅ passes on production | codec only |
| Backblaze restore of a Glaze upload | — | ✅ verified (`restore-account`) | — |
| Takeover of an official install (`inherit`) | — | ✅ passes on production | — |
| Own-server destination (`--server`) | — | ✅ | ❌ |
| E2E against own server (CI) | serves it | ✅ `npm run e2e` | ❌ |

The emulator's all-in-one tier serves the live flow on the real codec, so "works" means the
`e2e` CI job: the Rust client signs in, backs up and restores byte-exact against our own server.
The same suite sends Rust's native envelope to the loopback pod and verifies its
stored bytes with Node's crypto and zlib implementations. The suite is named scenarios, one file each
in `e2e/scenarios/`, run by `npm run e2e` or in Docker ([e2e/README.md](../e2e/README.md)).
Glaze-only extensions (`POST /glaze/v1/get_chunk` for own-key restore, blobs, the host list and `max-file-id`) live under
`/glaze/` so they can't be mistaken for Backblaze protocol. All of them are **transitional**: each names the official call it
stands in for and the capture that would replace it ([protocol-parity.md](approach/protocol-parity.md#glaze-only-endpoints-and-behaviours-step-4-review)).

Data model: account → **backup** (CLI `--profile`; one hguid, key, index and destination, like a
Backblaze computer) → **drive** (a volume) → files. See
[approach/backups-and-drives.md](approach/backups-and-drives.md); sign-in modes for self-hosted
servers are in [approach/self-hosting-auth.md](approach/self-hosting-auth.md).

## How a protocol change flows

```
captured evidence  ──►  docs/protocol/capture-log.md   (what was observed)
                        docs/protocol/spec.md           (the normative rule)
                              │
                              ▼
         packages/protocol-ts  (canonical codec — lands the change first)
                              │
                 node conformance/generate.ts
                              ▼
            conformance/vectors/*.json   (byte vectors, reviewed in the diff)
                        │             │
                        ▼             ▼
              packages/bzkit     packages/BackblazeKit   (ports made to pass)
```

CI runs all three conformance checks, so a change that lands in one
implementation but not the others fails the build.
