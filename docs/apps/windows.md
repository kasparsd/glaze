# Windows app

Shared concepts are in [client-apps.md](client-apps.md). Why the shell looks like this:
[UX review, 2026-12-08](../notes/2026-12-08-mocks-ux-review.md). Mock entry:
`apps/mocks/src/lib/shells/windows/WinDesktop.svelte` and `WinSettingsWindow.svelte`, with the shared
`screens/StatusMenu.svelte` and `screens/SetupFlow.svelte`.

**Status: Not implemented yet: the engine and CLI run on Windows and Linux; native UI pending.** The mock is guidance, aligned with the macOS app
([`apps/glaze-macos`](../../apps/glaze-macos/README.md), [macos-app.md](../approach/macos-app.md)): the same eight
state names and headlines, the Backblaze safety wording ("Uploaded to Backblaze", never
"backed up"), the same button set (sentence case, Quit is "Exit Glaze"), the same recovery
key format (32 base32 characters, 8 groups of 4) and the same setup steps. The macOS app is the source of truth;
where it changes, this page and the mock follow. How it gets built (framework, process model,
packaging, testing, phases): [approach/windows-app.md](../approach/windows-app.md). Full Disk Access doesn't exist on Windows: unreadable files read
as "Needs attention".

## Platform conventions that matter

- **New tray icons start hidden in the overflow**, and an app can't pin itself. The tray cannot
  be the only place status lives.
- Fluent uses a **ComboBox** where other platforms use a segmented control, and an
  **InfoBar** for callouts. Nav tabs are not a choice control.
- Sentence case for buttons and menu items. Quit is **Exit**.
- Windows 11 Settings-style sidebar window.
- **Elevated apps can't send toasts.** Run Glaze unelevated.
- Drives are named `Photos SSD (E:)`. There is no "Home": it is "Your user folder".
- Paths use `C:\Users\alex\...`.

## Surfaces

### Glance: tray flyout

A left-click flyout shows the shared `StatusMenu`: the macOS menu's header, backup rows, primary button, Pause,
Restore a file…, Open logs… and Exit Glaze, with Windows chrome (the mock). **Future:** a right-click context
menu, a toast with Open Glaze and Dismiss buttons when the state is Needs attention, a flyout header with
settings and more buttons. Esc closes the flyout; Win+B reaches the tray icon. Tooltip text carries the status
sentence.

### App window (Future)

`WinWindow` is one WinUI NavigationView window. Overview, Restore and Activity sit on top; the
five Settings panes are listed under a "Settings" section of the same navigation. Pages and
panes share one window, so no back arrow is needed. It opens on Overview from Start or a toast.

### Settings (Future)

The same window, with the five panes: General, Account, Folders & drives, Exclusions,
Performance. "Open at login" shows the Startup apps state. The mock has a Settings window; none of its panes
exist in the macOS app yet. Account is where the setup flow appears while the computer isn't set up.

### Setup

The mock embeds the macOS app's flow (`SetupFlow`) in Settings › Account while the computer isn't set up:
destination (Backblaze or My Glaze server), email, password, code, folders, recovery key
(Glaze server only), finishing, done. Folder paths read `C:\Users\alex` and `E:\Photos SSD`. See
[destinations.md](destinations.md#setup-step-by-step).

**Future, Windows-specific:** a `WinSetup` window with a step list and two more steps after sign-in:

1. **Keep Glaze in view:** explains that Windows hides new tray icons and shows a mock
   Taskbar settings page ("Other system tray icons") with a Glaze toggle.
2. **Startup:** toggle for starting Glaze at sign-in; notes it can change in Settings › Apps › Startup.
3. **Folders:** choose sources, including OneDrive, then start.

## Platform-specific issues

| Issue | Surfaced as |
|---|---|
| Controlled folder access blocked a restore to Documents | Warning: "Allow Glaze…", or restore to Downloads |
| Locked files (Outlook .pst, databases) | Warning, rare once VSS snapshots are used |
| Tray icon hidden | Setup step; Overview covers it afterwards |
| Startup disallowed in Settings › Apps | General row with link |
| OneDrive placeholders not downloaded | Handled by the OneDrive source budget |

## OS integration points

- **OneDrive Known Folder Move:** Documents, Desktop and Pictures are often redirected into
  OneDrive with Files On-Demand placeholders. A OneDrive source downloads within a budget,
  backs up, frees the space again.
- **VSS snapshots** for consistent reads of locked files.
- **Toasts** with actions via the unelevated process.
- **Controlled folder access** (Windows Security): offer an allow-list path.
- **Energy saver:** pause or switch to Gentle.
- **Startup apps** and **`ms-settings:taskbar`** deep links.
- **Credential Manager** for secrets.
- iCloud for Windows: iCloud sources appear when it is installed.

## Must-fixes from the review

These were drawn against an earlier mock revision. Nothing here is implemented, and the current mock keeps only
the tray flyout and Settings window; read every row as design status, not code status.

| Item | Status |
|---|---|
| OneDrive source | Addressed in mocks |
| Drive labels as `Photos SSD (E:)` | Addressed in mocks |
| Tray-visibility onboarding | Addressed in mocks |
| Right-click menu and tooltip | Addressed in mocks |
| Toasts with actions | Addressed in mocks (`WinToast.svelte`) |
| App window with Overview; Restore and Activity out of Settings | Addressed in mocks |
| ComboBox and InfoBar instead of segmented control and callout | Addressed in mocks (`Choice`; InfoBar is the `Callout` component with `ondismiss`) |
| Focus-visible styling | Addressed in mocks (`tokens/base.css`) |
| Opening `ms-settings:taskbar` and Settings › Apps | Open: the buttons are no-ops in the mocks |
| "Exit Glaze" | Open: the menu item has no handler |
| `Confirm` component for destructive actions | Open |

## Native ideas worth keeping

- **File Explorer context menu or Previous Versions:** "Restore Previous Version…" and
  "Is this backed up?" on the file.
- **VSS** removes the "couldn't read" class of issue.
- **Respect Energy saver** automatically.
- **Credential Manager** for credentials.
