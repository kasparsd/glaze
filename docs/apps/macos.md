# macOS app

Shared concepts are in [client-apps.md](client-apps.md). Why the shell looks like this:
[UX review, 2026-12-08](../notes/2026-12-08-mocks-ux-review.md). Mock entry:
`apps/mocks/src/lib/shells/macos/MacSurfaces.svelte`.

## Platform conventions that matter

- The HIG asks for a **menu, not a popover**, from a menu bar extra. A custom header view
  inside the menu is allowed.
- **macOS 26 lets people hide any app's menu bar item.** The item cannot be relied on.
- Settings holds options people rarely change. Tasks (a file browser, a log) don't belong there.
- Settings is a toolbar window: minimize and zoom dimmed, no back/forward, last pane remembered.
- Buttons and menu items use Title Case ("Back Up Now", "Open Privacy Settings").
- Template (monochrome) menu bar icons drop colour, so status must be a shape.
- Agent app: no Dock icon while only the menu bar item is running.

## Surfaces

### Glance: menu bar extra

An NSMenu (the `Menu` component) with a custom status header: shape icon, headline, detail and,
while uploading, a progress bar. Below it the shared actions: primary action, Pause Backups
submenu (For 1 Hour, For 8 Hours, Until Tomorrow, Until I Resume), Open Glaze, Restore Files…,
Settings… (⌘,), Quit Glaze (⌘Q). The icon shape changes per state and the uploading glyph is static.

### App window

`MacAppWindow`: Overview, Restore, Activity. Launching Glaze or reopening it opens Overview.
Because the menu bar item can be hidden, this is where status lives. The window content is the
shared `screens/app/` pages.

### Settings

`MacSettingsWindow`: a classic toolbar-tab window. The title is the pane name; there is no
sidebar. Minimize and zoom are dimmed with tooltips. Five panes: General, Account,
Folders & Drives, Exclusions, Performance.

### Setup

Setup starts with the shared destination steps (where backups go, connect, sign in, name this computer; see [destinations.md](destinations.md#setup-step-by-step)). The steps below follow sign-in.

`MacSetup`, four steps: Sign In → Full Disk Access → Open at Login → Choose What to Back Up.

1. **Full Disk Access:** explainer, "Open System Settings…", then a mock Privacy & Security
   list with a Glaze toggle and the hint to turn it on or drag it in. It can be skipped and
   granted later.
2. **Open at Login:** a toggle plus the note that the item appears under Login Items and can
   be turned off there.
3. **Choose What to Back Up:** the included sources, then Back Up Now starts the first backup.

## Platform-specific issues

| Issue | Surfaced as |
|---|---|
| Full Disk Access missing: Mail, Messages, Safari unreadable | Error issue, "Open Privacy Settings". Setup step; also re-checked later |
| Login item not approved | Row in General: "Allow in System Settings…" |
| Drive disconnected 21+ days | Warning issue before the 30-day deletion |
| iPhone backups unreadable without Full Disk Access | Same Full Disk Access issue; source stays off until granted |

## OS integration points

- **Full Disk Access** (TCC): needed for protected folders and for the iPhone backups Finder
  writes to `~/Library/Application Support/MobileSync/Backup`.
- **Login Items** via SMAppService.
- **Menu bar:** NSStatusItem with NSMenu. Handle the item being hidden by macOS 26.
- **iCloud Photos** via PhotoKit: full originals even with Optimize Storage, downloaded
  within a disk budget and evicted after upload.
- **iCloud Drive:** dataless files materialised through file coordination within the same budget.
- **Keychain** for secrets.
- **APFS snapshots** for a consistent read (idea, not committed).

## Must-fixes from the review

| Item | Status |
|---|---|
| Menu instead of popover (custom header allowed) | Addressed in mocks |
| First-run setup with Full Disk Access | Addressed in mocks |
| Restore and Activity out of Settings (app window) | Addressed in mocks |
| Settings chrome: dimmed minimize/zoom, no back/forward, last pane remembered | Addressed in mocks |
| Status by shape, static upload glyph, state in accessibility label | Addressed in mocks |
| Title Case labels | Addressed in mocks (`label()` in `model/platform.ts`) |
| Focus-visible styling | Addressed in mocks (`tokens/base.css`) |
| Real Full Disk Access detection and System Settings deep link | Open: the setup toggle is local mock state and "Open System Settings…" only reveals a mock pane |
| Real SMAppService `requiresApproval` state | Open: the login toggle is local mock state |

## Native ideas worth keeping

- **Finder Sync extension:** "Restore Previous Version…" and "Is this backed up?" on the file.
- **App Intents and Control Center controls:** Back Up Now, Pause, "Is my Mac backed up?".
- **Respect Low Power Mode and thermal state:** pause or switch to Gentle automatically.
- **Keychain** for credentials.
