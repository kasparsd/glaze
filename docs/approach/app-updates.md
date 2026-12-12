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
  binary open until it exits. When the daemon reports a different version from the bundled
  `bzclient`, the app restarts the LaunchAgent (see [Daemon handover](#daemon-handover)).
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
| **Sparkle 2** (chosen) | Yes, EdDSA-signed archives and feed | Sparkle's own window, or the app's UI through a custom user driver (Glaze: Settings › Updates) | Yes; the app restarts the daemon when its version differs | Open source, SwiftPM binary target, sandbox-optional, 13.0+ |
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

### Where updates show: Settings › Updates

Settings › Updates is the one place for updates, so a person always finds them in the same spot
and can check on their own. Glaze drives Sparkle through its own user driver (`SPUUserDriver`)
instead of Sparkle's update window. The pane has a fixed order:

1. **News, only when there is some.** An update on offer: its title and date, its release notes
   as formatted text (long notes show their first blocks and More…), one line on what doesn't
   change ("Backups keep running during the update. Your folders, settings and recovery keys stay
   as they are."), then **Skip This Version**, **Later** and **Install and Relaunch**. Download
   progress with **Cancel**, "ready to install" and "installing" replace the buttons in place,
   with the notes still above them. Right after an update, the same section says "Glaze was
   updated to 0.2.0" with what changed since the old version; it goes once the pane closes. A
   failed check is a notice here too, with **Try Again**, and an important update takes the
   attention symbol: both use Settings' one notice style (`Notice.swift`: a filled symbol in
   orange for attention or red for errors, the text, the fix as a trailing button).
2. **This Mac.** "Glaze 0.1.0 (412)" with what the last check found as its subtitle (last
   checked, up to date or checking), **Release Notes…** (every release, in a
   sheet) and **Check Now** (or **Try Again**).
3. **Automatic Updates.** The two toggles, and a footer on what checks send and that every
   update must carry the developer's signature.

The menu points there: "Glaze 0.2.0 is available" (or "installs when Glaze quits") above
**Update Available…** / **Install Update…**, and after an update "Glaze was updated to 0.2.0"
with **What's New in Glaze 0.2.0…**. Each item opens Settings › Updates; Check for Updates…
starts a check and opens the pane, where its result shows. Glaze has no Dock icon, so a scheduled
check that finds an update only changes the menu and the pane; a critical update
(`sparkle:criticalUpdate`) opens the pane by itself.

Why the pane rather than Sparkle's own window: Sparkle's window appears only when an update
exists and disappears on Later, so there is nowhere to go back to it, to see the last check, or
to read what changed. A settings pane is where a Mac person looks for that (System Settings ›
General › Software Update works the same way). The first version of the pane put every release
note on its own form row and kept the running version's notes below the toggles; that read as
settings and repeated "What's new" twice, so notes are now one block of text and only shown when
they're news.

### How the Mac prototype is wired

```
GlazeCore        UpdateController (ObservableObject): phase, menu text, what's new
                 AppUpdaterBackend protocol, UpdatePhase, UpdateOffer
                 Changelog: parses CHANGELOG.md into releases of ordered blocks
                 LaunchHistory: the build and version last launched
GlazeUpdater     SparkleUpdaterBackend: SPUUpdater + SPUUserDriver → phases
GlazeUI          UpdatesPage (Settings › Updates), menu note and items
Glaze            wires the Sparkle backend in, or "unavailable" when the build has no feed
```

- **Only the app links Sparkle.** `GlazeCore`, `GlazeUI`, the snapshot renderer and the tests use
  the protocol and a fixture backend, so they build and run without the framework.
- **Standard surfaces.** The pane is a grouped `Form` of `LabeledContent`, `Toggle`,
  `ProgressView` and system buttons; release notes are `Text` (paragraphs, • items, subheadings) with inline Markdown, and More… is a `.link` button. Asking for
  permission to check is an `NSAlert`.
- **Consent.** `SUEnableAutomaticChecks` is not set, so on the second launch Glaze asks whether
  to check automatically and sends no system profile. The answer is the toggle in Settings ›
  Updates.
- **Builds without a feed don't check.** `swift run` and builds without `GLAZE_SPARKLE_PUBLIC_KEY`
  have no `SUFeedURL`/`SUPublicEDKey`; the menu item is hidden and Settings says the build doesn't
  check for updates.

### The changelog

`CHANGELOG.md` at the repository root is the one source of release notes, written like an App
Store "What's New":

- Each release is `## 0.2.0 — 2026-12-20`, then free Markdown: a sentence or two on what the
  release means, a short `-` list, and `###` subheadings for a long release. Inline bold,
  italics, code and links work. **Fixed:** / **Important:** prefixes are optional.
- `Changelog.swift` keeps the blocks in order (paragraph, bullet, subheading) and the app shows
  them as one text block, so the notes read the same in the app, in the feed and on the GitHub
  release page.
- `## Unreleased` collects changes as they land; at release it is renamed to the version.
- `build-app.sh` copies the file into `Contents/Resources`, where Release Notes… reads it.
- `release-update.sh` takes the release's section out of the copy in the built app, so the notes
  shown before an update are the same ones the updated app shows afterwards. It refuses to
  release a version without notes.

### Source: GitHub Releases

The repository is public, so each release is a GitHub Release, tag `v<version>`, holding:

- `Glaze-<version>-<build>.zip`, the app;
- `appcast.xml`, the feed listing every release so far.

The app's feed URL is `https://github.com/kasparsd/glaze/releases/latest/download/appcast.xml`:
GitHub redirects `latest` to the newest non-prerelease, so publishing a release updates the feed
with no other hosting. Each archive in the feed points at its own tag
(`…/releases/download/v<version>/…`). A prerelease never becomes `latest`, so betas need their
own feed (a `beta` `sparkle:channel` in a feed served elsewhere, or a separate URL); that's open.

### Signing

Three signatures, each checked before anything installs:

| What | Key | Checked by |
|---|---|---|
| The archive | EdDSA (Ed25519) update key, `SUPublicEDKey` in the app | Sparkle, before unpacking |
| The feed, notes included | The same EdDSA key; the app sets `SURequireSignedFeed` | Sparkle, before reading the feed |
| The app inside | Developer ID, notarized (M1) | Sparkle (same team as the running app) and Gatekeeper |

The signed feed matters because the release notes are what the person reads to decide: a feed
someone altered (on GitHub or in transit) is refused instead of showing false notes or a
different download. Sparkle only accepts a signed feed together with
`SUVerifyUpdateBeforeExtraction` (it refused to start without it), which build-app.sh sets too:
every archive must carry the EdDSA signature, so the key can't be rotated through Developer ID
alone. Losing the EdDSA key means only a Developer ID-signed update with a new key
can follow (Sparkle's key rotation), so back it up.

### Build, sign and publish

`scripts/build-app.sh` reads:

| Variable | Default | Goes to |
|---|---|---|
| `GLAZE_VERSION` | the Cargo workspace version | `CFBundleShortVersionString` |
| `GLAZE_BUILD` | `git rev-list --count HEAD` | `CFBundleVersion` (Sparkle compares this; it must only grow) and the engine's version |
| `GLAZE_FEED_URL` | unset: no updater | `SUFeedURL` (set it together with the key, or neither) |
| `GLAZE_SPARKLE_PUBLIC_KEY` | unset: no updater | `SUPublicEDKey`, plus `SURequireSignedFeed` |

It embeds `Sparkle.framework` in `Contents/Frameworks` and `CHANGELOG.md` in
`Contents/Resources`. Then:

```bash
scripts/release-update.sh ~/glaze-releases --github kasparsd/glaze
```

writes the release's notes next to a new zip, runs `generate_appcast --embed-release-notes`
(EdDSA signature per archive, no deltas), points each archive at its tag, signs and verifies the
feed, and prints the `gh release create` command. It publishes nothing itself. Keys:
`generate_keys` (in `.build/artifacts/sparkle/Sparkle/bin`) keeps the EdDSA pair in the login
keychain; CI passes `--ed-key-file` with the key from a secret.

Appcast features worth using later: `sparkle:minimumSystemVersion` (13.0),
`sparkle:criticalUpdate`, `sparkle:phasedRolloutInterval`.

### Tried end to end (2026-12-12)

On a local feed (`http://127.0.0.1`, a throwaway EdDSA key, ad-hoc signed builds 900 and 901),
with Sparkle's stock window: build 900 fetched the appcast at launch and Sparkle offered 0.1.1;
with automatic install on, it downloaded the zip and replaced the bundle when the app quit; the
signature still verified and the next launch recorded build 901 as an update. Also checked: the
GitHub URL rewrite and feed signature in `release-update.sh`, and that `generate_appcast` embeds
`.md` notes as `sparkle:format="markdown"`. Then, with the custom driver, the signed feed and
embedded notes: build 900 started the updater, fetched the feed, accepted its signature and
received 0.1.1 from a scheduled check. Not tried yet: clicking through Settings › Updates in the
running app (the pane and menu were checked in snapshots only), a Developer ID build, a real
HTTPS feed on GitHub, and the daemon restart with a real LaunchAgent running.

### Daemon handover

The daemon writes the engine version it runs (`bzengine::version()`, `0.2.0+420`) to
`daemon.json`, and `bzclient status --json` reports both `engine_version` (the binary answering)
and `daemon.version` (the running daemon). At launch, once setup is done and a daemon is running,
the app compares them: if they differ, it runs `bzclient service install`, which boots the
LaunchAgent out (the daemon gets SIGTERM and up to 90 s, `ExitTimeOut`, to finish its batch) and
back in on the bundled binary. That also catches a daemon started by another copy of the app.

A daemon from before this change reports no version; then the app falls back to restarting it
on the first launch of a new build (`LaunchHistory`). A first launch ever, a stopped daemon or an
unfinished setup does nothing.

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

`bzclient` needs no updater of its own. On the Mac and Windows it ships inside the app and is
updated with it: one archive, one version, one signature. Only `bzclient` without an app
(servers, scripts) updates on its own, through a package manager: a Homebrew tap on macOS and
Linux, apt/rpm on Linux, winget on Windows. A `bzclient self-update` is not planned.

## Open

0. The user-facing page on update checks, what they send and how updates are verified:
   [docs/website/updates.md](../website/updates.md) (draft). Keep it in step with this plan.

1. Developer ID signing and notarization (M1): blocks shipping updates (Full Disk Access).
2. Generate the production EdDSA key, keep a backup, add it to CI as a secret.
3. CI job on a `v*` tag: build, sign, notarize, `release-update.sh --github`, `gh release
   create` (P4). The job needs the previous release's archives (or its appcast) to keep older
   items in the feed.
4. A beta channel: prereleases never become `latest`, so betas need a feed of their own.
5. Windows and Linux: build the recommended channel when those clients exist.
