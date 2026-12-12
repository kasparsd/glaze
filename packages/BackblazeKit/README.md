# BackblazeKit — Swift protocol library for macOS/iOS

The Swift implementation of the Backblaze personal-backup **protocol**: wire format
(`bz_many_files_2`, `bzff32x`, native envelopes), crypto and API client, for native Apple apps
(macOS 13+, iOS 16+). It's checked against the shared conformance vectors.

The backup **engine** is Rust ([`packages/bzengine`](../bzengine)); the command line on macOS
is the Rust [`apps/bzclient`](../../apps/bzclient). Apple apps get the engine through
generated bindings rather than a Swift re-implementation: see
[docs/approach/one-engine.md](../../docs/approach/one-engine.md). The Swift engine and CLI
were retired on 2026-12-08 and remain in git history.

Protocol reference: [`docs/protocol/spec.md`](../../docs/protocol/spec.md).

## Authentication (answering "is there an OAuth client_id?")

No. There is no embedded OAuth `client_id` and it isn't RFC OAuth2. From the
binaries: the client does a bespoke **B2 "create session"** exchange
(username/password *or* `"credentialsType":"oauth"`) and gets back a
**`bz_v5_…` bearer token** + `hexAccountId`, which it replays on every call.
**SSO is datacenter-orchestrated**: the DC hands the client a ready-made
`ssoUrlToUse`; the client opens it in the browser and runs a **loopback web
server** to catch the `?code=&state=` redirect at `http://localhost:<port>`.
Fleet (Groups) installs use a `group_token` + `groupId`; **personal installs do not**
(see below). BackblazeKit has no SSO or sign-in controller: `LiveClient` covers the
password-and-code flow, and the loopback SSO step is not implemented here.

## Production flow (per `../../docs/protocol/capture-log.md`)

`API/LiveClient.swift` and `Format/LiveWire.swift` implement production
sign-in, registration, and pod upload. The Rust engine and `bzclient` drive the
real sign-in and upload today; these Swift types are the protocol library. The shared framing follows
`packages/protocol-ts/src/bzmany2.ts`.

```
b2_create_session → b2_present_credentials (password → sms)            LiveClient.signIn
  → ca<cluster>/api2/at_install_time_add_host                          LiveClient.registerHost
      client-generated 24-hex hguid + nqhostHex + PKCS#1 private key escrowed inline, NO groupToken
  → ca<cluster>/api/sync_host_info (multipart) → bz_auth_token/bz_upload_url/bz_cvt
  → api<cluster>/api2/get_b1_upload_urls → rotating pod targets
  → <pod>/api/upload_batch_of_files (text/xml, bz_many_files_2)  primary → fallback
```

The caller runs sign-in, key generation and registration through `LiveClient` and keeps the
result as a `LiveIdentity` (`BZIdentity` in `Config.swift` is the persisted form); the
library has no controller and no CLI of its own.
Real fguids (`LiveWire.fguid`) are `4_h<hguid>_f<fileid>_d<date>_m<time>_c<cluster>_v<vault>_t<target>`.

`Bzff32xNative.encodePayload` creates the native default-account envelope with
zlib, AES-CBC, and RSA-2048 PKCS#1 v1.5, the same bytes as the Rust and TypeScript codecs.
This library does not run backups. The Rust engine does, and its uploads in this envelope are
accepted on production and restore byte for byte
([production results](../../docs/approach/protocol-parity.md#production-results-2026-12-11)).
Shared framing is covered by [`conformance/`](../../conformance). The legacy `DatacenterClient`
continues to serve the emulator path.

## Layout

```
Sources/BackblazeKit/
  Config.swift            environments, endpoints, on-disk paths, identity
  Crypto/Crypto.swift     AES-128-CBC (FEK), RSA-2048 OAEP seal/unseal, SHA-1
  Format/Bzff.swift       per-file encrypted container codec  (matches backend)
  Format/Bzcomb.swift     "bz_many_files_2" batch codec       (matches backend)
  Format/ByteBuffer.swift little-endian reader/writer, BZError
  API/DatacenterClient.swift  emulator /api/* surface
  API/LiveClient.swift    captured production flow (auth → register → session → upload)
  Format/Bzff32xNative.swift  native default-account envelope (zlib, AES-CBC, RSA-2048 PKCS#1 v1.5)
  Format/BzDone.swift     bz_done v5 line codec
  Format/BzFtp.swift      bzftp decode and restore zip references
  Format/LiveWire.swift   real fguid, bz_many_files_2 + bzff32x codec, nqhost, XML attrs, multipart, SHA-1
  API/APIModels.swift     Decodable response shapes
Tests/BackblazeKitTests/          format round-trip + tamper tests, live wire-shape tests,
                                  bzff32x native, BzFtp, shared conformance vectors (ConformanceTests)
```

## Build & run (macOS — requires Xcode/Swift toolchain)

```bash
# library + tests
cd packages/BackblazeKit
swift build && swift test

# iOS build check
xcodebuild -scheme BackblazeKit -destination 'generic/platform=iOS' build

```

> Uses Security and CommonCrypto (Apple platforms). `Format/LiveWire.swift` is pure Foundation
> and builds on Linux too. `Format/Bzff.swift`/`Bzcomb.swift` are the emulator stand-in codec.
