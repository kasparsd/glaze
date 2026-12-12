# Backups and drives

How Backblaze structures one computer's backup (host → drives → files), what we know about it
and how firmly, and how it maps onto glaze's **backup** (CLI: `--profile`; the code and older docs called it a prefix).

**Summary.** Two levels, and they do different jobs:

- A **backup** (Backblaze's *computer*/host; glaze's profile) is a **trust and lifecycle
  boundary**: its own identity (hguid), key, index, license, retention and destination.
- A **drive** is a **namespace inside one backup**: one volume of that machine. It shares the
  backup's identity and key and partitions its file tree, and restores are chosen per drive.

Default: **one backup per machine, holding all its drives.** Make a second backup only when you
need a different trust boundary, destination or lifecycle.

---

## 1. What Backblaze does

Evidence labels: **CAPTURED** = seen on the wire (`docs/protocol/`) or in the web dashboard
(owner's screenshot of a test computer, 2026-12-08),
**PUBLIC** = public reverse-engineering, **INFERRED** = our reading of the evidence, not
verified.

### The computer (host) is the unit of identity, billing and retention

- **CAPTURED.** A host is one `hguid` (client-generated, 24 hex), registered once with
  `at_install_time_add_host`. That call escrows the host's RSA key and claims a **license** for
  it (capture-log §2).
- **CAPTURED.** The dashboard titles a computer with its `nqhost`: the screenshot's
  `6fec21d12740_2026_12_07` is `<12-hex machine id>_<registration date>`, the same value the
  client sends as `nqhostHex` at registration (capture-log §2; `livewire::nqhost`).
- **CAPTURED.** **License** and **Version History** (retention, e.g. 30-day) are shown per
  computer, so they are host-level settings.
- **CAPTURED.** Everything after sign-in is per host: `sync_host_info` mints a write token for
  one hguid, uploads are `fguid`s that embed the hguid, and restores name one `hguid`.
- **CAPTURED.** A replacement machine can **inherit** a host's backup state
  (`inherit_backup_state_*`, capture-log §8e). The host outlives the physical machine.

### Drives are volumes inside a host

- **CAPTURED.** The dashboard lists **Selected Drives** per computer (e.g. `C:\`), each with its
  own "Latest File Uploaded".
- **CAPTURED.** `host_testimony` sends a `bzpostinfo` XML with host, volume and mountpoint
  stats, `backup_stage` and selected-file counts (capture-log §6). The dashboard's "Selected for
  Backup: 13 files / 749 KB" and "Remaining Files" match this. **INFERRED:** this attestation is
  where the dashboard's per-host and per-drive figures come from. The client's author
  confirms it: the testimony is how the server learns progress ("Latest File Uploaded"), plus
  RAM and OS version for support (REPORTED,
  [source](https://www.reddit.com/r/backblaze/comments/pvt1n9/_/hed49ca/)). Its full schema isn't in our
  captures.
- **CAPTURED.** Creating a restore names **one** drive: the web form carries
  `hexTopLevelDriveName` = hex of the volume name (`4d6163696e746f7368204844` = `Macintosh HD`;
  capture-log §8g). So a restore is scoped to a single drive of a single host.
- **CAPTURED / INFERRED.** The web restore tree is browsed per folder
  (`user_b1_build_file_tree`, server-assigned `folderId`s). **INFERRED:** its top level is the
  host's drives.
- **PUBLIC.** The client assigns each volume a 28-character `bzVolumeGuid` (`v000…` for the boot
  volume, `v001…`, `v002…` for additional drives), writes it to `<mount>/.bzvol/bzvol_id.xml`,
  records active mounts in `bzdata/bzvolumes.xml` (`mountPointPathHex`,
  `lastTimeVolumeWasSeenAttachedGmtMillis`, `numBytesFreeOnVolume`, `numBytesTotalOnVolume`), and
  keeps per-volume file lists under `bzdata/bzfilelists/<bzVolumeGuid>_<label>_filelist.dat`. A
  replacement-drive report (`r/backblaze`, `qxo8mh`) indicates that both the
  volume name and the marker can affect reassociation. The exact matching rules
  remain unverified. Community issue reports also describe volume detection
  failures with some virtual filesystems on Windows.
- **REPORTED.** The author says `.bzvol` holds nothing but the drive's 24-hex ID (the `v000`
  prefix plus 24 hex makes the 28 characters). Deleting it never helps. Cloning it
  doesn't either: selecting the drive mints a fresh ID, and dedup finds files wherever they
  are now ([source](https://www.reddit.com/r/backblaze/comments/waeuej/_/odp6iu1/),
  [source](https://www.reddit.com/r/backblaze/comments/q3n535/_/hg49azr/)).
- **COMMUNITY REPORT.** Customers reported outreach around 90 TB. The published
  terms grant discretion and specify no numeric threshold.

### Where drive and path information travels

- **CAPTURED.** It is **not** in the upload batch. `bz_many_files_2` carries `fileId`,
  `contentSha1` and the encrypted chunk; the `fguid` carries hguid, a date and the cvt. No
  path, no drive.
- **CAPTURED.** Paths, and with them drives, travel in the **backup catalog**: `upload_bzcomb`
  sends `bz_comb_YYYYMMDD_1.bzcf`, whose records are themselves bzff-encrypted (capture-log §6),
  plus `upload_backup_state_extras`.
- **INFERRED.** Backblaze can show the tree and build restores because it holds the escrowed key
  and decrypts the catalog server-side (consistent with its server-side zip restore, spec §6).

---

## 2. glaze today

- A **profile** is exactly a Backblaze host. `--data/profiles/<name>/` holds its own hguid
  (`live-identity.json`), RSA key (`keys/pek_private.der`), SQLite index, and `profile.json`
  (recorded `sources`, `excludes` and `server`). See `apps/bzclient/README.md`.
- A profile's sources are a flat list of paths. The index still keys files by absolute path, but
  it records each volume the scan meets in a `drives` table (id, label, mount point, whether the
  identity is stable, last seen). `status` lists the drives, and `status --check` raises `drives`
  when one has been away longer than `--max-drive-absence-days` (7 by default). A missing source
  (an unplugged drive) is recorded, warned about and not treated as deleted.
- On Backblaze, Glaze reports its volumes the way the official client does (the testimony and the
  extras zip's `bzvolumes.xml`; it writes no `bzvol_id.xml` files, its ids live in
  `glaze_volumes.json` in its own profile), and the dashboard shows the boot volume as
  `Macintosh HD` (P14 in [protocol-parity.md](protocol-parity.md#production-results-2026-12-11)).
- On a self-hosted server the encrypted catalog has one segment per drive
  ([recovery.md](recovery.md)). On Backblaze the catalog is the official `bz_comb`.

---

## 3. Mapping

| Backblaze | glaze concept | glaze CLI / storage |
|---|---|---|
| account | account (owner mode: exactly one) | server-side; `signin --email` |
| computer / host (`hguid`, license, retention) | **backup** (CLI: profile) | `--profile <name>` → `profiles/<name>/` |
| host display name (`nqhost`) | backup name + machine | `profile.json` `name`; `nqhost` at registration |
| drive (volume, `.bzvol`, `hexTopLevelDriveName`) | **drive** (derived from the volume) | index `drives` table; files are not yet keyed by drive (§5) |
| selected folders + exclusions | backup sources + excludes | `profile.json` `sources` / `excludes` |
| destination (implicit: Backblaze) | backup destination | `profile.json` `server` (`--server`) |
| catalog (`.bzcf`, encrypted) | `bz_comb` on Backblaze; the encrypted per-drive catalog on a self-hosted server | sent after each pass |
| inherit backup state (new machine) | move or adopt a backup | copy `profiles/<name>/` (future: `adopt`) |
| restore (one drive, zip, server decrypts) | restore (client decrypts) on a self-hosted server; `restore-account` on Backblaze | `bzclient restore <path>`; per drive (proposed) |

---

## 4. When to use a drive, when a separate backup

**Use drives, the default.** Every volume the backup's sources touch becomes a drive on its
own: `C:\` and `D:\`, or `Macintosh HD` and an external `Photos SSD`. No configuration. On
Backblaze this costs one license per machine, as the official client does.

**Make a separate backup only when you need one of these:**

| Need | Why a drive can't do it |
|---|---|
| A different **key / trust boundary** (e.g. work vs personal) | drives share the host's key; one leaked key exposes every drive |
| A different **destination** (home server vs Backblaze) | the destination is per host |
| A different **lifecycle**: retention, schedule, or deleting it independently | retention and license are per host |
| Unlinkable backups (the server must not correlate them) | drives share an hguid |
| **Portable data**: a drive backed up from whichever machine it's plugged into | a drive belongs to one host (see below) |

**Cost.** On Backblaze every backup is a licensed computer. On your own server, backups are free.

**Portable drives** are the interesting edge. As a drive, an external SSD belongs to the host
that backed it up; plugged into another machine it becomes a new drive of *that* host, which
uploads it again. As its own backup, it can continue from any machine, if the backup's state
travels with it. Option for later: keep that backup's `profiles/<name>/` on the drive itself,
encrypted at rest with a passphrase.

---

## 5. Proposed design

1. **Naming (done).** The CLI and engine call the setup for one backup a **profile**
   (`--profile <name>`, `profiles/<name>/`), so that "backup" can mean what is stored at the
   destination. The apps still show the list as Backups.
2. **Drives in the index.** *The `drives` table is built (see §2); keying files by drive is not.* Add a `drives` table, `{drive_id, label, fs_uuid, last_mount,
   last_seen}`, and key files by `(drive_id, path relative to the drive root)` instead of the
   absolute path. Identity comes from the volume, not the mount point:

   | OS | Mount point | Stable identity | Label |
   |---|---|---|---|
   | Windows | `GetVolumePathNameW` (`C:\`) | volume GUID (`\\?\Volume{…}`) | volume label |
   | macOS | `statfs` `f_mntonname` | volume UUID (`getattrlist` `ATTR_VOL_UUID`) | volume name |
   | Linux | `/proc/self/mountinfo` | filesystem UUID (`/dev/disk/by-uuid`) | fs label, else mount point |

   A volume without a stable identity (some network shares) falls back to its mount point,
   and `status` says so.
3. **Catalog per drive.** *Built for the self-hosted catalog.* The encrypted catalog is organized by drive, so
   restoring a single drive, or listing what a drive holds, needs only that section.
4. **What the server sees.** On Backblaze the server reads everything. For glaze servers, decide
   explicitly. Proposal: drive **labels and counts** go in plaintext (status pages and the
   dashboard can show them, as with `bzpostinfo`); **file paths stay inside the encrypted
   catalog**, so a glaze server can't read them, even your own. Plaintext paths could be an
   opt-in later.
5. **CLI.**
   - `status` lists drives under each backup: label, mount, files, last upload, attached or not.
   - `restore --drive "Photos SSD" [path…]` restores a whole drive or part of one.
   - A detached drive stays in the index as "not attached". It is never treated as deleted.
6. **Removable drives.** Back them up when attached and never mark their files deleted
   because the volume vanished. Server-side retention for detached drives is a policy
   decision; ours is open. Backblaze's policy, as its client author describes it:
   - With 30-day history, a drive missing for more than 30 days is purged and fully
     re-uploaded when it returns.
   - With 1-year history it stays for about 60–89 days (his two accounts differ).
     After that, reattaching forces a full local re-read and verify, but no
     re-upload.

   ([source](https://www.reddit.com/r/backblaze/comments/g4ourj/_/fnzjshi/),
   [source](https://www.reddit.com/r/backblaze/comments/1ly62nr/_/n2taprd/))
   Dedupe ignores drive letters, so files moved between drives still match server
   copies ([source](https://www.reddit.com/r/backblaze/comments/oeek53/_/h48grz7/)).

## 6. Open questions

- The `bzpostinfo` schema: which per-volume fields `host_testimony` sends. A controlled capture
  with two drives attached would answer it.
- Whether `user_b1_build_file_tree`'s top level is the drive list (check on a two-drive host).
- Whether drive labels must be unique within a host (two volumes named `Untitled`).
