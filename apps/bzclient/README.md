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
bzclient [--data <dir>] [--profile <name>] [--threads <n>] <command>

  signin   sign in and register this host with a destination:
           --server <url> (your own server) or --server production (Backblaze)
           [--label <name>] [--host <name>] [--json] [--force]
  restore  verify and restore a file from a self-hosted destination to --to <file>
           [--version <uploaded_at|index>]
  restore-account  restore from a Backblaze account the way the official Restore App does:
           sign in, list the account's computers, pick files or folders, download and verify
           (needs no local backup). --computer <hguid|name>, --browse <folder>, --to <dir>
  ls       list what a backup can restore, with versions [--under <path>] [--json]
  scan     walk paths, update the dirty-gate index, queue changed files
  backup   scan + seal + upload changed files
  watch    event-driven backup: native watcher drives incremental uploads
           (scan/backup/watch: omit paths to reuse the prefix's recorded ones;
            --all runs every prefix)
  push     upload specific files
  sources set <paths...>   replace the recorded folders without scanning or uploading
  sources check <paths...> say which folders would be skipped whole (--json); changes nothing
  verify   compare local files with the existing backup index
           [paths...] [--check-sha1]
  inherit  take over the official Backblaze client's backup (same hguid, key, fileIds, bz_done);
           --dry-run only reports. [--from <bzdata dir>] [--install-dir <dir with userPub.pem>]
           [--public-key <file>] [--server production|<url>] [--lenient] [--skip-running-check]
           [--verify-sha1] [--json] [--samples N]. Stop the official client first.
  takeover continue a backup whose state was copied from another Mac on this one
  daemon   supervise every backup that has recorded folders (event-driven, rescan every 6 h);
           one per data directory. --log-file <path> logs there (rotated at ~5 MB);
           --log-in-data is --log-file <data>/logs/daemon.log, for a service definition that
           can't hold a home path (the agent plist inside Glaze.app)
  pause / resume   stop or allow the daemon starting new passes
  service install | uninstall | restart | status   the login service (LaunchAgent, systemd
           user unit). restart is a no-op ("not running") when the service isn't loaded. On macOS
           the Glaze app registers its own agent from a plist inside Glaze.app (SMAppService):
           status and restart treat a loaded net.glaze.agent (the app's) with no file in
           ~/Library/LaunchAgents as installed ("registered by the Glaze app")
  access   which places macOS protects this process can read (Mail, Messages, Safari, Photos
           library): readable, refused (EPERM) or not there (ENOENT, inconclusive). --json prints
           {"v":1,"full_disk_access":true|false|null,"places":[{id,name,path,readable}]}
  status   index summary, recovery state, and known drives
           --all for every prefix; --check to evaluate backup health; --json (with --all)
  remove   stop backing up --profile <name>; moves it to <data>/removed/
  recovery setup   create or rotate this backup's recovery key (own server only)
  recover  rebuild a backup on a new machine: --server <url> --email <e>
           [--backup <name|hguid>]; asks for the recovery key (or BZ_RECOVERY_KEY)
```

Global `--data` (or `BZCLIENT_DATA`) sets the state directory; `--threads`
defaults to cores - 1. `backup`, `watch`, `push` and `daemon` take `--dry-run`, `--max-failures`, `--batches-in-flight` and `--post-client-info`.
On a Backblaze destination, `--post-client-info` turns on the hourly update check
(`clientversion.xml`). It is off by default because the official client attaches a report about
the computer (`bzpostinfo`) to it, and Glaze uploads that only when asked (protocol-parity R27).
Chunk and batch sizing is the official client's (files up to 15,000,000 bytes batched, bigger
files whole and alone up to 100 MiB, larger files in 10 MiB parts; a file with the same bytes as
an earlier upload is not sent again); it is not a setting.

### Upload retries and exit status

A pass follows the official client's target policy: it fetches four upload targets once, sends
each batch to its slot's target, and sends a refused batch at once to the slot's fallback target.
Up to four batches are on the wire at once, one per slot, as the official client has;
`--batches-in-flight` (1 to 4, default 4) lowers that. Batches are recorded in order, however they
finish, and the memory they hold is capped (192 MiB of planned batch size).
If both refuse, the pass fetches targets once more and ends; the batch waits for the next pass.
`--max-failures` (default 1, as the official client) is how many such batches in a row end the
pass. Each batch gets its own timestamp, as the official client's does.

A pass that ends with files still waiting (refused, or not tried) prints
`NOT FINISHED: N file(s) still waiting to upload` and exits 1. The daemon treats that as a failed
pass and tries again after 120 seconds instead of waiting for a file change.
`BZCLIENT_UPLOAD_TRACE=1` writes one line to stderr for each upload attempt: the call, the
target's host (no userinfo, path or query), the request size and the pod's answer. Every error,
trace line and `Debug` print passes through `bzkit::redact`: URLs lose userinfo, query and
fragment, and token, cookie and password fields and long token-like runs are replaced.

## Profiles (multiple backups, one destination)

A **profile** is the setup for one backup: its own identity (hguid), client-held key,
SQLite index, destination and folders, living under `--data/profiles/<name>/`. Many profiles can
target the same destination; on the server each is namespaced by its hguid, so
they can't read or correlate each other. This supports both one install driving
several backups and many installs each with one.

Use `--profile <name>` (or `BZCLIENT_PROFILE`) to select one. For `recover`, `--profile` names
the local profile to create, and `--backup` selects which backup to recover from the server.

```
bzclient --profile photos signin --server https://backup.example.com --email you@...
bzclient --profile photos backup ~/Photos           # back it up
bzclient status --all                               # one line per profile ('*' = active)
bzclient --profile photos status                    # just this profile
bzclient --profile photos backup                    # replay its recorded paths
bzclient backup --all                               # every profile, one after another
bzclient watch --all                                # one watch loop per profile
```

`signin` records its `--server` in the profile, so each profile can target a different
destination, and re-running `signin` without `--server` reuses it. `backup` and `watch` record
their paths and `--exclude` globs in the profile's `profile.json` (`scan` doesn't), so a bare
`backup` or any `--all` run replays them. `--all` takes no paths or excludes and skips profiles
with none recorded; one profile failing (say, an unmounted drive) doesn't stop the others, but the
exit status reports it. `watch --all` runs every loop under the one `--threads`
pool and lets one upload pass run at a time, so many profiles cost no more CPU
than one.

With one profile you never need to name it: a command uses the only one there
is, whatever its name (`default` until you choose another). With several and none named, `status`
(and `status --check`) covers all of them, `restore` picks the one that holds the path, and the
other commands stop and list the names. `signin` and `recover` always mean `default` unless
told otherwise.

`bzclient --profile <name> remove` stops backing one up: it waits for the batch in
flight and moves the directory to `--data/removed/`. The name must be typed: `BZCLIENT_PROFILE`
is not enough. Files already uploaded stay on the
destination. The moved directory still holds the private keys and tokens; delete it yourself
once you're sure you won't need them.
`signin --label "Home NAS"` gives a profile a display name; `--profile` stays its id.

A profile is what Backblaze calls a *computer*; the volumes it covers are its *drives*. Prefer
one profile per machine; see [docs/approach/backups-and-drives.md](../../docs/approach/backups-and-drives.md)
for when a second one is worth it.

## Exclusions

Glaze skips what the official Backblaze client skips. `--exclude <glob>` skips more
(`--exclude node_modules --exclude 'photos/*.jpg'`), and a glob starting with `!` keeps files
that are only skipped by default (`--exclude '!*.dmg'`). See
[docs/approach/exclude-rules.md](../../docs/approach/exclude-rules.md).

## Offline audit and status alerts

```bash
bzclient --profile photos verify --check-sha1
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

## Inheriting from the official client (dry run)

```bash
bzclient inherit --dry-run                                   # the official client's default folder
bzclient inherit --dry-run --from ~/bzdata-copy --verify-sha1 --json > report.json
```

Backblaze calls the feature "Inherit Backup State". Stage 1 only reads: it parses the official
client's `bzbackup/bzdatacenter/bz_done_*.dat` logs, folds them into per-path state, compares
that with the disk and with this backup's index, and checks the log's columns against the values
Glaze assumes. It changes nothing: the official files are opened read-only, nothing is created,
locked or uploaded, `bzfileids.dat` is not opened (only its presence and size are shown), and the
Glaze index is opened read-only with no fileId allocated. Without `--dry-run` the command creates a
new backup that continues the official one (no sign-in; the official client must be stopped; the
official folders are only read). It refuses with exit 2, writing nothing, when the state is
inconsistent. Design and stage 2: [protocol-parity.md](../../docs/approach/protocol-parity.md#inheriting-a-backup-from-the-official-client).

`--from` is the `bzdata` folder. The default is `/Library/Backblaze.bzpkg/bzdata` on macOS and
`C:\ProgramData\Backblaze\bzdata` on Windows. If reading is denied, copy the folder (a read-only copy is
best) and pass the copy with `--from`, or give the terminal Full Disk Access. `--samples N` keeps
N examples per list (default 20). `--verify-sha1` hashes files whose size and modification time
match and compares with the logged SHA-1; large files have no whole-file hash and are not read.
Which Glaze backup is compared follows `--data` and `--profile` (no profile means no comparison).

Exit 0 means the folder was read, even with unparsed lines. Exit 1 means it could not be read.

### `--json` schema (`v: 2`)

One object. Adding a field keeps `v`; renaming, removing or retyping one raises it. FileIds are
16-digit lowercase hex strings; sizes and counts are numbers.

| Field | Content |
|---|---|
| `v`, `kind` | `2`, `"inherit-dry-run"` |
| `read_only`, `note` | `true`, and the sentence that nothing was changed |
| `source` | `bzdata`, `datacenter`, `os`, `skipped_names` (`bz_done*` names not read) |
| `bzfileids` | `path`, `state` (`present`/`absent`/`unreadable`), `bytes`, `opened` (always `false`) |
| `days` | `count`, `first`, `last` (`YYYYMMDD`) |
| `files[]` | `name`, `day`, `split`, `bytes`, `lines`, `error` |
| `lines` | `total`, `blank`, `crlf`, `too_long`, `parsed`, `unparsed`, `by_version`, `by_action`, `columns_by_version` (version to column count to lines) |
| `unparsed` | `count`, `by_reason`, `samples[]` (`file`, `line`, `reason`, `text`), at most `--samples` |
| `paths` | `total`, `live`, `deleted`, `expired`, `incomplete`, `reference_only`, `live_with_unfinished_upload`, `large_live`, `with_dedup_refs`, `versions`, `multi_version` |
| `max_file_id` | the highest fileId in the log |
| `conflicts` | `path_with_several_ids` and `id_on_several_paths`, each `count` and `samples[]` |
| `anomalies` | `reassembly_without_parts`, `part_count_mismatch`, `duplicate_parts`, `abandoned_part_runs`, `reassembly_differs_from_parts` |
| `disk` | `compared`, `os`, `live_paths`, `foreign`, `not_absolute`, `missing`, `matching`, `differing` (each `count`, `bytes`), `size_same_mtime_differs`, `not_a_file`, `unreadable`, `sha1` (`same`, `content_differs`, `unverifiable_large`, `read_errors`; `null` without `--verify-sha1`), `would_import`, `would_upload` (`count`, `bytes`), `samples[]` |
| `glaze` | `state` (`compared`/`no_profile`/`unreadable`/`not_requested`), `index`, `error`, `compared`, `same_id`, `unknown_to_glaze`, `different_id` and `id_on_other_path` (`count`, `samples[]`) |

Paths of the other OS's style (`C:\` on macOS) are `foreign` and are not looked at. A live path
counts as `matching` when its size and its modification time in milliseconds equal the log's.
`would_import` is what stage 2 could take over without uploading; `would_upload` is what differs.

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

On a Backblaze destination Glaze uploads what the official client uploads: the same payload
envelope, sizing, fileIds and `bz_done` / `bz_comb` catalog
([protocol-parity.md](../../docs/approach/protocol-parity.md)). Production accepts the uploads
(small-file batches, medium files and 10 MiB parts), the web restore lists them and returns
them byte for byte, and so does the official Restore App
([production results](../../docs/approach/protocol-parity.md#production-results-2026-12-11)).
A Backblaze upload is "uploaded to Backblaze" or "accepted by the upload service" in the
output, never "backed up".

- `signin --server production` registers a new computer (named `<host>_YYYY_MM_DD`, as the
  official client names its computers). `inherit` takes over the official client's computer
  instead.
- Restore from Backblaze is `restore-account`, not `restore`. `restore` reads self-hosted
  destinations only.
- `restore-account` refuses a computer that uses a private encryption key. The checks so far used
  accounts without one.
- Known differences from the official client are listed in
  [protocol-parity.md](../../docs/approach/protocol-parity.md); coverage is in
  [coverage.md](../../docs/protocol/coverage.md).

## Security

- **The profile is a credential.** `<data>/profiles/<name>/` holds the host keys, the identity,
  the index and `bzdata`. With the host id and public key another program can resume writes
  under this computer's identity, and a copied public key proves nothing about the device
  ([review](../../docs/approach/backblaze-security-review.md), "Host installation data can confer
  write access"). Treat a copy of the profile, a backup of it, or a disk image that contains it
  as a secret: do not put it in a shared folder, a ticket or a support bundle, and do not
  restore it onto a second computer while the first is active.
- **Owner-only on disk.** Glaze creates directories `0700` and files `0600` (Unix) and checks
  this each time a backup is opened: anything looser is fixed and reported on stderr as
  `warning: ... owner-only`. On Windows no mode bits exist; state under `%USERPROFILE%` inherits
  that folder's ACL, a `--data` folder elsewhere inherits its parent's, and Glaze does not check
  or change those ACLs. Keep `--data` inside your user profile.
- **One writer per computer.** Never run the official Backblaze client and Glaze (or two
  copies of one profile) at the same time. `inherit` and `takeover` print a warning; Glaze only
  checks that the official client is not running when `inherit` starts.
- **Keep catalogs and traces out of shared diagnostics.** The index and catalog segments keep
  sizes, identifiers and SHA-1 values that identify known files; logs and `BZCLIENT_UPLOAD_TRACE`
  output carry host names and paths. `status --json` reports only the backup name, account
  email, server, source folders, counts and health text (no keys, host ids, tokens or catalogs),
  and shows only the first 8 characters of the host id in its text form. `signin`, `inherit` and
  `restore-account` print full host ids: do not paste them next to a profile file. Send the output
  of `status`, never the profile folder.
- **Command-line secrets.** `--password`, `--code` and `--recovery-key` are visible to other
  users in `ps` and are kept in shell history. They still work for scripts, are marked
  discouraged in `--help`, trigger a warning when typed (the value is never echoed), and are
  not needed: use the prompt, `--password-stdin` (first line of stdin; the second-factor code,
  if asked, is the next), or `BZ_PASSWORD`, `BZ_CODE` and `BZ_RECOVERY_KEY` in the environment.

## Notes

- Both destinations get the official envelope, `sealed_FEK(256) + AES-128-CBC(zlib(slice))`
  followed by the shared `qbzend` marker. For a Glaze destination the key and IV are sealed to
  the backup's RSA data key inside each chunk, so the index and catalog hold only a random
  16-byte version tag. Versions uploaded before this used `flag + IV + ciphertext` with the
  file key sealed in the index and catalog. Restore still reads them.
- Byte identity with the TS and Swift implementations is enforced by the shared
  [`conformance`](../../conformance) vectors (`cargo test -p bzkit --test conformance`).
