# Glaze for macOS: replacing the Backblaze app

**Goal.** One Mac (a family member's) runs Glaze instead of the Backblaze app: same backups,
far less CPU, a menu bar icon that says "backed up" or what needs attention.

## Pieces

| Piece | What | Where |
|---|---|---|
| Engine | Rust `bzengine` (index, scan, upload, restore, recovery) | `packages/bzengine` |
| Daemon | `bzclient daemon`: one supervisor for every backup, launched by launchd at login | `apps/bzclient` |
| Service | `bzclient service install|uninstall|status`: writes/loads the LaunchAgent | `apps/bzclient` |
| Menu bar app | `Glaze.app`: SwiftUI `MenuBarExtra`; renders daemon state, sends commands | `apps/glaze-macos` |

The menu bar app holds no engine logic (docs/approach/one-engine.md). It runs the bundled
`bzclient` binary and reads JSON.

## Contract between the app and the CLI/daemon

All under the data directory `D` (default `~/.bzclient`, override `BZCLIENT_DATA`).

**`bzclient status --all --json`** prints one JSON object on stdout and exits 0:

```json
{
  "v": 1,
  "daemon": {"running": true, "pid": 4242, "state": "idle", "paused": false,
              "started_at": 1765200000, "last_error": null},
  "backups": [
    {"name": "default", "registered": true, "server": "https://backup.example.com",
     "destination": "glaze",
     "recovery": "ready",
     "sources": ["/Users/me"],
     "files": 120345, "uploaded": 120300, "pending": 45, "rejected": 0,
     "last_backup_at": 1765203600,
     "last_complete_pass_at": 1765203600,
     "absent_sources": [{"path": "/Volumes/Photos SSD", "label": "Photos SSD", "since": 1765100000}],
     "health": [{"condition": "pending", "kind": "progress", "detail": "45 files waiting"}]}
  ]
}
```

- `daemon.state`: `stopped` | `idle` | `scanning` | `uploading` | `paused`.
- `destination`: `glaze` | `backblaze`. `recovery`: `ready` | `not_set_up` | `unsupported` |
  `unregistered`.
- `last_backup_at`: epoch seconds of the last completed upload, or `null`.
- `last_complete_pass_at` (added; `last_backup_at` is unchanged): epoch seconds of the last pass that finished with nothing left to do (no pending, rejected or changed files, no refusal). `stale` follows this, not `last_backup_at`, so a Mac whose files have not changed stays healthy. `null` until a first full pass.
- `absent_sources` (added): recorded sources that are not there now (an unplugged drive), each with `path`, a friendly volume `label` and `since` (epoch seconds of the first time it was missing). The rest of the backup carries on without them.
- `health`: the same conditions as `status --check` (empty = healthy). Each entry has `condition`, `detail` and, added, `kind`: `problem` | `progress` | `info`. `status --check` and the notify hook ignore `info`.
- Condition names and kinds (`HEALTH_CONDITIONS` in `bzengine::app`): `unregistered`, `moved`, `recovery`, `catalog`, `unverified`, `stale`, `rejected`, `unreadable`, `full_disk_access`, `drives` are problems; `pending` is progress; `drive_absent` is info. `stale` is a problem only after the age limit has passed since the last complete pass (or since registration, when none has finished yet); a first backup that is under way, or that has files waiting, reports `pending` progress ("first backup in progress: N file(s) waiting") instead.
- New conditions: `moved` ("this backup belongs to another Mac": the machine id stored at registration differs from this Mac's; uploads are refused until `takeover`), `full_disk_access` (macOS only; the daemon probes protected locations directly: EPERM means no access, ENOENT is inconclusive, so it is never raised on a guess; the probe result is also in `daemon.json`), `drive_absent` (info: "Photos SSD not connected for 3d0h; it backs up again when it is back (flagged after 7 day(s))"), and `drives` (problem: the same source once it has been gone for `max_drive_absence_days`, default 7).
- `unreadable` is for per-file errors only. The detail starts with the count, then the first path and its reason: "1204 files can't be read: first /Users/me/Library/Mail (Operation not permitted)" ("1 file can't be read: …" for one).
- Limits: `status` takes `--max-age-hours` and `--max-drive-absence-days`, and also reads the limits the daemon runs with from `daemon.json` (`limits`), so the app sees the same verdict as the daemon. Per value the order is flag, then `daemon.json`, then env (`BZCLIENT_MAX_AGE_HOURS`, `BZCLIENT_MAX_DRIVE_ABSENCE_DAYS`), then the default.
- Unknown fields must be ignored by readers. `v` bumps only on a breaking change. The app decodes `v`; if `v > 1` it shows a gentle "Update Glaze" note and keeps working with the fields it knows.
- How the app reads `health`: each entry's `kind` decides (`problem` is a problem, `progress` is progress, `info` is a calm note). Without `kind` (an older engine) it classifies by name: `pending` progress, `unverified` and `drive_absent` info, `unregistered` not set up, everything else a problem, including conditions it has never heard of (a new problem is never hidden). `unregistered` always means "not set up". `moved` is its own state ("This backup belongs to another Mac", action Take Over Backup… = `bzclient --backup N takeover`). A legacy `stale` with "no completed backup recorded" is progress ("First backup in progress") while files are pending or a backup is running.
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
| `bzclient pause` / `bzclient resume` | create/remove `D/paused`; the daemon finishes the batch in flight and then idles |
| `bzclient backup --all` | run a pass now (the daemon serializes it via the per-backup lock) |
| `bzclient --backup <name> ls [--under <path>] --json` | list what can be restored (below) |
| `bzclient --backup <name> restore <path> --to <dest>` | restore one file; `--to` must not exist yet, so the app picks a free name. The app always passes `--backup`: the Restore Files window knows which backup it listed. `--version <uploaded_at>` (epoch seconds from `ls`; a number below 10^9 is an index, newest first: 0 is the latest, 1 the one before) restores an older version. Without `--backup`, bzclient picks the only backup, or the one whose index holds the path, and otherwise errors naming the choices. Read-only commands (`restore`, `ls`, `status`) never create a backup: a typo is "no such backup" |
| `bzclient --backup <name> recovery setup [--json]` | New Recovery Key…: the key is printed the moment the server holds it. With `--json` one line: `{"v":1,"recovery_key":"…","retired_keys":n,"catalog_published":bool,"warning":null\|"…"}`. `catalog_published: false` plus a `warning` means the key is valid but the catalog republish is pending (the next pass retries it). It rotates the data key and the catalog key; the old recovery key stops working |
| `bzclient --backup <name> sources set <paths…>` | replaces the recorded sources without scanning or uploading; the recorded excludes are kept. A path that is not there is still recorded (an unplugged drive). A running daemon restarts that backup's watch |
| `bzclient --backup <name> backup --dry-run <folders…>` | records the folders after a stat-only scan, without uploading. Without `--exclude` it now keeps the recorded excludes (it used to reset them); with `--exclude` it replaces them. The app no longer uses it (it uses `sources set`) |
| `bzclient --backup <name> takeover` | Take Over Backup…: for a backup copied from another Mac. Re-reads the catalog, raises the next fileId by a safety gap (1,000,000) so ids never collide with the other Mac's, and records this Mac's id. Works offline for a backup without recovery |
| `bzclient service install` / `uninstall` | LaunchAgent `~/Library/LaunchAgents/net.glaze.bzclient.plist` running `bzclient daemon` |

## Setup from the app: `signin --json`

`bzclient [--backup <name>] signin --server <url|production> --email <e> --json` speaks JSON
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

**Order and safety.** The key exists the moment the backup registers, so it is shown first, before the folders: destination, email, challenges, **recovery key**, folders, finishing, done. The app then runs `bzclient --backup <name> sources set <folders…>` to record the folders (no scan, no upload, excludes kept), and `bzclient service install` (from the bundled binary) to start the daemon.

- The key is held in memory only (never written to disk or logged by the app; "Save as Text…" writes only where the user chooses). "I've saved my recovery key" is required to continue.
- Closing the window before confirming asks "Your recovery key hasn't been saved yet": Show Key Again, or Close Anyway. Closing anyway keeps the key in memory for the app session; the menu shows "Show Recovery Key…" until it is confirmed.
- **Resume.** A registered backup with no `sources` shows "Setup isn't finished" with "Finish setting up Glaze" as the primary action, which opens setup at the folders step (after any unconfirmed key). "Start Glaze Backups" never starts a daemon for a backup with no folders; it routes to finishing setup. The window also opens for Choose Folders… (`sources set`; no service restart if the daemon runs, which restarts that backup's watch itself) and New Recovery Key… (warns first, then runs `recovery setup --json`; the engine's `warning`, for example a pending catalog republish, is shown under the key, and the key is held with that warning if the window is closed).
- The setup window sizes to each step's content; the final screen summarises folders, server, "Recovery key saved ✓" and where to find Glaze in the menu bar.

Paths: the CLI records sources and indexes files under their **canonical** path
(`realpath`), so the initial scan and the FSEvents-driven daemon agree, for example on
`/var` vs `/private/var`. `restore <path>` canonicalizes its argument the same way, and
falls back to the absolute path when the file no longer exists.

**`ls --json`** (added): one object, `{"v":1,"backup":"photos","files":[{"path":"/…","size":123,"mtime":1765000000,"uploaded_at":1765203600,"exists_locally":false,"state":"uploaded","versions":[{"uploaded_at":1765203600,"size":123}]}]}`. It lists every restorable file, including ones deleted from the Mac (`exists_locally: false`), `versions` newest first. `--under <path>` (spelled `--prefix` in the request; `--prefix` is already the global backup alias, so the flag is `--under`, also `--path-prefix`) keeps only paths under that directory or the single file.

## Restore Files

"Restore Files…" in the menu opens a window (`Window("Restore Files", id: "restore")`, native list, detail pane and toolbar; the toolbar is the system's glass on macOS 26). It runs `bzclient --backup <name> ls --under <dir> --json` and nothing else for browsing: the app keeps no catalog.

- **Browse by folder.** A backup's `sources` are the top. One folder opens straight away; several show a list of them first. Opening a folder asks `ls --under <folder>` once, and everything below it is answered from that listing (the engine lists recursively), so navigating deeper doesn't re-run `ls`. Paths are compared canonically (`realpath(3)`, like the engine: `/var` and `/private/var` agree).
- **Search** by file name looks through the current folder and the folders inside it (at the top, every backed-up folder is loaded first).
- **Deleted files** (`exists_locally: false`) are greyed with a "Deleted" tag. A file with `state` other than `uploaded` and no versions says "Not backed up yet" and can't be restored.
- **Versions.** Choosing a file lists `versions` newest first; the latest is chosen by default. Restoring the latest passes no `--version`; an older one passes `--version <uploaded_at>`.
- **Destination.** `~/Downloads/Restored from Glaze` by default, Change… picks another folder. The app never overwrites: `restore --to` takes a path that doesn't exist, so a taken name becomes "name 2.ext", and an older version is named by its date ("name (2026-12-03 14.02).ext"). The folder is created if needed.
- **Several backups.** A backup picker joins the toolbar when more than one Glaze backup can restore. Backblaze backups are not offered (restore there is unverified).
- Errors are bzclient's own stderr text, shown in the window.
- Folders restore one file at a time: `restore` takes one file.

## Honesty rule for mixed setups

Green "Your files are backed up" requires **every** registered backup to be a Glaze destination and healthy. A Glaze server plus a Backblaze upload reads "Backed up to your server · Uploaded to Backblaze" with a blue badge. Back Up Now says "Upload finished" when any backup is Backblaze, and the Backblaze setup finish says "Glaze is uploading in the background" with an info glyph. A Glaze backup that has never completed is "First backup in progress", never green.

## Polling

`status --all --json` runs every 5 s while the menu panel or the setup window is on screen, every 60 s otherwise, and once immediately when the menu opens (the panel's window visibility is observed; `MenuBarExtra` keeps its content alive while closed).

## Backblaze as the destination: the safety rule

Backblaze's pods accept Glaze uploads. Whether those files appear in Backblaze's restore
tree is **unverified** (docs/protocol/capture-log.md §6–7; it needs `bz_done`/`bz_comb`
catalog publication). Until a real account round trip is verified, Glaze must not be the only
thing protecting a Mac that backs up to Backblaze:

- On a `backblaze` destination, the app shows "Running alongside Backblaze (verification
  pending)". It never suggests quitting the Backblaze app.
- A glaze-server destination is fully supported: backup, restore, recovery, all verified
  end to end in CI.

What unlocks the Backblaze takeover is one verification run on a real account: upload a
known file with Glaze, then find and restore it through Backblaze's own restore. The steps
are in [backblaze-takeover-verification.md](backblaze-takeover-verification.md).

## Design

The app follows the current macOS design language (Liquid Glass, macOS 26) using system components, not custom drawing.

**HIG rules applied (menu bar extra, windows, controls)**

- The menu is a `MenuBarExtra` in `.window` style: the system supplies the glass panel, so the views draw no panel background of their own. Content sits on it with standard margins and `Divider`s.
- Glass is for controls and status chrome, not content: the state badge, the Backblaze capsule, the setup choice cards and the buttons. Text and lists stay on the system background.
- One prominent action per surface (`.glassProminent`), everything else secondary (`.glass`) or a plain menu row. Menu rows keep the standard menu look: accent highlight under the pointer or keyboard focus, and a real `⌘Q` shortcut on Quit.
- The menu bar icon is a plain SF Symbol, so the system renders it as a template image (tinted for light/dark bars and wallpapers). Each state has its own shape, so status never depends on colour. It pulses while backing up, unless Reduce Motion is on.
- Type uses text styles (`.body`, `.callout`, `.headline`), not fixed point sizes. Colours are semantic (`.primary`, `.secondary`, system green/orange/red, the accent colour); nothing is hard-coded except white on tinted glass.
- Accessibility: the header is one labelled element, decorative badges are hidden from VoiceOver, icon-only buttons have labels, choice rows carry the selected trait, rows are focusable for keyboard navigation, and animations check Reduce Motion. Glass respects Reduce Transparency and Increase Contrast automatically; the fallback surfaces add a hairline outline when Increase Contrast is on.
- Honest wording is unchanged: a Backblaze destination says "Uploaded", never "backed up".

**Availability strategy**

`Package.swift` still targets macOS 13. Glass-era APIs (`glassEffect`, `.glass` / `.glassProminent` button styles) are used only behind `if #available(macOS 26, *)`, inside the small helpers in `GlazeUI/GlassSupport.swift` (`glazeSurface`, `glazeButton`). Older systems get a thin material with a hairline and `.bordered` / `.borderedProminent` buttons from the same call sites, so there is one view tree. Symbol effects are gated at macOS 14/15 the same way.

**How snapshots are rendered**

`swift run GlazeSnapshot [outdir]` writes `snapshots/*.png` (light, plus `-dark` for `backed-up` and `setup-destination`; `setup-close-prompt` is the real `NSAlert` drawn by AppKit) with `ImageRenderer`. SwiftUI glass does render there, with two caveats:

- Glass is composited by the window server. `ImageRenderer` draws it as empty until the process has shown a window, so the tool keeps a tiny transparent window up for the run, and it must run outside a sandbox.
- AppKit-backed controls (buttons, text fields, checkboxes) don't render, so `glazeSnapshotMode` swaps in drawn look-alikes. The menu panel and setup window chrome are drawn around the views over a wallpaper-like backdrop, to show translucency.

Capturing a real window instead (`screencapture`, ScreenCaptureKit) needs Screen Recording permission, which a build shell lacks. The images show the intended look; they are not screenshots of the live panel.
