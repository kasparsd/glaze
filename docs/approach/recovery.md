# Recoverable backups: keys, catalog, recovery

**Problem.** Two defects, one fix.

1. **Losing the machine loses the backup.** The RSA private key lives only in
   `keys/pek_private.der`, and the index lived only on the machine. Nothing that could rebuild
   either is on the server. (Per-file keys now travel inside each chunk, sealed to the RSA key.
   Versions from before that kept theirs only in the index.)
2. **The server can decrypt everything.** The protocol's registration
   (`at_install_time_add_host`) escrows an RSA private key inline, and `signin` escrowed **the
   same key** that seals every per-file key. Whoever holds the server's state can unseal all
   file keys.

**Fix.**
- Split the escrow key from the data key.
- Wrap the data key with a **recovery key** only the user holds.
- Upload an **encrypted catalog, one segment per drive**, after each backup.
- A fresh machine signs in, picks a backup, enters the recovery key, and gets back an index
  it can restore from and keep backing up into.

**The `bz_done` log is separate.** Glaze also keeps the official backup log locally
([engine-design.md](engine-design.md#the-bz_done-log)). Recovery doesn't read it: the encrypted
catalog below is still what rebuilds an index. On a Backblaze destination the log goes up after each
pass as the official `bz_comb` (`bzengine::publish`), which is the only form it leaves the machine in:
it holds paths in the clear. A self-hosted backup doesn't upload it. Step 4 of
[protocol-parity.md](protocol-parity.md) moves recovery onto the log once the `inherit_backup_state_*`
download is built; until then recovery reads the encrypted catalog.

## 1. Key hierarchy (per backup)

| Key | What it is | Where it lives | Who can use it |
|---|---|---|---|
| **escrow key** E | RSA-2048, generated at `signin` | sent to the server in `at_install_time_add_host` (the protocol requires it); not kept locally | the server, and it unlocks nothing |
| **data key** D | RSA-2048; seals each chunk's AES-128 key and IV (PKCS#1 v1.5, the official envelope; older versions: OAEP-SHA1 in the index) | `keys/pek_private.der` (0600); on the server only inside the envelope | the client |
| **catalog key** C | 32 random bytes; AES-256-GCM key for catalog segments | `keys/catalog.key` (0600); on the server only inside the envelope | the client |
| **recovery key** R | 20 random bytes (160 bit), shown **once** at setup | the user's password manager or paper; nowhere else | the user |

Recovery key format: 32 base32 characters (RFC 4648 alphabet, no padding) in 8 groups of 4,
e.g. `ABCD-EFGH-…`. Input is case-insensitive and ignores spaces and dashes.

**Envelope** (server blob `envelope`, JSON):

```json
{"v":1, "hguid":"<24 hex>", "kdf":"hkdf-sha256", "alg":"A256GCM", "nonce":"<b64 12 bytes>", "ct":"<b64>"}
```

- `W = HKDF-SHA256(ikm = R, salt = utf8(hguid), info = "glaze/envelope/v1", 32 bytes)`.
- `ct = AES-256-GCM(W, nonce, plaintext, aad = "glaze/envelope/v1|" + hguid)`.
- `plaintext = {"data_keys":[<b64 PKCS#1 DER>, …], "catalog_key":"<b64>", "created":"<rfc3339>"}`.
  `data_keys[0]` is current; older keys remain so earlier versions stay restorable after a
  rotation.

A wrong recovery key fails GCM authentication. It never yields garbage keys.

## 2. Catalog: one encrypted segment per drive

Drives as in [backups-and-drives.md](backups-and-drives.md): `bzengine::drives::drive_of(path)`
gives `{id, label, root, stable}`, where `id` is `[a-z0-9-]+` (`uuid-…` for a stable volume
identity, `mnt-…` from the mount point otherwise).

Server blob `catalog/<drive id>`:
`nonce(12) ‖ AES-256-GCM(C, nonce, deflate(json), aad = "glaze/catalog/v1|" + hguid + "|" + drive_id)`.

```json
{"v":1, "drive":{"id":"…","label":"Macintosh HD","root":"/"},
 "next_file_id": 1765200000000123,
 "files":[{"p":"Users/me/notes.txt", "size":18, "mtime_ns":…, "sha1":"<hex>",
           "chunks":[{"fid":"<16 hex>","i":0,"off":0,"len":18,"sk":"<b64 version key>","cs":"<hex>",
                      "fg":"<batch fguid>","cvt":"…","at":…}]}]}
```

- Each file is listed at its last completed upload. A pending or rejected replacement
  leaves the completed version in the catalog.
- `p` is relative to the drive root (forward slashes). The absolute path on recovery is
  `drive.root` joined with `p`. When the indexed path isn't lexically under the root, `p` is the
  absolute path instead (macOS firmlinks: `/Users/…` lives on the volume mounted at
  `/System/Volumes/Data`).
- `next_file_id` is the index's counter, so a recovered backup never hands out a fileId twice
  for a new path. A new version of a path reuses its fileId on purpose; the server stores chunks
  by `(hguid, fileId, stamp)`, where the stamp is the upload's 14-digit timestamp.
- A chunk entry carries `ts`, the stamp, when it has one. Entries from before the stamp have none
  and are fetched without a timestamp.
- A segment always lists its whole drive (the format has no deltas), but a publication rewrites
  only the drives that changed; see "Publication" below. Because clean drives keep the
  `next_file_id` they were published with, a segment's value can be older than the index's.
  Recovery takes the largest `next_file_id` across segments, and every publication rewrites at
  least one segment, so the maximum is always the newest.

### Publication

- **Per-drive dirty marker.** The index records the drive of each completed file
  (`files.drive`). Committing an uploaded file marks its drive dirty (`catalog_dirty`) and bumps
  the catalog revision. A file whose drive can't be determined at commit marks every drive
  dirty. Rows from before drive tracking, and rows imported by `recover`, have no drive; the
  next publication assigns them from the local filesystem (one probe per volume).
- **What is rebuilt.** A publication fixes the revision R, then rebuilds and uploads the
  segments of the dirty drives, then `meta`. Drives that aren't dirty keep the segment already
  on the server, and `meta` lists them from the counts recorded when they were last published
  (`catalog_drives`). Everything is rebuilt the first time (no record of a published catalog),
  after `recovery setup`, after `recover`, and for an index whose revision is ahead with no
  drive marked.
- **Failure and retry.** The published revision, the per-drive counts, and the cleared dirty
  markers are recorded together, only after every write succeeded. A failed publication leaves
  everything dirty and pending; the next one rebuilds the same drives. A drive that changes
  while a publication runs keeps its marker (it only clears markers at or below R).
- **Building a segment** is one set-based query per drive (files joined to the chunks of their
  completed version, in path order), streamed through the encoder, so memory holds one file's
  entries plus the compressed segment, not the whole catalog.
- **Throttling.** One-off commands (`backup`, `push`, `recovery setup`) publish at the end of
  the command, so the backup is recoverable when they return. `watch` and `daemon` publish at
  most once every `BZCLIENT_CATALOG_INTERVAL_MIN` minutes (default 15; 0 publishes on every
  pass), counted from the last successful publication (stored in the index, so it survives a
  restart). A pass that uploads nothing and finds the catalog not yet due makes no network call.
  The watch loop checks every 30 s whether a held-back publication has come due, and a clean
  daemon shutdown publishes whatever is pending. After a crash or a forced kill, up to one
  interval of uploads isn't in the catalog yet. The files are on the server; the next run
  publishes them.
- **Health.** `catalog_pending` and `catalog_pending_since` are in every backup's
  `status --json` entry. The `catalog` health condition (what `status --check` and the menu bar
  treat as "needs attention") is emitted only when publication is overdue: pending for longer
  than twice the interval (any time, when the interval is 0). Its detail reads like "recovery
  catalog not published for 2h 10m". A pending state with no recorded age starts its clock the
  first time health sees it and isn't flagged then. A normal throttled wait never raises the
  condition, so an emitted `catalog` is always actionable.
- **One drive is still one segment.** A typical Mac keeps everything on one volume, so every
  change dirties that drive's whole segment. The per-drive gate helps multi-volume setups;
  for the common case the throttle and the cheap build carry the load. Splitting a drive into
  several blobs would be a format change.

**Plaintext `meta` blob** (what a glaze server may show; paths are never in it):

```json
{"v":1, "name":"<backup name>", "drives":[{"id":"…","label":"…","root":"…","files":12,"bytes":749000}], "updated":"<rfc3339>"}
```

## 3. Server API (glaze extension, under `/glaze/v1/`)

Not Backblaze protocol, and **transitional**. The production destination has no equivalent, so
recovery there is unsupported, and the client says so. Each call stands in for an official one that
isn't captured well enough to implement, so none was switched or removed (step 4 review in
[protocol-parity.md](protocol-parity.md#glaze-only-endpoints-and-behaviours-step-4-review)):
`get_chunk` for `download_b1_files_from_vault`, `hosts` for `list_b1_computers`, the `catalog/*`
blobs for the uploaded `bz_done` in `bz_comb` read back by `inherit_backup_state_*`, and
`max-file-id` (no client calls it) for the same inherit flow. The `envelope` and `meta` blobs have
no official counterpart: Glaze keeps the data key off the server on purpose (gap 6).

| Call | Auth | Behaviour |
|---|---|---|
| `PUT /glaze/v1/blobs/<name>` (raw body ≤ 512 MiB) | `Authorization: <bz_auth_token>` (write token of the host) | atomic replace → `{name,size,sha256}` |
| `GET /glaze/v1/blobs/<name>` | same | bytes, or 404 |
| `GET /glaze/v1/blobs` | same | `{blobs:[{name,size,sha256,updatedAt}]}` |
| `DELETE /glaze/v1/blobs/<name>` | same | 204 / 404 |
| `GET /glaze/v1/hosts` | `Authorization: <signed-in session authToken>` (unexpired) | `{hosts:[{hguid,nqhost,registeredAt,lastSync,hasEnvelope,meta}]}` for the session's account |
| `GET /glaze/v1/hosts/<hguid>/max-file-id` | session authToken of the owning account, or the host's own write token | `{hguid,maxFileId,chunks}`; `maxFileId` is the highest stored chunk fileId (16 lowercase hex) or `null`. A client taking over an identity on a new machine picks ids above it. 404 for an unknown host or another account's, 401 without a token |

`POST /glaze/v1/get_chunk` takes `{hguid, fileId, timestamp, authToken}`. `timestamp` is the
14-digit stamp of the chunk's header. Without it the server reads the chunk stored before stamps
existed. A malformed one is HTTP 400.

A stored chunk is never overwritten with different content: `upload_batch_of_files` re-sends of an
identical chunk (same size and SHA-1) are accepted, but a batch that carries a
`(hguid, fileId, stamp)` already stored with different content is refused whole, HTTP 409
`reason="conflict"` with the offending ids and stamps in `glaze_detail` (nothing in the batch is
stored). The same fileId under a new stamp is a new version and is accepted. Details and durability:
[apps/server.md](../apps/server.md).

Blob names match `^[a-z0-9][a-z0-9._-]{0,63}(/[a-z0-9][a-z0-9._-]{0,63})?$`. Blobs are scoped to
the token's host; a token never reaches another host's blobs.

## 4. Client flows

- **`signin`** (new backup): generate E, D, C and R. Register with E (escrow). Save D and C.
  Upload the envelope. Print R once with clear instructions. Production destination: keep
  D = E (Backblaze's own restore decrypts with the escrowed key), skip the envelope and catalog,
  and say that this backup can't be recovered through glaze.
- **`recovery setup`** (existing backup): rotates the recovery key R, the data key D (the old
  one stays in `data_keys`) and the catalog key C (the old one stays in the envelope's
  `old_catalog_keys`, newest first, so a segment still sealed under it opens). Crash-safe
  order: ask for a full republish, store the new envelope, **show R at once**, save the keys
  locally, then republish every segment under the new C and prune. A failed catalog publish is
  only a warning: R is valid, recovery works (the envelope has the old C), and the publish
  stays pending for the next pass. One small window remains: between the envelope upload and the
  local key save (milliseconds); a crash there leaves a valid new R with an old local D, and
  running `recovery setup` again fixes it. A backup signed in before this design has D = E. Setup
  moves it to a fresh D, so new versions are no longer readable by the server. Old versions
  remain sealed to the escrowed key; re-uploading them is a later option.
- **`backup` / `watch`**: record the catalog revision and the file's drive as dirty in the same
  index transaction as completed file uploads. Publish the dirty drives' segments and `meta`,
  then record the published revision (`backup` at once, `watch` and `daemon` throttled; see
  "Publication"). A later pass retries outstanding publication even if no files need
  uploading. `status` reports the pending catalog, and `status --check` flags it once it is
  overdue.
- **`recover --server <url> --email <e> [--backup <name|hguid>]`** on a fresh machine:
  1. Sign in (password and second factor, as usual).
  2. `GET /glaze/v1/hosts`, then choose: by `--backup` (matches `meta.name` or the hguid), or
     the only one, or list and stop.
  3. `sync_host_info` for that hguid with the new session. Any signed-in session of the owning
     account works, so no keys are needed for this.
  4. Fetch the envelope, prompt for R (or `BZ_RECOVERY_KEY`), open it, write D and C.
  5. Fetch the `catalog/*` segments **that `meta.drives` lists** (others are ignored with a
     note: a stale segment is never trusted), rebuild the index (files as uploaded at their
     recorded version; chunks), and write `live-identity.json` and `profile.json`. Newest version
     wins: an import never replaces a newer version with an older one, whichever order the
     segments arrive in. `next_file_id` is raised past the highest id seen by a safety gap
     (1,000,000), because the server cannot report a maximum.
  6. `restore` now works, and `backup` continues the same backup from this machine. This is
     glaze's version of Backblaze's "inherit backup state".
- **Pruning.** After a full publication, `catalog/*` blobs not in the published `meta` are
  deleted from the server (best effort: a failure is ignored and retried the next time).
- **`takeover --profile N`** (a backup copied to another Mac): re-reads the catalog, raises
  `next_file_id` by the same gap, and records this machine's id. The client stores the machine id
  (macOS IOPlatformUUID, Linux `/etc/machine-id`, Windows MachineGuid) at registration. A
  different id later raises the `moved` health problem and refuses uploads until `takeover`;
  profiles from before this adopt the current id silently. `BZCLIENT_MACHINE_ID` overrides it
  (tests and support).
- **`status`** shows the recovery state: `ready` (an envelope with the current D exists),
  `not set up`, or `legacy key escrowed` (D = E; run `recovery setup`).

## 5. What this does not do yet

- Reading the highest fileId from the server: the server has `max-file-id` (§3), but no client
  calls it, so `recover` and `takeover` use the catalog maximum plus a safety gap. Using it would
  rely on another Glaze-only call; the official route is the state "inherit backup state" hands over.
- Recovery from the official catalog. The `bz_done` now reaches the server as `bz_comb`
  (`bzengine::publish`, spec section 9), but Glaze does not yet read it back: no
  `inherit_backup_state_*` download is implemented. The production check of the published
  `bz_comb` passed (P9, P10 in protocol-parity.md). The encrypted catalog stays until the inherit
  download is built (roadmap B6, protocol-parity.md step 4).
- Recording the backup's source paths for the recovered machine: after `recover`, run
  `backup <paths>` once.

- Delta or sharded segments within a drive (publication is incremental per drive only).
- Re-keying old versions that were sealed to an escrowed key.
- Passphrase-derived keys (Argon2id). The random recovery key is stronger and needs no KDF
  tuning. A passphrase option can wrap the same envelope later.
- Path remapping on recovery (`--map old=new`); restore takes the original path for now.
- **Rolled-back index detection (planned).** If the index is restored from a Time Machine
  snapshot or a disk clone, its catalog revision is older than the one already published.
  Publishing from it would drop every file uploaded since the snapshot.
  - **Planned rule:** before publishing, compare the local revision with the published
    `meta`. If the server is ahead, refuse to publish, raise a health condition, and offer
    `recover`.
  - **Pruning:** once index retention lands ([#1](https://github.com/kasparsd/glaze/issues/1)),
    a deliberate prune also shrinks the catalog. The prune must advance the revision, so
    the check compares revisions, never file counts.
  - **Precedent:** Backblaze's client handles the same case with Safety Freeze. It freezes
    a backup when its append-only log shrinks
    ([spec §4](../protocol/spec.md#server-side-consumers-of-the-catalog-reported)).
