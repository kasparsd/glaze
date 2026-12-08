# bzclient — a modern Backblaze-protocol backup client (Swift)

Speaks the **existing, unchangeable** Backblaze datacenter protocol (bz_v5 auth,
`bzff` → `bzcomb` → vault uploads, the `/api/*` surface), but replaces the
client-side engine with an event-driven, low-CPU design. It talks to the
emulator in `../../apps/emulator` for local development; point it at the real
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
The `bz_many_files_2` batch and its `bzff32x` per-file chunk are implemented byte-exact in
`LiveWire.encodeBzmany2`/`decodeBzmany2`, `encodeBzffChunk`/`decodeBzffChunk`, and
`buildBzffChunk` (which computes the JAMCRC trailer and the whole-chunk SHA-1 the pod
validates). The payload is `0x7d + IV(16) + AES-128-CBC ciphertext` with no per-chunk sealed
FEK (`LiveWire.framePayload`/`bzffFlag`); the 4-byte trailer is `LiveWire.jamcrc32` over
header..bzend, little-endian (`verifyBzffTrailer`); large files split by `LiveWire.planChunks`
(≈62 KB plaintext/chunk, reassembled by fileId order). Verified against prod (client-ts `prod-upload.ts`, f3722ca): a from-scratch batch is accepted
(`result="true"`) when framing, the JAMCRC trailer and both SHA-1s are correct **and** the
chunk's `(fileId, contentSha1)` is already in the account file index (a dedup hit); genuinely
new content is rejected (`"interrupted"`) until it is registered via the commit catalog
(`upload_bzcomb`/`bzdataz`), whose binary format is not yet decoded. `sync_host_info` carries
no user secret (`bzchk` is the constant `"1234"`). So framing/auth/session/upload are solved;
persisting brand-new content is the remaining frontier (shared with the TS side).
`DatacenterClient` remains the emulator client.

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
  Watch/FileSystemWatcher.swift  FSEvents wrapper (event-driven)
  Scan/FileScanner.swift  one-time reconcile walk (stat only)
  Scan/ExcludeRules.swift bzexcluderules-style predicates
  Engine/Concurrency.swift bounded parallel map + QoS
  Engine/BackupEngine.swift the pipeline: gate → hash → dedup → encrypt → upload
Sources/bzclient/BZClient.swift   CLI (@main)
Tests/BackblazeKitTests/          format round-trip + tamper tests, live wire-shape tests
```

## Build & run (macOS — requires Xcode/Swift toolchain)

```bash
# 1) start the emulator (from repo root)
docker compose up -d ca-cluster b2-api        # ca:8081  b2:8082

# 2) build the client
cd packages/BackblazeKit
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

The production batch (`bz_many_files_2`) and the `bzff32x` per-file chunk framing are
byte-exact (`LiveWire`, ported from the byte-validated `packages/protocol-ts/src/bzmany2.ts`). What is
**not** yet pinned is the `bzff32x` *payload* encryption and the 4-byte per-chunk trailer
checksum — so a batch this client builds is wire-correct but not yet restorable by Backblaze.
Separately, `Format/Bzff.swift`/`Format/Bzcomb.swift` remain the emulator stand-in codec, so
the client+emulator pair still works end-to-end offline.
