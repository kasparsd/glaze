# Glaze — platform mocks

Interactive mocks of the Glaze backup client on **macOS, Windows, Linux and iOS**.
They are built from one shared Svelte component library and run in a Vite dev server.
They exist to settle product and UX questions before native code is written.

```bash
npm install                  # once, at the repo root (npm workspaces)
npm run mocks                # http://localhost:5173
npm run typecheck -w @glaze/mocks
npm run build -w @glaze/mocks   # static build in apps/mocks/dist/
```

The gallery shows every app surface on every platform side by side ("All platforms").
Click a cell to open it full size with design notes. Every mock is clickable and
shares one simulated engine, so pressing **Back up now** on the Mac also moves the
Windows tray and the iPhone widget. The URL holds the view, scenario and theme
(`#/windows/settings?scenario=attention&theme=dark`), so links can be shared.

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

| | Glance surface | Configuration surface |
|---|---|---|
| macOS | Menu bar extra (agent app, no Dock icon) | Settings window, System Settings-style sidebar |
| Windows | Tray flyout | Settings window, Windows 11 Settings-style |
| Linux | AppIndicator / StatusNotifierItem | libadwaita Preferences window |
| iOS | Home screen widget | Companion app: computers, files, settings |

On desktop the app is a **menu bar / tray app plus a Settings window**. Sign-in, exclusions,
folders, performance, activity and restore all live in Settings. The phone does not back
itself up. It is the safety net: it watches every computer on the account and gets files
back from anywhere.

### Scenarios

Every surface is designed against the states people actually land in: *Protected,
Backing up, First backup, Needs attention, Paused, Offline, Signed out*. Pick one in the
gallery's toolbar.

## Architecture

```
src/
  lib/
    model/      product model: types, fixtures, scenarios, simulated engine (Svelte runes store),
                status copy shared by every surface, platform presentation (paths, words)
    tokens/     semantic CSS variables, mapped per platform (light + dark)
    ui/         shared components (Button, Toggle, Group, Row, Segmented, StatusMark…).
                They read only tokens and adapt per platform through .p-<platform> scoping.
    screens/    product screens, written once: StatusMenu, settings panes, iOS screens
    shells/     platform chrome: desktops, menu bar / taskbar / top bar, windows, phone
    platforms/  Mock.svelte: platform × surface → shell + screens
  gallery/      the matrix / focus viewer, URL state, design notes
```

Dependencies only point downward: **model → ui → screens → shells → platforms → gallery**.
Screens never branch on the OS for layout. They ask `model/platform.ts` for names and
paths, and leave the look to tokens and components. That keeps the four platforms
consistent in behaviour and native in feel.

### Adding things

- **A settings pane**: add it to `screens/settings/panes.ts` and `SettingsContent.svelte`.
  Every platform's window picks it up.
- **A state**: add a scenario in `model/store.svelte.ts` and its sentence in
  `model/status.ts`.
- **A platform** (e.g. KDE): add a token file, a shell (desktop + window), and wire it
  in `platforms/Mock.svelte`.

## Honesty notes

- What the mocks show is limited to what the engine can actually report (see
  `packages/protocol-ts`, `packages/bzengine` and `packages/BackblazeKit`): hosts,
  inherit-backup, the private encryption key, exclude rules, server-side dedup
  ("already on server"), versioned restore.
- The logo and name are placeholders. Glaze is not affiliated with Backblaze.
