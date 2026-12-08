# Glaze for macOS: replacing the Backblaze app

**Goal.** One Mac (a family member's) runs Glaze instead of the Backblaze app: same backups,
far less CPU, a menu bar icon that says "backed up" or what needs attention.

## Pieces

| Piece | What | Where |
|---|---|---|
| Engine | Rust `bzengine` (index, scan, upload, restore, recovery) | `packages/bzengine` |
| Daemon | `bzclient daemon`: one supervisor for every backup, launched by launchd at login | `apps/bzclient` |
| Service | `bzclient service install|uninstall|status`: writes/loads the LaunchAgent | `apps/bzclient` |
| Menu bar app | `Glaze.app`: SwiftUI `MenuBarExtra`; renders daemon state, sends commands | `apps/glaze-macos` |

The menu bar app holds no engine logic (docs/approach/one-engine.md). It runs the bundled
`bzclient` binary and reads JSON.

## Contract between the app and the CLI/daemon

All under the data directory `D` (default `~/.bzclient`, override `BZCLIENT_DATA`).

**`bzclient status --all --json`** prints one JSON object on stdout and exits 0:

```json
{
  "v": 1,
  "daemon": {"running": true, "pid": 4242, "state": "idle", "paused": false,
              "started_at": 1765200000, "last_error": null},
  "backups": [
    {"name": "default", "registered": true, "server": "https://backup.example.com",
     "destination": "glaze",
     "recovery": "ready",
     "sources": ["/Users/me"],
     "files": 120345, "uploaded": 120300, "pending": 45, "rejected": 0,
     "last_backup_at": 1765203600,
     "health": [{"condition": "pending", "detail": "45 files waiting"}]}
  ]
}
```

- `daemon.state`: `stopped` | `idle` | `scanning` | `uploading` | `paused`.
- `destination`: `glaze` | `backblaze`. `recovery`: `ready` | `not_set_up` | `unsupported` |
  `unregistered`.
- `last_backup_at`: epoch seconds of the last completed upload, or `null`.
- `health`: the same conditions as `status --check` (empty = healthy).
- Unknown fields must be ignored by readers. `v` bumps only on a breaking change.

**Daemon state file** `D/daemon.json`: the daemon's half of the above (`pid`, `state`,
`paused`, `started_at`, `last_error`, `updated_at`), rewritten atomically on change.
`status --json` reads it, and reports `running: false` when the pid is gone.

**Commands** (each exits 0 on success; the app shows stderr on failure):

| Command | Effect |
|---|---|
| `bzclient pause` / `bzclient resume` | create/remove `D/paused`; the daemon finishes the batch in flight and then idles |
| `bzclient backup --all` | run a pass now (the daemon serializes it via the per-backup lock) |
| `bzclient restore <path> --to <dest>` | restore one file |
| `bzclient service install` / `uninstall` | LaunchAgent `~/Library/LaunchAgents/net.glaze.bzclient.plist` running `bzclient daemon` |

## Setup from the app: `signin --json`

`bzclient [--backup <name>] signin --server <url|production> --email <e> --json` speaks JSON
lines, one object per line on stdout. The app answers each challenge with one line on stdin
(the plain answer text, newline-terminated). Nothing is prompted on the terminal in this mode,
and human text goes to stderr only.

```json
{"event":"challenge","type":"password"}
{"event":"challenge","type":"totp"}            // or "sms" (the code was just sent), "email", …
{"event":"error","message":"credential problem: bad_password","retryable":true}
{"event":"registered","backup":"default","server":"https://…","hguid":"…","account_id":"…",
 "destination":"glaze","recovery":"ready","recovery_key":"ABCD-EFGH-…"}
```

- After a `retryable` error the same challenge is re-sent, up to 3 attempts per challenge.
  A fatal error is `{"event":"error","retryable":false}` and exit 1.
- `recovery_key` is present only on a `glaze` destination with `recovery: "ready"`. The app
  must show it once, offer Copy, and require "I've saved it" before continuing. It's never
  written to disk by the app.
- `recovery` is `ready`, `failed` (with `recovery_error`) or `unsupported` (Backblaze).

The app then runs `bzclient --backup <name> backup --dry-run <folders…>` to record the folders
without uploading, and `bzclient service install` (from the bundled binary) to start the daemon.

Paths: the CLI records sources and indexes files under their **canonical** path
(`realpath`), so the initial scan and the FSEvents-driven daemon agree, for example on
`/var` vs `/private/var`. `restore <path>` canonicalizes its argument the same way, and
falls back to the absolute path when the file no longer exists.

## Backblaze as the destination: the safety rule

Backblaze's pods accept Glaze uploads. Whether those files appear in Backblaze's restore
tree is **unverified** (docs/protocol/capture-log.md §6–7; it needs `bz_done`/`bz_comb`
catalog publication). Until a real account round trip is verified, Glaze must not be the only
thing protecting a Mac that backs up to Backblaze:

- On a `backblaze` destination, the app shows "Running alongside Backblaze (verification
  pending)". It never suggests quitting the Backblaze app.
- A glaze-server destination is fully supported: backup, restore, recovery, all verified
  end to end in CI.

What unlocks the Backblaze takeover is one verification run on a real account: upload a
known file with Glaze, then find and restore it through Backblaze's own restore. The steps
are in [backblaze-takeover-verification.md](backblaze-takeover-verification.md).

## Design

The app follows the current macOS design language (Liquid Glass, macOS 26) using system components, not custom drawing.

**HIG rules applied (menu bar extra, windows, controls)**

- The menu is a `MenuBarExtra` in `.window` style: the system supplies the glass panel, so the views draw no panel background of their own. Content sits on it with standard margins and `Divider`s.
- Glass is for controls and status chrome, not content: the state badge, the Backblaze capsule, the setup choice cards and the buttons. Text and lists stay on the system background.
- One prominent action per surface (`.glassProminent`), everything else secondary (`.glass`) or a plain menu row. Menu rows keep the standard menu look: accent highlight under the pointer or keyboard focus, and a real `⌘Q` shortcut on Quit.
- The menu bar icon is a plain SF Symbol, so the system renders it as a template image (tinted for light/dark bars and wallpapers). Each state has its own shape, so status never depends on colour. It pulses while backing up, unless Reduce Motion is on.
- Type uses text styles (`.body`, `.callout`, `.headline`), not fixed point sizes. Colours are semantic (`.primary`, `.secondary`, system green/orange/red, the accent colour); nothing is hard-coded except white on tinted glass.
- Accessibility: the header is one labelled element, decorative badges are hidden from VoiceOver, icon-only buttons have labels, choice rows carry the selected trait, rows are focusable for keyboard navigation, and animations check Reduce Motion. Glass respects Reduce Transparency and Increase Contrast automatically; the fallback surfaces add a hairline outline when Increase Contrast is on.
- Honest wording is unchanged: a Backblaze destination says "Uploaded", never "backed up".

**Availability strategy**

`Package.swift` still targets macOS 13. Glass-era APIs (`glassEffect`, `.glass` / `.glassProminent` button styles) are used only behind `if #available(macOS 26, *)`, inside the small helpers in `GlazeUI/GlassSupport.swift` (`glazeSurface`, `glazeButton`). Older systems get a thin material with a hairline and `.bordered` / `.borderedProminent` buttons from the same call sites, so there is one view tree. Symbol effects are gated at macOS 14/15 the same way.

**How snapshots are rendered**

`swift run GlazeSnapshot [outdir]` writes `snapshots/*.png` (light, plus `-dark` for `backed-up` and `setup-destination`) with `ImageRenderer`. SwiftUI glass does render there, with two caveats:

- Glass is composited by the window server. `ImageRenderer` draws it as empty until the process has shown a window, so the tool keeps a tiny transparent window up for the run, and it must run outside a sandbox.
- AppKit-backed controls (buttons, text fields, checkboxes) don't render, so `glazeSnapshotMode` swaps in drawn look-alikes. The menu panel and setup window chrome are drawn around the views over a wallpaper-like backdrop, to show translucency.

Capturing a real window instead (`screencapture`, ScreenCaptureKit) needs Screen Recording permission, which a build shell lacks. The images show the intended look; they are not screenshots of the live panel.
