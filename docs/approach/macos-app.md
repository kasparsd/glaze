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
