# Glaze for macOS: replacing the Backblaze app

**Goal.** One Mac (a family member's) runs Glaze instead of the Backblaze app: same backups,
far less CPU, a menu bar icon that says "backed up" or what needs attention.

## Pieces

| Piece | What | Where |
|---|---|---|
| Engine | Rust `bzengine` (index, scan, upload, restore, recovery) | `packages/bzengine` |
| Daemon | `bzclient daemon`: one supervisor for every backup, launched by launchd at login | `apps/bzclient` |
| Service | `bzclient service install|uninstall|status`: writes/loads the LaunchAgent (CLI and Linux). The app registers its own agent instead (below) | `apps/bzclient` |
| Menu bar app | `Glaze.app`: SwiftUI `MenuBarExtra`; renders daemon state, sends commands | `apps/glaze-macos` |

The menu bar app holds no engine logic (docs/approach/one-engine.md). It runs the bundled
`bzclient` binary and reads JSON.

## Contract between the app and the CLI/daemon

All under the data directory `D` (default `~/.bzclient`, override `BZCLIENT_DATA`).

**`bzclient status --all --json`** prints one JSON object on stdout and exits 0:

```json
{
  "v": 1,
  "engine_version": "0.2.0+420",
  "daemon": {"running": true, "pid": 4242, "state": "idle", "paused": false,
              "started_at": 1765200000, "last_error": null, "version": "0.2.0+420"},
  "backups": [
    {"name": "default", "registered": true, "server": "https://backup.example.com",
     "label": "Home NAS", "account": "you@example.com",
     "destination": "glaze",
     "recovery": "ready",
     "sources": ["/Users/me"],
     "files": 120345, "uploaded": 120300, "pending": 45, "rejected": 0, "deleted": 12,
     "last_backup_at": 1765203600,
     "last_complete_pass_at": 1765203600,
     "absent_sources": [{"path": "/Volumes/Photos SSD", "label": "Photos SSD", "since": 1765100000}],
     "health": [{"condition": "pending", "kind": "progress", "detail": "45 files waiting"}]}
  ]
}
```

- `daemon.state`: `stopped` | `idle` | `scanning` | `uploading` | `paused`.
- `engine_version` (added): the version of the `bzclient` answering, `<version>+<build>`. `daemon.version` (added): the version the running daemon started as, from `daemon.json`; absent when no daemon runs or it predates the field. When both are known and differ, the app restarts the daemon ([app-updates.md](app-updates.md#daemon-handover)).
- `name` is the id `--profile` takes. `label` (added) is what the user calls the backup, or `null`; the app shows it in place of `name`. `account` (added) is the email signed in with, or `null` for a backup registered before it was recorded.
- `destination`: `glaze` | `backblaze`. `recovery`: `ready` | `not_set_up` | `unsupported` |
  `unregistered`.
- `deleted` (added): files deleted from the Mac whose backed-up versions are kept. They are also counted in `files` and `uploaded`, never in `pending` or `rejected`. Older engines omit it; read a missing value as 0.
- `last_backup_at`: epoch seconds of the last completed upload, or `null`.
- `last_complete_pass_at` (added; `last_backup_at` is unchanged): epoch seconds of the last pass that finished with nothing left to do (no pending, rejected or changed files, no refusal). `stale` follows this, not `last_backup_at`, so a Mac whose files have not changed stays healthy. `null` until a first full pass.
- `absent_sources` (added): recorded sources that are not there now (an unplugged drive), each with `path`, a friendly volume `label` and `since` (epoch seconds of the first time it was missing). The rest of the backup carries on without them.
- `health`: the same conditions as `status --check` (empty = healthy). Each entry has `condition`, `detail` and, added, `kind`: `problem` | `progress` | `info`. `status --check` and the notify hook ignore `info`.
- Condition names and kinds (`HEALTH_CONDITIONS` in `bzengine::app`): `unregistered`, `moved`, `recovery`, `catalog`, `stale`, `rejected`, `unreadable`, `bzdone`, `full_disk_access`, `drives` are problems; `pending` is progress; `drive_absent` is info. `stale` is a problem only after the age limit has passed since the last complete pass (or since registration, when none has finished yet); a first backup that is under way, or that has files waiting, reports `pending` progress ("first backup in progress: N file(s) waiting") instead.
- New conditions: `moved` ("this backup belongs to another Mac": the machine id stored at registration differs from this Mac's; uploads are refused until `takeover`), `full_disk_access` (macOS only; the daemon probes protected locations directly: EPERM means no access, ENOENT is inconclusive, so it is never raised on a guess; the probe result is also in `daemon.json`), `drive_absent` (info: "Photos SSD not connected for 3d0h; it backs up again when it is back (flagged after 7 day(s))"), and `drives` (problem: the same source once it has been gone for `max_drive_absence_days`, default 7).
- `bzdone` (new) means the official-format backup log (`bz_done`) disagrees with the index, would shrink if published, or skipped a path it can't write. The detail is the engine's own text; the app shows it as it does any other problem.
- `unreadable` is for per-file errors only. The detail starts with the count, then the first path and its reason: "1204 files can't be read: first /Users/me/Library/Mail (Operation not permitted)" ("1 file can't be read: …" for one).
- Limits: `status` takes `--max-age-hours` and `--max-drive-absence-days`, and also reads the limits the daemon runs with from `daemon.json` (`limits`), so the app sees the same verdict as the daemon. Per value the order is flag, then `daemon.json`, then env (`BZCLIENT_MAX_AGE_HOURS`, `BZCLIENT_MAX_DRIVE_ABSENCE_DAYS`), then the default.
- Unknown fields must be ignored by readers. `v` bumps only on a breaking change. The app decodes `v`; if `v > 1` it shows a gentle "Update Glaze" note and keeps working with the fields it knows.
- How the app reads `health`: each entry's `kind` decides (`problem` is a problem, `progress` is progress, `info` is a calm note). Without `kind` (an older engine) it classifies by name: `pending` progress, `unverified` (no longer sent by the engine) and `drive_absent` info, `unregistered` not set up, everything else a problem, including conditions it has never heard of (a new problem is never hidden). `unregistered` always means "not set up". `moved` is its own state ("This backup belongs to another Mac", action Take Over Backup… = `bzclient --profile N takeover`). A legacy `stale` with "no completed backup recorded" is progress ("First backup in progress") while files are pending or a backup is running.
- Full Disk Access comes from `full_disk_access`. An older engine (an `unreadable` entry with no `kind`) whose detail says "Operation not permitted"/EPERM is still read as Full Disk Access; an engine that sends `kind` is trusted, so its other `unreadable` entries show as "N files couldn't be read".
- "Backed up X ago" follows `last_complete_pass_at` when present and non-null, else `last_backup_at`. A backup with neither is a first backup.
- `absent_sources` (and `drive_absent`) show as a calm line under the backup, "Photos SSD not connected — will back up when plugged in", without changing the green state. `drives` (gone past the grace period) is a problem and its entry's own text is shown; the same drive isn't repeated as a calm line.

**Daemon state file** `D/daemon.json`: the daemon's half of the above (`pid`, `state`,
`paused`, `started_at`, `last_error`, `updated_at`), rewritten atomically on change. Added fields:
`limits` (`max_age_hours`, `max_drive_absence_days`, `catalog_interval_secs`: what the daemon runs
with) and `full_disk_access` (`true`/`false`, from its own probe; absent when unknown).

**Daemon logs.** The service writes launchd's output to `D/logs/launcher.log` (tiny). The daemon
redirects its own stdout/stderr to `D/logs/daemon.log` (`bzclient daemon --log-file <path>`, set in the
plist) and rotates it at about 5 MB (`BZCLIENT_LOG_MAX_BYTES` overrides), keeping one old copy
(`daemon.log.1`). launchd opens `StandardOutPath` itself, so renaming that file would not redirect it; the
daemon re-opens its own file instead.
`status --json` reads it, and reports `running: false` when the pid is gone.

**Commands** (each exits 0 on success; the app shows stderr on failure):

| Command | Effect |
|---|---|
| `bzclient pause` / `bzclient resume` | create/remove `D/paused`; a running pass ends after the batches in flight (up to four) and the daemon idles |
| `bzclient --profile <name> remove` | stop backing it up from this Mac. Waits for the batches in flight, then moves the profile (keys and index included) to `D/removed/`. Files already uploaded stay on the destination |
| `bzclient backup --all` | run a pass now (the daemon serializes it via the per-backup lock). Exits 1 (stderr `error: upload incomplete: N file(s) still waiting ...`) when the pass ends with refused batches, so the app shows an error, never "Upload finished" |
| `bzclient --profile <name> ls [--under <path>] --json` | list what can be restored (below) |
| `bzclient --profile <name> restore <path> --to <dest>` | restore one file; `--to` must not exist yet, so the app picks a free name. The app always passes `--profile`: the Restore Files window knows which backup it listed. `--version <uploaded_at>` (epoch seconds from `ls`; a number below 10^9 is an index, newest first: 0 is the latest, 1 the one before) restores an older version. Without `--profile`, bzclient picks the only backup, or the one whose index holds the path, and otherwise errors naming the choices. Read-only commands (`restore`, `ls`, `status`) never create a backup: a typo is "no such backup" |
| `bzclient --profile <name> recovery setup [--json]` | New Recovery Key…: the key is printed the moment the server holds it. With `--json` one line: `{"v":1,"recovery_key":"…","retired_keys":n,"catalog_published":bool,"warning":null\|"…"}`. `catalog_published: false` plus a `warning` means the key is valid but the catalog republish is pending (the next pass retries it). It rotates the data key and the catalog key; the old recovery key stops working |
| `bzclient --profile <name> sources set <paths…>` | replaces the recorded sources without scanning or uploading; the recorded excludes are kept. A path that is not there is still recorded (an unplugged drive). A running daemon restarts that backup's watch |
| `bzclient --profile <name> backup --dry-run <folders…>` | records the folders after a stat-only scan, without uploading. Without `--exclude` it now keeps the recorded excludes (it used to reset them); with `--exclude` it replaces them. The app no longer uses it (it uses `sources set`) |
| `bzclient --profile <name> takeover` | Take Over Backup…: for a backup copied from another Mac. Re-reads the catalog, raises the next fileId by a safety gap (1,000,000) so ids never collide with the other Mac's, and records this Mac's id. Works offline for a backup without recovery |
| `bzclient access --json` | Full Disk Access page: `{"v":1,"full_disk_access":true\|false\|null,"places":[{"id","name","path","readable":true\|false\|null}]}`. `readable: null` means the place isn't there, which says nothing either way; any `false` makes `full_disk_access` false. Ids today: `mail`, `messages`, `safari`, `photos`. The app asks before taking over (any refused place) and before starting folders that contain a refused place, then polls about every 1.5 s while the page is up. An engine without the command (non-zero exit, or no JSON) never blocks setup |
| `bzclient service restart` | after access arrives: `launchctl kickstart -k` (or `systemctl --user restart`) so the daemon reads with the new access. Prints `restarted`, or `not running` and changes nothing |
| `bzclient service install` / `uninstall` | LaunchAgent `~/Library/LaunchAgents/net.glaze.bzclient.plist` running `bzclient daemon`. The app uses it only outside a bundle (`swift run`, tests), and `uninstall` to remove an older install before registering |
| App agent (`SMAppService.agent(plistName: "net.glaze.agent.plist")`) | plist at `Glaze.app/Contents/Library/LaunchAgents/`, written by `build-app.sh`: `BundleProgram Contents/Resources/bzclient`, `daemon --log-in-data` (log to `D/logs/daemon.log`, data dir from the default), same keys as the file plist, no `StandardOutPath`. macOS lists it under Glaze in Login Items & Extensions. `requiresApproval` shows "Turn on Glaze in Login Items & Extensions…" and opens System Settings. Label `net.glaze.agent`, not `net.glaze.bzclient`: macOS keeps a background-item record per label, and the record a `service install` left (with its disabled state) was applied to the app's agent, so `register()` failed with "Operation not permitted" (seen 2026-12-12). `service status` and `restart` treat a loaded `net.glaze.agent` with no file as installed ("registered by the Glaze app") |

## Several backups

Each backup has its own destination, sign-in, keys, folders and exclusions, and one daemon runs them all, taking turns to upload.

- **Menu.** Short on purpose: the headline, a detail line only when it adds something the backup lines don't, one line per backup ("Name · Backed up 5 minutes ago"; a problem the headline already names isn't repeated under it), then the state's primary action, Back Up Now, Pause Backups, Show Recovery Key… (only while a key is unsaved), Restore Files…, Settings… (⌘,) and Quit. With more than one backup, each backup's line opens it in Settings. Choose Folders…, New Recovery Key…, Open Logs…, Add Backup… and Manage Backups… live in Settings, and there is no Check for Updates… item (an update item shows only while one is waiting). Opening Glaze again while it runs shows Settings.
- **Settings.** A sidebar of backups, Add Backup in the toolbar, and the selected backup's Destination and Folders as sections beside it, with Remove Backup… under them (also in the sidebar row's context menu). Folders is the standard editable list: + (an open panel, several folders) adds, − removes the selected folder after an alert (not the last one), and each change is saved at once with `sources set` (no service restart; a running daemon notices). Errors show inline. A backup with no folders keeps Choose Folders…, which finishes setup. A folder says which other backups also hold it. Open Logs… is in Destination. Copy to Another Destination… starts Add Backup with the same folders.
- **Add.** The setup window has an optional name beside the sign-in fields (free text, sent as `--label`; left empty it is the destination's name; the app derives an unused id from it).
- **One unfinished backup** (no folders) beside working ones is shown as a problem with that backup; it doesn't block the others.
- **Not built:** General and Performance settings, per-backup exclusions in the app, per-backup pause and schedule, renaming.

## Setup from the app: `signin --json`

`bzclient [--profile <name>] signin --server <url|production> --email <e> [--label <text>] --json` speaks JSON
lines, one object per line on stdout. The app answers each challenge with one line on stdin
(the plain answer text, newline-terminated). Nothing is prompted on the terminal in this mode,
and human text goes to stderr only.

```json
{"v":1,"event":"challenge","type":"password"}
{"v":1,"event":"challenge","type":"totp"}            // or "sms" (the code was just sent), "email", …
{"v":1,"event":"error","message":"credential problem: bad_password","retryable":true}
{"v":1,"event":"registered","backup":"default","server":"https://…","hguid":"…","account_id":"…",
 "destination":"glaze","recovery":"ready","recovery_key":"ABCD-EFGH-…"}
```

- Every line carries `"v":1` (added). Readers ignore unknown fields.
- A backup that is already registered is not replaced: `signin` (also with `--json`) ends with a non-retryable error that mentions `--force`, and changes nothing. `signin --force` registers anew and keeps the old keys under `keys/old` so older versions stay restorable.
- After a `retryable` error the same challenge is re-sent, up to 3 attempts per challenge.
  A fatal error is `{"event":"error","retryable":false}` and exit 1.
- `recovery_key` is present only on a `glaze` destination with `recovery: "ready"`. The app
  must show it once, offer Copy, and require "I've saved it" before continuing. It's never
  written to disk by the app.
- `recovery` is `ready`, `failed` (with `recovery_error`) or `unsupported` (Backblaze).

**The window.** Setup runs in a window of its own (`SetupWindow.swift`), opened by the app on first run. Every page has the same header: icon, title, help text. Destination, email and password are one page. The app answers the `password` challenge from the form, and shows a code field on the same page if a second challenge follows. A wrong password is shown above the fields and the corrected one goes to the same session; Send a New Code (text message) signs in again.

**Order and safety.** The key exists the moment the backup registers, so it is shown first, before the folders: sign in (and code), **recovery key**, folders. Starting the backup shows progress on the folders page, then the window closes. The app then runs `bzclient --profile <name> sources set <folders…>` to record the folders (no scan, no upload, excludes kept), and registers the daemon with `SMAppService` (`bzclient service install` outside a bundle).

- The key is held in memory only (never written to disk or logged by the app; "Save as Text…" writes only where the user chooses). "I've saved my recovery key" is required to continue.
- Cancelling before confirming asks "Your recovery key hasn't been saved yet": Cancel (back to the key), or Close Anyway. The window's close button doesn't ask. Closing anyway keeps the key in memory for the app session; the menu and Settings offer "Show Recovery Key…" until it is confirmed.
- **Resume.** A registered backup with no `sources` shows "Setup isn't finished" with "Finish Setting Up Glaze…" as the primary action, which opens setup at the folders step (after any unconfirmed key). "Start Glaze Backups" never starts a daemon for a backup with no folders; it routes to finishing setup. The window also opens for New Recovery Key… (folders are edited in Settings › Backups with `sources set`, not here) (warns first, with a Create New Key button that is destructive and not the default, then runs `recovery setup --json`; the engine's `warning`, for example a pending catalog republish, is shown under the key, and the key is held with that warning if setup is cancelled).
- Cancelling after sign-in keeps the registered backup; Settings shows it with Choose Folders….
- The window sizes to each step's content. There is no final screen.

Paths: the CLI records sources and indexes files under their **canonical** path
(`realpath`), so the initial scan and the FSEvents-driven daemon agree, for example on
`/var` vs `/private/var`. `restore <path>` canonicalizes its argument the same way, and
falls back to the absolute path when the file no longer exists.

**`ls --json`** (added): one object, `{"v":1,"backup":"photos","files":[{"path":"/…","size":123,"mtime":1765000000,"uploaded_at":1765203600,"exists_locally":false,"deleted_at":1765290000,"state":"uploaded","versions":[{"uploaded_at":1765203600,"size":123}]}]}`. It lists every restorable file, including ones deleted from the Mac (`exists_locally: false`, and `deleted_at`, the Unix time a scan found it gone, `null` while it is present; both come from the index, so a deletion shows after the next scan or watcher event, and a file on an unplugged drive still shows as local), `versions` newest first. `--under <path>` (also `--path-prefix`) keeps only paths under that directory or the single file.

## Restore Files

"Restore Files…" in the menu opens a window (`Window("Restore Files", id: "restore")`, native list, detail pane and toolbar; the toolbar is the system's glass on macOS 26). It runs `bzclient --profile <name> ls --under <dir> --json` and nothing else for browsing: the app keeps no catalog.

- **Browse by folder.** A backup's `sources` are the top. One folder opens straight away; several show a list of them first. Opening a folder asks `ls --under <folder>` once, and everything below it is answered from that listing (the engine lists recursively), so navigating deeper doesn't re-run `ls`. Paths are compared canonically (`realpath(3)`, like the engine: `/var` and `/private/var` agree).
- **Search** by file name looks through the current folder and the folders inside it (at the top, every backed-up folder is loaded first).
- **Deleted files** (`exists_locally: false`) are greyed with a "Deleted" tag. A file with `state` other than `uploaded` and no versions says "Not backed up yet" and can't be restored.
- **Versions.** Choosing a file lists `versions` newest first; the latest is chosen by default. Restoring the latest passes no `--version`; an older one passes `--version <uploaded_at>`.
- **Destination.** `~/Downloads/Restored from Glaze` by default, Change… picks another folder. The app never overwrites: `restore --to` takes a path that doesn't exist, so a taken name becomes "name 2.ext", and an older version is named by its date ("name (2026-12-03 14.02).ext"). The folder is created if needed.
- **Several backups.** A backup picker joins the toolbar when more than one Glaze backup can restore. Backblaze backups are not offered yet.
- Errors are bzclient's own stderr text, shown in the window.
- Folders restore one file at a time: `restore` takes one file.

## Decision: one app for backup and restore

**Decided 2026-12-08.** Glaze ships one app. Restore stays in Glaze.app and runs on the same
`bzclient`/`bzengine`. There is no separate restore or downloader app.

**Why Backblaze ships two.** Backblaze never says why. Since 9.0.0.742 it has shipped a
standalone `BackblazeRestore.app` beside the backup client
([client-revisions.md](../protocol/client-revisions.md)). It replaced the older Downloader,
which only fetched restores created on the website over `bzftp`
([capture-log.md](../protocol/capture-log.md) §8c, §8h). From the recovered binaries,
the likely reasons are these:

| Reason | Evidence | Relevance to Glaze |
|---|---|---|
| Restore covers the whole account, backup one computer | The Restore app calls `api2/list_b1_computers`, so you can pick any computer; the backup client is tied to one `hguid` | **Yes**: restoring onto a new or borrowed Mac is the main case |
| Installing the backup client registers a computer and starts uploading | The installer calls `api2/at_install_time_add_host`; "inherit backup state" is a separate step (§8e) | **Yes**: getting files back must not turn the Mac into a backup computer |
| Different permissions | Backup is an installer, a root daemon (`bzserv`) and Full Disk Access; Restore is a user app in a DMG | Partly: one app bundle can provide a restore-only path |
| Different sign-in | Restore needs a `secure.backblaze.com` web session (SSO, `JSESSIONID`, Cloudflare); the client token isn't accepted (§8h) | Backblaze only, and we can't drive it (below) |
| Different codebase and release schedule | Swift/TCA over a C++ layer shared with Windows, separate from the old `bzdesk` client | No: Glaze has one engine ([one-engine.md](one-engine.md)) |

**What we take from it.** The split solves two real problems: restoring without becoming a
backup computer, and restoring without installing the backup machinery. Glaze solves both
inside the one app. Two apps would mean a second UI and a second mock to keep in step with
the engine, and users would have to know which app to open.

**First run asks what the person came to do:** Back up this computer, Restore files, or Replace a
computer. With the Backblaze app installed (`/Library/Backblaze.bzpkg` exists), Take over from the
Backblaze app is added first and preselected, and starting a new backup stays available. The screen
shows the full design, but Restore files and Replace a computer aren't built: Continue on them shows
"This isn't built yet".

**Taking over** (`Takeover.swift`) has no sign-in:

1. **Check Backup** runs `inherit --dry-run --json`, which only reads, and shows how many files are
   already uploaded and how many changed since.
2. The person stops the Backblaze app.
3. **Take Over** runs `inherit --json`. The engine refuses, writing nothing (exit 2), while that app
   is running or its state is inconsistent. It can't be cancelled once started.
4. The folders page follows, then the background service. Deletions are only detected inside the
   chosen folders, so choosing fewer than the Backblaze app had records nothing as deleted.

Before Check Backup, the app asks `bzclient access --json`; any refused place opens the Full
Disk Access page first (below). A check that is still refused offers the same page.
**Not yet run against a real Mac install:** where the app
keeps `userPub.pem` and `bzinstall.xml` on macOS is assumed (spec, "What `inherit` reads"), whether
Full Disk Access is enough to read them is unknown, and so is the best way for a person to stop it.

### Full Disk Access page

Option D in [the onboarding note](../notes/2026-12-12-full-disk-access-onboarding.md). One setup
page, three ways in: before taking over, before starting folders that contain a refused place,
and from the menu's **Allow Full Disk Access…** when the daemon reports `full_disk_access`.

- It lists the protected places (Mail, Messages, Safari, Photos library) that are there and
  can't be read, as `LabeledContent` rows with SF Symbols. Places that aren't on this Mac are left out.
- The numbered steps follow this Mac's System Settings: before macOS 27.3, turn on Glaze or add it
  with +; from 27.3, + then **Bypass System Protections** (OK for each kind of data), with a line
  on why Choose Folders isn't enough. No picture of System Settings: it would go stale.
- **Open System Settings** opens the Full Disk Access pane (`Privacy_AllFiles`; from 27.3 it may
  stop at Privacy & Security, so the steps say to click Full Disk Access). The page then polls
  `access --json` and turns into "Glaze Can Read All Your Files" by itself; no "I'm done" button.
  When access arrives the app runs `service restart`, so nobody needs System Settings' Quit & Reopen.
- A Choose Folders grant (27.3) shows as **Glaze Can Read Some of Your Files**, with the places
  still refused and the ones that open marked Readable.
- **Not Now** (or **Continue Without Them** when partly granted) carries on: the backup never waits
  for this page, and the menu keeps showing the state.

Seen in snapshots only (`setup-access-*`, light and dark). Not yet tried on a real Mac: whether
the grant reaches the LaunchAgent daemon (roadmap M3, the "responsible process" question), and the
27.3 flow itself.

Planned:

- **Restore and replace from the welcome screen** (mocked in `apps/mocks`). They go to a page
  headed by the choice, with the destination and its sign-in fields.
- **Restore from another computer** (mocked in `apps/mocks`). On Backblaze, Restore files goes: sign in, pick a computer on the account,
  browse its files (`restore-account`; not yet run on production, and computers with a private
  encryption key are refused). On a Glaze server: sign in, pick one of the account's backups,
  enter the recovery key, then browse it in Restore Files. It doesn't add a computer to the account, start the daemon
  or ask for Full Disk Access. Restore files leaves the recovered backup read-only on this Mac;
  Replace a computer continues it here (`takeover`), which for another computer's Backblaze
  backup isn't built. The engine part exists:
  `recover` rebuilds the index on a fresh machine, verified end to end against a glaze server
  ([recovery.md](recovery.md)). The app flow and the read-only guarantee are new. The app runs
  without being installed, so this path also works straight from the DMG.
- **Download Backblaze restores.** Glaze can't create Backblaze restores: the create step
  needs the web session described above, which is behind a Cloudflare challenge from scripts (§8g, §8h).
  It can list restores already created on the website (`restoreinfo`) and download each
  signed `b2_url` ZIP with the client token. This was tested against production for an
  official-client upload (§8b, §8d). Restore Files would show these under "Prepared restores",
  with a link to create a restore on the Backblaze website. That replaces the old Downloader.

**What would justify a second app.** Restore would need privileges the main app must not have,
or a platform (iOS, the Mac App Store sandbox) would have to forbid the backup daemon in the same
bundle. Even then it would be a separate target sharing `bzengine` and the same views, not a
separate codebase.

## Honesty rule for mixed setups

Green "Your files are backed up" requires **every** registered backup to be a Glaze destination and healthy. A Glaze server plus a Backblaze upload reads "Backed up to your server · Uploaded to Backblaze" with a blue badge. Back Up Now says "Upload finished" when any backup is Backblaze, and the app carries no other caveat for Backblaze: a Backblaze upload is "uploaded", never "backed up", and that is the whole rule. A Glaze backup that has never completed is "First backup in progress", never green.

## Polling

`status --all --json` runs every 5 s while the menu is open or the setup window is on screen, every 60 s otherwise, and once immediately when the menu opens (observed through `NSMenu`'s tracking notifications).

## Backblaze as the destination: restore is verified

Verified on a real account on 2026-12-11 ([production results](protocol-parity.md#production-results-2026-12-11)): a file Glaze uploaded
restores byte for byte through Backblaze's web restore (P10) and the official Restore App (P16),
Glaze takes over an official install (P12, on Windows), and the official client inherits it back
(P13). The record is in [backblaze-takeover-verification.md](backblaze-takeover-verification.md).

- Glaze replaces the Backblaze app. With it installed, setup opens on Take over from the Backblaze app: the person quits
  it, and Glaze uploads. Starting a new backup beside the app stays available as the other choice.
- Accounts with a private encryption key aren't covered.
- On a `backblaze` destination the app says "Uploaded to Backblaze" and the time, with no note about verification
  or the Backblaze app.
- A glaze-server destination is fully supported: backup, restore, recovery, all verified
  end to end in CI.

## Design

The app is built from the platform's standard SwiftUI/AppKit components, so the system supplies Liquid Glass on macOS 26 and the classic look before. Rules: [`AGENTS.md`](../../AGENTS.md). Nothing is drawn to imitate a control: there are no custom-drawn views (the state glyphs in the menu are plain SF Symbols; the menu bar icon is the mono muffin drawn as a template image, with a badge per state: alert, pause, half-strength when stopped or not set up, a ring while backing up — `MenuBarIcon.swift`, snapshot `menubar-icons.png`).

### Component choices per surface

| Surface | Components | Why (HIG) |
|---|---|---|
| Menu bar extra | `MenuBarExtra(.menu)`: disabled items for status (headline, one line per backup with its last backup or progress, other problems), `Button`s for commands, `Toggle` for Pause, `Divider` | [The menu bar](https://developer.apple.com/design/human-interface-guidelines/the-menu-bar): a menu bar extra shows a menu. |
| Restore Files | `NavigationSplitView` (sidebar `List` of backed-up folders, shown only when there are several), detail `Table` (Name, Date Modified, Size, sortable; double-click or Return opens a folder; context menu with Open or Restore), `.toolbar` (back and forward through the folders visited, backup `Picker`, refresh, Details), `.searchable`, `.navigationTitle`, `.inspector` with a grouped `Form` (version `Picker(.radioGroup)`, destination `LabeledContent`, default-action Restore), `ContentUnavailableView` | [Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars), [Search fields](https://developer.apple.com/design/human-interface-guidelines/search-fields), [Windows](https://developer.apple.com/design/human-interface-guidelines/windows). The system draws toolbar, sidebar and search as glass on 26. |
| Settings | `Window` scene with `NavigationSplitView` and a full-height sidebar (not the `Settings` scene, whose preference-tabs title bar centres the title and pushes toolbar items onto a row of their own); Settings… (⌘,) comes from `CommandGroup(replacing: .appSettings)`. Sidebar `List` (220 pt) of Updates, License and the backups with a row context menu, Add Backup in the sidebar’s `.toolbar`, the pane’s name as the window title, detail grouped `Form` with `LabeledContent` rows and a bordered `List` of folders with borderless + / − `Button`s beneath it; confirmation `.alert` | [Settings](https://developer.apple.com/design/human-interface-guidelines/settings), [Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars) |
| Setup | Its own `Window`: `Form(.grouped)`, `Picker(.radioGroup)` for the destination with a `Link` under it, `TextField` / `SecureField`, `LabeledContent`, `GroupBox` with a selectable monospaced `Text` for the recovery key, `Toggle(.checkbox)`, footer `Button`s: primary `.defaultAction` + `.borderedProminent`, Cancel `.cancelAction` | [Windows](https://developer.apple.com/design/human-interface-guidelines/windows), [Onboarding](https://developer.apple.com/design/human-interface-guidelines/onboarding), [Designing for macOS](https://developer.apple.com/design/human-interface-guidelines/designing-for-macos): dialog buttons and default actions. |

**Menu style decision: `.menu`.** The HIG asks a menu bar extra to show a menu unless its content is too complex for one. Glaze's status fits as disabled items: long text (an engine error) wraps onto several items, and upload progress is a percentage rather than a bar. A system menu does not update every row live while open.

### Availability matrix

Deployment target macOS 13. The build has zero availability warnings (the compiler enforces gating at this target).

| Feature | Minimum macOS | Fallback |
|---|---|---|
| `NavigationSplitView`, `Table`, `Form(.grouped)`, `.searchable`, `.toolbar`, `MenuBarExtra`, `Picker(.radioGroup)`, `Toggle(.switch/.checkbox)` | 13 | none needed |
| `.inspector` | 14 | `HSplitView` with the same detail view as a trailing pane |
| `toolbar(removing: .sidebarToggle)` in Settings | 14 | the system's sidebar button stays |
| `ContentUnavailableView` | 14 | a `VStack` of symbol, title and detail |
| `buttonBorderShape(.capsule)` | 14 | system default rounded-rectangle button |
| Symbol content transition `.replace` | 14 | no transition |
| `symbolEffect(.pulse)` while backing up | 15 | static symbol (the symbol shape already differs per state) |
| Liquid Glass on toolbar, sidebar, buttons, menus | 26 | the system's classic materials and bordered buttons (automatic) |

`GlazeUI/GlassSupport.swift` holds these gates and the `glazeLegacyStyle` environment value (default: not available on 26). Views read it for choices that are theirs to make (today: button shape). Light/dark, Reduce Motion, Reduce Transparency and Increase Contrast come from the system components.

### Universal binaries

`scripts/build-app.sh` builds Glaze with `swift build -c release --arch arm64 --arch x86_64` and bzclient for `aarch64-apple-darwin` and `x86_64-apple-darwin` joined by `lipo`. Both use `MACOSX_DEPLOYMENT_TARGET=13.0`. The script prefers rustup's toolchain (a Homebrew `rustc` has only the host std) and prints `lipo -info` and `vtool` minos for every slice. CI builds the app, then fails if any binary lacks a slice or has minos above 13, and smoke-tests the x86_64 bzclient under Rosetta.

### How snapshots are rendered

`swift run GlazeSnapshot [outdir]` writes `snapshots/*.png` and `snapshots/menu-*.txt`; `GLAZE_SNAPSHOT_LEGACY=1 swift run GlazeSnapshot snapshots/legacy` writes the legacy set. Settings, setup and restore are hosted in a real offscreen `NSWindow` (`NSHostingController`, so SwiftUI toolbars, search and inspector become real `NSToolbar` items) and captured with `bitmapImageRepForCachingDisplay` + `cacheDisplay`. Real AppKit controls appear; there are no look-alikes in the product views or the tool.

Limitations, stated plainly:

- A system menu can't be drawn without opening it on screen and taking focus, so each menu state is written as text: the items AppKit builds from the view (`NSHostingMenu`, macOS 14.4+), with dimmed and checked items marked. Symbols and layout aren't recorded.
- The tool process is not the active app, so controls draw in their inactive look: no accent on the prominent button, dimmed title text and traffic lights.
- `cacheDisplay` does not capture window-server glass, so the 26 set shows toolbars as flat system fills.
- `GLAZE_SNAPSHOT_LEGACY=1` flips the choices the views make themselves. It cannot make macOS 27 draw macOS 13 controls: the legacy images show this system's controls with the legacy-style environment value, not a pre-26 OS.
- Needs to run outside a sandbox (in a sandbox the windows render empty).
- The live running app is the final proof; these images are not screenshots of it.

