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

Layout of [`docs/mocks/`](mocks/): `showcase/` and `overview/` for the big pictures, then one folder per platform with one
folder per surface. File names are the scenario, setup step or settings pane shown; `-dark` marks the dark appearance.
Everything else is light. Simulated data (names, dates, CPU samples) is placeholder.

**Contents:** [Showcase](#showcase) · [All platforms](#all-platforms) · [macOS](#macos) · [Windows](#windows) ·
[Linux](#linux) · [iOS](#ios)

## Showcase

The main surfaces of each desktop platform on one desktop: the menu bar or tray menu open, the app window and Settings.
This is the gallery's **Showcase** view.

### macOS

Menu bar extra (Implemented), Restore Files window (Implemented), Settings window (Future).

| Light | Dark |
|---|---|
| ![macOS showcase, light](mocks/showcase/macos-light.png) | ![macOS showcase, dark](mocks/showcase/macos-dark.png) |

### Windows

Tray flyout and Settings window. Not built yet.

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
| ![Moved to another Mac](mocks/macos/menubar/moved.png)<br>Moved to another Mac | ![Drive not connected](mocks/macos/menubar/drive-absent.png)<br>Drive not connected | ![Backblaze alongside](mocks/macos/menubar/backblaze.png)<br>Backblaze alongside |
| ![Server + Backblaze](mocks/macos/menubar/mixed.png)<br>Server + Backblaze | ![First backup with ETA (Future)](mocks/macos/menubar/seeding.png)<br>First backup with ETA (Future) | ![Offline (Future)](mocks/macos/menubar/offline.png)<br>Offline (Future) |

### Setup window · Implemented

Every step of the setup flow, plus the same window reused for resuming setup, changing folders and a new recovery key.

| Light | Dark |
|---|---|
| ![Setup window, destination, light](mocks/macos/setup/destination.png) | ![Setup window, destination, dark](mocks/macos/setup/destination-dark.png) |

|  |  |  |
|---|---|---|
| ![Destination](mocks/macos/setup/destination.png)<br>Destination | ![Email](mocks/macos/setup/email.png)<br>Email | ![Password](mocks/macos/setup/password.png)<br>Password |
| ![Password (wrong password)](mocks/macos/setup/password-error.png)<br>Password (wrong password) | ![Verification code](mocks/macos/setup/code.png)<br>Verification code | ![Recovery key](mocks/macos/setup/recovery-key.png)<br>Recovery key |
| ![Folders](mocks/macos/setup/folders.png)<br>Folders | ![Finishing](mocks/macos/setup/finishing.png)<br>Finishing | ![Done](mocks/macos/setup/done.png)<br>Done |
| ![Done (Backblaze)](mocks/macos/setup/done-backblaze.png)<br>Done (Backblaze) | ![Finish setup (resume at folders)](mocks/macos/setup/finish-folders.png)<br>Finish setup (resume at folders) | ![Choose Folders…](mocks/macos/setup/edit-folders.png)<br>Choose Folders… |
| ![New Recovery Key… (warning)](mocks/macos/setup/new-key-intro.png)<br>New Recovery Key… (warning) | ![New Recovery Key (shown)](mocks/macos/setup/new-key.png)<br>New Recovery Key (shown) | ![New Recovery Key (with engine warning)](mocks/macos/setup/new-key-warning.png)<br>New Recovery Key (with engine warning) |

### Restore Files window · Implemented

| Light | Dark |
|---|---|
| ![Restore Files window, light](mocks/macos/restore/browser.png) | ![Restore Files window, dark](mocks/macos/restore/browser-dark.png) |

With more than one backed-up folder (here an external drive), the window opens on a folder list:

![Restore Files window, folder list](mocks/macos/restore/folder-list.png)

### Settings window · Future

| Light | Dark |
|---|---|
| ![Settings window, General, light](mocks/macos/settings/general.png) | ![Settings window, General, dark](mocks/macos/settings/general-dark.png) |

|  |  |  |
|---|---|---|
| ![Account](mocks/macos/settings/account.png)<br>Account | ![Folders & Drives](mocks/macos/settings/folders.png)<br>Folders & Drives | ![Exclusions](mocks/macos/settings/exclusions.png)<br>Exclusions |
| ![Performance](mocks/macos/settings/performance.png)<br>Performance | ![Activity](mocks/macos/settings/activity.png)<br>Activity | ![Restore](mocks/macos/settings/restore.png)<br>Restore |

Exclusions, scrolled to Folders & files:

![Excluded folders and files](mocks/macos/settings/exclusions-folders.png)

![Exclusions in dark mode](mocks/macos/settings/exclusions-dark.png)

## Windows

Not built yet: the engine and CLI run on Windows; native UI pending.

### Tray flyout · Not built yet

| Light | Dark |
|---|---|
| ![Tray flyout, light](mocks/windows/tray/backed-up.png) | ![Tray flyout, dark](mocks/windows/tray/backed-up-dark.png) |

|  |  |  |  |
|---|---|---|---|
| ![Backing up](mocks/windows/tray/backing-up.png)<br>Backing up | ![Needs attention](mocks/windows/tray/needs-attention.png)<br>Needs attention | ![Not set up](mocks/windows/tray/not-set-up.png)<br>Not set up | ![Backblaze alongside](mocks/windows/tray/backblaze.png)<br>Backblaze alongside |

### Settings window · Not built yet

Setup is embedded in the Account pane while the computer is not set up (last image).

| Light | Dark |
|---|---|
| ![Settings window, General, light](mocks/windows/settings/general.png) | ![Settings window, General, dark](mocks/windows/settings/general-dark.png) |

|  |  |  |
|---|---|---|
| ![Account](mocks/windows/settings/account.png)<br>Account | ![Folders & Drives](mocks/windows/settings/folders.png)<br>Folders & Drives | ![Exclusions](mocks/windows/settings/exclusions.png)<br>Exclusions |
| ![Performance](mocks/windows/settings/performance.png)<br>Performance | ![Activity](mocks/windows/settings/activity.png)<br>Activity | ![Restore](mocks/windows/settings/restore.png)<br>Restore |
| ![Account, not set up](mocks/windows/settings/account-not-set-up.png)<br>Account, not set up |  |  |

Exclusions, scrolled to Folders & files:

![Excluded folders and files](mocks/windows/settings/exclusions-folders.png)

## Linux

Not built yet: the engine and CLI run on Linux; native UI pending.

### Top bar indicator · Not built yet

| Light | Dark |
|---|---|
| ![Top bar indicator, light](mocks/linux/tray/backed-up.png) | ![Top bar indicator, dark](mocks/linux/tray/backed-up-dark.png) |

|  |  |  |  |
|---|---|---|---|
| ![Backing up](mocks/linux/tray/backing-up.png)<br>Backing up | ![Needs attention](mocks/linux/tray/needs-attention.png)<br>Needs attention | ![Not set up](mocks/linux/tray/not-set-up.png)<br>Not set up | ![Backblaze alongside](mocks/linux/tray/backblaze.png)<br>Backblaze alongside |

### Preferences window · Not built yet

Setup is embedded in the Account pane while the computer is not set up (last image).

| Light | Dark |
|---|---|
| ![Preferences window, General, light](mocks/linux/settings/general.png) | ![Preferences window, General, dark](mocks/linux/settings/general-dark.png) |

|  |  |  |
|---|---|---|
| ![Account](mocks/linux/settings/account.png)<br>Account | ![Folders & Drives](mocks/linux/settings/folders.png)<br>Folders & Drives | ![Exclusions](mocks/linux/settings/exclusions.png)<br>Exclusions |
| ![Performance](mocks/linux/settings/performance.png)<br>Performance | ![Activity](mocks/linux/settings/activity.png)<br>Activity | ![Restore](mocks/linux/settings/restore.png)<br>Restore |
| ![Account, not set up](mocks/linux/settings/account-not-set-up.png)<br>Account, not set up |  |  |

Exclusions, scrolled to Folders & files:

![Excluded folders and files](mocks/linux/settings/exclusions-folders.png)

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
