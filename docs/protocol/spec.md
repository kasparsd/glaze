# Protocol spec (normative)

The wire rules every implementation in this repo must follow. Evidence for each
rule is in [capture-log.md](capture-log.md); this file is the short normative
statement. The canonical codec is `packages/protocol-ts`. For what is
solved-live vs. reconstructed vs. still open, see [coverage.md](coverage.md).

Conventions: **hex** = lowercase ASCII hex digits. **raw** = binary bytes.
All lengths are in bytes. CONFIRMED = observed on the wire; ASSUMED = inferred.

## 1. Identifiers

- **hguid** — 24 lowercase hex, client-generated at registration (CONFIRMED).
- **fguid** — 83 ASCII chars:
  `4_h<hguid:24>_f<fileId:16hex>_d<YYYYMMDD>_m<HHMMSS>_c<cluster>_v<vault>_t<target>`.
  The batch header uses fileId `0`. No content hash is embedded.
- **cvt** — `c<cluster>_v<vault>_t<target>`, from `sync_host_info` / `get_b1_upload_urls`.
- **fileId** — 64-bit, assigned from a monotonic counter; a large file's chunks
  take consecutive ids and are reassembled server-side in fileId order.

## 2. `bz_many_files_2` batch

| Field | Len | Type | Notes |
|---|---|---|---|
| magic | 15 | ASCII | `bz_many_files_2` |
| lead | 1 | ASCII | constant `0` |
| fguid | 83 | ASCII | §1 (fileId `0`) |
| count | 4 | hex | number of chunks |
| totalSize | 8 | hex | full batch length; MUST equal the buffer length |
| index[count] | 44 each | — | `fileId(16 hex) + chunkLen(8 hex) + contentSha1(20 raw)` |
| indexSha1 | 20 | raw | SHA-1 of bytes `[0 .. end of index]` |
| chunk[count] | chunkLen each | — | a `bzff32x` chunk (§3) |

`contentSha1` is the SHA-1 of the **whole** chunk (header+payload+bzend+trailer).
Decoders MUST bounds-check every field, reject a `count` that exceeds the buffer
before allocating, require `totalSize == bufferLength`, and reject trailing bytes.

## 3. `bzff32x` chunk

```
header  80  ASCII  "bzff32" <typeDigit> "_" <hguid:24> <fileId:16hex> <timestamp:14> <flags:18>
payload  n  raw    §4
qbzend   6  ASCII  "qbzend"   (end marker; the leading 'q' = 0x71)
trailer  4  raw    JAMCRC (little-endian) over header..qbzend
```

- **typeDigit** — `0` for the batch's first (lead) entry, `1` for every other
  entry. It does NOT mean small-file vs chunk (CONFIRMED).
- **timestamp** — `YYYYMMDDHHMMSS` (14 digits).
- **flags** — 18 chars, constant `000000-------_n___` in all captures; carries no
  offset/index/total.
- **JAMCRC** = CRC-32 (poly `0xedb88320`, init `0xffffffff`) **without** the final
  inversion, stored little-endian.

## 4. Payload and the upload contract

Pipeline for a backed-up file: plaintext → compress → encrypt → `bzff` chunk.

An **upload payload** is:

```
flag(1) + IV(16) + AES-128-CBC ciphertext
```

immediately followed by the chunk's `qbzend` end marker (§3).

- **end marker** — the real client writes `qbzend`, not `bzend`; the `q` (`0x71`)
  is the marker's first byte. The pod requires it: a chunk whose encrypted region
  is **not** terminated by `q` before `bzend` is rejected with `interrupted`
  (CONFIRMED). This is what earlier notes called "the last payload byte must be
  `0x71`" — it is the marker's `q`, not a ciphertext byte. (Proof: for every real
  chunk `(payloadLen − 1) % 16 == 0`, i.e. the encrypted region is block-aligned
  and the odd byte out is the marker's `q`.)
- **flag** — first byte; opaque to the pod (`0x7d`/`0x77`/`0x86` observed).
- The ciphertext body and the payload length are otherwise opaque to the pod: it
  validates the framing, `indexSha1`, each chunk's `contentSha1`, the header, and
  the `qbzend` marker + JAMCRC trailer — nothing else. It does not decrypt or
  otherwise verify the ciphertext.

An independent client therefore uses its **own** AES key/IV and keeps the key
itself (the engine seals each per-file key to the host RSA public key in its
local index); restore is the client's own path.

Large files split into fixed-size plaintext chunks (~62 KB; the canonical
`CHUNK_PLAINTEXT_DEFAULT` is 62096) with the remainder last.

## 5. Control plane (summary)

`b2_create_session` → `b2_present_credentials` (password, then 2FA) → registration
`at_install_time_add_host` (self-generated hguid + escrowed RSA key, **no**
groupToken) → `sync_host_info` (mints `bz_auth_token`, `bz_upload_url`, `bz_cvt`;
carries no user secret, so a registered host refreshes a write token without
re-running 2FA) → `get_b1_upload_urls` (rotating pod targets, primary + fallback)
→ `upload_batch_of_files`. Full detail and endpoint matrix in
[capture-log.md](capture-log.md) and [api-verification.md](api-verification.md).

## 6. Restore (read direction)

Two transports; both need no client key on a default account — Backblaze decrypts
server-side with the escrowed key.

- **Auth gate + poll/list:** `restoreinfo` on `ca{cluster}.backblaze.com` with the
  legacy form (`hexemailaddr`, `bzsanity = sha1(hexemailaddr)[1,3,5,7]`,
  `bz_v5_auth_token`, `hexpassword=none`). With no prepared restores it returns a bare
  `result="true"`; once restores exist it lists each as `<restore rid serverhost
  state b2_url enc_pass_key …/>` with a **freshly re-minted** signed `b2_url` — so a
  client discovers and downloads restores on the client token alone (verified live).
  The backed-up-file manifest comes from `bz_comb_inventory` + the `.bzcf` catalog.
- **Create Restore (web-session only):** `POST /user_restore.htm` on the tree host
  (`baseURL`/`tree-*.secure.backblaze.com`) — a Struts2 form (`restore=restore`,
  `restoreMethod=zip`, `hguid`, `restoreFileName`, `hexTopLevelDriveName`, the
  `begin`/`last`/`endBackupTime` window) carrying a page-scoped **Struts2 CSRF token**
  minted by a prior `GET` of the restore page. Authorized by the signed-in session
  (`JSESSIONID` + CSRF token + Cloudflare `cf_clearance` + 2FA-verified `bz_2fv`), **not**
  by the `bz_v5` token as a bearer — so it is reproducible only by driving the full web
  session, not from the client token. The desktop client never creates restores.
- **Zip restore (verified):** that *Create Restore* writes a server-side-decrypted
  ZIP to B2 and returns a signed URL
  `https://f{NNN}.backblazeb2.com/file/b2-zipRestoreStorage-{NNN}/{hguid}/{restoreId}/{name}.zip?Authorization=3_…_dnld`
  (a `3_`-prefix B2 **download** capability token). Download = HTTPS GET + unzip.
- **bzftp downloader:** `restorezipdownloadex` on a per-restore `restore-*` host with
  `{hguid, rid, request_firstbyteindex, request_numbytes}`, framed with a 24-byte
  prelude `bzftp001t_aaaaaabzftp002` and a 56-byte postlude
  `bzftpsha<40-hex-sha1>bzftpend`. Decoder: `packages/protocol-ts/src/bzftp.ts`.
- **Native Restore app (direct vault chunks):** the standalone macOS Restore app
  (`10.0.4.1082`) creates the restore over `api2` — `list_b1_computers` →
  `user_b1_build_file_tree`(AssignRestoreId+CreateCandidateList) → `candidate_list_status`
  → `download_b1_files_from_vault` — streaming file **chunks** reassembled locally from a
  `FileChunks(FileID, ChunkID, SeqNum, FileOffset, state)` table. Session-gated
  (`b2_present_credentials`, 2FA), but **not** Cloudflare-gated. RE from the app binary;
  see [capture-log.md](capture-log.md) §8h.

Full detail in [capture-log.md](capture-log.md) §8.

## 7. Conformance

Changes land in `packages/protocol-ts` first, then `node conformance/generate.ts`
regenerates [`../../conformance/vectors`](../../conformance/vectors). Every
implementation reproduces those bytes exactly; CI enforces it.
