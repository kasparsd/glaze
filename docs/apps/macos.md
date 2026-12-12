# macOS app

Shared concepts are in [client-apps.md](client-apps.md). Why the shell looks like this:
[UX review, 2026-12-08](../notes/2026-12-08-mocks-ux-review.md).

**Source of truth: [`apps/glaze-macos`](../../apps/glaze-macos/README.md) and
[`docs/approach/macos-app.md`](../approach/macos-app.md).** This page describes what the app does, then what
is still design. The mocks (`apps/mocks`: `screens/StatusMenu.svelte`, `screens/SetupFlow.svelte`,
`shells/macos/`) follow the code; its rendered screens are `apps/glaze-macos/snapshots/*.png`.

## What is implemented

A menu bar app (`Glaze.app`, SwiftUI `MenuBarExtra`) that holds no engine logic: it runs the bundled
`bzclient`, reads `status --all --json` every few seconds and sends commands.

### Menu bar menu

`GlazeUI/MenuView.swift`, 330 pt wide. Top to bottom:

1. **Status header.** An SF Symbol per state, the headline and a one-line subtitle.
2. **One row per backup.** Name, a "Backblaze" capsule on that destination, "Backed up 5 minutes ago"
   (or "Uploaded …" for Backblaze) and "45 files waiting", each health problem with a warning glyph.
3. **Hint** (Full Disk Access only): "Add Glaze (and bzclient) in Full Disk Access, then click Back Up Now."
4. **One primary button** for the state.
5. **Back Up Now** (Full Disk Access only), **Pause Backups** (hidden while paused), **Restore Files…**,
   **Open Logs…**, then **Quit Glaze** (⌘Q).

Eight states (`OverallState`), each with its own shape so status never relies on colour:

| State | Headline | Subtitle | Primary button |
|---|---|---|---|
| Backed up | Your files are backed up | Backed up 5 minutes ago | Back Up Now |
| Backing up | Backing up… | Backing up — 45 files left | Back Up Now ("Working…" while a pass runs) |
| Paused | Backups are paused | Resume to keep your files protected | Resume Backups |
| Needs attention | Needs attention | the first problem, "(and N more)" | Back Up Now |
| Full Disk Access | Glaze needs Full Disk Access | Some of your files can't be read yet | Open Privacy Settings… |
| Daemon stopped | Glaze backups are stopped | Backups are not running. | Start Glaze Backups |
| Not set up | Glaze isn't set up yet | Sign in to start your first backup | Set Up Glaze… |
| Backblaze upload | Uploaded to Backblaze | Uploaded 25 minutes ago | Back Up Now |

Restore of Glaze uploads from Backblaze is verified ([macos-app.md](../approach/macos-app.md#backblaze-as-the-destination-restore-is-verified)),
so Glaze may ask to quit the Backblaze app on takeover. The app still shows the older wording above and
never calls a `backblaze` destination "backed up".

**Restore Files…** opens the Restore Files window (`GlazeUI/RestoreView.swift`,
`GlazeCore/RestoreBrowser.swift`): browse or search what `bzclient ls` lists, pick a version, choose a
destination, and it runs `bzclient --profile <name> restore <path> --to <dest>`. **Open Logs…** opens the daemon log. Messages ("Backups paused",
"Backup finished", or the error text) appear under the buttons.

### Setup window

`GlazeUI/SetupView.swift` and `GlazeCore/SetupCoordinator.swift`: a 500 × 440 window titled "Set Up
Glaze", opened from "Set Up Glaze…" and automatically at launch when nothing is registered. One step per
screen:

1. **Destination:** Backblaze (first and selected) or My Glaze server (address field). With the Backblaze app installed, setup
   opens on Take over from the Backblaze app, and a new Backblaze backup beside it is the other choice.
2. **Email.**
3. **Password.** A wrong one: "That password didn't work. Please try again."
4. **Code:** authenticator (6 digits), text message or email, as the server asks.
5. **Folders:** the home folder by default; Add Folder…, remove.
6. **Recovery key** (Glaze server only): 8 groups of 4 in two rows of four, Copy, and a required
   "I've saved my recovery key". Shown once, never written to disk.
7. **Finishing:** records the folders (`sources set`) and installs the LaunchAgent (`service install`).
8. **Done:** "Glaze is backing up in the background."

## Platform conventions that matter

- The HIG asks for a **menu, not a popover**, from a menu bar extra. A custom header view inside it is allowed.
- **macOS 26 lets people hide any app's menu bar item.** The item cannot be relied on, which is why a future
  app window should answer "am I protected?" too.
- Buttons and menu items use Title Case ("Back Up Now", "Open Privacy Settings…").
- Status is a shape (the menu bar icon is the state's SF Symbol), never colour alone.
- Agent app: no Dock icon while only the menu bar item is running.

## Platform-specific issues

| Issue | Surfaced as |
|---|---|
| Files unreadable without Full Disk Access (**implemented**) | The "Glaze needs Full Disk Access" state, a hint and "Open Privacy Settings…" |
| Daemon not running (**implemented**) | "Glaze backups are stopped" and "Start Glaze Backups" |
| Login item not approved (Future) | Row in General: "Allow in System Settings…" |
| Drive disconnected 21+ days (Future) | Warning before the 30-day deletion; today the engine's `drives` condition appears as a problem line |

## Future (designed, not built)

Kept as design. The Settings window is partly built (a sidebar of backups with Destination, Folders and Remove Backup…); its mock is tagged **Implemented** and marks General, Performance, Activity and Exclusions as Future.

- **App window** (Overview, Restore, Activity). Launching Glaze would open Overview, so status survives a
  hidden menu bar item. Restore would become a file browser with versions.
- **Settings window, the rest.** Built today: a backups sidebar, each backup's Destination and Folders, the
  recovery key and Remove Backup…. Still design: General, Performance, Activity and Exclusions.
- **Setup steps:** Full Disk Access with a System Settings deep link, Open at Login (SMAppService), naming
  the computer or continuing an existing backup.
- **Pause durations** (For 1 Hour, For 8 Hours, Until Tomorrow, Until I Resume); today Pause Backups pauses
  until Resume.
- **First backup progress** with bytes and ETA, an **offline** state, a CPU sparkline and menu progress bar.
- **iCloud Photos and iCloud Drive sources**, **Finder Sync** ("Restore Previous Version…", "Is this backed
  up?"), **App Intents and Control Center controls**, respecting Low Power Mode, APFS snapshots, Keychain
  for secrets.

## OS integration points

- **Full Disk Access** (TCC): needed for protected folders and for the iPhone backups Finder writes to
  `~/Library/Application Support/MobileSync/Backup`. The app opens the Privacy pane; it does not toggle it.
- **LaunchAgent** `~/Library/LaunchAgents/net.glaze.bzclient.plist` via `bzclient service install`.
- **Updates:** Sparkle 2 behind Settings › Updates, which shows an update's release notes as formatted text before it installs, what changed right after an update, and every release under Release Notes… (from the bundled `CHANGELOG.md`); the menu points there. When the daemon reports a different version from the bundled `bzclient`, the app restarts it ([app-updates.md](../approach/app-updates.md)).
- **Menu bar:** `MenuBarExtra` with the window style. Handle the item being hidden by macOS 26 (Future).
- **Login Items** via SMAppService, **iCloud**, **Keychain**, **APFS snapshots**: Future.
