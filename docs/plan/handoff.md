# Glaze implementation handoff

The implementation checkpoint is `fcef897` (`docs: clarify Backblaze protocol coverage`). Chunk 1 changes are in the working tree and still need review and final validation. The previous run stopped when OpenCode Go returned HTTP 429 for its weekly quota. Chunks 2–4 did not start.

This handoff is tracked. `docs/plan/roadmap.md` and both copies of `community-report.md` under `docs/plan/` and `docs/plans/` are local and gitignored. To resume in another checkout, bring those files and the in-scope working-tree diff. Preserve the existing `apps/mocks/` and `.claude/` changes when staging implementation work.

## Chunk 1 review

- **Backup status.** `status --all --check` checks all prefixes. Completed-version matching prevents a lone acknowledged chunk from counting as a completed backup. Regression tests cover both cases. Review when the CLI reports `pending` or Backblaze reports `unverified` before committing. A transport acknowledgment alone cannot establish recoverability.
- **Rust compatibility.** The exclusion code uses `map_or` in place of `is_none_or` to support the declared Rust 1.80 minimum. Strict Clippy passed on the installed toolchain. A Rust 1.80 build is still pending.
- **Upload order.** The queue promotes one smallest file per detected drive, then sorts remaining work by size and path. Retries restart at byte zero. Review the upload and engine test diffs together.
- **MFA.** The Rust, TypeScript, and Swift live clients have updated challenge guards. A Rust mock regression covers a response that has both a token and a pending challenge. Recheck the TypeScript and Swift behavior on the final diff.

## Remaining work

1. Review the current diff and finish qualifying the evidence in `docs/protocol/spec.md`, `docs/protocol/capture-log.md`, `docs/approach/backups-and-drives.md`, and both local copies of `community-report.md`. Check the report's caveat when describing historical sizing hints, exact `bzx` and `bzy` boundaries, `.bzvol` and volume-name behavior, and enforcement anecdotes.
2. Run `cargo fmt --all`. At the last checkpoint, `cargo fmt --check` flagged `main.rs`, `cli.rs`, `excludes.rs`, and `scan.rs`. At that same checkpoint, `git diff --check`, strict Clippy, and `cargo test --workspace` passed, with 82 Rust tests. Rerun those checks after formatting and review. Rerun TypeScript conformance and type checks, Swift tests, and a freshly built loopback E2E. Earlier passes for those suites predate the partial fixes.
3. Commit reviewed protocol documentation, auth, and engine/CLI changes in logical groups after validation.
4. Resume the local roadmap with shared fixtures (Chunk 2), then drive inventory, offline audit, transition alerts, and aliases (Chunk 3), then orchestration extraction (Chunk 4). Implementation and validation are pending for all three chunks.

Native Backblaze catalog publication and byte-exact restore of a Glaze upload remain outside the scope of the four chunks. Production compatibility still needs evidence for the native record semantics and section boundaries, plus verification of an actual upload and restore.
