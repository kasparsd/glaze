# Architecture

A monorepo with several apps over a small set of shared packages, all speaking
one protocol. The protocol definition is code (`packages/protocol-ts`) plus a
normative prose spec ([protocol/spec.md](protocol/spec.md)); every other
implementation is checked against shared byte vectors so the apps cannot drift.

## Apps

| App | Path | Platforms | Purpose |
|---|---|---|---|
| Emulator | `apps/emulator` | Node 24 | 1:1 local emulator of the datacenter API (CA + B2 tiers) |
| Rust client | `apps/bzclient` | Windows, macOS, Linux | cross-platform CLI backup client |
| Swift CLI | `apps/bzclient-swift` | macOS | CLI front end over BackblazeKit |
| UI mocks | `apps/mocks` | browser | product/UX mocks of the menu bar + Settings apps on macOS, Windows, Linux and the iOS companion. Design: [apps/client-apps.md](apps/client-apps.md) |

## Packages

| Package | Path | Language | Purpose |
|---|---|---|---|
| `@glaze/protocol-ts` | `packages/protocol-ts` | TypeScript | **canonical** codec + validator + reference engine |
| `bzkit` | `packages/bzkit` | Rust | protocol codec, crypto, HTTP client |
| `bzengine` | `packages/bzengine` | Rust | SQLite index, scan, upload/restore, native watcher |
| `BackblazeKit` | `packages/BackblazeKit` | Swift | protocol + engine library for Apple apps |

## Parity matrix

| Capability | protocol-ts | bzkit/bzengine (Rust) | BackblazeKit (Swift) |
|---|---|---|---|
| `bz_many_files_2` + `bzff32x` framing | ✅ canonical | ✅ | ✅ |
| Backblaze default-account envelope writer | ✅ | ✅ | ✅ |
| Hardened/strict decoders | ✅ | ✅ | ✅ |
| Upload payload `0x71` terminator | ✅ | ✅ | ✅ |
| Conformance vectors | ✅ generates | ✅ checks | ✅ checks |
| RSA/AES crypto | ✅ | ✅ | ✅ |
| SQLite dirty-gate index | ✅ | ✅ | ✅ (library) |
| Native filesystem watcher | inotify (demo) | ✅ notify (all 3 OS) | ✅ FSEvents (macOS) |
| Glaze-format restore | ✅ | ✅ | partial |
| Backblaze upload | experimental | experimental | experimental |
| Backblaze restore of a Glaze upload | unverified | unverified | unverified |
| Own-server destination (`--server`) | — | ✅ | ❌ |
| E2E against own server (CI) | serves it | ✅ `npm run e2e` | ❌ |

The emulator's all-in-one tier serves the live flow on the real codec, so "works" means the
`e2e` CI job: the Rust client signs in, backs up and restores byte-exact against our own server.
The same suite sends Rust's native envelope to the loopback pod and verifies its
stored bytes with Node's crypto and zlib implementations.
Glaze-only extensions (currently `POST /glaze/v1/get_chunk`, for own-key restore) live under
`/glaze/` so they can't be mistaken for Backblaze protocol.

Data model: account → **backup** (CLI `--prefix`; one hguid, key, index and destination, like a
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
