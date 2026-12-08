# Glaze: platform mocks

Interactive mocks of the Glaze backup client on **macOS, Windows, Linux and iOS**, built
from one shared Svelte component library and run in a Vite dev server. They settle product
and UX questions before native code is written. The design they implement is in
[docs/apps/](../../docs/apps/client-apps.md).

```bash
npm install                     # once, at the repo root (npm workspaces)
npm run mocks                   # http://localhost:5173
npm run typecheck -w @glaze/mocks
npm run build -w @glaze/mocks   # static build in apps/mocks/dist/
```

## Surfaces

| | Glance | App window | Settings | Setup |
|---|---|---|---|---|
| macOS | Menu bar extra (NSMenu with status header) | Overview / Restore / Activity | Toolbar-tab Settings window | Sign in, Full Disk Access, login, folders |
| Windows | Tray flyout, right-click menu, toast | One NavigationView window | Same window, 5 panes | Sign in, tray visibility, startup, folders |
| Linux | Quick Settings › Background apps, notification banner | AdwNavigationSplitView window | AdwPreferencesDialog over the app window | Sign in, background consent, folders, start |
| iOS | Home screen widget | Companion app (Computers, Restores, Settings) | In the companion app | n/a |

Settings has exactly five panes: General, Account, Folders & drives, Exclusions, Performance.

## Scenarios

Protected, Backing up, First backup, Needs attention, Paused, Offline, Signed out. Pick one in
the gallery toolbar. All mocks share one simulated engine, so "Back up now" on the Mac also
moves the Windows tray and the iPhone widget.

## Gallery URLs

The gallery shows every surface on every platform. Click a cell to open it full size. The URL
holds platform, surface, scenario, theme, page and pane:

- `#/macos/app?scenario=attention&page=overview`
- `#/windows/settings?pane=folders`
- `#/linux/setup`
- `#/ios/menubar?theme=dark`

## Layout

```
src/lib/
  model/      types, fixtures, scenarios, simulated engine, status copy, actions, platform words
  tokens/     semantic CSS variables per platform; :focus-visible rules in base.css
  ui/         shared components (Button, Choice, Callout, Group, Row, StatusMark…)
  screens/    written once: StatusMenu, app/ pages, settings/ panes, ios/
  shells/     <platform>/<X>Surfaces.svelte is each desktop platform's entry
  platforms/  Mock.svelte: platform × surface → shell + screens
src/gallery/  matrix and focus viewer, URL state, design notes
```

Dependencies point downward: **model → tokens/ui → screens → shells → platforms → gallery**.
Screens never branch on the OS for layout; they ask `model/platform.ts` for names and paths.

**Adding things:** a Settings pane goes in `screens/settings/panes.ts` and
`SettingsContent.svelte`; an app page in `panes.ts` and `screens/app/AppContent.svelte`; a
scenario in `model/store.svelte.ts` plus its sentence in `model/status.ts`; a platform needs a
token file, shells with a `<X>Surfaces.svelte`, and a line in `platforms/Mock.svelte`.

## Limits and honesty

- Buttons that would open `ms-settings:` or System Settings do nothing. Setup toggles for Full
  Disk Access and the background portal are local mock state. Windows "Exit Glaze" has no handler.
- What the mocks show is limited to what the engine can report: hosts, inherit-backup, the
  private encryption key, exclude rules, server-side dedup, versioned restore.
- The logo and name are placeholders. Glaze is not affiliated with Backblaze.
