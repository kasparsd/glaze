# Client apps: shared design

Glaze is an open backup client that speaks the Backblaze Personal Backup protocol. It backs up
to a **destination**: Backblaze (the default) or your own Glaze server, and no screen assumes either (see
[destinations.md](destinations.md)). It is not affiliated with or endorsed by Backblaze. This
page is the design every client app shares.
Per-platform specifics are in [macos.md](macos.md), [windows.md](windows.md),
[linux.md](linux.md) and [ios.md](ios.md). The reasoning behind the shell model is recorded
in [the 2026-12-08 UX review](../notes/2026-12-08-mocks-ux-review.md) and, for iOS, in
[iOS backup options](../notes/2026-12-08-ios-backup-options.md). The interactive mocks
live in [`apps/mocks`](../../apps/mocks/README.md).

## Who it's for and what they need

People who run their own Glaze server, or pay for Backblaze Personal Backup, and want a client that stays out of the way
and that they can trust. Their jobs, in order of importance:

1. **Know I'm protected**, at a glance, at any moment, on any device.
2. **Fix problems when told.** Interrupt only when the person must act, and say exactly what to do.
3. **Get files back**: the right version, deleted files, nothing overwritten.
4. **Set it and forget it.** Back up everything by default; make exclusions visible and
   reversible; cost nothing while idle (near-zero CPU is a headline feature, so it is shown, not claimed).

## Principles

- **Destination-agnostic.** Backblaze is one destination, a Glaze server another. Screens
  read the destination's capabilities (restore method, licences, second factors, account
  links) and never check the brand. See [destinations.md](destinations.md).
- **Status needs a home that is not the glance surface.** The menu bar item, tray icon and
  GNOME panel entry are optional on every OS: macOS 26 lets people hide any app's item,
  Windows starts new tray icons hidden, stock GNOME has no tray. The app window's Overview
  answers "am I protected?" whenever the app is opened. The glance surface is a shortcut.
- **Controls report the OS's real state.** Launch at login, notification permission and
  background access belong to the OS. The row shows the actual state with a fix-it link
  ("Allow in System Settings…"). There is no "Show in menu bar" toggle: the app cannot control it.
- **Status never relies on colour alone, and icons don't animate.** Every state has its own
  shape (check, upload arrow, "!", pause, cloud-off) so it survives template rendering, tinted
  widgets and colour blindness. A spinning icon repaints constantly and contradicts the
  idle-CPU pitch.
- **Failure modes are per OS.** Full Disk Access, Controlled folder access and inotify limits are
  different problems with different fixes. Each OS gets its own issue library.
- **Back up what people think of as their files.** iCloud Drive, iCloud Photos, OneDrive
  and iPhone backups are sources, handled by downloading within a disk budget, backing up
  and freeing the space again, not skipped.
- **Honesty.** Never promise what the protocol, the OS or our infrastructure can't deliver.
  Snapshots say how old they are; background work is described as "iOS decides when".
- **Native controls live in the component library.** A choice is a segmented control, a
  ComboBox or an AdwToggleGroup depending on the OS. Screens are written once and ask for
  `Choice`, not for a widget.

## Anatomy

The same on every desktop. Only the chrome changes.

| Part | macOS | Windows | Linux |
|---|---|---|---|
| Glance surface | Menu bar extra: an NSMenu with a status header | Tray flyout, right-click menu, tooltip | KDE/Ubuntu: dbusmenu indicator. GNOME: Background Apps status line plus notifications |
| App window | Overview / Restore / Activity | same | same |
| Settings | Toolbar window, 5 panes | Sidebar, 5 panes | Preferences, 5 panes |
| First run | Sign in, Full Disk Access, login item, first backup | Sign in, show the tray icon, first backup | Sign in, background consent, first backup |

**Glance surface.** Native and modest: status, the one action, Pause, a few links. No
progress bars or custom panels where the OS menu can't draw them.

**App window.** Opens on **Overview** when launched or reopened: status, the one action, issues,
the CPU sparkline, restores ready to download. **Restore** is a file browser with versions.
**Activity** is the log. These are tasks, so they are not in Settings.

**Settings.** Exactly five panes, for options people rarely change: General, Account,
Folders & drives, Exclusions, Performance.

**First-run setup.** Sign in, then the one step where that platform loses users (see the
platform docs), then start the first backup. Sign-in is part of setup, not only a Settings pane.

**iOS companion.** A viewer of other computers: status of every computer on the account,
files, restores. It does not back up the phone by default.

## Shared model

### Health and scenarios

Seven scenarios cover every state a person lands in. Each surface answers "am I protected,
and what should I do?" in all of them.

| Scenario | Health | Tone | Icon shape | Headline |
|---|---|---|---|---|
| Protected | `protected` | ok | check-circle | Backed up |
| Backing up | `running` | busy | upload | Backing up |
| First backup | `seeding` | busy | upload | First backup in progress |
| Needs attention | `attention` | warn | alert-triangle | N things need attention |
| Paused | `paused` | muted | pause-circle | Backup paused |
| Offline | `offline` | muted | cloud-off | Waiting for network |
| Signed out | `signed-out` | muted | user | Not backing up |

### Status object

`status(platform)` returns one object that every surface renders:
`{ health, tone, icon, headline, detail, progress }`. `progress` is 0 to 100 during a run and
`null` otherwise. Detail carries the specifics: files left and ETA, last backup time, why
paused ("On battery power", "Resumes in 3 hours"), changes waiting. One sentence of product
language per state means the menu, window and phone never disagree.

### Actions

The primary action is the single thing the state calls for. First match wins:

1. Not signed in: **Sign in…**
2. Paused: **Resume backup**
3. Offline: **Try again**
4. Issues present: **Review issues…** (opens Overview)
5. Uploading: none
6. Otherwise: **Back up now**

Pause durations: **For 1 hour, For 8 hours, Until tomorrow, Until I resume.**

Glance menu contents, top to bottom: primary action; Pause backups (submenu, hidden while
already paused or offline); separator; Open Glaze; Restore files… (with "(N ready)" when
restores are waiting); separator; Settings; Quit. Each platform draws these its own way but
never offers a different set.

### Issues

An issue has a severity (warning, error, info), a title, a detail sentence, an optional
action and an optional list of platforms it applies to. The issue library is per OS:

| Platform | Issues |
|---|---|
| macOS | Full Disk Access missing |
| Windows | Controlled folder access blocked a restore; locked files (rare with VSS snapshots) |
| Linux | Permission denied on root- or container-owned files; out of inotify watches |
| iOS | Background App Refresh off; Low Power Mode; limited Photos access; iCloud originals not downloaded |
| All desktops | A drive disconnected for 21 days (backups of drives gone 30 days are deleted) |

Actions: grant access, connect drive, view files, retry, renew, open settings.

### Sources

| Kind | Examples | Handling |
|---|---|---|
| Home | Home folder, "Your user folder" on Windows | Watched by the native watcher |
| Drive | `Photos SSD` | Warns before the 30-day disconnect deletion |
| Cloud | iCloud Drive, iCloud Photos, OneDrive | Placeholders downloaded within a disk budget, backed up, freed again |
| Device backup | iPhone/iPad backups the OS writes to the computer | macOS: needs Full Disk Access |

Cloud and device sources are offered only where they exist (iCloud needs macOS or iCloud
for Windows; OneDrive needs Windows).

### Restores

How a restore works depends on the destination ([destinations.md](destinations.md)):

- **Glaze server: in the app.** The client fetches its own chunks (`/glaze/v1/get_chunk`),
  verifies each one and the whole file's SHA-1, decrypts and writes the result. No web step,
  no zip. Verified end to end in CI (`npm run e2e`).
- **Backblaze: requested on the web → preparing → ready → downloading → done.** Creating a
  restore is a signed-in website action (captured: `POST /user_restore.htm`, web session and
  CSRF token only); the client lists restores via `restoreinfo` and downloads the zip.
  **Blocked for Glaze uploads:** Backblaze can't decrypt files sealed with Glaze's own key, so
  until the engine uploads in Backblaze's key and catalog scheme, the app offers no Backblaze
  restore.
- Restores never overwrite existing files.
- iOS lists and requests restores; restoring from a Glaze server on the phone needs recovery
  keys (architecture review item 2).

### Other protocol facts that show up in the UI

- On Backblaze, each host registration claims a licence: adding a computer, or an
  experimental phone backup, consumes one. On a Glaze server, backups are free. Licence copy
  appears only where the destination has licences.
- `sync_host_info` needs no 2FA after registration, so a registered computer keeps uploading
  without asking again.
- `inherit_backup_state` transfers backup state for dedup and continuity, not files. It is
  not a restore. The UI never presents it as one.
- Server-side dedup is reported as "already on server".

## Copy and labels

- **macOS:** Title Case for buttons and menu items ("Back Up Now"). Everyone else:
  sentence case. Strings are authored in sentence case and pass through `label(platform, text)`.
- **Terms per OS:** Settings… (macOS), Settings (Windows, iOS), Preferences (Linux);
  Quit Glaze (macOS), Exit Glaze (Windows), Quit (Linux); Finder, File Explorer, Files;
  Trash, Recycle Bin, Recently Deleted.
- **Paths:** `~/Documents` on macOS and Linux, `C:\Users\alex\Documents` on Windows.
- **Drives:** `/Volumes/Photos SSD`, `Photos SSD (E:)`, `/run/media/alex/Photos SSD`.
  Windows has no "Home": it is "Your user folder".

## Accessibility baseline

- Every interactive element has a visible `:focus-visible` ring in the platform's style:
  macOS keyboard focus ring, Windows 11 double ring, libadwaita focus outline (rules in
  `tokens/base.css`).
- Labels include the state: "Glaze, 2 issues", "Computers, 1 needs attention".
- Status is shape plus colour. Never colour alone.
- Reduced motion: progress is determinate bars and static glyphs. Nothing spins.
- Keyboard paths: Esc closes menus and flyouts, logical Tab order, Win+B reaches the tray.
- VoiceOver and Narrator read the headline and detail as one string.
- **Open:** iOS layout uses fixed sizes, so Dynamic Type would break it. Native work must use it.

## Brand

The mark is a **glazed doughnut seen from above**: a golden dough ring under a glossy blueberry-blue glaze with an irregular edge, two or three drips and a soft highlight. The ring reads as a continuous backup loop, and a ring silhouette stays legible at 16 px in a menu bar or tray, where muffin or cake shapes turn to mush. The mark is original: the blue glaze and cream flecks are deliberate, and it avoids pink icing, rainbow sprinkles and anything that echoes another brand.

| Variant | Where | Notes |
|---|---|---|
| Colour | App icon, window chrome, notifications, favicon, setup | Cream-to-peach rounded square, dough ring, blue glaze. The blue matches the apps' accent |
| Mono (template) | Menu bar, tray, symbolic and tinted icons | One colour (`currentColor`), a ring with a wavy glaze edge and two drips. Drips sit bottom-left so the status badge (bottom-right) never collides. Static, never animated |

Usage rules:

- Mono for status items, colour everywhere else. Never tint the colour mark or use it in the menu bar.
- Status is carried by the badge shape, not by recolouring the mark.
- Never combine the mark with a destination's logo (Backblaze or any other). Destinations appear as text and their own icon in the destination picker only.
- Keep clear space of a quarter of the icon width. Do not rotate, outline or add sprinkles.

Implemented in `apps/mocks/src/lib/ui/Logo.svelte` (`mono` prop) and used by `TrayIcon`.

## Decisions

| Date | Decision | Rationale |
|---|---|---|
| 2026-12-08 | App window with an Overview on all desktops; Restore and Activity move there; Settings keeps five panes | The glance surface is optional on every OS, so the window people launch must answer the status question. Settings is for rarely changed options |
| 2026-12-08 | No push service for now | iOS says it checks a few times a day and shows data freshness. Timely "computer went quiet" alerts are a separate backend project |
| 2026-12-08 | Linux packaging: native first (rpm/deb plus a systemd user service), Flatpak later | The cgroup enforces the CPU promise with `CPUWeight`/`Nice`/idle IO. Flatpak follows with `~/.var/app` and removable-drive caveats documented |
| 2026-12-08 | The apps are destination-agnostic; setup starts with "Where should your backups go?", Backblaze first and preselected in every choice | The official self-hosted server makes Backblaze one destination among others. Capabilities drive the UI, so a new destination needs no new screens |
| 2026-12-08 | Brand: a glazed doughnut seen from above, blue glaze, mono ring for status items | The ring suggests a backup loop and survives 16 px; the blue harmonises with the UI accent and keeps clear of familiar pink-and-sprinkles doughnut imagery |
| 2026-12-08 | Check App Store guideline 5.2.2 before any native iOS work | An independent client signing in with Backblaze credentials may face review questions. It does not block the mocks |

## Open questions

- Does registering a phone as a host consume a paid licence, and does the server accept it?
- Backblaze restore for Glaze uploads: the Restore app's vault chunk download, or the official
  key and catalog scheme. Without one, Backblaze is write-only for Glaze.
- `GET /glaze/v1/info` for server discovery and capabilities (needs a server change).
- How long does a realistic photo library take using overnight background tasks only?
- Dynamic Type support on iOS.
- The mocks cannot open `ms-settings:` or System Settings, and setup toggles for Full Disk Access and the background portal are local state. Real OS state detection is native work.

## How the mocks implement this

`apps/mocks` is a Svelte + Vite app. Dependencies point downward:
**model → tokens/ui → screens → shells → platforms → gallery**.

| Layer | Path | Role |
|---|---|---|
| Model | `src/lib/model/` | Types, fixtures, scenarios, simulated engine, `status.ts`, `actions.ts`, `platform.ts` |
| Tokens and UI | `src/lib/tokens/`, `src/lib/ui/` | Semantic CSS variables per platform; shared components such as `Choice`, `Callout`, `Group`, `Row`, `StatusMark`. `Callout` (with `ondismiss`) is the Notice component; `Confirm` is still open |
| Screens | `src/lib/screens/` | Written once: `StatusMenu`, `app/` pages, `settings/` panes, iOS screens |
| Shells | `src/lib/shells/<platform>/` | Platform chrome. `<X>Surfaces.svelte` (`MacSurfaces`, `WinSurfaces`, `LinuxSurfaces`) is each desktop platform's entry. Native shells: macOS `MacAppWindow`, `MacSettingsWindow`, `MacSetup`; Windows `WinWindow` (one NavigationView for pages and panes), `WinToast`, `WinSetup`; Linux `QuickSettings`, `Notification`, `AdwAppWindow`, `AdwPreferencesDialog`, `AdwSetup` |
| Platforms | `src/lib/platforms/Mock.svelte` | platform × surface → shell + screens |
| Gallery | `src/gallery/` | Matrix and focus viewer, URL state, design notes |

Screens never branch on the OS for layout. They ask `model/platform.ts` for names and paths
and leave looks to tokens and components.

Run it with `npm run mocks` (http://localhost:5173). The URL holds platform, surface,
scenario, theme and page, for example
`#/macos/app?scenario=attention&page=overview`, `#/windows/settings?pane=folders` or `#/linux/setup`.
All mocks share one simulated engine, so "Back up now" on the Mac also moves the Windows
tray and the iPhone widget.
