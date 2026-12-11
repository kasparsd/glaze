# Client apps: shared design

Glaze is an open backup client that speaks the Backblaze Personal Backup protocol. It backs up
to a **destination**: your own Glaze server (fully supported) or Backblaze (experimental, running
alongside the Backblaze app), and no screen assumes either (see [destinations.md](destinations.md)).
It is not affiliated with or endorsed by Backblaze. This page is the design every client app shares.
Per-platform specifics are in [macos.md](macos.md), [windows.md](windows.md),
[linux.md](linux.md) and [ios.md](ios.md). The reasoning behind the shell model is recorded
in [the 2026-12-08 UX review](../notes/2026-12-08-mocks-ux-review.md) and, for iOS, in
[iOS backup options](../notes/2026-12-08-ios-backup-options.md). The interactive mocks
live in [`apps/mocks`](../../apps/mocks/README.md).

## Source of truth: the implementation

**The mocks and these docs follow the implementation, not the other way round.** The macOS menu
bar app exists in [`apps/glaze-macos`](../../apps/glaze-macos/README.md). Its contract with the CLI
and daemon is [`docs/approach/macos-app.md`](../approach/macos-app.md) (the `status --all --json`
and `signin --json` protocols and the Backblaze safety rule). Where this page, a platform page or a
mock contradicts that code, the code wins and the doc is changed. The macOS app's wording is in
`Sources/GlazeCore/Strings.swift`, its states in `OverallState.swift`, and its rendered screens in
`apps/glaze-macos/snapshots/*.png`.

Every surface is in one of three states:

| Status | Meaning | Where |
|---|---|---|
| **Implemented** | Built and reproduced exactly by the mock | macOS menu bar menu, macOS setup window |
| **Future** | Designed, not built. Kept as design, never shown as shipped | macOS Settings window; an Overview/app window; Pause durations; exclusions, performance and activity panes; a restore browser; first-backup progress and ETA; Full Disk Access, Open at Login and naming steps in setup |
| **Not implemented yet** | No native app. The engine and CLI run on Windows and Linux; native UI pending. The mock is guidance aligned with the macOS wording and state model | Windows, Linux, iOS |

What the macOS app does today: a menu bar menu with eight states, one row per backup, one primary
button, Pause/Resume, Restore a File…, Open Logs…, Quit; and a setup window (destination, email,
password, code, folders, recovery key, finishing, done). Everything else in this document that
isn't on that list is Future.

## Who it's for and what they need

People who run their own Glaze server, or pay for Backblaze Personal Backup, and want a client that stays out of the way
and that they can trust. Their jobs, in order of importance:

1. **Know I'm protected**, at a glance, at any moment, on any device.
2. **Fix problems when told.** Interrupt only when the person must act, and say exactly what to do.
3. **Get files back**: the right version, deleted files, nothing overwritten.
4. **Set it and forget it.** Back up everything by default; make exclusions visible and
   reversible; cost nothing while idle (near-zero CPU is a headline feature, so it is shown, not claimed).

## Principles

- **Destination-agnostic, with one safety rule.** A Glaze server is the supported destination;
  Backblaze is another, experimental one. Screens read the destination's capabilities (restore
  method, licences, second factors, account links) and never check the brand, with one exception
  that the implementation makes: a `backblaze` destination never reads "backed up" (see
  [Backblaze safety rule](#backblaze-safety-rule)). See [destinations.md](destinations.md).
- **Status needs a home that is not the glance surface.** The menu bar item, tray icon and
  GNOME panel entry are optional on every OS: macOS 26 lets people hide any app's item,
  Windows starts new tray icons hidden, stock GNOME has no tray. The app window's Overview
  answers "am I protected?" whenever the app is opened. The glance surface is a shortcut.
- **Controls report the OS's real state.** Launch at login, notification permission and
  background access belong to the OS. The row shows the actual state with a fix-it link
  ("Allow in System Settings…"). There is no "Show in menu bar" toggle: the app cannot control it.
  (Future: the macOS app has no settings rows yet. It offers "Open Privacy Settings…" in its menu
  when it needs Full Disk Access.)
- **Status never relies on colour alone, and icons don't animate.** Every state has its own
  shape (check, upload arrow, "!", pause, shield, info, question mark, cloud-off) so it survives template rendering, tinted
  widgets and colour blindness. A spinning icon repaints constantly and contradicts the
  idle-CPU pitch.
- **Failure modes are per OS.** Full Disk Access, Controlled folder access and inotify limits are
  different problems with different fixes. Each OS gets its own issue library.
- **Back up what people think of as their files (Future).** iCloud Drive, iCloud Photos, OneDrive
  and iPhone backups are sources, handled by downloading within a disk budget, backing up
  and freeing the space again, not skipped.
- **Honesty.** Never promise what the protocol, the OS or our infrastructure can't deliver.
  Snapshots say how old they are; background work is described as "iOS decides when".
- **Native controls live in the component library.** A choice is a segmented control, a
  ComboBox or an AdwToggleGroup depending on the OS. Screens are written once and ask for
  `Choice`, not for a widget.

## Anatomy

The same on every desktop. Only the chrome changes. Status: macOS glance and setup are
implemented; everything else in the table is Future or not implemented yet.

| Part | macOS | Windows | Linux |
|---|---|---|---|
| Glance surface | **Implemented.** Menu bar extra: a SwiftUI `MenuBarExtra` panel with a status header | Tray flyout (not implemented yet) | KDE/Ubuntu: dbusmenu indicator. GNOME: Background Apps status line plus notifications (not implemented yet) |
| Setup | **Implemented.** A "Set Up Glaze" window: destination, email, password, code, folders, recovery key, finishing, done | Embedded in Settings › Account (not implemented yet) | Embedded in Preferences › Account (not implemented yet) |
| App window | Future: Overview / Restore / Activity | Future | Future |
| Settings | Future: toolbar window | Future: sidebar | Future: Preferences |

**Glance surface.** Native and modest: a status header, one row per backup, the one action, Pause,
Restore a File…, Open Logs…, Quit. No progress bars or custom panels.

**App window (Future).** An Overview window opened on launch would answer "am I protected?" for people
who hide the menu bar item. The macOS app has none yet: the menu is the only status surface.

**Settings (Future).** Options people rarely change: General, Account, Folders & drives, Exclusions,
Performance. The macOS app has no settings window; folders are chosen in setup.

**First-run setup.** Sign-in is part of setup, not a Settings pane. The implemented macOS flow is
destination, email, password, code, folders, recovery key (Glaze server only), finishing, done. The
platform-specific steps this document once listed (Full Disk Access, login item, tray visibility,
background consent) are Future: the macOS app shows "Open Privacy Settings…" in the menu when files can't be read.

**iOS companion (not implemented yet).** A viewer of other computers: status of every computer on the
account, files, restores. It does not back up the phone by default.

## Shared model

### States and status

The state model is the macOS app's `OverallState` (`Sources/GlazeCore/OverallState.swift`), derived
from `bzclient status --all --json` ([macos-app.md](../approach/macos-app.md)). Eight states cover
every case. Each surface answers "am I protected, and what should I do?" in all of them, in the
app's own words:

| State | Icon shape | Tone | Headline | Subtitle |
|---|---|---|---|---|
| Backed up | check-circle | ok | Your files are backed up | Backed up 5 minutes ago |
| Backing up | upload | busy | Backing up… | Backing up — 45 files left |
| Paused | pause-circle | muted | Backups are paused | Resume to keep your files protected |
| Needs attention | alert-triangle | warn | Needs attention | the first health condition's text, "(and N more)" |
| Full Disk Access | shield | warn | Glaze needs Full Disk Access | Some of your files can't be read yet |
| Daemon stopped | cloud-off | muted | Glaze backups are stopped | Backups are not running. |
| Not set up | help-circle | muted | Glaze isn't set up yet | Sign in to start your first backup |
| Backblaze alongside | info | busy | Uploaded to Backblaze | Uploaded 25 minutes ago · Backblaze app still protects this Mac |

Precedence, first match wins (`OverallState.derive`): a failed status read, then no registered
backup (Not set up), daemon stopped, paused, unreadable files (Full Disk Access), any health
condition other than `pending` (Needs attention), a daemon error, scanning or uploading (Backing
up), a Backblaze-only destination (Backblaze alongside), otherwise Backed up. `pending` is progress,
not a problem.

Two states from earlier designs have no counterpart in the app and are **Future**: *First backup*
(day-one progress with bytes and ETA) and *Offline* (changes queue locally). Today a first backup
reads "Backing up", and a failed status read reads "Needs attention".

Full Disk Access is macOS-only. On Windows and Linux the same unreadable files read as Needs
attention, with the OS's own wording.

### Status object

`status(platform)` returns one object that every surface renders:
`{ health, tone, icon, headline, detail, progress }`. `health` is one of the states above (kebab-case:
`backed-up`, `backing-up`, `paused`, `needs-attention`, `needs-full-disk-access`, `daemon-stopped`,
`not-set-up`, `uploaded-to-backblaze`). `progress` is 0 to 100 during a run and `null` otherwise, and
only the iOS mock uses it: the macOS menu shows no progress bar. One sentence of product language per
state means the menu, window and phone never disagree.

### Backblaze safety rule

Restore of Glaze uploads from Backblaze was verified on 2026-12-11
([macos-app.md](../approach/macos-app.md#backblaze-as-the-destination-restore-is-verified)), so Glaze may
ask the person to quit the Backblaze app when it takes over.

The app's wording predates that: on a `backblaze` destination it shows "Uploaded to Backblaze" with
"Backblaze app still protects this Mac", and a note on the backup row: "Running alongside Backblaze
(verification pending)". It doesn't say "backed up".

### Actions

The primary action is the single thing the state calls for. First match wins
(`MenuView.primaryButton`):

1. Not set up: **Set Up Glaze…** (opens the setup window)
2. Daemon stopped: **Start Glaze Backups** (`bzclient service install`; reads "Starting…" while it runs)
3. Full Disk Access: **Open Privacy Settings…**
4. Paused: **Resume Backups**
5. Otherwise: **Back Up Now** (`bzclient backup --all`; reads "Working…" while it runs)

Menu contents, top to bottom, which every platform offers and none extends: status header; one row
per backup (name, "Backed up N ago" or "Uploaded N ago", "N files waiting", each problem, and the
Backblaze note); a hint ("Add Glaze (and bzclient) in Full Disk Access, then click Back Up Now.", Full
Disk Access only); the primary action; **Back Up Now** (Full Disk Access only); **Pause Backups**
(hidden while paused; disabled while not set up or stopped); **Restore a File…**; **Open Logs…**;
separator; **Quit Glaze** (⌘Q). Each platform words the labels its own way (sentence case outside
macOS) but never offers a different set.

**Future:** Pause durations (For 1 Hour, For 8 Hours, Until Tomorrow, Until I Resume), Open Glaze,
Settings…, "Review issues…", restores "(N ready)". The app pauses until you resume.

### Issues (Future, except Full Disk Access)

In the macOS app today an issue is a health condition from `status --check` (`unregistered`,
`recovery`, `catalog`, `unverified`, `stale`, `pending`, `rejected`, `unreadable`, `drives`), shown
as a line on the backup row, with unreadable files promoted to the Full Disk Access state. The
richer issue model below, with severities, per-OS libraries and actions, is the Future design.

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

### Sources (Future)

Today the macOS app backs up the folders chosen in setup (default: the home folder), recorded as canonical paths. The table below is the Future design.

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

- **Glaze server: in the app (implemented as Restore a File…).** The client fetches its own chunks (`/glaze/v1/get_chunk`, transitional until the Restore app's vault download is captured),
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
  sentence case ("Back up now"). The mocks keep both sets in `menuLabels(platform)`
  (`apps/mocks/src/lib/model/platform.ts`); the sentences themselves come from `Strings.swift`.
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

The mark is a **glazed muffin**: a big cream glaze with a caramel shine arc, dripping over a wide, low chocolate baking cup (wide so it does not read as ice cream), on caramel orange. The glaze reads as a protective coat. The glaze takes most of the mark, so it is what you notice at 16 px. The mark is original: it avoids pink icing, rainbow sprinkles and anything that echoes another brand.

| Variant | Where | Notes |
|---|---|---|
| Colour | App icon, window chrome, notifications, favicon, setup | Caramel-orange rounded square, big cream glaze, wide chocolate cup. The macOS app icon is the layered Icon Composer file `apps/glaze-macos/Resources/AppIcon.icon`, so the system adds Liquid Glass and the dark, clear and tinted looks |
| Mono (template) | Menu bar, tray, symbolic and tinted icons | One colour (`currentColor`): solid glaze with the shine arc cut out, over a wide solid cup. The arc is bold so it reads at 16 px. Animated only while uploading, on Windows and Linux (design, in the mocks): inside a still dome the drips and shine arc slide sideways, the arc bending to match the curve, so the muffin seems to turn. With Reduce Motion it stays still and shows a ring |

Usage rules:

- Mono for status items, colour everywhere else. Never tint the colour mark or use it in the menu bar.
- Status is carried by the badge shape, not by recolouring the mark.
- Never combine the mark with a destination's logo (Backblaze or any other). Destinations appear as text and their own icon in the destination picker only.
- Keep clear space of a quarter of the icon width. Do not rotate, outline or add sprinkles.

**Future: custom icon colours as a paid perk.** Caramel stays the default; paying customers could pick other palettes (Blueberry, Blackberry, Mint and so on). Only the colours change, never the shape. macOS has no supported way for an app to change its icon in Finder (alternate icons are an iOS and tvOS feature), so on the Mac a chosen colour would likely apply to the mark inside Glaze only. Check this before promising it. The mocks show the picker in Settings › General, and every colour at every size under **Icons**.

Where each form goes in the mocks:

| Surface | Form |
|---|---|
| Home screen, widget, first setup screen on iOS | App icon, Liquid Glass (`AppIcon`) |
| First setup screen, taskbar and title bar on Windows and Linux | Flat colour logo (`AppIcon`, `Logo`) |
| Tray and top bar on Windows and Linux | Mono glyph (`TrayIcon`) |
| First setup screen on macOS | The app icon, from the system (`SetupView.swift`) |
| macOS menu bar and later setup steps | SF Symbols |

Implemented in `apps/mocks/src/lib/ui/Logo.svelte` (`mono` prop), with `AppIcon.svelte` for the per-platform app icon. The macOS app's menu bar icon today is the state's own SF Symbol (check, upload arrow, pause, …) with no mark; the mono muffin with a badge is a Future refinement.

### Alternatives considered

**Cookie drive** (2026-12-11, not used; the muffin stays). A rounded-square drive under a cream glaze that reads as a cookie: two chocolate chips and a third that glows as the drive light.

| Variant | Notes |
|---|---|
| Colour | Same palettes as the muffin |
| Outline glyph | Solid glaze with two drips and the shine cut out, an outlined body and the single light. Drawn on an 18 px grid; with three drips or two chips it started to look like a face |

For it: says "your computer's drive, protected" more directly than the muffin. In one colour the outline style kept the drips readable, where a solid glyph with a gap along the drip turned into a squiggle.

Also explored: a glazed document, floppy disk, jar, shield and stacked coats of glaze. All are on the [design canvas](https://claude.ai/artifact/HJRbeFYpnFnSwtaUgCGZ2y) (private). Both cookie drive variants are in the mocks under **Icons** (`apps/mocks/src/gallery/CookieDrive.svelte`).

## Decisions

| Date | Decision | Rationale |
|---|---|---|
| 2026-12-08 | App window with an Overview on all desktops; Restore and Activity move there; Settings keeps five panes | The glance surface is optional on every OS, so the window people launch must answer the status question. Settings is for rarely changed options. **Future:** the macOS app has neither yet |
| 2026-12-08 | No push service for now | iOS says it checks a few times a day and shows data freshness. Timely "computer went quiet" alerts are a separate backend project |
| 2026-12-08 | Linux packaging: native first (rpm/deb plus a systemd user service), Flatpak later | The cgroup enforces the CPU promise with `CPUWeight`/`Nice`/idle IO. Flatpak follows with `~/.var/app` and removable-drive caveats documented |
| 2026-12-08 | The apps are destination-agnostic; setup starts with "Where should Glaze keep your backups?" | The official self-hosted server makes Backblaze one destination among others. Capabilities drive the UI, so a new destination needs no new screens. **Superseded in part by the implementation:** "My Glaze server" is first and preselected, and Backblaze is "experimental — runs alongside the Backblaze app" |
| 2026-12 | The implementation is the source of truth; mocks and docs follow it | `apps/glaze-macos` ships. Guidance written before it is kept as Future, and what contradicts it is changed |
| 2026-12-08 | Brand: a glazed doughnut seen from above, blue glaze, mono ring for status items | The ring suggests a backup loop and survives 16 px; the blue harmonises with the UI accent and keeps clear of familiar pink-and-sprinkles doughnut imagery |
| 2026-12-11 | Brand: a glazed muffin replaces the doughnut; the mono glyph keeps the shine arc | A muffin with dripping glaze reads better and says what the name means |
| 2026-12-08 | Check App Store guideline 5.2.2 before any native iOS work | An independent client signing in with Backblaze credentials may face review questions. It does not block the mocks |

## Open questions

- Does registering a phone as a host consume a paid licence, and does the server accept it?
- Backblaze restore for Glaze uploads: the Restore app's vault chunk download, or the official
  key and catalog scheme. Without one, Backblaze is write-only for Glaze.
- `GET /glaze/v1/info` for server discovery: not built, withdrawn until an official call can serve it (AGENTS.md: no invented endpoints).
- How long does a realistic photo library take using overnight background tasks only?
- Dynamic Type support on iOS.
- The mocks cannot open `ms-settings:` or System Settings: "Open Privacy Settings…" only shows a note. The macOS app detects unreadable files from the engine's health conditions, not from TCC directly.

## How the mocks implement this

`apps/mocks` is a Svelte + Vite app. Dependencies point downward:
**model → tokens/ui → screens → shells → platforms → gallery**. It follows the implementation (see
[Source of truth](#source-of-truth-the-implementation)).

| Layer | Path | Role |
|---|---|---|
| Model | `src/lib/model/` | `contract.ts` (the `status --json` shapes, `deriveOverall`, the app's wording, fixtures in the contract's shape), `store.svelte.ts` (scenarios, simulated engine), `setup.svelte.ts` (setup flow), `status.ts`, `platform.ts` |
| Tokens and UI | `src/lib/tokens/`, `src/lib/ui/` | Semantic CSS variables per platform; shared components such as `Callout`, `Group`, `Row`, `Toggle`, `StatusMark` |
| Screens | `src/lib/screens/` | Written once: `StatusMenu` (all desktops), `SetupFlow` (macOS setup window, embedded elsewhere), `settings/` panes (Future), iOS screens |
| Shells | `src/lib/shells/<platform>/` | Platform chrome: desktops with their menu bar / taskbar / top bar, settings windows, the macOS `MacSetupWindow`, the iOS phone |
| Platforms | `src/lib/platforms/Mock.svelte` | platform × surface → shell + screens |
| Gallery | `src/gallery/` | Matrix and focus viewer, URL state, the Implemented / Future / Not implemented yet tags and design notes (`notes.ts`) |

Screens never branch on the OS for layout. They ask `model/platform.ts` for names and paths
and leave looks to tokens and components.

Run it with `npm run mocks` (http://localhost:5173). The URL holds platform, surface, scenario,
setup step and theme, for example `#/macos/menubar?scenario=full-disk-access` or
`#/macos/setup?scenario=not-set-up&step=recovery-key`. All mocks share one simulated engine and one status report, so
"Back Up Now" on the Mac also moves the Windows tray and the iPhone widget.
