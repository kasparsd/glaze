# Linux app

Shared concepts are in [client-apps.md](client-apps.md). Why the shell looks like this:
[UX review, 2026-12-08](../notes/2026-12-08-mocks-ux-review.md). Mock entry:
`apps/mocks/src/lib/shells/linux/GnomeDesktop.svelte` and `AdwSettingsWindow.svelte`, with the shared
`screens/StatusMenu.svelte` and `screens/SetupFlow.svelte`. The reference desktop is GNOME with
libadwaita 1.6+, with KDE handled as a second target.

**Status: Not implemented yet: the engine and CLI run on Windows and Linux; native UI pending.** The mock is guidance, aligned with the macOS app
([`apps/glaze-macos`](../../apps/glaze-macos/README.md), [macos-app.md](../approach/macos-app.md)): the same eight
state names and headlines, the Backblaze safety wording ("Uploaded to Backblaze … Backblaze app still protects
this computer", never "backed up"), the same button set (sentence case), the same recovery key format (32 base32
characters, 8 groups of 4) and the same setup steps. The macOS app is the source of truth. `bzclient service
install` already writes the systemd user unit, so the daemon side exists; Full Disk Access doesn't exist on Linux,
so unreadable files read as "Needs attention".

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

- **Mock:** a top bar indicator opening the shared `StatusMenu` (the macOS menu's header, backup rows, primary
  button, Pause, Restore a file…, Open logs… and Quit), in libadwaita metrics.
- **Stock GNOME (Future):** no tray. The glance surface would be **Quick Settings › Background apps**
  (showing the line Glaze hands the Background portal via `SetStatus`) plus a **notification banner** with
  actions when something needs attention. The mock doesn't draw either.
- **KDE and Ubuntu (Future):** a dbusmenu indicator via StatusNotifierItem, with status as the top item
  and the shared actions as plain menu items. dbusmenu can't draw progress or buttons.

### App window (Future)

`AdwAppWindow`: an AdwNavigationSplitView with a sidebar of Overview, Restore and Activity, a
header bar and a primary menu. This is the main status home on GNOME.

### Preferences (Future)

`AdwPreferencesDialog` shown over the dimmed app window, with the five panes: General,
Account, Folders & drives, Exclusions, Performance. Closing it returns to the app window.

### Setup

The mock embeds the macOS app's flow (`SetupFlow`) in Preferences › Account while the computer isn't set up:
destination (My Glaze server or Backblaze experimental), email, password, code, folders, recovery key
(Glaze server only), finishing, done. Removable drives read `/run/media/alex/Photos SSD`. See
[destinations.md](destinations.md#setup-step-by-step).

**Future, Linux-specific:** an `AdwSetup` with Back/Next and dots after sign-in: Run in the background →
Your folders → Start backup. The background page shows the portal's consent dialog. Filesystem access
applies if shipped as a Flatpak.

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

These were drawn against an earlier mock revision. Nothing here is implemented, and the current mock keeps only
the top bar indicator and Preferences window; read every row as design status, not code status.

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
