# Protocol spec (normative)

The shared batch and chunk framing and the payload formats used by Backblaze
and Glaze. Evidence is in [capture-log.md](capture-log.md). Implementation and
verification status are in [coverage.md](coverage.md). The canonical framing
codec is `packages/protocol-ts`.

Conventions: **hex** = lowercase ASCII hex digits. **raw** = binary bytes.
All lengths are in bytes. CONFIRMED = observed on the wire; ASSUMED = inferred.

## 1. Identifiers

- **hguid** — 24 lowercase hex, client-generated at registration (CONFIRMED).
- **fguid** — 83 ASCII chars:
  `4_h<hguid:24>_f<fileId:16hex>_d<YYYYMMDD>_m<HHMMSS>_c<cluster>_v<vault>_t<target>`.
  The batch header uses fileId `0`. No content hash is embedded.
- **cvt** — `c<cluster>_v<vault>_t<target>`, from `sync_host_info` / `get_b1_upload_urls`.
- **fileId** — 64-bit. Glaze assigns consecutive IDs to its own file chunks.
  Official-client reassembly also depends on inner records and catalog metadata
  whose full semantics remain open.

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

`contentSha1` is the SHA-1 of the **whole** chunk (header + payload + `qbzend` + trailer).
Decoders MUST bounds-check every field, reject a `count` that exceeds the buffer
before allocating, require `totalSize == bufferLength`, and reject trailing bytes.

## 3. `bzff32x` chunk

```
header  80  ASCII  "bzff32" <typeDigit> "_" <hguid:24> <fileId:16hex> <timestamp:14> <flags:18>
payload  n  raw    §4
qbzend   6  ASCII  "qbzend"   (end marker; the leading 'q' = 0x71)
trailer  4  raw    JAMCRC (little-endian) over header..qbzend
```

- **typeDigit** — Glaze uses `0` for the batch's first entry and `1` for the rest.
- **timestamp** — `YYYYMMDDHHMMSS` (14 digits).
- **flags** — 18 chars, constant `000000-------_n___` in all captures; carries no
  offset/index/total.
- **JAMCRC** = CRC-32 (poly `0xedb88320`, init `0xffffffff`) **without** the final
  inversion, stored little-endian.

## 4. Payload formats and pod acceptance

### Backblaze default-account payload

The re-extracted official-client chunks use a 256-byte envelope immediately
after the 80-byte header. The AES ciphertext starts at byte 336.

```text
RSA-2048 PKCS#1 v1.5(AES-128 key[16] || IV[16]) + AES-128-CBC ciphertext
```

The envelope is sealed to the public half of the RSA key escrowed at
registration. AES-CBC uses PKCS#7 padding. Several decrypted samples
zlib-decompressed into nested bz records. The full set of inner records and
the selection of compressed records remain open. The observed envelope is
specific to the tested default account. The passphrase-enabled format remains
unverified. [Capture evidence](capture-log.md#backblaze-chunk-encryption)

### Glaze payload

The established Glaze format uses a one-byte flag, a 16-byte plaintext IV,
and AES-128-CBC ciphertext, followed by `qbzend`. Glaze keeps file keys in
its own index for this format. Its default 62,096-byte chunk setting is an
implementation choice. The production-facing clients can emit the default
Backblaze envelope with zlib-compressed input. Native file and catalog records
and end-to-end production restore remain unverified.

### Pod acceptance

Both formats share the six-byte `qbzend` marker and the JAMCRC trailer.
The codec represents the first marker byte `q` at the end of its internal
payload slice. The tested production pod accepted opaque payloads with
valid outer framing and rejected the altered marker. The successful pod
response establishes upload acceptance. Restore requires a separate check
that the new file appears in Backblaze's restore tree and downloads byte for
byte.

## 5. Control plane (summary)

`b2_create_session` → `b2_present_credentials` (password, then 2FA) → registration
`at_install_time_add_host` (self-generated hguid + escrowed RSA key, **no**
groupToken) → `sync_host_info` (mints `bz_auth_token`, `bz_upload_url`, `bz_cvt`;
carries no user secret, so a registered host refreshes a write token without
re-running 2FA) → `get_b1_upload_urls` (rotating pod targets, primary + fallback)
→ `upload_batch_of_files`. Full detail and endpoint matrix in
[capture-log.md](capture-log.md) and [api-verification.md](api-verification.md).

## 6. Restore (read direction)

Backblaze decrypted the official-client fixture server-side and returned a
cleartext ZIP. Native vault downloads and restoration of a Glaze upload remain
unverified.

- **Auth gate + poll/list:** `restoreinfo` on `ca{cluster}.backblaze.com` with the
  legacy form (`hexemailaddr`, `bzsanity = sha1(hexemailaddr)[1,3,5,7]`,
  `bz_v5_auth_token`, `hexpassword=none`). With no prepared restores it returns a bare
  `result="true"`; once restores exist it lists each as `<restore rid serverhost
  state b2_url enc_pass_key …/>` with a **freshly re-minted** signed `b2_url` — so a
  client discovers and downloads restores on the client token alone (verified live).
  `bz_comb_inventory` lists `.bzcf` catalog objects. Their full file mapping
  still needs to be decoded.
- **Create Restore (web-session only):** `POST /user_restore.htm` on the tree host
  (`baseURL`/`tree-*.secure.backblaze.com`) — a Struts2 form (`restore=restore`,
  `restoreMethod=zip`, `hguid`, `restoreFileName`, `hexTopLevelDriveName`, the
  `begin`/`last`/`endBackupTime` window) carrying a page-scoped **Struts2 CSRF token**
  minted by a prior `GET` of the restore page. Authorized by the signed-in session
  (`JSESSIONID` + CSRF token + Cloudflare `cf_clearance` + 2FA-verified `bz_2fv`), **not**
  by the `bz_v5` token as a bearer — so it is reproducible only by driving the full web
  session, not from the client token. The desktop client never creates restores.
- **ZIP restore (verified for an official-client upload):** *Create Restore* writes a server-side-decrypted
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
  `FileChunks(FileID, ChunkID, SeqNum, FileOffset, state)` table. B2 sign-in was
  verified. The app binary points to a separate web session for the tree
  operations. The exact session handoff and vault response remain unverified.
  See [capture-log.md](capture-log.md) §8h.

Full detail in [capture-log.md](capture-log.md) §8.

## 7. Conformance

Changes land in `packages/protocol-ts` first, then `node conformance/generate.ts`
regenerates [`../../conformance/vectors`](../../conformance/vectors). Every
implementation reproduces those bytes exactly; CI enforces it.
