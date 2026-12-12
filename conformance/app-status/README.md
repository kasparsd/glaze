# App status conformance

Language-neutral scenarios for the "am I protected?" logic that every Glaze app repeats: a
`status --all --json` document in, an overall state, a headline, one line per backup and a primary
action out. Each file is one scenario:

```json
{
  "status": { "...": "exactly what bzclient emits, or null when there is nothing to read" },
  "fetchError": "optional: why the last refresh failed; status is then null",
  "now": "2025-12-08T15:20:00Z",
  "expected": {
    "kind": "backed-up",
    "headline": "Your files are backed up",
    "detail": null,
    "rows": [{ "id": "ALEX-LAPTOP", "title": "ALEX-LAPTOP · Backed up 5 minutes ago", "problems": [], "absentDrives": [] }],
    "primary": "back-up-now",
    "primaryLabel": "Back up now",
    "tone": "ok",
    "showsPause": true,
    "canRestore": true
  }
}
```

`expected` is what the menu or flyout shows. `detail` is the optional line under the headline (null
when the backup lines already say it). `kind` is the overall state (`backed-up`, `backing-up`,
`first-backup`, `paused`, `uploaded-to-backblaze`, `backed-up-and-uploaded`, `moved`,
`needs-attention`, `not-set-up`, `needs-setup-finish`, `daemon-stopped`). `primary` is the lead
button (`set-up`, `finish-setup`, `take-over`, `start`, `resume`, `back-up-now`). `updateNeeded: true`
may appear when the report's `v` is newer than the app understands.

## Who reads them

- **Windows:** `apps/glaze-windows/tests/Glaze.Core.Tests` asserts every file. `Glaze.Core` also embeds
  the files as its `Fixtures` (the app's `--fixture <name>` mode and screenshots), so a scenario is
  written once.
- **macOS:** not wired in yet. The macOS tests still build their own fixtures. Until then the files
  are written in the **Windows** wording, and the macOS expectations are the `menu-*.txt` snapshots.

Add or change wording in these files first, then in the code.

## Where the Windows wording differs from macOS

| macOS | Windows | Why |
|---|---|---|
| Title Case buttons (`Back Up Now`, `Pause Backups`, `Restore Files…`, `Quit Glaze`) | Sentence case (`Back up now`, `Pause backups`, `Restore files…`, `Exit Glaze`); `Settings`, no ellipsis | Windows copy rules; `menuLabels('windows')` in `apps/mocks/src/lib/model/platform.ts` |
| This Mac, another Mac | this computer, another computer | OS term |
| `Mum's MacBook` | `ALEX-LAPTOP` | Windows computer name in the mocks |
| `/Users/me`, `/Volumes/Photos SSD` | `C:\Users\alex`, `E:\Photos SSD` | Windows paths |
| `Glaze needs Full Disk Access` state and `Allow Full Disk Access…` button | none | Windows has no such permission. A `full_disk_access` condition is an ordinary problem: "Needs attention" with the engine's detail. The macOS `full-disk-access` fixture and its "operation not permitted" guess for older engines are dropped |
| `needs-attention` fixture built on Full Disk Access | built on 1,204 unreadable files (a file in use by another process) | same |

Scenarios the macOS snapshots do not have: `paused`, `fetch-error`. `recovery-key-unsaved` has the
healthy status of `backed-up` because the unsaved key is app state, not part of the status report; the
app adds "Show recovery key…" itself.

Unchanged on purpose: the headlines and details otherwise, the apostrophes exactly as the Swift code
writes them (`Glaze isn't set up yet`, `couldn’t be uploaded`, `couldn't be read`), and the rule that a
Backblaze upload is "uploaded", never "backed up".
