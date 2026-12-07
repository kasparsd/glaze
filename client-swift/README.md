# bzclient — a modern Backblaze-protocol backup client (Swift)

Speaks the **existing, unchangeable** Backblaze datacenter protocol (bz_v5 auth,
`bzff` → `bzcomb` → vault uploads, the `/api/*` surface), but replaces the
client-side engine with an event-driven, low-CPU design. It talks to the
emulator in `../backend` for local development; point it at the real
datacenter by swapping the endpoints (and the wire codec — see "Wire format").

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
at `http://localhost:<port>`. Fleet installs use a `group_token` + `groupId`.
`AuthController` implements the password + loopback flows and persists identity.

## Layout

```
Sources/BackblazeKit/
  Config.swift            environments, endpoints, on-disk paths, identity
  Crypto/Crypto.swift     AES-128-CBC (FEK), RSA-2048 OAEP seal/unseal, SHA-1
  Format/Bzff.swift       per-file encrypted container codec  (matches backend)
  Format/Bzcomb.swift     "bz_many_files_2" batch codec       (matches backend)
  Format/ByteBuffer.swift little-endian reader/writer, BZError
  API/DatacenterClient.swift  one method per /api/* endpoint
  API/APIModels.swift     Decodable response shapes
  Auth/AuthController.swift    sign-in, SSO loopback, PEK keygen+register
  Index/IndexStore.swift  SQLite dirty-gate index (replaces bzfileids.dat)
  Watch/FileSystemWatcher.swift  FSEvents wrapper (event-driven)
  Scan/FileScanner.swift  one-time reconcile walk (stat only)
  Scan/ExcludeRules.swift bzexcluderules-style predicates
  Engine/Concurrency.swift bounded parallel map + QoS
  Engine/BackupEngine.swift the pipeline: gate → hash → dedup → encrypt → upload
Sources/bzclient/BZClient.swift   CLI (@main)
Tests/BackblazeKitTests/          format round-trip + tamper tests
```

## Build & run (macOS — requires Xcode/Swift toolchain)

```bash
# 1) start the emulator (from repo root)
docker compose up -d ca-cluster b2-api        # ca:8081  b2:8082

# 2) build the client
cd client-swift
swift build
swift test                                    # format/crypto round-trips

# 3) use it against the emulator
.build/debug/bzclient signin --email you@example.test --host my-mac \
    --env emulator --ca http://localhost:8081 --b2 http://localhost:8082
.build/debug/bzclient backup ~/Documents --ca http://localhost:8081 --b2 http://localhost:8082
.build/debug/bzclient watch  ~/Documents --ca http://localhost:8081 --b2 http://localhost:8082
.build/debug/bzclient status
.build/debug/bzclient restore --fguid <id> --out /tmp/recovered.bin
```

> This package targets macOS (FSEvents, Security, CommonCrypto). It is a
> scaffold: it compiles against the system frameworks and talks to the emulator;
> production hardening (keychain storage for the PEK, resumable chunk uploads,
> throttling policy, APFS snapshots for consistent reads) is marked in-code.

## Wire format caveat

The exact bytes of the real `bzff`/`bzcomb` were **not** recovered statically.
`Format/Bzff.swift` and `Format/Bzcomb.swift` use a documented stand-in that is
byte-identical to the emulator's codec, so the client+emulator pair works
end-to-end. To talk to the **real** datacenter, capture the real layout
dynamically (the client is curl+OpenSSL — a TLS-intercepting proxy or a Frida
hook on `BzOpenSSL::*`) and swap both codecs. Nothing else changes.
