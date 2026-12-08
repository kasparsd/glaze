# bzclient (Rust)

The cross-platform backup client — one codebase for Windows, macOS and Linux. It
is built on the Rust packages [`bzkit`](../../packages/bzkit) (protocol codec,
crypto, HTTP) and [`bzengine`](../../packages/bzengine) (SQLite index, scan,
upload/restore, native watcher). Protocol: [`docs/protocol/spec.md`](../../docs/protocol/spec.md).

## Build

```bash
cargo build --release -p bzclient                 # host platform
# Windows cross-build (mingw configured in .cargo/config.toml):
rustup target add x86_64-pc-windows-gnu
cargo build --release -p bzclient --target x86_64-pc-windows-gnu
```

## Commands

```
bzclient [--data <dir>] [--backup <name>] [--threads <n>] <command>

  signin   sign in and register this host with a destination:
           --server <url> (your own server) or --server production (Backblaze)
  restore  verify and restore a file from a Glaze destination to --to <file>
  scan     walk paths, update the dirty-gate index, queue changed files
  backup   scan + seal + upload changed files
  watch    event-driven backup: native watcher drives incremental uploads
           (scan/backup/watch: omit paths to reuse the prefix's recorded ones;
            --all runs every prefix)
  push     upload specific files
  verify   compare local files with the existing backup index
           [paths...] [--check-sha1]
  status   index summary, recovery state, and known drives
           --all for every prefix; --check to evaluate backup health
  recovery setup   create or rotate this backup's recovery key (own server only)
  recover  rebuild a backup on a new machine: --server <url> --email <e>
           [--backup <name|hguid>]; asks for the recovery key (or BZ_RECOVERY_KEY)
```

Global `--data` (or `BZCLIENT_DATA`) sets the state directory; `--threads`
defaults to cores − 1. Upload verbs take `--dry-run` and `--max-failures`. Chunk and batch sizing
is the official client's (small files batched, medium files whole, large files in 10 MiB
parts); it is not a setting.

## Prefixes (multiple backups, one destination)

A **prefix** is an isolated backup — its own identity (hguid), client-held key,
and SQLite index — living under `--data/prefixes/<name>/`. Many prefixes can
target the same destination; on the server each is namespaced by its hguid, so
they can't read or correlate each other. This supports both one install driving
several backups and many installs each with one.

Use `--backup <name>` to select the local backup. `--prefix <name>` and
`BZCLIENT_PREFIX` also work. For `recover`, put the local `--backup` before
the subcommand or use `--prefix`. A `--backup` after `recover` selects the
remote source.

```
bzclient --prefix photos signin --server https://backup.example.com --email you@...
bzclient --prefix photos backup ~/Photos           # back it up
bzclient status --all                              # one line per prefix ('*' = active)
bzclient --prefix photos status                    # just this prefix
bzclient --prefix photos backup                    # replay its recorded paths
bzclient backup --all                              # every prefix, one after another
bzclient watch --all                               # one watch loop per prefix
```

`signin` records its `--server` in the prefix, so each prefix can target a different
destination, and re-running `signin` without `--server` reuses it. `backup` and `watch` record their paths and `--exclude` globs in the prefix's
`prefix.json` (`scan` doesn't), so a bare `backup` or any `--all` run replays
them. `--all` takes no paths or excludes and skips prefixes with none recorded;
one prefix failing (say, an unmounted drive) doesn't stop the others, but the
exit status reports it. `watch --all` runs every loop under the one `--threads`
pool and lets one upload pass run at a time, so many prefixes cost no more CPU
than one.

`--prefix` defaults to `default`, so single-backup use needs no prefix flags at
all. A prefix is a plain directory; to delete one, remove
`--data/prefixes/<name>/` (its `keys/` unlocks restores, so that's permanent).
An older flat `--data` layout is migrated into `prefixes/default/` on first run.

A prefix is what Backblaze calls a *computer*; the volumes it covers are its *drives*. Prefer
one prefix per machine; see [docs/approach/backups-and-drives.md](../../docs/approach/backups-and-drives.md)
for when a second one is worth it.

## Offline audit and status alerts

```bash
bzclient --backup photos verify --check-sha1
bzclient status --all --check --notify-cmd /path/to/alert-hook
```

`verify` reads the index and checks the supplied paths or recorded sources
using the backup's exclusions. Add `--check-sha1` to compare file contents.
Exit 0 means every audited file matched. Exit 1 means at least one path was
unreadable or a file was pending, rejected, untracked, or modified.

`status --check` flags missing sources and known drives that are missing or
overdue. The default `--max-drive-absence-days` is 7. The optional executable
receives a single argument for each new or resolved condition. A failed hook
is eligible for retry on the next check.

## Recovery (own server)

`signin` to your own server prints a **recovery key** once (`XXXX-XXXX-…`, 8 groups). Store it
in a password manager. Your server can't read your files: they're sealed to a data key it only
holds wrapped by the recovery key. After each backup the client uploads an encrypted catalog
(one segment per drive), so a new machine can rebuild the backup:

```
bzclient --data ~/.bzclient recover --server https://backup.example.com --email you@... --backup default
bzclient restore ~/Documents/notes.txt --to ./notes.txt
bzclient backup ~/Documents      # continues the same backup from this machine
```

A backup signed in before recovery existed shows `recovery: not set up` in `status`; run
`bzclient recovery setup` once. Running it again rotates the recovery key (earlier versions stay
restorable). Design: [docs/approach/recovery.md](../../docs/approach/recovery.md).

## Backblaze production

Production uploads are experimental. The client compresses its file slices
with zlib and wraps each chunk's AES key and IV in the recovered
default-account envelope. An accepted batch confirms pod acknowledgement.
Existing Backblaze prefixes submit files previously acknowledged in the older
Glaze format on their next upload pass.
Glaze restore for this destination is unavailable pending native file and
catalog records and a verified Backblaze restore.
[Protocol coverage](../../docs/protocol/coverage.md)

## Notes

- Both destinations get the official envelope, `sealed_FEK(256) + AES-128-CBC(zlib(slice))`
  followed by the shared `qbzend` marker. For a Glaze destination the key and IV are sealed to
  the backup's RSA data key inside each chunk, so the index and catalog hold only a random
  16-byte version tag. Versions uploaded before this used `flag + IV + ciphertext` with the
  file key sealed in the index and catalog. Restore still reads them.
- Byte identity with the TS and Swift implementations is enforced by the shared
  [`conformance`](../../conformance) vectors (`cargo test -p bzkit --test conformance`).
