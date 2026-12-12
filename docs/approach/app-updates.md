# App updates outside the app stores

Status: macOS prototype built (roadmap M8). Windows and Linux are options, not code.

Glaze ships outside the Mac App Store for now (see [why](#why-not-the-mac-app-store-first)), so it
has to update itself. This page compares the ways to do that on each platform, records the macOS
choice and how it is wired, and lists what is still open.

Glaze's own update check is **not** the official client's update check. On a Backblaze
destination `bzclient --post-client-info` sends `clientversion.xml` to Backblaze for protocol
parity ([protocol-parity.md](protocol-parity.md)); that is part of the wire protocol and says
nothing about Glaze's version. Glaze's update check goes only to Glaze's own feed, never to
Backblaze.

## What an update has to handle

- **Two binaries, one version.** `Glaze.app` bundles `bzclient` (`Contents/Resources/bzclient`).
  The LaunchAgent runs that bundled copy as the daemon. An update replaces both at once; there is
  no separate engine update on the Mac.
- **A daemon that keeps running.** Replacing the bundle doesn't stop the daemon: it keeps the old
  binary open until it exits. After an update the app restarts the LaunchAgent, so the daemon runs
  the new `bzclient` (see [Daemon handover](#daemon-handover)).
- **Full Disk Access.** macOS ties the grant to the binary's code signing requirement. With
  Developer ID signing (roadmap M1) the grant survives updates. With today's ad-hoc signing every
  update is a new identity and **loses Full Disk Access**, so shipping updates needs M1 first.
- **Data written by a newer engine.** Downgrades aren't supported. The engine already reports
  `isNewerThanSupported` and the menu says "Update Glaze to see everything"; that note now sits
  next to Check for Updates….
- **Trust.** An update must be signed by us twice over: the archive with an update key, the app
  with our Developer ID. Either check failing means no install.
- **Privacy.** No update check before the person agrees to one, no system profile sent, and the
  feed request carries nothing about their backups.

## macOS

| Option | Updates itself | Platform look | Fits a background daemon | Notes |
|---|---|---|---|---|
| **Sparkle 2** (chosen) | Yes, EdDSA-signed archives, delta updates | The standard Mac update alert most direct-download apps use | Yes; the app restarts the LaunchAgent on relaunch | Open source, SwiftPM binary target, sandbox-optional, 13.0+ |
| Mac App Store | Yes, by the App Store | Yes | Hard: see below | Review and sandbox risk |
| Homebrew cask | Only on `brew upgrade` | n/a | Yes | Good second channel; cask sets `auto_updates true` so brew doesn't fight Sparkle |
| Own updater (download DMG, swap bundle) | Whatever we write | We would draw it | Yes | Re-implements Sparkle's signature checks, installer and UI. No |

### Why not the Mac App Store first

- **Sandbox.** App Store apps must be sandboxed. A sandboxed app reaches only folders the person
  picks one at a time (security-scoped bookmarks), not the whole home folder and external drives
  that a backup of "everything" reads, and its helper daemon is sandboxed too.
- **Review.** A third-party client for Backblaze's service, built from a reverse-engineered
  protocol, is at risk in review, and each fix waits for review again.
- **Speed.** A backup client sometimes needs a same-day fix (a protocol change on the server).
  Sparkle ships it in minutes; critical updates can be marked as such.

The App Store stays possible later for a sandboxed, folder-picker edition; Sparkle builds and App
Store builds would differ only by the updater target.

### How the Mac prototype is wired

```
GlazeCore        UpdateController (ObservableObject) ← AppUpdaterBackend protocol
                 LaunchHistory: "was this launch the first after an update?"
GlazeUpdater     SparkleUpdaterBackend: SPUStandardUpdaterController + gentle reminders
GlazeUI          Menu: "Check for Updates…" / "Update Available…"; Settings › Updates
Glaze            wires the Sparkle backend in, or "unavailable" when the build has no feed
```

- **Only the app links Sparkle.** `GlazeCore`, `GlazeUI`, the snapshot renderer and the tests use
  the protocol and a fixture backend, so they build and run without the framework.
- **Standard surfaces.** Sparkle's own alert is the update window. Glaze adds a menu item and a
  Settings pane built from `Toggle`, `LabeledContent` and `Button` in a grouped `Form`.
- **Gentle reminders.** Glaze has no Dock icon, so a scheduled check that finds an update doesn't
  pop a window over what the person is doing. It shows **Update Available…** in the menu instead;
  choosing it opens Sparkle's alert. A check the person asked for, or one in the first seconds
  after launch (Sparkle counts that as "in focus"), shows the alert at once.
- **Consent.** `SUEnableAutomaticChecks` is not set, so Sparkle asks on the second launch whether
  to check automatically. The answer is the toggle in Settings › Updates.
- **Builds without a feed don't check.** `swift run` and builds without `GLAZE_SPARKLE_PUBLIC_KEY`
  have no `SUFeedURL`/`SUPublicEDKey`; the menu item is hidden and Settings says the build doesn't
  check for updates.

### Build, sign and publish

`scripts/build-app.sh` reads:

| Variable | Default | Goes to |
|---|---|---|
| `GLAZE_VERSION` | the Cargo workspace version | `CFBundleShortVersionString` |
| `GLAZE_BUILD` | `git rev-list --count HEAD` | `CFBundleVersion` (Sparkle compares this; it must only grow) |
| `GLAZE_FEED_URL` | unset: no updater | `SUFeedURL` (set it together with the key, or neither) |
| `GLAZE_SPARKLE_PUBLIC_KEY` | unset: no updater | `SUPublicEDKey` |

It embeds `Sparkle.framework` in `Contents/Frameworks`. `scripts/release-update.sh` zips the
built app and runs Sparkle's `generate_appcast` over a folder of releases, which writes
`appcast.xml` with an EdDSA signature per archive (and deltas against earlier releases).

Keys: `generate_keys` (in `.build/artifacts/sparkle/Sparkle/bin`) creates the EdDSA pair in the
login keychain; CI gets the private key as a secret file (`--ed-key-file`). Losing it means only a
Developer ID-signed update with a new key can follow (Sparkle's key rotation), so back it up.

Hosting: the archives as GitHub Release assets, `appcast.xml` on GitHub Pages or any HTTPS
host. Appcast features worth using: `sparkle:minimumSystemVersion` (13.0),
`sparkle:criticalUpdate`, `sparkle:phasedRolloutInterval`, and a `beta` `sparkle:channel`.

### Tried end to end (2026-12-12)

On a local feed (`http://127.0.0.1`, a throwaway EdDSA key, ad-hoc signed builds 900 and 901):
build 900 fetched the appcast at launch and Sparkle offered 0.1.1; with automatic install on, it
downloaded the zip and replaced the bundle when the app quit; the signature still verified and
the next launch recorded build 901 as an update. Not tried yet: a Developer ID build, a real
HTTPS feed, deltas, the Update Available… menu path after a later scheduled check, and the daemon
restart with a real LaunchAgent running.

### Daemon handover

The app records the `CFBundleVersion` it last launched as (`LaunchHistory`). On the first launch
after it changes, once status says a daemon is running, the app runs `bzclient service install`:
that boots the LaunchAgent out (the daemon gets SIGTERM and up to 90 s, `ExitTimeOut`, to finish
its batch) and back in on the new binary. A first launch ever, or a launch with no daemon, does
nothing.

Better later: the daemon reports its version in `daemon.json` and the app restarts it only when
that differs from the bundled `bzclient --version`. That also catches a daemon started by an
older copy of the app somewhere else.

## Windows

| Option | Notes |
|---|---|
| **WinSparkle + signed MSI** (lean) | WinSparkle reads the **same appcast format and EdDSA signatures** as Sparkle, so one release pipeline. It downloads the MSI, which stops the `bzclient` service, replaces files and restarts it (MSI `ServiceControl`). Needs an Authenticode certificate |
| Velopack | Modern successor to Squirrel, Rust core, delta updates, per-user install with no UAC. Service handover is ours to script in its hooks |
| MSIX + App Installer | Built-in auto-update from an `.appinstaller` file. Packaged apps run background work as a packaged service or a startup task with limits; check those before choosing |
| Microsoft Store | Now takes unpackaged MSI/EXE apps that update themselves; a discovery channel, not an updater |
| winget | Discovery and `winget upgrade`; publish the MSI manifest on each release |

Recommendation: WinSparkle with a signed MSI and a winget manifest. The appcast and keys are
shared with macOS; only the archive differs. The Windows build plan
([windows-app.md](windows-app.md)) builds on this choice.

## Linux

Linux users expect the system to update software, not each app.

| Option | Notes |
|---|---|
| **Flatpak (Flathub)** | GNOME Software and KDE Discover update it. Backup tools ship there (Pika Backup, Déjà Dup). Needs `--filesystem=host` (or narrower) and the Background portal to run at login instead of writing a systemd unit |
| **apt / rpm repository** | For `bzclient` alone on servers and headless machines; updated by `apt upgrade` / `dnf upgrade`; the package restarts the systemd user unit |
| AppImage + AppImageUpdate | Works anywhere, but updates are opt-in tooling and no daemon handling |
| Snap | Auto-updates by default; strict confinement makes whole-home backups awkward |

Recommendation: Flatpak for the app, an apt/rpm repository for the CLI. No self-updater on Linux.

## The standalone CLI

`bzclient` without an app (servers, scripts) updates through a package manager: a Homebrew tap
on macOS and Linux, apt/rpm on Linux, winget on Windows. A `bzclient self-update` is not planned;
when the CLI is bundled in an app, the app's updater owns it.

## Open

1. Developer ID signing and notarization (M1): blocks shipping updates (Full Disk Access).
2. Generate the production EdDSA key and decide where the feed lives (`GLAZE_FEED_URL`).
3. CI job: build, sign, notarize, `release-update.sh`, publish archives and appcast (P4).
4. Daemon version in `daemon.json`, so the handover compares versions instead of launches.
5. Windows and Linux: build the recommended channel when those clients exist.
