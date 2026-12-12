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

**Status (12 December, restore-safety branch): refused cleanly, assembly not implemented.** No capture holds a large file's candidate list (the only restore captures are one 40-byte file, spec §6), so ordering, the completion record, the total size and a whole-file hash are UNKNOWN and assembly would be a guess. `restore-account` now groups the candidate list by path before writing anything. A path with several entries, or an entry whose chunk column is not a whole file's `k0_...`, is refused: `failed <path>: this file is stored in parts (N entries in the restore list); multipart restore is not supported yet (nothing was written for it)`. No part, temporary file or directory is created, the statistics report it as failed and the exit code is 1. Whole files in the same selection still restore.
- **Why the small file was lost (probable cause, not confirmed on production).** The client called `load_tree` of folder `0` with `reload: true` once per named path, but the official app does so once, when it opens the tree. The selection lives in the server session, so a reload after the first tick very likely dropped it, leaving only the last path selected. That matches the run: small file first, large file second, only the large one restored. The client now reads the root once per run and stops if the selected-file count ever shrinks. The emulator models the reload as clearing the selection, so the e2e scenario `restore-multipart` fails on the old behaviour; the real server's behaviour is the part that needs the production check.
- **The vault refusal (hypothesis).** The large-file run listed 19 existing-path errors, one success and one vault refusal. That adds up to 21 candidates for 20 parts: one extra entry that the vault refuses, listed before the first part (the refusal needs a name that did not yet exist). A reassembly record (`!`, `k1_n<count>`, whole-file size) listed beside the parts would fit, since its fguid is not a stored object. Not captured. The refusal rule above covers it either way.
- **Capture that would settle it.** The official Restore App (`bzrestore.exe`, any recent version) restoring one file over 100 MiB (a 120 MiB random file is enough) from a computer whose backup holds it, with the flows saved: the `candidate_list.txt` lines (columns 4, 5, 6, 9, 10 per line: fileId, chunk, fguid, size, path; the order, whether a `k1` line is present), every `download_b1_files_from_vault` request (one fguid or several per call) and the final file's SHA-1 against the source. A second run selecting this file and a small one together settles the mixed-selection grouping.

**Production check (12 December, after the fix).** `restore-account` selected `small/catalog-check.txt` and `large/random-200m-kill.bin` together on the same computer. The small file restored with a matching SHA-1. The large file was refused with 21 entries in the list, nothing was written for it, nothing else was left in the folder and the exit code was 1. So the lost small file is fixed, and the list holds one entry more than the 20 parts; what that entry is stays unconfirmed. The overwrite and link cases were tested locally only.

**Large files (12 December, later).** The production list of the 200 MiB file showed the shape: a header `k1_n00014` with the total size and 20 `k5_n` part lines whose SHA-1s match the source (spec §6). This settles the extra entry and replaces the capture proposed above. `restore-account` now assembles such files into a temporary file and publishes it only when every part and the total size check out. Verified against the emulator; a production restore of the large file is still to be run.

### Host installation data can confer write access

The [host sync capture](../protocol/spec.md#8-the-official-clients-local-state) and [production checks P2 and P12](protocol-parity.md#production-results-2026-12-11) show that an existing installation can resume writes without a fresh account login. The host identifier and public encryption key travel in the request, with additional inheritance state required in some cases. A public key can be copied and supplies no cryptographic proof that the original device is present.

A leaked installation archive or diagnostic bundle could let another writer publish changes under the same computer. P21 shows that legitimate deletion records change the visible file count. Whether conflicting writes would displace recoverable history is unknown. This evidence establishes neither read access nor an account-wide 2FA bypass.

Treat the combined host profile as a credential. Restrict access to local state, exclude it from support exports and warn about concurrent writers during takeover. Ask Backblaze privately about write scope, revocation after device loss and stale-writer protections. Avoid promising that a password reset invalidates a copied profile.

### A restore can destroy a pre-existing local file

[Account restore](../../apps/bzclient/src/restore_account.rs#L279) checks the final name, downloads and verifies bytes, then writes a predictable sibling with a replacement extension. Restoring `report.pdf` can truncate an existing `report.bzrestore-part` and rename it away. This needs only a name collision. Existing directory links can also redirect writes outside the chosen folder. The initial existence check cannot prevent a concurrent replacement.

Use a new private restore folder until fixed. Create unique, exclusive temporary files under a verified directory handle, reject link traversal and commit without replacement. Set timestamps through the file handle. Require regression tests for existing siblings, linked parents, concurrent destinations and interrupted restores on each platform.

**Status (12 December, restore-safety branch): fixed on macOS and Linux, Windows written but not run.** `apps/bzclient/src/restore_write.rs` stages every restored file as `.bzrestore-<16 random hex>.tmp` in the destination directory, created exclusively (`O_CREAT|O_EXCL|O_NOFOLLOW`; `create_new` on Windows), so no existing file is touched whatever its name. On Unix each directory below `--to` is opened with `openat(O_NOFOLLOW)` from the previous handle, so a link is refused and a directory swapped for a link mid-restore cannot redirect the write (`--to` itself may be a link). The modification time is set through the open handle, then the file is published with `linkat`, which fails if the name exists (a no-replace rename where the filesystem has no hard links), so a name created during the restore is never overwritten and the file fails. A staged file that is dropped before the commit is removed, so an interrupted restore leaves nothing under the final name. Windows uses `create_new`, a `symlink_metadata` check that rejects every reparse point (junctions included) and `MoveFileExW` without replace; there the check and the use of a directory are separate steps, so a directory swapped in between is a residual race. The Windows build was not compiled here (the target is not installed). Regression tests: unit tests in `restore_write.rs` (existing sibling, existing final file, dangling link at the final name, linked parent, `--to` as a link, name created mid-restore, interrupted restore, unsafe components) and the e2e scenario `restore-multipart` through the real client (sibling, existing final, symlinked parent, cut download).

### Recovery confidence exceeds the evidence for some workloads

[Production P7, P10, P16, P17, P21 and R8](protocol-parity.md#production-results-2026-12-11) distinguish resumed uploads from byte-verified downloads. The earlier documented restore successes involve 40–43 byte files. The deletion check measured a drop in active files. It did not recover a deleted version. The 30-day check is due 10 January 2027.

Before relying on retention, recover a deleted version, an older edited version and a resumed multipart file on an isolated test computer. Compare against independently retained source hashes after the retention checkpoint and after switching clients. Show the last verified recovery separately from the last successful upload.

## Privacy and integrity boundaries

- **Provider access matters for sensitive files.** The [envelope and restore findings](../protocol/spec.md#6-restore-read-direction) and [Backblaze's key custody explanation](https://www.backblaze.com/computer-backup/docs/data-encryption-and-passphrases) agree that default backups are decryptable by Backblaze. A private encryption key (PEK) adds a user-held passphrase. The official restore code indicates the service receives it during recovery. The repo lacks a PEK wire capture and cannot verify server memory erasure. [Glaze account restore](../../apps/bzclient/src/restore_account.rs#L297) rejects sealed replies. Disclose this before takeover and verify an official recovery path. Users requiring provider-blind confidentiality should encrypt sensitive data locally and keep recovery keys separately.
- **Metadata can identify content.** The [catalog index](../../packages/bzkit/src/catalog.rs#L335) replaces paths with extensions but retains sizes, identifiers and SHA-1 values for whole files or parts. Someone with access to that index can compare known documents or infer file types. Full local logs contain paths. Keep catalogs and traces out of shared diagnostics. The evidence does not establish what every PEK configuration exposes.
- **Checksums have a limited role.** The [wire envelope](../protocol/spec.md#3-bzff32x-chunk) uses CBC without a MAC and RSA PKCS#1 v1.5 key wrapping. Glaze compares restored size and SHA-1 with the service's candidate list. This catches accidental corruption but cannot independently authenticate both content and history if the same source supplies altered bytes and matching metadata. No practical decryption attack is established. Preserve Backblaze compatibility and use separately protected local manifests with modern hashes for recovery drills.
- **Restore diagnostics may disclose access URLs.** [Candidate downloads](../../packages/bzkit/src/live_client/restore.rs#L529) carry authorization in the query. [Transport errors](../../packages/bzkit/src/live_client.rs#L299) stringify the request error and its causes. A failed transfer could put a signed URL in a support log. Its lifetime and actual disclosure were not measured. Strip URLs before formatting errors and test with synthetic secret markers. Prefer interactive prompts over command-line passwords and codes.

## Local validation boundary

The [multipart emulator](../../apps/emulator/src/routes/live.ts#L102) models a matching registered key and checks seeded inheritance state. The [older control handler](../../apps/emulator/src/routes/control.ts#L89) has a different trust model. Its comment about host ID alone conflicts with P2. Keep these fixtures distinct and correct the comment before drawing conclusions from tests. A mock pass establishes client behavior against modeled rules only.

### Local results on 12 December

A lower-cost subagent ran these synthetic loopback scenarios using the existing debug client. All three passed.

| Command | Evidence |
| --- | --- |
| `node e2e/run.ts inherit` | Synthetic official state resumed uploads, a mismatched key failed, and the original test key decrypted the upload. |
| `node e2e/run.ts restore-seeded` | Selected folder bytes and modification time matched. The modeled expired-license host also restored. |
| `node e2e/run.ts backup-restore-recovery` | Matching host key obtained a write token without an account Authorization header. Missing and wrong keys failed. Cross-host chunk reads failed. Version recovery and catalog retry passed, including an intentional filesystem failure. |

These scenarios did not exercise the local temporary-file collision, signed URL disclosure, PEK recovery or real retention periods. The profile recovery scenario includes self-hosted behavior and cannot establish Backblaze's recovery guarantees.
