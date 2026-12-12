# Glaze for macOS

A menu bar app that replaces the Backblaze app's UI for a non-technical user. It has **no backup
logic**: it runs the Rust `bzclient` binary, renders the JSON from `bzclient status --all --json`,
and sends commands (`backup --all`, `pause`/`resume`, `ls --json`, `restore <path> --to <dest>`).

Contract (JSON schema, daemon state, commands): [docs/approach/macos-app.md](../../docs/approach/macos-app.md).

## Layout

- `GlazeCore`: models, `BZClientRunner`, `StatusStore`, wording. No UI, unit tested.
- `GlazeUI`: SwiftUI menu, settings, setup and restore views built from standard components, plus actions (open panels, logs, quit) and availability gates.
- `GlazeUpdater`: Sparkle 2 behind `GlazeCore`'s `AppUpdaterBackend`. Only the app links it ([app updates](../../docs/approach/app-updates.md)).
- `Glaze`: the `MenuBarExtra` app (accessory app, no Dock icon).
- `GlazeSnapshot`: hosts each window fixture offscreen and writes `snapshots/*.png`, and each menu state as `snapshots/menu-*.txt` (`GLAZE_SNAPSHOT_LEGACY=1` for `snapshots/legacy`).

## Build and run

From the repo root, `make mac-run` builds and launches the app; `make help` lists the rest.
The commands below are what those targets run.

```sh
swift build && swift test            # library + tests
swift run Glaze                      # from source (finds ../../target/{release,debug}/bzclient)
swift run GlazeSnapshot              # refresh snapshots/
./scripts/build-app.sh               # build/Glaze.app: universal (arm64 + x86_64, macOS 13+), bundles bzclient, ad-hoc signed
./scripts/release-update.sh <dir>    # zip build/Glaze.app into <dir> and write its Sparkle appcast.xml
```

Updates: a build checks for updates only when built with `GLAZE_FEED_URL` and
`GLAZE_SPARKLE_PUBLIC_KEY`; `GLAZE_VERSION` and `GLAZE_BUILD` set its version. See
[docs/approach/app-updates.md](../../docs/approach/app-updates.md).

Signing: ad-hoc by default. Set `GLAZE_SIGN_IDENTITY` (a name or hash from
`security find-identity -v -p codesigning`) to sign inside out with the hardened runtime; a
`Developer ID Application` identity also gets a secure timestamp. Notarization, stapling and the
DMG are still roadmap M1. The bundle carries the background agent's plist in
`Contents/Library/LaunchAgents`; the app registers it with `SMAppService`.

`bzclient` is found via `GLAZE_BZCLIENT`, then `Contents/Resources/bzclient`, then
`target/release|debug/bzclient` above the working dir, then `/usr/local/bin/bzclient`.
The data dir is `BZCLIENT_DATA` or `~/.bzclient`. Setup runs in the app, in a window of its own (`Set Up Glaze…`, opened on first launch).
A first run asks what you want to do. Taking over from the Backblaze app runs
`bzclient inherit` (`GlazeCore/Takeover.swift`); restore and replace aren't built. A new backup
drives `bzclient signin --json` and then `sources set <folders>` and `service install`
(`GlazeCore/Signin.swift`, `SetupCoordinator.swift`, `GlazeUI/SetupView.swift`).

## Snapshot limits

Snapshot windows are never active, so the default button (`.borderedProminent`, Return) is drawn white like the
other buttons, radio buttons black and the title bar grey. Real windows draw them in the accent colour. The code
is the same; only the renderer is limited. Menu states are text, not images.

Settings snapshots also centre the window title in a separate title bar. The real window has no toolbar
items, puts the title at the leading edge of the page and runs the sidebar to the top.

## Backblaze destinations

Restore of Glaze uploads from Backblaze is verified
([contract doc](../../docs/approach/macos-app.md#backblaze-as-the-destination-restore-is-verified)). On a
`backblaze` destination the app says "Uploaded to Backblaze" and never "backed up". Taking over from the Backblaze
app is the usual way in; a new backup beside it is the other.
