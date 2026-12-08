# Running a glaze server for a family

The server in `apps/emulator` (`BZ_TIER=all`) is a real home server: it speaks the live protocol,
keeps every family member's backup, and, for people who choose it, it is their **only offsite
copy**. This page covers how it stores data, what survives a crash, how to back the server
itself up, and how to run it as a service. Sign-in modes are in
[approach/self-hosting-auth.md](../approach/self-hosting-auth.md); the API is in
[approach/recovery.md](../approach/recovery.md) §3 and `apps/emulator/README.md`.

## What is stored where (`$BZ_DATA_DIR`, default `/data`)

| Path | Contents | Written how |
|---|---|---|
| `live.db` (+ `live.db-wal`, `live.db-shm` while running) | SQLite: hosts and escrowed keys, write tokens, one row per stored chunk, blob metadata | one transaction per upload batch, WAL, `synchronous=FULL` |
| `live-vault/<hguid>/packs/<id>.pack` | the exact chunk bytes the client uploaded: one pack per accepted batch, chunks back to back; each chunk row stores `(pack, off, size)` | temp file, one fsync, rename, directory fsync, then the rows commit |
| `live-vault/<hguid>/<fileId>.bzff` | chunks stored by earlier server versions (one file per chunk); still read | as before |
| `live-vault/<hguid>/blobs/…` | envelope, meta, catalog segments | same |
| `auth.json` | owner or users, password hashes, TOTP seeds, sessions | whole file, atomic rename |
| `live.json.migrated` | the old JSON database, kept after the SQLite migration | none (read-only record) |

Do not copy `live.db` with `cp` while the server runs: use the backup command below.

## Durability rules

- **A committed row always has its bytes.** A batch's new chunks are written to ONE pack file
  (temp file in the final directory, fsync, rename, directory fsync); only then does the
  metadata transaction commit. Blobs use the same temp-fsync-rename sequence. A crash in between
  leaves an orphan pack with no rows, which is harmless.
- **An acknowledged batch survives power loss.** The database runs in WAL mode with
  `synchronous=FULL`: each commit fsyncs the WAL before the client gets "accepted".
  `synchronous=NORMAL` would be faster, but in WAL mode it can lose the last commits on power
  loss (the database stays consistent, but it would forget batches the client already marked
  uploaded, and those chunks would never be re-sent). The cost is one fsync per batch, not per
  record. `BZ_SQLITE_SYNC=normal` selects NORMAL if the machine has its own protection (UPS,
  battery-backed storage).
- **One batch = one transaction.** The cost of a batch no longer depends on how many records
  the server already holds. (The old JSON store rewrote the whole database on every batch.)
- **Why packs.** One file per chunk meant one file fsync per chunk: about 6 ms each on
  macOS/APFS, serialised (parallel fsyncs do not help), which capped durable ingest near 150
  chunks/s. A pack makes the cost per batch (one fsync of the pack, one of the directory, one WAL
  commit), independent of how many chunks it carries; see
  [bench/results-2026-12-08-server-sqlite.md](../../bench/results-2026-12-08-server-sqlite.md).
  `BZ_VAULT_FSYNC=none` skips the pack fsync (directory fsync and database commit stay). Only use
  it behind a UPS or on a filesystem with ordered journaling you trust.
- **Single process.** One server process per data directory. Two would not corrupt SQLite, but
  nothing coordinates their vault writes.

## No silent overwrites

Chunks are keyed by `(hguid, fileId, stamp)`, where the stamp is the 14-digit timestamp in the
chunk header. A new version of a file reuses its fileId under a new stamp. A re-upload with the
same size and SHA-1 is an idempotent success. A chunk that already holds different content is
refused: the **whole batch** is
rejected with nothing stored, HTTP 409, `result="false" reason="conflict"`, and a `glaze_detail`
attribute naming the offending `fileId`s and stamps. (The pod acknowledges whole batches, so the batch is
the unit of rejection; accepting the rest would make the client believe the conflicting chunk
was stored.) The Rust client shows it as a refused batch: `HTTP 409 conflict (chunk …)`.

The Rust engine takes each path's fileIds from its index (`path_file_ids` in `index.rs`) and a fresh upload stamp for every planned version (`next_upload_stamp`, strictly rising). A lost acknowledgment makes it re-plan the file under a new stamp on the next pass, so a 409 from its own retry cannot loop.

This happens when two machines use one identity (a cloned disk, a restored backup of the client's
state) and both hand out the same file ids. To take over an identity safely, ask the server
where its ids end. (Transitional, and no Glaze client calls it today: `recover` and `takeover`
use the catalog maximum plus a gap. The official counterpart is "inherit backup state", not yet
captured; see [protocol-parity.md](../approach/protocol-parity.md#glaze-only-endpoints-and-behaviours-step-4-review).)

```
GET /glaze/v1/hosts/<hguid>/max-file-id
Authorization: <session authToken of the owning account>  or  <the host's bz_auth_token>
→ 200 {"hguid":"…","maxFileId":"00000000000001f4"|null,"chunks":1234}
```

`maxFileId` is 16 lowercase hex (null when the host has no chunks); choose ids above it. 404 for an
unknown host or one owned by another account, 401 without a valid token.

## Upgrading from `live.json`

On first start with the new server, if `$BZ_DATA_DIR/live.json` exists, the server imports it into
`live.db` in one transaction (hosts, unexpired write tokens, chunk and blob records, the cvt
version), logs the counts, and renames the file to `live.json.migrated` (with a timestamp if one
already exists). If the process dies after the import commits but before the rename, the next
start imports again; rows already present win, so nothing is overwritten. A `live.json` that is
not valid JSON stops the server with a clear message and is left alone: starting empty next to an
existing vault would orphan every chunk. Nothing in the vault moves.

Rolling back: stop the server, put the old `live.json.migrated` back as `live.json` and use the
previous version. Anything uploaded after the migration is only in `live.db`.

## Backing up the server

```
BZ_DATA_DIR=/var/lib/glaze npm run -w @glaze/emulator backup -- /mnt/offsite/glaze [--checksum] [--prune]
```

Safe while the server is running. It writes `live.db` (SQLite online backup: a consistent
snapshot even under writes, integrity-checked), `auth.json`, the vault synced rsync-style, and a
`BACKUP.json` manifest. It copies the database first and the vault second: chunks are immutable
and never deleted, so every row in the copy has its bytes (pack rows are checked by pack size). A last pass verifies exactly that
against the copy (every chunk present with the right size, every blob with the right hash) and
exits 2 if not; run it again.

- Default skip rule is size plus modification time (like rsync); `--checksum` compares SHA-256
  and repairs same-size corruption (slow: it reads both sides).
- `--prune` removes files from the copy that the server no longer has (deleted blobs).
- The destination must be outside the data directory.
- **Restore:** stop the server, copy the destination's contents over `$BZ_DATA_DIR`
  (`live.db`, `auth.json`, `live-vault/`), start the server. Clients keep working with the same
  sign-ins and tokens.

### Getting the copy offsite

The backup directory is the thing to replicate; it is a plain directory and every file in it is
either immutable (chunks) or small. The server holds client-encrypted chunks (the family's keys
are not on it), but it also holds `auth.json` (password hashes and TOTP seeds) and the escrowed
registration keys in `live.db`, so encrypt what leaves the house.

1. A second disk or NAS in the house, as the first target: `backup -- /Volumes/nas/glaze`.
2. Offsite from that directory with a tool that dedupes and encrypts, for example:
   - `restic -r b2:<bucket>:glaze backup /Volumes/nas/glaze` (or `rclone sync` to a crypt remote);
   - a Backblaze B2 bucket or a friend's server over SSH with `rsync -a --delete /Volumes/nas/glaze/ host:glaze/`.
3. Run both nightly, backup first, offsite after it. Chunk files never change, so the nightly
   delta is only what was uploaded that day plus `live.db`.
4. **Test a restore** at least once: copy to a scratch directory, start a server on it
   (`BZ_DATA_DIR=<scratch> PORT=8099 npm start -w @glaze/emulator`), and restore a file from a
   client against it. Until that works, you have not got a backup.
5. Watch the exit code: 0 is a verified copy, 2 means incomplete.

## Running it as a service

Docs only: nothing here is installed by the repository. The server needs Node 24 or newer
(`node:sqlite` is built in; there is no native build step). Pick a data directory on a disk
you back up, a password (`BZ_OWNER_PASSWORD_FILE`), and the public URL clients will use.

### Docker (simplest)

`docker compose up -d` from the repo root (see `docker-compose.yml`): the `glaze-data` volume is
`/data`. Back up with
`docker compose exec glaze node scripts/backup.ts /backup` and mount a host directory at `/backup`.

### Linux (systemd)

`/etc/systemd/system/glaze.service`:

```ini
[Unit]
Description=Glaze backup server
After=network-online.target
Wants=network-online.target

[Service]
User=glaze
WorkingDirectory=/opt/glaze/apps/emulator
Environment=BZ_TIER=all PORT=8080 BZ_DATA_DIR=/var/lib/glaze
Environment=BZ_PUBLIC_URL=https://glaze.example.com
Environment=BZ_OWNER_EMAIL=you@example.com
Environment=BZ_OWNER_PASSWORD_FILE=/etc/glaze/owner-password
ExecStart=/usr/bin/node --disable-warning=ExperimentalWarning src/server.ts
Restart=on-failure
RestartSec=3
# Let the SQLite WAL checkpoint and in-flight batches finish on stop.
TimeoutStopSec=30
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=/var/lib/glaze

[Install]
WantedBy=multi-user.target
```

Nightly backup, `/etc/systemd/system/glaze-backup.service` + `.timer`:

```ini
[Service]
Type=oneshot
User=glaze
WorkingDirectory=/opt/glaze/apps/emulator
Environment=BZ_DATA_DIR=/var/lib/glaze
ExecStart=/usr/bin/node --disable-warning=ExperimentalWarning scripts/backup.ts /mnt/nas/glaze
# then your offsite step, e.g. ExecStartPost=/usr/bin/restic -r … backup /mnt/nas/glaze
```

```ini
[Timer]
OnCalendar=*-*-* 03:30:00
Persistent=true
[Install]
WantedBy=timers.target
```

### macOS (launchd)

`~/Library/LaunchAgents/com.example.glaze.plist` (use `/Library/LaunchDaemons` to run at boot
without a login):

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>com.example.glaze</string>
  <key>WorkingDirectory</key><string>/Users/me/glaze/apps/emulator</string>
  <key>ProgramArguments</key><array>
    <string>/opt/homebrew/bin/node</string>
    <string>--disable-warning=ExperimentalWarning</string>
    <string>src/server.ts</string>
  </array>
  <key>EnvironmentVariables</key><dict>
    <key>BZ_TIER</key><string>all</string>
    <key>PORT</key><string>8080</string>
    <key>BZ_DATA_DIR</key><string>/Users/me/glaze-data</string>
    <key>BZ_PUBLIC_URL</key><string>https://glaze.example.com</string>
    <key>BZ_OWNER_PASSWORD_FILE</key><string>/Users/me/.config/glaze/owner-password</string>
  </dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardOutPath</key><string>/Users/me/glaze-data/server.log</string>
  <key>StandardErrorPath</key><string>/Users/me/glaze-data/server.log</string>
</dict></plist>
```

Load with `launchctl bootstrap gui/$UID ~/Library/LaunchAgents/com.example.glaze.plist`. A second
plist with `StartCalendarInterval` (Hour 3, Minute 30) running `node scripts/backup.ts <dest>`
does the nightly backup. Keep the Mac awake and prevent disk sleep (`pmset -a sleep 0`), and
never put `BZ_DATA_DIR` on a volume that unmounts.

### In front of the internet

Put a TLS reverse proxy (Caddy, nginx, Traefik) in front, set `BZ_PUBLIC_URL` to its https URL,
raise the proxy's body limit above 1 GB (batches and blobs can be large) and its timeouts above a
few minutes. Never set `BZ_DEBUG=1` on an exposed server.

## Capacity and the load test

`npm run -w @glaze/emulator load-test` (`apps/emulator/scripts/load-test.ts`) drives a real
server process through the real upload path with synthetic batches and reports records/s and
RSS as the store grows. Results: [bench/results-2026-12-08-server-sqlite.md](../../bench/results-2026-12-08-server-sqlite.md).
Rough sizing: metadata is about 250 bytes per chunk record (300,000 records is about 72 MiB of
SQLite), so disk is dominated by the chunks themselves.

## Environment

| Variable | Default | Effect |
|---|---|---|
| `BZ_DATA_DIR` | `/data` | everything above |
| `BZ_SQLITE_SYNC` | `full` | `normal` relaxes the commit fsync (see Durability) |
| `BZ_VAULT_FSYNC` | `file` | `none` skips the pack fsync |
| `BZ_PUBLIC_URL` | request host | URL handed to clients |
| `BZ_DEBUG` | off | `1` serves `/debug/state` (never on an exposed server) |
