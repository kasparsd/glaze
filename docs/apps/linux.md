# Linux app

Shared concepts are in [client-apps.md](client-apps.md). Why the shell looks like this:
[UX review, 2026-12-08](../notes/2026-12-08-mocks-ux-review.md). Mock entry:
`apps/mocks/src/lib/shells/linux/LinuxSurfaces.svelte`. The reference desktop is GNOME with
libadwaita 1.6+, with KDE handled as a second target.

## Platform conventions that matter

- **Stock GNOME has no tray.** An app appears under Background Apps, and can set a status line.
- **StatusNotifierItem menus are plain dbusmenu items.** No progress bars or buttons. KDE's HIG
  treats tray icons as a last resort.
- libadwaita: **AdwToggleGroup / AdwComboRow** for choices, **AdwBanner / AdwToast** for
  callouts, a Preferences window with a sidebar.
- Sentence case. Quit is **Quit**; the settings window is **Preferences**.
- Paths are `~/...`; removable drives mount at `/run/media/alex/Photos SSD`.

## Surfaces

### Glance

- **Stock GNOME:** no tray. The mock's glance surface is **Quick Settings › Background apps**
  (`QuickSettings`, showing the line Glaze hands the Background portal via `SetStatus`) plus a
  **notification banner** with actions when something needs attention (`Notification`).
- **KDE and Ubuntu:** a dbusmenu indicator via StatusNotifierItem, with status as the top item
  and the shared actions as plain menu items. The mock only notes this with a caption; it does
  not draw it.

### App window

`AdwAppWindow`: an AdwNavigationSplitView with a sidebar of Overview, Restore and Activity, a
header bar and a primary menu. This is the main status home on GNOME.

### Preferences

`AdwPreferencesDialog` shown over the dimmed app window, with the five panes: General,
Account, Folders & drives, Exclusions, Performance. Closing it returns to the app window.

### Setup

Setup starts with the shared destination steps (where backups go, connect, sign in, name this computer; see [destinations.md](destinations.md#setup-step-by-step)). The steps below follow sign-in.

`AdwSetup`, four pages with Back/Next and dots: Sign in → Run in the background → Your
folders → Start backup. The background page shows the portal's consent dialog. Filesystem
access applies if shipped as a Flatpak.

## Platform-specific issues

| Issue | Surfaced as |
|---|---|
| Permission denied on root- or container-owned files (212 in the mock) | Warning, "Show files". Fix by granting read access or excluding the folder |
| Out of inotify watches in continuous mode | Warning, "Raise limit…". Glaze rescans hourly until raised |
| Flatpak sandbox gaps, notably `~/.var/app` | Documented; shown as an issue when relevant |
| Removable drives under Flatpak | Documented caveat |
| Background not allowed | General row with fix-it link |

## OS integration points

- **Background portal:** `RequestBackground` and `SetStatus` (GNOME).
- **Notifications** with actions.
- **StatusNotifierItem and dbusmenu** (KDE, Ubuntu).
- **Packaging, native first:** rpm/deb plus a **systemd user service**. The cgroup enforces the CPU
  promise with `CPUWeight`, `Nice` and idle IO. **Flatpak follows**, with portals and sandbox
  permissions, the `~/.var/app` caveat and removable-drive access documented.
- **inotify limits** (`fs.inotify.max_user_watches`).
- **Secret Service** for credentials.
- **Snapshots** (btrfs, LVM, ZFS) for consistent reads (idea, not committed).
- **GNOME Power Saver:** pause or switch to Gentle.
- Nautilus and Dolphin extensions for file-level actions (idea).

## Must-fixes from the review

| Item | Status |
|---|---|
| Main window with an Overview | Addressed in mocks |
| Indicator instead of a popover; GNOME no-tray path (Quick Settings line, notification with actions) | Addressed in mocks for GNOME; the KDE/Ubuntu dbusmenu indicator is described, not drawn |
| Per-OS issues (permissions, inotify) | Addressed in mocks |
| AdwToggleGroup and AdwBanner instead of linked buttons and callouts | Addressed in mocks (`Choice`; banner is the `Callout` component with `ondismiss`) |
| Focus-visible styling | Addressed in mocks (`tokens/base.css`) |
| Packaging decision (native first) | Decided 2026-12-08 |
| Real Background portal calls | Open: the setup consent is local mock state |
| Sandbox and permission story (Flatpak) | Open; documented caveats only |
| `Confirm` component for destructive actions | Open |

## Native ideas worth keeping

- **Nautilus and Dolphin extensions:** "Restore Previous Version…" and "Is this backed up?".
- **Snapshots** remove the "couldn't read" class.
- **Respect Power Saver** automatically.
- **Secret Service** for credentials.
