# Roadmap

> Tracked in Git. Written 2026-12-10 from the lead engineering review
> (https://claude.ai/artifact/JmauW4C6HXe11TFqMbsj9a); statuses brought up to date 2026-12-12.
> The sections from "Earlier" down are history (all implemented).

## Direction (decided 2026-12-10)

- **Glaze ships first as a replacement for the official Backblaze client.** The self-hosted Glaze
  server is for local testing and an alternative destination.
- **Legacy crypto only on Backblaze.** The official envelope (AES-128-CBC, RSA PKCS#1 v1.5,
  SHA-1) is used for Backblaze connections only. Self-hosted destinations get a modern,
  authenticated envelope chosen per destination ([AGENTS.md](../AGENTS.md)).
- So the critical path is the Backblaze side. The `bz_comb` upload, inherit, takeover and restore
  checks passed on a test account (2026-12-11). What is left is the 30-day re-check, a signed
  app (M1) and the real-hardware checks (M3, M18).

**Priority:** P0 blocks shipping the Backblaze replacement to one Mac · P1 needed before people
rely on it unattended · P2 quality, proof and polish · P3 later or secondary.
**Complexity:** S under a day · M a few days · L one to two weeks · XL multi-week or blocked on
outside work (captures, accounts, Apple enrolment).
**Status:** *Done* (with commit) · *Open* · *Blocked*.

## Next

### Backblaze protocol and takeover

| # | Item | Priority | Complexity | Status | Notes |
|---|---|---|---|---|---|
| B1 | Capture sprint: E1 `bz_comb`, E5 inherit, F1/F3 vault download, F7 `list_b1_computers`, E6 real `bz_done` census | P0 | XL | Mostly done 2026-12-11 | Done on Docker Wine with a test account: `bz_comb`, inherit, the `bz_done` census, sizing and dedup ([results](approach/protocol-parity.md#production-results-2026-12-11)). F1/F3 (vault download) and F7 (`list_b1_computers`) were captured with the Restore App flow (P16, P17). Still open: private-encryption-key accounts |
| B2 | Upload `bz_comb` (build the container; `record_published`) | P0 | L | Done `8a91054` | Production accepted it; the web restore lists Glaze's files and restored one byte-exact |
| B3 | Takeover verification, Stage 1 then Stage 2 (+30-day version-ageing check) | P0 | M | Stage 1 passed 2026-12-11 | Outcome A on a test account; stage 2 and the 30-day re-check (2027-01-10) remain ([backblaze-takeover-verification.md](approach/backblaze-takeover-verification.md)) |
| B4 | `inherit` Stage 2: continue an official backup (hguid, fileIds, `bz_done` byte for byte) | P0 | L | Done `e98dd26`, `1e588e9` | Passed on production (Windows, machine 2): every inherited path matched, 0 refused |
| B5 | Fix `bz_done` assumptions from the E6 census (thread `u--`, `r_h` fguid, `-`/`!` shapes) | P0 | S | Done `e486dd1`, `cd27c71` | Flags, thread, part size, `=` lines, daily deletion check, `!` shape |
| B6 | Recovery from the official catalog via inherit (replace the Glaze catalog on Backblaze) | P1 | L | Open | Inherit flow captured 2026-12-11; a Glaze inherit from Backblaze needs the person's sign-in (the request carries email, password and key fields) |
| B7 | Prepared Backblaze restores: list `restoreinfo`, download `b2_url` ZIPs in Restore Files | P1 | M | Open | Tested against production for official uploads; the Restore App path (B8) is the one the official app uses |
| B8 | Restore through Glaze the way the Restore App does (`download_b1_files_from_vault`) | P1 | L | Done 2026-12-11 (P17) | Captured 2026-12-11 (P16). Backblaze decrypts on its side for accounts without a private encryption key, as for web restores, so this is not local decryption; private-key accounts are refused until captured |
| B9 | Rolled-back state detection (Safety Freeze equivalent) | P1 | M | Open | Refuse to publish an index older than the published catalog |
| B10 | Round trip back to the official client: a fresh official install inherits a computer whose files Glaze uploads | P0 | M | Done 2026-12-11 | P13 in [protocol-parity.md](approach/protocol-parity.md#production-results-2026-12-11): the official client continued without uploading anything again |
| B11 | Dashboard details from Glaze: drive name, progress after a takeover, `onlinename` format, `clientversion.xml` | P1 | M | In progress | Done: drive name (P14), computer name (P19), `clientversion.xml` (P18). Open: progress after a takeover (R4); the official `bzpostinfo` form (R27) |
| B12 | Official upload target and retry policy, one timestamp per batch (R26, R9) | P0 | M | Done `17beec0`, `8dd1c57` | A pass that leaves files waiting prints `NOT FINISHED` and exits 1; the daemon retries after 120 s. Passed on production (P20) |

### Engine (Rust)

| # | Item | Priority | Complexity | Status | Notes |
|---|---|---|---|---|---|
| E1 | Whole-request 300 s HTTP timeout: 100 MiB files never upload below ~2.8 Mbit/s up | P0 | S | Done `5a2e161` | Per-request ceiling scaled to payload size; TCP keepalive |
| E2 | Daemon shutdown: stop between batches, join threads, launchd `ExitTimeOut` | P0 | S | Done `e636ef0` | Today a 10 s wait, then exit; accepted batches re-uploaded |
| E3 | One backup that fails to open stops the whole daemon | P0 | S | Done `e636ef0` | `main.rs` discovery loop `start(...)?` |
| E4 | Status opens indexes read-write every 5 s; DEFERRED write transactions | P1 | S | Done `4105088` | Read-only open for status, IMMEDIATE writes, explicit busy timeout |
| E5 | Torn reads: re-stat after reading a file's chunks | P1 | S | Done `e636ef0` | |
| E6 | Back Up Now as a daemon trigger (app sends intent, daemon works) | P0 | M | Open | Today the app runs `backup --all` as its own child, normal priority |
| E7 | Self-hosted modern envelope: AEAD + modern key wrap, chosen per destination; official envelope kept readable; emulator keeps the official path testable | P1 | L | Open | New direction; document as Glaze's own format |
| E8 | Index retention and tombstones (#1), wiring the `-` line | P1 | L | Partly done | Tombstones and the daily `-` line are built ([engine-design.md](approach/engine-design.md#deleted-files)); retention and pruning are open |
| E9 | Resumable 10 MiB parts (#2) | P1 | L | Done `cc3ccdf` | Accepted parts survive a crash or a refusal; the skipped prefix is re-hashed ([engine-design.md](approach/engine-design.md#resumable-large-file-uploads)). Production P7 passed |
| E10 | Watcher drops FSEvents overflow / must-scan-subdirs; only the 6 h rescan catches it | P1 | M | Open | `notify-debouncer-full`, subtree rescan |
| E11 | Status counts: stop `COUNT`/`SUM` over all rows per poll | P1 | M | Open | Keep counts in `meta` or publish in `daemon.json` |
| E12 | Large trees: chunked settle, cursor-based planning, capped error list | P1 | M | Open | First scan holds every candidate in memory |
| E13 | Secrets: Keychain behind a trait, no `--password` on argv, `Zeroizing` symmetric keys, warn on `http://` | P2 | M | Open | `Debug` redaction of tokens is in the E1 fix |
| E14 | Battery, Low Power Mode and thermal throttling; optional bandwidth limit | P2 | M | Open | |
| E15 | Move daemon/watch orchestration from `main.rs` into `bzengine::daemon`; text status from `status::Report` | P2 | M | Open | |
| E16 | Golden-file test for the status JSON (shared with Swift contract tests) | P2 | S | Open | |
| E17 | Fuzz/proptest targets for `decode_bzmany2`, `open_bzff_chunk`, `bzdone::parse` | P2 | M | Open | |
| E18 | Dependency upgrades: `rsa` 0.10 (Marvin, RUSTSEC-2023-0071), `rusqlite` 0.41 (SQLite CVE, RUSTSEC-2026-0459; needs Rust 1.89), replace `chrono` (unmaintained, RUSTSEC-2026-0543); thiserror 2, notify 8, rand 0.9; dedupe windows-sys | P1 | M | Open | Ignored in `deny.toml` with reasons until done; `rsa` 0.10 touches every seal/unseal path |
| E19 | Symlink policy: decide, then record links as links; show skipped links | P2 | S + M | Open | Decision first |
| E20 | MSRV 1.88 (declared 1.80 was false) + CI job; `cargo deny` | P2 | S | Done `97da25d` | |
| E21 | E2E scenario: a takeover that meets files it can't read publishes no `-` lines for them, and they stay restorable | P0 | S | Open | The rule is in `scan.rs` ("unreadable is not deleted"); pin it before the Windows service work moves code. Runs on macOS, Linux and Windows |
| E22 | After a takeover, warn when inherited paths sit under another user's home folder that this daemon can't read | P1 | S | Open | Turns the macOS accepted difference ([protocol-parity.md](approach/protocol-parity.md#accepted-differences)) into something visible instead of left to chance |

### macOS app and distribution

| # | Item | Priority | Complexity | Status | Notes |
|---|---|---|---|---|---|
| M1 | Developer ID signing, hardened runtime, notarization, staple, DMG | P0 | M | Open (owner) | Ad-hoc signing today; Gatekeeper blocks downloads |
| M2 | `SMAppService` login item from a plist in the bundle; `AssociatedBundleIdentifiers` | P0 | M | Built, live check open | The app registers `Contents/Library/LaunchAgents/net.glaze.agent.plist` with `SMAppService.agent` (`GlazeCore/LoginService.swift`); an older `~/Library/LaunchAgents` install is removed first; outside a bundle it falls back to `service install`. Not yet seen in Login Items on a real Mac |
| M3 | Confirm on a clean Mac which binary needs Full Disk Access; fix the hint | P0 | S | Open | Needs real hardware |
| M4 | Runner: timeout and terminate on cancel | P1 | S | Done `5c31f77` | |
| M5 | `os.Logger` logging; keep decode errors | P1 | S | Done `5c31f77` | |
| M6 | Open Logs… opens the folder, not `logs/daemon.log` | P2 | S | Done `5c31f77` | |
| M7 | Strict-concurrency warnings (17), then Swift 6 tools | P2 | S + S | Warnings done `5c31f77`; Swift 6 tools open | |
| M8 | Sparkle 2 updates, one appcast for app and `bzclient` | P1 | M | Prototype | Settings › Updates runs the flow with release notes from `CHANGELOG.md`; signed feed on GitHub Releases; daemon restarted when its version differs; `release-update.sh`. Tried on a local feed. Shipping needs M1 (Full Disk Access is lost on ad-hoc updates), a production key and a release CI job ([app-updates.md](approach/app-updates.md)) |
| M9 | Settings window: Open at Login, Folders & Exclusions with a "what is excluded" view, pause durations | P1 | M | Partly done | A Settings window with a sidebar of backups, folders, recovery key and Remove Backup is built; Open at Login, the exclusions view and pause durations are open. Top community ask |
| M10 | Notifications: no backup in N days, Full Disk Access lost | P1 | S | Open | |
| M11 | Restore from another computer (read-only recovered backup) | P1 | M | Open | |
| M12 | Status polling → watch `daemon.json` with `DispatchSource` | P2 | S | Open | Cuts idle wakeups |
| M13 | Info.plist version from git tag; app icon | P2 | S | Open | |
| M14 | Localization (string catalog); frames that grow with Dynamic Type | P2 | M | Open | |
| M15 | Menu actions as hand-laid rows: move to a standard `Menu`/`List` | P2 | M | Open | Design call against AGENTS.md rule 2 |
| M16 | Window hiding via proxy delegate and `alphaValue = 0` → `openWindow` | P2 | S | Open | |
| M17 | Snapshot image diffs in CI; view-model tests for `GlazeUI` | P2 | M | Open | |
| M18 | Verify on real macOS 13–26, Intel and Apple silicon; live menu bar capture | P0 | M | Open | Never done |
| M19 | Docs drift: `docs/apps/macos.md`, BackblazeKit README | P2 | S | Done `5c31f77` | Still says "Restore a File…": `docs/apps/client-apps.md`, `apps/mocks/README.md` |

### Windows app

Plan: [windows-app.md](approach/windows-app.md). WinUI 3 in C# on .NET 10, the Rust daemon as a
LocalSystem service (decided 2026-12-12), signed MSI. These follow the Mac; none blocks it.

| # | Item | Priority | Complexity | Status | Notes |
|---|---|---|---|---|---|
| W1 | Groundwork: data dir `C:\ProgramData\Glaze` with ACLs, DPAPI sealing, OneDrive placeholders never hydrated, Windows e2e scenarios (locked file, long path, junction loop, placeholder) | P2 | M | Open | Needs P2 (Windows CI green) first |
| W2 | Service: `bzclient daemon --service` (`windows-service` crate), `status.json`, control codes for pause/resume/Back up now, `service install`, service tests as a standard user | P2 | M | Open | The smaller service: no full pipe ([windows-app.md](approach/windows-app.md#the-smaller-service)) |
| W3 | `apps/glaze-windows`: `Glaze.Core` and the tray flyout, menu, tooltip and toast from fixtures | P2 | M | Open | Can start now, alongside W1 and W2 |
| W4 | Takeover and setup on Windows through UAC (`inherit`, `signin --json`, recovery key, folders) | P2 | M | Open | |
| W5 | Release: WiX MSI x64 and ARM64, WinSparkle, SignPath signing, winget | P2 | M | Open | Needs a `LICENSE` file and P4 |
| W6 | VSS for locked files | P2 | L | Open | Capture when the official client takes snapshots first |
| W7 | App window: Overview, Restore over a restore-only pipe, Activity, Settings | P3 | L | Open | |

### Supporter licenses

Plan: [licensing.md](approach/licensing.md). Psss is the maker, and one license system serves
every Psss app (a token lists the apps it covers). Voluntary $9/year Personal and $18/year Family
licenses, nothing enforced. Stripe Managed Payments takes payments (Stripe is the merchant of
record); a Cloudflare Worker issues Ed25519-signed tokens the app checks offline; Polar.sh is
the fallback if our account can't use Managed Payments.

| # | Item | Priority | Complexity | Status | Notes |
|---|---|---|---|---|---|
| L1 | Token format, signing key, `conformance/license/` vectors, Swift verifier and state machine | P2 | S | Built | TypeScript verifier and `npm run keygen` in `apps/license-server`; Swift verifier, states and controller in `GlazeCore`; both pass `conformance/license/v1.json`. No production key yet |
| L2 | `apps/license-server`: Worker, D1, Stripe adapter with Managed Payments, `/buy`, `/thanks`, webhook, email | P2 | M | Built, not deployed | 83 tests in `workerd` with a fake Stripe, email and rate limiters; per-IP rate limits on `/recover`, `/manage`, `/buy` and `/v1/refresh`; emails link to the https `/license` page; optional display fields in the token. Deploying needs a domain (`my.psss.app`), Managed Payments approved for our Stripe account and the setup in its README |
| L3 | macOS Settings › License, `glaze://license` URL scheme, refresh, menu line; mocks | P2 | M | Built, not run end to end | Pane with inline entry, menu line, daily refresh, snapshots and mocks; 39 license tests. A `glaze://` link is added at once when no license counts and asks before replacing a supporter or ended one; Check License reports its result; Use a Different License… replaces a stored license. The `glaze://` link and refresh against the local server (`make license-dev`) are untested in a built app |
| L4 | `/recover` and `/manage` email links | P2 | S | Built | In L2 |
| L5 | Polar adapter, only if Managed Payments isn't available to us | P3 | M | Open | Fallback; nothing else in the plan changes |
| L6 | `psss-license` Rust crate and `bzclient license status --json` for Windows | P3 | S | Open | |

### Proof, process and repo

| # | Item | Priority | Complexity | Status | Notes |
|---|---|---|---|---|---|
| P1 | Side-by-side benchmark against the official client (24 h idle CPU, RSS, wakeups, energy) | P1 | M | Open | The headline claim; Reddit asked for it |
| P2 | CI green on every job, Windows included; protect `main`; land through PRs | P0 | M | Open | 0 of the last 40 runs passed; Windows Rust tests paused |
| P3 | Track this roadmap in GitHub issues with milestones | P2 | S | Open | This file moved to `docs/roadmap.md` and is tracked |
| P4 | Releases: version tags, changelog, signed artifacts from CI | P1 | M | Open | |
| P5 | Repo hygiene: 7.8 GB of worktrees, stray `backend/` and `client-ts/`, duplicate `docs/plans/` | P3 | S | Open | |
| P6 | Pin the toolchain (`rust-toolchain.toml`) | P3 | S | Done `15da14b` | |

### Self-hosted server (secondary)

| # | Item | Priority | Complexity | Status | Notes |
|---|---|---|---|---|---|
| S1 | Server side of the modern envelope (E7) | P1 | M | Open | |
| S2 | Split `apps/server` from `apps/emulator`; delete the stand-in `bzformat.ts` | P3 | M | Open | |
| S3 | Pack scrub, health endpoint, server backup recipe | P3 | M | Open | Before anyone uses it as their only copy |
| S4 | BackblazeKit frozen; UniFFI dropped until iOS work starts | P3 | S | Open | The CLI boundary stays |

### Community asks without a plan yet

- **RAM and CPU proof**: P1 above.
- **Exclusions by folder name in the UI**: M9.
- **A "Back up now" that always does something visible**: E6.
- **Recovery that never means wiping the backup**: `recover` and `takeover` exist; reach them from the app (M11).

### Issues

| Issue | State | Roadmap |
|---|---|---|
| [#1](https://github.com/kasparsd/glaze/issues/1) Index retention | open | E8 |
| [#2](https://github.com/kasparsd/glaze/issues/2) Resumable uploads | built (`cc3ccdf`); close when confirmed | E9 |
| #3–#8 | closed, not planned | #4 "show what's excluded" is now M9 |

---

## Earlier: review fixes, conformance, drives/verify, engine orchestration

**Implemented.** See [handoff.md](plan/handoff.md) for commits, validation, and the
Rust 1.80 dependency blocker. The sections below preserve the original scope.

---

## Chunk 1: Fix Review Regressions, Qualify Docs, and Commit Initial Improvements

### Scope
1. **Fix `Option::is_none_or` MSRV regression (`packages/bzengine/src/excludes.rs`):**
   - Workspace `rust-version = "1.80"` in `Cargo.toml` predates `Option::is_none_or` (stabilized in 1.82).
   - Replace every `.is_none_or(...)` with `.map_or(true, ...)` so `cargo clippy --workspace --all-targets -- -D warnings` passes under MSRV 1.80 rules.
2. **Fix upload queue ordering (`packages/bzengine/src/index.rs`, `packages/bzengine/src/upload.rs`, `packages/bzengine/tests/engine.rs`):**
   - Remove `Index::interrupted_multi_chunk_paths`: `UploadJob::plan` always starts files at byte offset `0` with fresh `fileId`s, and `c.sealed_key != f.version_key` falsely matches historical chunks from older completed versions after a file is edited again.
   - Keep the clean, accurate ordering in `upload::pending_files`: promote one smallest pending file per distinct drive first, then order remaining files by `(stat.size ASC, path ASC)`.
   - Update the test in `packages/bzengine/tests/engine.rs` to test smallest-first ordering and multi-drive lead promotion without claiming mid-file resumption.
3. **Fix TypeScript MFA loop early termination (`packages/protocol-ts/src/production.ts`):**
   - In `b2PresentCredentials`: if `challenge != null` (the server issued another challenge and `json.isAuthenticated` is `false`), `isAuthenticated` MUST be `false` even if `clientToken` is non-null:
     `isAuthenticated: challenge == null && (Boolean(json.isAuthenticated) || clientToken != null)`.
   - Check `packages/bzkit/src/live_client.rs` and `packages/BackblazeKit/Sources/BackblazeKit/API/LiveClient.swift` for the same invariant (`out.is_authenticated = out.challenge.is_none() && (j["isAuthenticated"].as_bool().unwrap_or(false) || out.client_token.is_some())`).
4. **Fix `bzclient status --check` false positives (`packages/bzengine/src/index.rs`, `apps/bzclient/src/main.rs`, `apps/bzclient/tests/cli.rs`):**
   - `Index::last_backup_at`: only consider chunks belonging to a **completed** file version (`SELECT MAX(c.uploaded_at) FROM chunks c JOIN files f ON f.path = c.path WHERE f.state = 1 AND f.version_key = c.sealed_key AND c.uploaded_at > 0`). A single acknowledged chunk of an incomplete multi-chunk file must NOT produce a `last backup` timestamp.
   - In `status()`:
     - When `backblaze` is true (`ctx.targets_backblaze()`), hold condition `unverified` (`Backblaze destination: pod acknowledgement confirms transport only; restore is unverified`) so `status --check` never reports false backup health on an experimental Backblaze target.
     - When `c.pending > 0`, hold condition `pending` (`{c.pending} file(s) pending upload`).
     - When `c.uploaded == 0`, `stale` holds (`no completed backup recorded`).
   - Support `status --all --check`: when both `--all` and `--check` are passed, evaluate health conditions across every prefix (or hold `unregistered` if no prefixes exist) and exit `1` if any prefix has holding conditions.
5. **Qualify protocol & community docs (`docs/protocol/spec.md`, `docs/protocol/capture-log.md`, `docs/approach/backups-and-drives.md`, `docs/plan/community-report.md`):**
   - Explicitly state that the 999-file limit, ~30 MB batch threshold, and 15 MB / 100 MB / 10 MB cutoffs come from the 2020 architecture notes (`ski-epic.com`), not live wire enforcement tests.
   - State that the 2020 notes describe the purpose of the two combined sections in `bz_comb`, while the exact `bzx` and `bzy` byte boundaries and inner records remain unverified.
   - State that SMS 2FA was captured against production, while TOTP comes from public client code (`kyl191/bzdownloader`) and local emulator tests.
   - State in `backups-and-drives.md` and `community-report.md` that both the drive/volume name and `.bzvol/bzvol_id.xml` (`bzVolumeGuid`) matter when replacing a drive (`r/backblaze` `qxo8mh`), and that the 90 TB report reflects customer outreach while the published Terms of Service grant discretion without a numeric threshold.
6. **Validation & Commit:**
   - Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npm run conformance`, and `swift test`.
   - Stage ONLY the protocol/engine/CLI files (never `apps/mocks/**` or `.claude/`) and commit in two logical commits:
     - `docs(protocol): clarify bz_done v5, bz_comb, and volume notes`
     - `feat(bzclient): add queue ordering, compound excludes, and status --check`

---

## Chunk 2: Expand Cross-Language Conformance Suite (`conformance/`)

### Scope
1. Expand `conformance/generate.ts`, `conformance/check-ts.ts`, `packages/bzkit/tests/conformance.rs`, and `packages/BackblazeKit/Tests/BackblazeKitTests/ConformanceTests.swift` so that `conformance/vectors/bzmany2-basic.json` (or additional vector sections inside it) tests:
   - Existing `bz_many_files_2` + `bzff32x` + `jamcrc32` positive vectors,
   - **`bzftp` framing vectors** (`bzftp001t_aaaaaabzftp002` + payload + `bzftpsha<40-hex-sha1>bzftpend`): positive encode/decode round-trip and negative tamper/truncation vectors verified across TS (`bzftp.ts`), Rust (`bzkit::bzftp`), and Swift (`BzFtp.swift`),
   - **Negative `bz_many_files_2` / `bzff32x` vectors** (truncated batch, wrong magic, `totalSize` mismatch, corrupted `indexSha1`, corrupted `JAMCRC`, missing `0x71` terminator, oversized `count`) that TS, Rust, and Swift decoders must all reject.
2. **Validation & Commit:**
   - Run `node conformance/generate.ts`, `npm run conformance`, `cargo test --workspace`, `swift test`, and `cargo clippy --workspace --all-targets -- -D warnings`.
   - Commit: `test(conformance): add bzftp and negative decoder vectors`

---

## Chunk 3: First-Class Drives Table, Offline `bzclient verify` Audit, State-Transition Alerts & `--backup` Alias

### Scope
1. **Drives persistence in `index.sqlite` (`packages/bzengine/src/index.rs`, `packages/bzengine/src/scan.rs`):**
   - Add `drives(id TEXT PRIMARY KEY, label TEXT NOT NULL, root TEXT NOT NULL, stable INTEGER NOT NULL, last_seen INTEGER NOT NULL)` table in `Index::init`.
   - During `scan`, record/update the `Drive` (`DriveCache::drive_of`) for each scanned root/file with `last_seen = now`.
   - Add `Index::drives(&self) -> Result<Vec<StoredDrive>>` returning known drives ordered by `root`.
   - Show known drives in `bzclient status` and flag `drives` in `status --check` if any recorded drive's root is missing or `last_seen` exceeds `--max-drive-absence-days` (default `7`).
2. **Offline `bzclient verify` command (`packages/bzengine/src/ scan.rs` or `verify.rs` + `apps/bzclient/src/main.rs`):**
   - Add `bzengine::verify` (and `bzclient verify [paths...] [--check-sha1]`): walks the target paths (or recorded prefix sources) with the active exclusion rules without mutating the index or uploading.
   - Reports counts of `verified` (uploaded and stat matches, plus SHA-1 matches when `--check-sha1` is set), `pending`, `rejected`, `untracked` (on disk but not in index), `modified` (stat or SHA-1 differs from uploaded record), `excluded`, and `unreadable`.
   - Exits `0` only when all non-excluded files are `verified` and `unreadable == 0`; exits `1` otherwise.
3. **State-transition alerting on `status --check` (`--notify-cmd <cmd>`):**
   - When `--notify-cmd <cmd>` is passed to `status --check`, persist `<prefix_root>/sent.<condition>` files:
     - When a condition holds and `sent.<condition>` does not exist, invoke `<cmd> "<prefix>: <COND> -- <detail>"` (only writing `sent.<condition>` if the command exits `0`).
     - When a condition no longer holds and `sent.<condition>` exists, invoke `<cmd> "<prefix>: RESOLVED: <COND> (was: <prev>)"` (removing `sent.<condition>` if the command exits `0`).
4. **`--backup` CLI flag with `--prefix` alias (`apps/bzclient/src/main.rs`):**
   - Support `--backup <name>` (`visible_alias = "prefix"`, `env = "BZCLIENT_PREFIX"`) as the primary flag name per `docs/approach/backups-and-drives.md` §5.1 while keeping `--prefix` working identically for all existing callers and tests.
5. **Validation & Commit:**
   - Add CLI and engine tests in `packages/bzengine/tests/engine.rs` and `apps/bzclient/tests/cli.rs`.
   - Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
   - Commit: `feat(bzclient): add drives table, verify command, and alert hooks`

---

## Chunk 4: Extract Engine Orchestration Module (`packages/bzengine/src/app.rs`)

### Scope
1. Extract reusable health-check and upload-pipeline types out of `apps/bzclient/src/main.rs` into `packages/bzengine/src/app.rs` (exported as `bzengine::app`):
   - `HealthCondition`, `HealthReport`, `evaluate_health(...)`, and `human_age(secs: i64)` so health evaluation is testable in `bzengine` and reusable by daemon/GUI consumers.
   - `PassEvent` / `seal_pipeline(job: UploadJob, failed: Arc<Mutex<HashSet<usize>>>)` helper encapsulating the bounded-channel background sealer thread so `apps/bzclient/src/main.rs` is thinner and cleaner.
2. **Validation & Commit:**
   - Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npm run conformance`, `swift test`, and `node e2e/bzclient-emulator.ts`.
   - Commit: `refactor(bzengine): extract health evaluation and sealer pipeline`
