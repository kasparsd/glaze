# Glaze — platform mocks

Interactive mocks of the Glaze backup client on **macOS, Windows, Linux and iOS**.
They are built from one shared Svelte component library and run in a Vite dev server.

## The rule: mocks follow the implementation

The mocks were drawn first, as guidance. A native macOS app now exists
([`apps/glaze-macos`](../glaze-macos/README.md)), so the direction has flipped: **when a mock and the
implementation disagree, the implementation wins and the mock is changed.**

Sources of truth, in order:

1. `apps/glaze-macos/Sources/**` (`GlazeCore/Strings.swift`, `OverallState.swift`, `GlazeUI/MenuView.swift`,
   `SettingsView.swift`, `SetupView.swift`) and its rendered `apps/glaze-macos/snapshots/*.png`.
2. [`docs/approach/macos-app.md`](../../docs/approach/macos-app.md): the `status --all --json` and
   `signin --json` contract and the Backblaze safety rule.
3. [`docs/approach/recovery.md`](../../docs/approach/recovery.md),
   [`backups-and-drives.md`](../../docs/approach/backups-and-drives.md) and
   [`backblaze-takeover-verification.md`](../../docs/approach/backblaze-takeover-verification.md).

Every mock surface carries one of three tags in the gallery, and the design notes say why:

| Tag | Meaning |
|---|---|
| **Implemented** | Built in `apps/glaze-macos`. The mock reproduces it: same states, headlines, subtitles, buttons and order. macOS menu bar menu and setup window. |
| **Future** | Designed, not built (macOS Settings window, CPU sparkline, restore browser, first-backup and offline states). Kept so the idea isn't lost; never presented as shipped. |
| **Not implemented yet** | Windows, Linux and iOS have no finished native app. The engine and CLI run on Windows and Linux; native UI pending. Their mocks are guidance, aligned with the macOS wording and state model. Windows also has a WinUI 3 scaffold (`apps/glaze-windows`, fixture data only, no engine yet); the Windows mocks follow it: WinUI controls, the tray flyout, its right-click context menu, the setup window, and Updates and License in Settings. |

To change what a mock says, change `apps/glaze-macos` first (or the contract doc), then follow it here.

```bash
cd apps/mocks
npm install
npm run dev        # http://localhost:5173
npm run check      # svelte-check (types + a11y)
npm run build      # static build in dist/
npm run screenshots        # regenerate docs/mocks/*.png (needs `npx playwright install chromium` once)
npm run screenshots:check  # fail if a mock no longer matches its image
```

[`docs/mocks.md`](../../docs/mocks.md) embeds every screenshot. Run `npm run screenshots` after changing a mock and commit the
images with the change. They are Playwright screenshot tests, one per image, listed in `screenshots/docs.spec.ts`. When a check
fails, `npx playwright show-report node_modules/.screenshots/report` shows the old and new image side by side.

The gallery shows every app surface on every platform side by side ("All platforms").
Click a cell to open it full size with design notes. **Showcase** puts the main surfaces of each desktop platform on one
desktop (menu bar or tray menu open, the app window and Settings); the root README uses it. Every mock is clickable and
shares one simulated engine and one status report, so pressing **Back Up Now** on the Mac also moves the
Windows tray and the iPhone widget. Two menus switch the state: **Scenario** (the eight states the app derives, plus
the Future ones) and **Setup step** (every screen of the setup flow). The URL holds the view, scenario, setup
step and theme (`#/macos/setup?scenario=not-set-up&step=recovery-key&theme=dark`), so links can be shared.

**Full Disk Access** (`#/access`; option D Implemented, the others Future) is a lab for the Full Disk Access step: Glaze's page and a stand-in for System Settings on one simulated Mac, four guidance options, and the flows before and from macOS 27.3. Findings in [`docs/notes/2026-12-12-full-disk-access-onboarding.md`](../../docs/notes/2026-12-12-full-disk-access-onboarding.md).

**Icons** (`#/icons`) shows the mark in every form: the Liquid Glass app icon in each colour, appearance and size, the
flat logo, the monochrome glyph and the tray states. Colours live in `src/lib/model/palettes.json`. After changing
them or the icon's shape, run `python3 scripts/render-icons.py` (needs Xcode 26+ and ImageMagick); it re-renders
`public/icons/` and the macOS app's `AppIcon.icon`.

## Who it's for and what they need

People paying for Backblaze Personal Backup who want a client that stays out of the way
and that they can trust. In order of importance:

1. **"Am I protected?"** answered at a glance, at any moment, on any device.
2. **It doesn't cost me anything.** Near-zero CPU while idle is a headline feature, so it
   is shown live (menu bar sparkline, Performance pane), not just claimed.
3. **When I need a file back, I get it**, including the right version and deleted files,
   without overwriting anything.
4. **Tell me only when I must act**, and tell me exactly what to do: grant Full Disk
   Access, plug in a drive before its backup is deleted after 30 days, files locked by
   another app.
5. **Control without homework.** Back up everything by default and make exclusions
   visible and reversible, with a "Is this file backed up?" check.

## Product shape

| | Glance surface | Setup | Configuration surface |
|---|---|---|---|
| macOS | Menu bar extra (agent app, no Dock icon). **Implemented** | Setup window. **Implemented** | Settings window. **Implemented** |
| Windows | Tray flyout. Not implemented yet | Embedded in Settings › Account | Settings window. Not implemented yet |
| Linux | AppIndicator / StatusNotifierItem. Not implemented yet | Embedded in Preferences › Account | libadwaita Preferences. Not implemented yet |
| iOS | Home screen widget. Not implemented yet | Sign-in in the companion app | Companion app. Not implemented yet |

Today the macOS app is a **menu bar menu, a Settings window (updates, license, backups), a setup window
and a restore window**; logs open from **Open Logs…**. Exclusions, performance and activity panes are
not built, so the macOS mock doesn't show them. The phone does not back itself up: it is the safety net that watches every computer on
the account and gets files back from anywhere (not implemented yet).

### Scenarios

The state model is the macOS app's `OverallState`, derived from the `status --all --json` contract
(`src/lib/model/contract.ts`). Eight states, each shown on every platform:

*Backed up, Backing up, Paused, Needs attention, Full Disk Access, Daemon stopped, Not set up, Backblaze alongside.*

Backblaze alongside reads "Uploaded to Backblaze … Backblaze app still protects this Mac", never "backed up",
as the app does today. Restore of Glaze uploads there is verified, so the takeover screens ask to quit the
Backblaze app. Two more scenarios,
*First backup* and *Offline*, are Future (design only). Full Disk Access is macOS-only; elsewhere the same
unreadable files read as Needs attention.

## Architecture

```
src/
  lib/
    model/      contract.ts: the status/signin JSON contract, `deriveOverall`, wording and fixtures in the
                contract's shape (follows apps/glaze-macos). store.svelte.ts: scenarios and the simulated
                engine (Svelte runes). setup.svelte.ts: the setup flow state. status.ts: one status object
                for every surface. platform.ts: paths and words per OS
    tokens/     semantic CSS variables, mapped per platform (light + dark)
    ui/         shared components (Button, Toggle, Group, Row, Segmented, StatusMark…).
                They read only tokens and adapt per platform through .p-<platform> scoping.
    screens/    product screens, written once: StatusMenu, SetupFlow, settings panes (Future), iOS screens
    shells/     platform chrome: desktops, menu bar / taskbar / top bar, windows, phone
    platforms/  Mock.svelte: platform × surface → shell + screens
                Showcase.svelte: one desktop per platform with its menu, app window and Settings together
  gallery/      the matrix / focus viewer, URL state, design notes
```

Dependencies only point downward: **model → ui → screens → shells → platforms → gallery**.
Screens never branch on the OS for layout. They ask `model/platform.ts` for names and
paths, and leave the look to tokens and components. That keeps the four platforms
consistent in behaviour and native in feel.

### Adding things

- **A state**: first add it to `apps/glaze-macos` (`OverallState`, `Strings.swift`). Then mirror it in
  `model/contract.ts` (`deriveOverall`, `headlines`, `symbols`, a fixture) and add a scenario in
  `model/store.svelte.ts`. If the app doesn't have it yet, mark the scenario `future: true`.
- **A setup step**: mirror `SetupCoordinator.Step` in `model/setup.svelte.ts` and `screens/SetupFlow.svelte`.
- **A settings pane** (Future): add it to `screens/settings/panes.ts` and `SettingsContent.svelte`.
  Every platform's window picks it up.
- **A platform** (e.g. KDE): add a token file, a shell (desktop + window), and wire it
  in `platforms/Mock.svelte`.

## Honesty notes

- What is tagged **Implemented** matches the app. Everything else says what it is. A mock never shows a
  feature as shipped when the app doesn't have it.
- Everything on Windows, Linux and iOS is guidance. Their data
  (exclusions, versions, CPU samples, activity) is simulated and not part of the JSON contract.
- The engine reports hosts, canonical source paths, recovery state and health conditions
  (`unregistered`, `recovery`, `catalog`, `unverified`, `stale`, `pending`, `rejected`, `unreadable`, `drives`).
  Mocks stay within that.
- The logo and name are placeholders. Glaze is not affiliated with Backblaze.
