# BackblazeKit — Swift library for macOS/iOS

The Swift implementation of the Backblaze personal-backup protocol, packaged as a
library for native Apple apps (macOS 13+, iOS 16+). The command-line front end lives in
[`apps/bzclient-swift`](../../apps/bzclient-swift); the cross-platform (Windows/macOS/Linux)
client is the Rust workspace ([`apps/bzclient`](../../apps/bzclient)).
Protocol reference: [`docs/protocol/spec.md`](../../docs/protocol/spec.md).

It speaks the **existing, unchangeable** Backblaze protocol but replaces the client-side
engine with an event-driven, low-CPU design. It also talks to the emulator in
[`apps/emulator`](../../apps/emulator) for offline development.

## Why rebuild the engine (the Reddit/forum "CPU spin" problem)

The stock macOS client's cost comes from its *control loop*, not the protocol:

| Stock client | bzclient |
|---|---|
| `bzfilelist` does **periodic full-tree walks** | **FSEvents**-driven: the kernel reports only what changed; idle CPU ≈ 0; a one-time `reconcile` seeds the index |
| Re-hashes files on a schedule | **Dirty-gate**: `(inode,size,mtime,ctime)` lookup in SQLite decides "changed?" *before* reading a byte — unchanged files are never hashed |
| Single-threaded SHA-1 pass | **Bounded parallel** hashing/encryption across cores at `.utility` QoS (leaves a core for the user) with backpressure |
| One flat `bzfileids.dat` that grows until it fails ("too large") | **Indexed SQLite** (`files`, `chunks`) with WAL — O(log n) lookups, no unbounded flat file |
| Fleet of processes signalling via flag files | **One daemon**, async work queue |

Server-side dedup (`/api/filecheck`) skips content the vault already has, and the
protocol's own fixed-size large-file chunk unit (sketched in
`BackupEngine.planChunks`) lets a one-byte change in a huge file re-upload only
the affected chunk — all without changing the wire.

> Note: FastCDC / BLAKE3 would be faster still, but they'd change the on-the-wire
> format and content hash (SHA-1), which is fixed by the real backend. So the
> wins here are all in *scheduling and detection*, which are ours to change.

## Authentication (answering "is there an OAuth client_id?")

No. There is no embedded OAuth `client_id` and it isn't RFC OAuth2. From the
binaries: the client does a bespoke **B2 "create session"** exchange
(username/password *or* `"credentialsType":"oauth"`) and gets back a
**`bz_v5_…` bearer token** + `hexAccountId`, which it replays on every call.
**SSO is datacenter-orchestrated**: the DC hands the client a ready-made
`ssoUrlToUse`; the client opens it in the browser and runs a **loopback web
server** (`AuthController.runSSOLoopback`) to catch the `?code=&state=` redirect
at `http://localhost:<port>`. Fleet (Groups) installs use a `group_token` + `groupId`;
**personal installs do not** (see below). `AuthController` implements the password,
loopback and production install flows and persists identity.

## Production flow (per `../../docs/protocol/capture-log.md`)

`API/LiveClient.swift` + `Format/LiveWire.swift` implement the personal-backup flow as
captured from the genuine client against production. The `packages/protocol-ts/` module is canonical
(its `bz_many_files_2`/`bzff32x` codec is byte-validated against the real captured batch);
this Swift codec is a byte-identical port of `packages/protocol-ts/src/bzmany2.ts`:

```
b2_create_session → b2_present_credentials (password → sms)            LiveClient.signIn
  → ca<cluster>/api2/at_install_time_add_host                          LiveClient.registerHost
      client-generated 24-hex hguid + nqhostHex + PKCS#1 private key escrowed inline, NO groupToken
  → ca<cluster>/api/sync_host_info (multipart) → bz_auth_token/bz_upload_url/bz_cvt
  → api<cluster>/api2/get_b1_upload_urls → rotating pod targets
  → <pod>/api/upload_batch_of_files (text/xml, bz_many_files_2)  primary → fallback
```

`AuthController.signInProduction` runs sign-in + key generation + registration and stores
`live-identity.json`; the CLI exposes it as `signin --env production` and `push --env production`.
Real fguids (`LiveWire.fguid`) are `4_h<hguid>_f<fileid>_d<date>_m<time>_c<cluster>_v<vault>_t<target>`.

The `bz_many_files_2` batch and its `bzff32x` chunk are byte-exact
(`LiveWire.encodeBzmany2`/`decodeBzmany2`, `encodeBzffChunk`/`decodeBzffChunk`, `buildBzffChunk`,
which computes the JAMCRC trailer and the whole-chunk SHA-1 the pod validates). An **upload payload**
is `flag + IV(16) + AES-128-CBC ciphertext + 0x71` (`LiveWire.frameUploadPayload`): the pod checks
only the trailing `0x71`, so payloads sealed with the client's own key are accepted and new content
persists. The decoders are strict: they bounds-check every field and throw rather than trap on
hostile input. Byte identity with the TS and Rust implementations is enforced by
[`conformance/`](../../conformance) (`ConformanceTests`). `DatacenterClient` remains the emulator client.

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
  Format/LiveWire.swift   real fguid, bz_many_files_2 + bzff32x codec, nqhost, XML attrs, multipart, SHA-1
  API/APIModels.swift     Decodable response shapes
  Auth/AuthController.swift    sign-in, SSO loopback, PEK keygen+register
  Index/IndexStore.swift  SQLite dirty-gate index (replaces bzfileids.dat)
  Watch/FileSystemWatcher.swift  FSEvents wrapper (event-driven, macOS only)
  Scan/FileScanner.swift  one-time reconcile walk (stat only)
  Scan/ExcludeRules.swift bzexcluderules-style predicates
  Engine/Concurrency.swift bounded parallel map + QoS
  Engine/BackupEngine.swift the pipeline: gate → hash → dedup → encrypt → upload
Tests/BackblazeKitTests/          format round-trip + tamper tests, live wire-shape tests,
                                  shared conformance vectors (ConformanceTests)
../../apps/bzclient-swift/        CLI (@main) built on this library
```

## Build & run (macOS — requires Xcode/Swift toolchain)

```bash
# library + tests
cd packages/BackblazeKit
swift build && swift test

# iOS build check
xcodebuild -scheme BackblazeKit -destination 'generic/platform=iOS' build

# CLI against the emulator (from repo root: npm run emulator)
cd ../../apps/bzclient-swift && swift build
.build/debug/bzclient signin --email you@example.test --host my-mac \
    --env emulator --ca http://localhost:8081 --b2 http://localhost:8082
.build/debug/bzclient backup ~/Documents --ca http://localhost:8081 --b2 http://localhost:8082
.build/debug/bzclient watch  ~/Documents --ca http://localhost:8081 --b2 http://localhost:8082
```

> Uses Security and CommonCrypto (Apple platforms). `Format/LiveWire.swift` is pure Foundation
> and builds on Linux too. Not yet done: keychain storage for the key, resumable chunk uploads,
> APFS snapshots for consistent reads, and a Swift port of the Rust engine's sealed-key
> index and verified restore. `Format/Bzff.swift`/`Bzcomb.swift` are the emulator stand-in codec.
