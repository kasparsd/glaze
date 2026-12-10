# Glaze implementation handoff

The four roadmap chunks are implemented in the existing Rust, TypeScript, and
Swift codebase.

| Scope | Commit |
|---|---|
| Protocol and drive evidence | `dc3ca4f` |
| Shared `bzftp` and malformed batch and chunk vectors | `e58f2f9` |
| Pending MFA challenge handling | `752ff2e` |
| Smallest-first per-drive upload order and compound exclusions | `70b0e92` |
| Completed-version status, drive inventory, offline audit, transition alerts, and shared engine orchestration | `9077370` |

`bzclient verify` audits supplied paths or recorded sources using the existing
index. `status --all --check` evaluates each prefix and can run a notification
hook on condition changes. `--backup` selects the local backup and `--prefix`
remains available. Within `recover`, the subcommand's existing `--backup` flag
selects the remote source.

## Validation

- Rust workspace tests, formatting, strict Clippy, TypeScript conformance and
  type checks, Swift BackblazeKit tests, and the loopback emulator E2E passed.
- A locked check with Rust 1.80.1 could not build the existing dependency
  graph. The first failure was `base64ct 1.8.3`, whose manifest requires
  Edition 2024. The workspace passed on the installed stable toolchain.

## macOS takeover work (2026-12-08)

Goal: a standalone Mac client that replaces the official Backblaze app for one
household Mac.

| Scope | Commit |
|---|---|
| One engine (`bzengine`); TypeScript client kept | `0b24bc7`, `e9b8d13`, `6b5ff68` |
| Daemon, `status --json`, pause/resume, launchd/systemd service | `afaa39c` |
| `signin --json` setup protocol and canonical source paths | `4b90d9b`, `297a9ac` |
| Glaze for macOS: menu bar app, in-app setup, health states | `29ab478`, `b8aacdc`, `3497845`, `210a3f7` |
| Incremental, throttled recovery catalog | `a420906` |
| Review fixes: resilient sources, machine id/takeover, permanent file ids, durable SQLite + pack server | `89dbb0a` |
| Restore Files window: deleted files and older versions | `c4d7030` |
| Standard SwiftUI components, universal build back to macOS 13 | `b9abb7d` |
| UI rule: platform components and Apple HIG (`AGENTS.md`) | `a92c28a`, `c2b7130` |
| Mocks synced with the implementation | `000f324` and the macOS commits above |
| Benchmarks | `e7ef19b`, `eef916d` |

All gates passed at `b9abb7d`: Rust fmt/clippy/tests, TypeScript conformance,
protocol, typecheck and emulator tests, the loopback E2E, and 121 Swift tests.

### Open

- **Destination decision.** Glaze is standalone only against a glaze server
  today. On a Backblaze destination it still needs the official app, because
  Glaze doesn't publish the native file-list catalog (bz_done/bzcomb), and
  Backblaze has nowhere to store the Glaze recovery catalog. Choose between
  "glaze server only" (remove Backblaze from the app) and "Backblaze takeover"
  (build both, then run
  [backblaze-takeover-verification.md](../approach/backblaze-takeover-verification.md)
  with a real account).
- **Restore stays in the one app** (decision in
  [macos-app.md](../approach/macos-app.md#decision-one-app-for-backup-and-restore)). Next:
  - **Restore from another computer:** a setup path that signs in, runs `recover`
    and opens Restore Files without registering a computer, starting the daemon or asking for
    Full Disk Access. The recovered backup stays read-only until `takeover`. Needs a
    read-only recovered state in `bzclient`, the setup flow in the app, and the matching mock.
  - **Prepared Backblaze restores:** list web-created restores (`restoreinfo`) in
    Restore Files and download their signed `b2_url` ZIPs. Needs `bzclient` commands for
    listing and downloading, the window section and the matching mock.
- **Not yet verified on hardware:** a live menu bar capture, and runs on real
  macOS 13 to 26 and on Intel Macs (Rosetta smoke tests only).
- **Owner-only:** Developer ID signing and notarization, an always-on glaze
  server with an offsite copy, and the target Mac's model and macOS version.

## Open protocol work

Native Backblaze catalog publication and byte-exact restore of a Glaze upload
are outside this roadmap. Production compatibility still needs evidence for the
native record semantics and section boundaries, plus verification of an actual
upload and restore.

The roadmap is tracked at [docs/roadmap.md](../roadmap.md). Both copies of the community report
under `docs/plan/` and `docs/plans/` are local planning files.
