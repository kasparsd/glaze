# Mocks at a glance

Screenshots of every surface in the interactive mocks ([`apps/mocks`](../apps/mocks/README.md)), so the design can be
reviewed without running the gallery. The mocks follow the implementation in `apps/glaze-macos`; each section says where its
surface stands:

| Tag | Meaning |
|---|---|
| **Implemented** | Built in `apps/glaze-macos`. The mock reproduces it. |
| **Future** | Designed, not built. Kept so the idea isn't lost. |
| **Not built yet** | No native app on this platform. Guidance aligned with the macOS wording and states. |

The images are generated, not drawn: regenerate them after changing a mock with

```bash
cd apps/mocks && npm run screenshots
```

`npm run screenshots:check` compares the mocks with these images without changing them. Text renders slightly differently
on each operating system, so run both on macOS.

Layout of [`docs/mocks/`](mocks/): `showcase/` and `overview/` for the big pictures, then one folder per platform with one
folder per surface. File names are the scenario, setup step or settings pane shown; `-dark` marks the dark appearance.
Everything else is light. Simulated data (names, dates, CPU samples) is placeholder.

**Contents:** [Showcase](#showcase) · [All platforms](#all-platforms) · [macOS](#macos) · [Windows](#windows) ·
[Linux](#linux) · [iOS](#ios)

## Showcase

The main surfaces of each desktop platform on one desktop: the menu bar or tray menu open, the app window and Settings.
This is the gallery's **Showcase** view.

### macOS

Menu bar extra (Implemented), Restore Files window (Implemented), Settings window (Implemented for backups; General, Performance and Activity are Future).

| Light | Dark |
|---|---|
| ![macOS showcase, light](mocks/showcase/macos-light.png) | ![macOS showcase, dark](mocks/showcase/macos-dark.png) |

### Windows

Tray flyout and Settings window, following the WinUI scaffold. Not built yet.

| Light | Dark |
|---|---|
| ![Windows showcase, light](mocks/showcase/windows-light.png) | ![Windows showcase, dark](mocks/showcase/windows-dark.png) |

### Linux (GNOME)

Top bar indicator and Preferences window. Not built yet.

| Light | Dark |
|---|---|
| ![Linux (GNOME) showcase, light](mocks/showcase/linux-light.png) | ![Linux (GNOME) showcase, dark](mocks/showcase/linux-dark.png) |

## All platforms

The gallery's matrix view: every surface on every platform, in the *Backed up* scenario.

| Light | Dark |
|---|---|
| ![All platforms, light](mocks/overview/all-platforms-light.png) | ![All platforms, dark](mocks/overview/all-platforms-dark.png) |

## macOS

### Menu bar extra · Implemented

The glance surface, in every scenario the app derives from `bzclient status --all --json`. The last two are Future.

| Light | Dark |
|---|---|
| ![Menu bar extra, backed up, light](mocks/macos/menubar/backed-up.png) | ![Menu bar extra, backed up, dark](mocks/macos/menubar/backed-up-dark.png) |

|  |  |  |
|---|---|---|
| ![Backed up](mocks/macos/menubar/backed-up.png)<br>Backed up | ![Backing up](mocks/macos/menubar/backing-up.png)<br>Backing up | ![First backup](mocks/macos/menubar/first-backup.png)<br>First backup |
| ![Paused](mocks/macos/menubar/paused.png)<br>Paused | ![Needs attention](mocks/macos/menubar/needs-attention.png)<br>Needs attention | ![Full Disk Access](mocks/macos/menubar/full-disk-access.png)<br>Full Disk Access |
| ![Daemon stopped](mocks/macos/menubar/daemon-stopped.png)<br>Daemon stopped | ![Not set up](mocks/macos/menubar/not-set-up.png)<br>Not set up | ![Finish setup](mocks/macos/menubar/finish-setup.png)<br>Finish setup |
| ![Moved to another Mac](mocks/macos/menubar/moved.png)<br>Moved to another Mac | ![Drive not connected](mocks/macos/menubar/drive-absent.png)<br>Drive not connected | ![Backblaze upload](mocks/macos/menubar/backblaze.png)<br>Backblaze upload |
| ![Server + Backblaze](mocks/macos/menubar/mixed.png)<br>Server + Backblaze | ![First backup with ETA (Future)](mocks/macos/menubar/seeding.png)<br>First backup with ETA (Future) | ![Offline (Future)](mocks/macos/menubar/offline.png)<br>Offline (Future) |

### Setup window · Implemented

Every step of the setup flow, plus the same window reused for resuming setup, changing folders and a new recovery key.

| Light | Dark |
|---|---|
| ![Setup window, sign in, light](mocks/macos/setup/signin.png) | ![Setup window, sign in, dark](mocks/macos/setup/signin-dark.png) |

|  |  |  |
|---|---|---|
| ![Sign in](mocks/macos/setup/signin.png)<br>Sign in | ![Wrong password](mocks/macos/setup/password-error.png)<br>Wrong password | ![Verification code](mocks/macos/setup/code.png)<br>Verification code |
| ![Texted code](mocks/macos/setup/code-sms.png)<br>Texted code | ![Wrong code](mocks/macos/setup/code-error.png)<br>Wrong code | ![Recovery key](mocks/macos/setup/recovery-key.png)<br>Recovery key |
| ![Folders](mocks/macos/setup/folders.png)<br>Folders | ![Finishing](mocks/macos/setup/finishing.png)<br>Finishing | ![Finish setup (resume at folders)](mocks/macos/setup/finish-folders.png)<br>Finish setup (resume at folders) |
| ![New Recovery Key… (warning)](mocks/macos/setup/new-key-intro.png)<br>New Recovery Key… (warning) | ![New Recovery Key (shown)](mocks/macos/setup/new-key.png)<br>New Recovery Key (shown) | ![New Recovery Key (with engine warning)](mocks/macos/setup/new-key-warning.png)<br>New Recovery Key (with engine warning) |

### Restore Files window · Implemented

| Light | Dark |
|---|---|
| ![Restore Files window, light](mocks/macos/restore/browser.png) | ![Restore Files window, dark](mocks/macos/restore/browser-dark.png) |

With more than one backed-up folder (here an external drive), the window opens on a folder list:

![Restore Files window, folder list](mocks/macos/restore/folder-list.png)

### Settings window · Implemented

A window with a full-height sidebar (`SettingsView.swift`): Updates and License, then one page per backup
with its Destination, Folders and Remove Backup…. Add Backup… sits under the backups. The mock
shows only what the app has; schedule, pause and exclusions appear in the Windows and Linux designs.

| Light | Dark |
|---|---|
| ![Settings window, a backup, light](mocks/macos/settings/backups.png) | ![Settings window, a backup, dark](mocks/macos/settings/backups-dark.png) |

|  |  |  |
|---|---|---|
| ![Updates](mocks/macos/settings/updates.png)<br>Updates | ![License](mocks/macos/settings/license.png)<br>License | ![Backup, folders](mocks/macos/settings/backups-folders.png)<br>Backup, folders |

## Windows

Not built yet: the engine and CLI run on Windows. A WinUI 3 scaffold exists in `apps/glaze-windows` (fixture data only, no engine behind it yet), and these mocks follow it: WinUI controls throughout (bordered Buttons, InfoBadge, InfoBar, SettingsExpander, ComboBox, SelectorBar, BreadcrumbBar, RadioButtons). A new tray icon starts in the overflow (^) area on Windows 11 until the user pins it; the mocks draw it pinned.

### Tray flyout · Not built yet

| Light | Dark |
|---|---|
| ![Tray flyout, light](mocks/windows/tray/backed-up.png) | ![Tray flyout, dark](mocks/windows/tray/backed-up-dark.png) |

|  |  |  |  |
|---|---|---|---|
| ![Backing up](mocks/windows/tray/backing-up.png)<br>Backing up | ![Needs attention](mocks/windows/tray/needs-attention.png)<br>Needs attention | ![Not set up](mocks/windows/tray/not-set-up.png)<br>Not set up | ![Backblaze upload](mocks/windows/tray/backblaze.png)<br>Backblaze upload |

### Tray context menu · Not built yet

Right-click on the tray icon opens a WinUI MenuFlyout with the same commands as the flyout (the state's primary command, Pause backups, Restore files…, then Settings and Exit Glaze).

| Light | Dark |
|---|---|
| ![Tray context menu, light](mocks/windows/tray/context-menu.png) | ![Tray context menu, dark](mocks/windows/tray/context-menu-dark.png) |

### Settings window · Not built yet

The same split as macOS: app-wide pages, then a Backups section with one item per backup.

| Light | Dark |
|---|---|
| ![Settings window, General, light](mocks/windows/settings/general.png) | ![Settings window, General, dark](mocks/windows/settings/general-dark.png) |

|  |  |  |
|---|---|---|
| ![Performance](mocks/windows/settings/performance.png)<br>Performance | ![Activity](mocks/windows/settings/activity.png)<br>Activity | ![Restore](mocks/windows/settings/restore.png)<br>Restore |
| ![Backup](mocks/windows/settings/backups.png)<br>Backup | ![Backup, folders](mocks/windows/settings/backups-folders.png)<br>Backup, folders | ![Backup, exclusions](mocks/windows/settings/backups-exclusions.png)<br>Backup, exclusions |
| ![Not set up](mocks/windows/settings/not-set-up.png)<br>Not set up |  |  |

Updates and License are footer items at the bottom of the navigation pane, below the backups; a dot on Updates says an update is waiting. Both are fixture-driven scaffolds (not wired to `bzclient`), as in `apps/glaze-windows`.

### Updates · Not built yet

| Update available | Downloading | Ready to restart |
|---|---|---|
| ![Update available](mocks/windows/updates/available.png) | ![Downloading](mocks/windows/updates/downloading.png) | ![Ready](mocks/windows/updates/ready.png) |

|  |  |  |
|---|---|---|
| ![Dark](mocks/windows/updates/available-dark.png)<br>Update available, dark | ![After an update](mocks/windows/updates/after-update.png)<br>After an update | ![Important](mocks/windows/updates/important.png)<br>Important update |
| ![Failed](mocks/windows/updates/failed.png)<br>Failed | ![Engine newer](mocks/windows/updates/engine-newer.png)<br>Glaze older than the engine | ![Checking](mocks/windows/updates/checking.png)<br>Checking |
| ![Up to date](mocks/windows/updates/up-to-date.png)<br>Up to date |  |  |

### License · Not built yet

| Supporter | Unregistered | Dark |
|---|---|---|
| ![Supporter](mocks/windows/license/supporter.png) | ![Unregistered](mocks/windows/license/unregistered.png) | ![Supporter, dark](mocks/windows/license/supporter-dark.png) |

|  |  |  |
|---|---|---|
| ![Ended](mocks/windows/license/ended.png)<br>Ended | ![Ending soon](mocks/windows/license/ending-soon.png)<br>Ending soon | ![Other app](mocks/windows/license/other-app.png)<br>License for another app |
| ![Not valid](mocks/windows/license/invalid.png)<br>Not valid | ![No connection](mocks/windows/license/check-failed.png)<br>Check license, no connection | ![Use a different license](mocks/windows/license/replace.png)<br>Use a different license |
| ![Enter license](mocks/windows/license/enter-dialog.png)<br>Enter license dialog | ![Entry error](mocks/windows/license/entry-error.png)<br>Entry error | ![Remove license](mocks/windows/license/remove-dialog.png)<br>Remove confirmation |

### Setup window · Not built yet

A window of its own (640 × 650, “Set up Glaze”), as in `apps/glaze-windows`: Back, the accent button and Cancel at the bottom right, “Step N of M” above the title, no Full Disk Access step, and the UAC shield on each button that starts the elevated helper.

| Light | Dark |
|---|---|
| ![Welcome, light](mocks/windows/setup/welcome.png) | ![Welcome, dark](mocks/windows/setup/welcome-dark.png) |

|  |  |  |
|---|---|---|
| ![Take over](mocks/windows/setup/takeover.png)<br>Take over | ![Checked](mocks/windows/setup/takeover-found.png)<br>Take over, checked | ![Declined](mocks/windows/setup/takeover-declined.png)<br>Windows permission declined |
| ![Running](mocks/windows/setup/takeover-running.png)<br>Taking over | ![Sign in](mocks/windows/setup/signin.png)<br>Sign in | ![Server](mocks/windows/setup/signin-server.png)<br>Sign in, Glaze server |
| ![Password error](mocks/windows/setup/password-error.png)<br>Wrong password | ![Code](mocks/windows/setup/code.png)<br>Verify your sign-in | ![Recovery key](mocks/windows/setup/recovery-key.png)<br>Recovery key |
| ![Unsaved key](mocks/windows/setup/recovery-key-unsaved.png)<br>Closing with an unsaved key | ![Folders](mocks/windows/setup/folders.png)<br>Folders | ![Starting](mocks/windows/setup/finishing.png)<br>Starting |
| ![Keep in view](mocks/windows/setup/keep-in-view.png)<br>Keep Glaze in view | ![Resume](mocks/windows/setup/finish-folders.png)<br>Finish setup | ![New key](mocks/windows/setup/new-key-intro.png)<br>New recovery key |
| ![New key shown](mocks/windows/setup/new-key.png)<br>New recovery key, shown | ![Add backup](mocks/windows/setup/add-signin.png)<br>Add backup | ![Add folders](mocks/windows/setup/add-folders.png)<br>Add backup, folders |

## Linux

Not built yet: the engine and CLI run on Linux; native UI pending.

### Top bar indicator · Not built yet

| Light | Dark |
|---|---|
| ![Top bar indicator, light](mocks/linux/tray/backed-up.png) | ![Top bar indicator, dark](mocks/linux/tray/backed-up-dark.png) |

|  |  |  |  |
|---|---|---|---|
| ![Backing up](mocks/linux/tray/backing-up.png)<br>Backing up | ![Needs attention](mocks/linux/tray/needs-attention.png)<br>Needs attention | ![Not set up](mocks/linux/tray/not-set-up.png)<br>Not set up | ![Backblaze upload](mocks/linux/tray/backblaze.png)<br>Backblaze upload |

### Preferences window · Not built yet

The same split as macOS: app-wide pages, then one page per backup.

| Light | Dark |
|---|---|
| ![Preferences window, General, light](mocks/linux/settings/general.png) | ![Preferences window, General, dark](mocks/linux/settings/general-dark.png) |

|  |  |  |
|---|---|---|
| ![Performance](mocks/linux/settings/performance.png)<br>Performance | ![Activity](mocks/linux/settings/activity.png)<br>Activity | ![Restore](mocks/linux/settings/restore.png)<br>Restore |
| ![Backup](mocks/linux/settings/backups.png)<br>Backup | ![Backup, folders](mocks/linux/settings/backups-folders.png)<br>Backup, folders | ![Backup, exclusions](mocks/linux/settings/backups-exclusions.png)<br>Backup, exclusions |
| ![Not set up](mocks/linux/settings/not-set-up.png)<br>Not set up |  |  |

## iOS

Not built yet. The phone does not back itself up: it watches every computer on the account and gets files back.

### Home screen widget · Not built yet

| Light | Dark |
|---|---|
| ![Home screen widget, light](mocks/ios/widget.png) | ![Home screen widget, dark](mocks/ios/widget-dark.png) |

### Companion app · Not built yet

|  |  |  |  |  |
|---|---|---|---|---|
| ![Computers](mocks/ios/app-computers.png)<br>Computers | ![Files](mocks/ios/app-files.png)<br>Files | ![Settings](mocks/ios/app-settings.png)<br>Settings | ![Computers, dark](mocks/ios/app-computers-dark.png)<br>Computers, dark | ![Sign-in (not set up)](mocks/ios/sign-in.png)<br>Sign-in (not set up) |
