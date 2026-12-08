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

## Open protocol work

Native Backblaze catalog publication and byte-exact restore of a Glaze upload
are outside this roadmap. Production compatibility still needs evidence for the
native record semantics and section boundaries, plus verification of an actual
upload and restore.

The roadmap and both copies of the community report under `docs/plan/` and
`docs/plans/` are local planning files.
