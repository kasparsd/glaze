# Backblaze Personal Backup security review

12 December 2026 · Glaze at `d06dbc6` · pre-release assessment

**Keep an independent, versioned copy of important files.** Glaze has demonstrated small restores. The evidence still leaves gaps around long-term retention, recovery after deletion and large files. Fix multipart recovery and local restore safety before recommending Glaze for a user's only copy.

This review covers the documented captures, Rust client and local emulator. The production restore tests below used the disposable capture account and the existing debug client. Other production evidence comes from repository documentation. No production authorization bypass or tampering tests were performed. Priority reflects potential harm and the conditions required. No account compromise or permanent server-side loss was demonstrated.

## High priority

### Confirmed on production — a failed restore leaves part of a file under its final name

On 12 December, normal sign-in through `tools/glaze-restore-env` listed six computers. Using the existing test Mac profile to select its computer, I ran `restore-account` into separate empty private temporary folders. Original fixtures were unchanged. The client sends restore statistics. No backup uploads or deletions were requested.

| Selection | Observed outcome |
| --- | --- |
| Both fixtures below | Exit 1. Small file absent. Large output differed from source and had the same SHA-256 as the partial output below. |
| `small/catalog-check.txt` alone | Exit 0. All 43 bytes matched with `cmp`, including a separate match on millisecond modification time. |
| `large/random-200m-kill.bin` alone | Exit 1. A 10,485,760-byte file appeared at the final path with the source timestamp. It exactly matched the first of 20 source parts. The original is 209,715,200 bytes. There were 19 existing-path errors and a vault refusal. |

The [candidate loop](../../apps/bzclient/src/restore_account.rs#L218) treats each candidate as a complete file. [Per-candidate verification](../../apps/bzclient/src/restore_account.rs#L305) can succeed for one part. A user or downstream application could mistake this truncated file for recovered data despite the command failing. The test does not establish server-side corruption or loss of the remaining parts. The vault refusal and mixed-selection behavior need separate investigation.

**Release blocker.** Until assembly is supported, detect multipart selections before writing and fail clearly. Confirm ordering, completion records and request grouping against an official Restore App capture. Stage all parts privately, verify completeness and total size, then commit once. Test mixed selections and interrupted restores. Repeat the production comparison before claiming support.

### Host installation data can confer write access

The [host sync capture](../protocol/spec.md#8-the-official-clients-local-state) and [production checks P2 and P12](protocol-parity.md#production-results-2026-12-11) show that an existing installation can resume writes without a fresh account login. The host identifier and public encryption key travel in the request, with additional inheritance state required in some cases. A public key can be copied and supplies no cryptographic proof that the original device is present.

A leaked installation archive or diagnostic bundle could let another writer publish changes under the same computer. P21 shows that legitimate deletion records change the visible file count. Whether conflicting writes would displace recoverable history is unknown. This evidence establishes neither read access nor an account-wide 2FA bypass.

Treat the combined host profile as a credential. Restrict access to local state, exclude it from support exports and warn about concurrent writers during takeover. Ask Backblaze privately about write scope, revocation after device loss and stale-writer protections. Avoid promising that a password reset invalidates a copied profile.

**Status (12 December 2026, partly addressed).** Done: every file and directory Glaze creates in the state directory is owner-only (`0700` / `0600`, `bzengine::perm`); opening a backup checks the profile and fixes and reports anything looser; `inherit` and `takeover` print a warning against running the official client and Glaze (or two copies of a profile) on one computer; the text `status` shows only a short host-id prefix; no command exports the profile, and `status --json` carries no key, host id, token or catalog. Not done: on Windows no ACL is set or checked (state under `%USERPROFILE%` inherits that folder's ACL); Glaze cannot detect a second writer on another computer; the questions for Backblaze (write scope, revocation, stale-writer protection) are still open. See "Security" in [apps/bzclient/README.md](../../apps/bzclient/README.md).

### A restore can destroy a pre-existing local file

[Account restore](../../apps/bzclient/src/restore_account.rs#L279) checks the final name, downloads and verifies bytes, then writes a predictable sibling with a replacement extension. Restoring `report.pdf` can truncate an existing `report.bzrestore-part` and rename it away. This needs only a name collision. Existing directory links can also redirect writes outside the chosen folder. The initial existence check cannot prevent a concurrent replacement.

Use a new private restore folder until fixed. Create unique, exclusive temporary files under a verified directory handle, reject link traversal and commit without replacement. Set timestamps through the file handle. Require regression tests for existing siblings, linked parents, concurrent destinations and interrupted restores on each platform.

### Recovery confidence exceeds the evidence for some workloads

[Production P7, P10, P16, P17, P21 and R8](protocol-parity.md#production-results-2026-12-11) distinguish resumed uploads from byte-verified downloads. The earlier documented restore successes involve 40–43 byte files. The deletion check measured a drop in active files. It did not recover a deleted version. The 30-day check is due 10 January 2027.

Before relying on retention, recover a deleted version, an older edited version and a resumed multipart file on an isolated test computer. Compare against independently retained source hashes after the retention checkpoint and after switching clients. Show the last verified recovery separately from the last successful upload.

## Privacy and integrity boundaries

- **Provider access matters for sensitive files.** The [envelope and restore findings](../protocol/spec.md#6-restore-read-direction) and [Backblaze's key custody explanation](https://www.backblaze.com/computer-backup/docs/data-encryption-and-passphrases) agree that default backups are decryptable by Backblaze. A private encryption key (PEK) adds a user-held passphrase. The official restore code indicates the service receives it during recovery. The repo lacks a PEK wire capture and cannot verify server memory erasure. [Glaze account restore](../../apps/bzclient/src/restore_account.rs#L297) rejects sealed replies. Disclose this before takeover and verify an official recovery path. Users requiring provider-blind confidentiality should encrypt sensitive data locally and keep recovery keys separately.
- **Metadata can identify content.** The [catalog index](../../packages/bzkit/src/catalog.rs#L335) replaces paths with extensions but retains sizes, identifiers and SHA-1 values for whole files or parts. Someone with access to that index can compare known documents or infer file types. Full local logs contain paths. Keep catalogs and traces out of shared diagnostics. The evidence does not establish what every PEK configuration exposes.
  *Status (12 December 2026, partly addressed):* traces and errors no longer carry URL queries, userinfo, tokens or long token-like values (`bzkit::redact`), and the bzclient README says to keep the profile, catalogs and traces out of shared diagnostics. The catalog index is unchanged: it still holds sizes, identifiers and SHA-1 values, because it must match what the official client sends.
- **Checksums have a limited role.** The [wire envelope](../protocol/spec.md#3-bzff32x-chunk) uses CBC without a MAC and RSA PKCS#1 v1.5 key wrapping. Glaze compares restored size and SHA-1 with the service's candidate list. This catches accidental corruption but cannot independently authenticate both content and history if the same source supplies altered bytes and matching metadata. No practical decryption attack is established. Preserve Backblaze compatibility and use separately protected local manifests with modern hashes for recovery drills.
- **Restore diagnostics may disclose access URLs.** [Candidate downloads](../../packages/bzkit/src/live_client/restore.rs#L529) carry authorization in the query. [Transport errors](../../packages/bzkit/src/live_client.rs#L299) stringify the request error and its causes. A failed transfer could put a signed URL in a support log. Its lifetime and actual disclosure were not measured. Strip URLs before formatting errors and test with synthetic secret markers. Prefer interactive prompts over command-line passwords and codes.
  *Status (12 December 2026, addressed):* one helper, `bzkit::redact`, strips userinfo, query and fragment from every URL before an error or log is formatted (transport errors still name the cause: DNS, TLS, refusal). It also blanks token, cookie, password and similar fields and long token-like runs in reply bodies before they are truncated into errors, `BZCLIENT_UPLOAD_TRACE` lines and `Debug` prints (`UploadTarget`, `HostSession`). Tests inject a synthetic marker into URLs, headers and reply bodies and assert it never appears in an error, trace line or `Debug` text (`packages/bzkit/tests/no_secrets.rs`, plus unit tests next to the trace code). `--password`, `--code` and `--recovery-key` are marked discouraged, warn when typed (the value is never echoed) and have alternatives: the prompt, `--password-stdin` and the `BZ_*` environment variables. Not measured: signed URL lifetime and what the service logs.

## Local validation boundary

The [multipart emulator](../../apps/emulator/src/routes/live.ts#L102) models a matching registered key and checks seeded inheritance state. The [older control handler](../../apps/emulator/src/routes/control.ts#L89) has a different trust model. Its comment about host ID alone conflicts with P2. Keep these fixtures distinct and correct the comment before drawing conclusions from tests. A mock pass establishes client behavior against modeled rules only.

**Status (12 December 2026, addressed).** The comment in `control.ts` now states the trust model: the legacy `sync_host_info` accepts an account token, or the host id together with the public key registered for the account; the host id alone is refused (it was accepted before, which contradicted P2). The comment also says a copied public key proves nothing about the device. `live.ts`, which also checks seeded inheritance state, remains a separate fixture. `apps/emulator/scripts/smoke.ts` asserts both refusals. The existing `upload_restore_stats` smoke step fails on this branch and on main alike and is unrelated.

### Local results on 12 December

A lower-cost subagent ran these synthetic loopback scenarios using the existing debug client. All three passed.

| Command | Evidence |
| --- | --- |
| `node e2e/run.ts inherit` | Synthetic official state resumed uploads, a mismatched key failed, and the original test key decrypted the upload. |
| `node e2e/run.ts restore-seeded` | Selected folder bytes and modification time matched. The modeled expired-license host also restored. |
| `node e2e/run.ts backup-restore-recovery` | Matching host key obtained a write token without an account Authorization header. Missing and wrong keys failed. Cross-host chunk reads failed. Version recovery and catalog retry passed, including an intentional filesystem failure. |

These scenarios did not exercise the local temporary-file collision, signed URL disclosure, PEK recovery or real retention periods. The profile recovery scenario includes self-hosted behavior and cannot establish Backblaze's recovery guarantees.
