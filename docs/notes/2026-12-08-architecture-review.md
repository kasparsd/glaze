# Architecture review: where the plan and the product diverge

Product-owner / lead-architect pass over `main` at `622d129`. The aim is to challenge
decisions that were taken for speed and now cost more than they save. Each item gives the
evidence, why it matters long-term, and a concrete proposal. Ordered by impact.

---

## 1. The product is "your own server", but nothing can talk to one

> **Status (2026-12-08): done for the Rust client.** `signin --server`, server-provided URLs
> (no cluster rewriting off production), the emulator serves the live flow on the real codec,
> `bzclient restore` via the `/glaze/v1/get_chunk` extension, and an `e2e` CI job. Still open:
> deleting the stand-in codecs once the Swift CLI's emulator verbs are retired (item 3), and
> the Swift client's `--server`.

**Evidence**
- `bzclient signin` hardcodes `LiveEndpoints::production("000")`
  (`apps/bzclient/src/main.rs`, `signin`). No `--server` flag or config exists. The Swift CLI
  is the same: `DatacenterClient(endpoints: .production())`.
- `retarget()` in `bzkit/src/live_client.rs` rewrites `ca000` → `ca<cluster>` by parsing
  Backblaze hostnames. A self-hosted server has no such hostnames.
- The emulator (`apps/emulator`) does not implement the flow the real clients speak:
  no `b2_create_session`, `b2_present_credentials`, `at_install_time_add_host` or
  `get_b1_upload_urls`. Its upload routes decode a **stand-in** format
  (`apps/emulator/src/lib/bzformat.ts`: `bzff0001`, not `bzff32x`).
- Every **LIVE** row in `docs/protocol/coverage.md` was proven against Backblaze production
  with a real account. Not one was proven against our own server.

**Why it matters.** The stated product, an independent client and server that speak this
protocol, has no running path end to end. All verification depends on a third party's
production service, which is also the riskiest place to iterate. The emulator has drifted
into a second, incompatible protocol.

**Proposal: make "destination" a first-class concept and close the loop locally.**
1. `--server <url>` (env `BZCLIENT_SERVER`) on `signin`. It is stored in the identity
   (`LiveIdentity.endpoints` already persists endpoints) and per prefix in `prefix.json`.
   Production becomes one named destination, not the default code path.
2. Replace hostname `retarget()` with server-provided URLs. `sync_host_info` already returns
   `bz_upload_url`, and `get_b1_upload_urls` returns pod targets. Cluster rewriting becomes
   a Backblaze-only quirk behind the destination.
3. The emulator implements the **LIVE** flow on the real codec (`protocol-ts/src/bzmany2.ts`).
   Delete both stand-in `bzformat.ts` copies (emulator + protocol-ts) and Swift's
   `Bzff.swift`/`Bzcomb.swift` stand-ins.
4. CI gains an **end-to-end job**: start the emulator, then run
   `bzclient --server http://localhost:8080 signin → backup → restore`, comparing bytes.
   That job is the definition of "works". Production checks become occasional,
   manual and read-mostly.

## 2. Losing the disk loses the backup

> **Status (2026-12-08): done for glaze servers.** `signin` prints a recovery key; the
> data and catalog keys are sealed to it and stored server-side; an encrypted per-drive
> catalog is published (incrementally, throttled to 15 min in the daemon); `recover` + `restore`
> work on a fresh machine (e2e). Backblaze destinations: not covered, see
> `docs/approach/recovery.md` and `docs/approach/backblaze-takeover-verification.md`.

**Evidence.** Each file version gets a fresh AES key, sealed to the host RSA key and stored
**only** in the local `index.sqlite` (`bzengine/src/upload.rs` → `mark_uploaded(..., sealed_key)`).
The RSA private key lives only in `prefixes/<name>/keys/pek_private.der`. Nothing uploads
the index or the keys. Server-side zip restore can't help either: we upload our own
ciphertext, so the server can't decrypt it.

**Why it matters.** Machine loss is the main reason anyone runs a backup. Today that is
exactly the case where restore is impossible. This is a correctness bug at the product level,
not a feature gap.

**Proposal.**
- Upload an encrypted **catalog** (path → fileId/chunk list → sealed key) after each pass.
  The protocol already has slots for this: `upload_backup_state_extras`,
  `upload_metadata_archive`, and the `bzcomb`/`.bzcf` catalog container.
- Make the root key recoverable without the old machine. Either derive it from a user
  passphrase (Argon2id → key that wraps the RSA private key, stored server-side), or print a
  recovery key at `signin`. Then add `bzclient restore --from-server` on a fresh machine.
- Until this lands, `signin` should warn loudly and `status` should show
  "key not backed up".

## 3. Three engines for one team: stop porting features to Swift

> **Status (2026-12-08): done.** Decision in `docs/approach/one-engine.md`. The Swift CLI
> and BackblazeKit engine are gone; the TS client and emulator stay as reference. UniFFI
> bindings are not built yet: the macOS app runs the bundled `bzclient` instead.

**Evidence.** The engine and client logic exist three times: the TS reference engine
(`protocol-ts/src/{engine,index-store,watch,client,cli}.ts`), Rust (`bzengine` + `bzclient`)
and Swift (`BackblazeKit` Engine/Index/Scan/Watch + `bzclient-swift`). The parity matrix
already shows drift ("Verified restore: partial" in Swift). The plan's Step 3 is to
hand-port the prefix layer to Swift. Every future feature (catalog, recovery, destinations)
would be paid for three times.

**Why it matters.** Maintenance cost grows with every feature times every language.
Conformance vectors only catch codec drift, not behaviour drift (excludes, dirty-gate,
retry, prefix semantics).

**Proposal.**
- **Rust is the one engine.** It already runs on Windows, macOS and Linux, and has native
  watchers on all three.
- **Swift gets the engine through UniFFI** (Rust → Swift bindings, XCFramework for macOS
  and iOS). `BackblazeKit` shrinks to a thin, idiomatic wrapper plus Apple-only pieces
  (Keychain, FSEvents if preferred, UI). The Swift CLI is retired; the Rust CLI covers macOS.
- **TS keeps the codec and the server**, because the emulator needs the codec. The TS
  reference engine, CLI and watch are deleted or moved to `tools/`.
- **Drop Step 3** (hand-porting prefixes to Swift). It is the first casualty of this decision.

## 4. Orchestration lives in a 900-line CLI file

> **Status (2026-12-08): mostly done.** `bzengine::{profile, daemon, status, service, app}`
> own profiles, flows, the supervisor and health; the CLI renders. `main.rs` is still ~1,900
> lines of argument handling and output. A typed event stream is not done.

**Evidence.** `apps/bzclient/src/main.rs` (927 lines) holds the prefix layer, the upload
pipeline (sealer thread + bounded channel + commit/reject), the watch supervisor and
output. None of that is reusable by a daemon, a GUI or UniFFI bindings. (Step 2 just added
to it.)

**Proposal.** A `bzapp` crate (or a `bzengine::app` module) owning `Profile`/prefix
management, `Destination`, the upload pipeline and the supervisor, with a typed event stream
(`ScanDone`, `BatchAccepted`, `Refused{reason}` …). The CLI becomes a renderer over events,
and the same API is what UniFFI exports.

## 5. Replace `watch --all` with a daemon, and flags with a config file

> **Status (2026-12-08): daemon done, config file not.** `bzclient daemon`, `pause`/`resume`,
> `status --all --json` and `service install` (LaunchAgent / systemd user unit) exist.
> Per-backup state still lives in profile files; there is no `config.toml` or status socket,
> and no Windows service.

`watch --all` is a daemon in disguise, driven by state replayed from `prefix.json` files
that CLI flags write as a side effect. Long term:
- One declarative config (`~/.config/glaze/config.toml`): destinations, then backups
  (name, destination, paths, excludes, schedule/limits).
- `bzclient daemon` runs every backup from that config, with service install for launchd,
  systemd and Windows services, plus a local status socket for `status` and future UI.
- CLI flags stay for one-off runs. Per-backup state (identity, index) stays where it is.
- Rename **prefix** → **backup** (or "profile") in user-facing text. "Prefix" is internal
  jargon; users think "my Photos backup".

## 6. Conformance is one file

> **Status (2026-12-08): partly done.** The emulator's glaze API has an HTTP check
> (`scripts/glaze-check.ts`) and the e2e covers behaviour, but `conformance/vectors/` still
> holds one file. Negative and crypto vectors are still to do.

`conformance/vectors/` contains only `bzmany2-basic.json`. Gaps: bzftp framing, fguid/cvt
edge cases, deterministic crypto (fixed key/IV → bytes), and **negative** vectors that
every decoder must reject (truncation, bad JAMCRC, missing 0x71, oversize). Add a second
layer too: **HTTP scenario fixtures** (request → expected response) that the emulator
serves and every client replays. That catches protocol drift in behaviour, not just bytes.

## 7. Process: retire the agent-coordination machinery

> **Status (2026-12-08): not done.** Branch protection conflicts with the current
> direct-to-main working agreement and needs the owner's decision.

Today two agent sessions push straight to `main`, coordinate by message pings, and an
hourly trigger ff-merges and "mirrors" codec changes into the ports. CI only runs after
code is already on `main`. It works, but it is fragile and doesn't scale:
- With one engine (item 3) there is little left to mirror. CI's conformance jobs already
  fail a half-landed codec change, so **drop the hourly mirror trigger**.
- Land changes through **PRs with required CI** (branch protection), even when agents
  author them, so a red `main` can't happen. Directory ownership goes in `CODEOWNERS`,
  not in message protocols.
- The `qbzend` rename (naming only, identical bytes) has low value and a three-language
  blast radius. Do it in the spec/comments now; fold the code rename into the next real
  codec change rather than a dedicated cross-language pass.

---

## Proposed order

1. **Own-server loop** (item 1): `--server`, emulator speaks the LIVE flow on the real codec,
   e2e CI job. This unblocks honest verification of everything else.
2. **Recoverability** (item 2): encrypted catalog upload + recovery key + fresh-machine restore.
3. **Engine consolidation** (items 3–4): `bzapp` crate, then UniFFI for Swift; freeze Swift
   feature work now.
4. **Daemon + config** (item 5), **conformance expansion** (item 6) alongside.
5. **Process** (item 7): branch protection + CODEOWNERS now; it's cheap.
