Folded into [docs/apps/](../apps/client-apps.md); this note is the dated record.

# UX review of the platform mocks (macOS, Windows, Linux, iOS)

Reviewed against each platform's current guidelines (macOS 26 HIG, Windows 11 / Fluent and
Microsoft Learn, GNOME HIG / libadwaita 1.6+ and the KDE HIG, iOS 26 HIG) and against real apps
in the same category (Backblaze, Arq, OneDrive, Dropbox, Pika Backup, Déjà Dup, Find My).
Four platform reviews were run in parallel. This note combines them and judges them from the
product's first principles. Line references are under `apps/mocks/src/`.

## Verdict

The product thinking holds up. All four reviews independently credit it: one status sentence
shared by every surface, one primary action per state, the 30-day disconnected-drive warning,
"Is this file backed up?", restores that never overwrite, and capturing iCloud and the iPhone's
encrypted backup from the computer. The visual layer is also convincingly native on all four.

What breaks is the **shell model**. We assumed every desktop has a reliable, rich glance
surface. Three of four platforms say otherwise, and that undermines the first user need:
*"am I protected?", answered at any moment*.

## The cross-platform problems, from first principles

### 1. The glance surface is optional on every OS, so status needs a home of its own

| Platform | Reality | Source |
|---|---|---|
| macOS | The HIG asks for a **menu, not a popover**, from a menu bar extra. macOS 26 also lets people hide any app's item. | [HIG: The menu bar](https://developer.apple.com/design/human-interface-guidelines/the-menu-bar) |
| Windows | New tray icons start **hidden in the overflow**, and an app can't pin itself. | [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/5600219/other-system-tray-icons-constantly-having-to-activ) |
| Linux | Stock GNOME has **no tray**. StatusNotifierItem menus are plain dbusmenu items (no progress bars or buttons). KDE's HIG treats tray icons as a last resort. | [GNOME Discourse](https://discourse.gnome.org/t/system-tray-icons-in-gtk4/22615), [KDE HIG](https://develop.kde.org/hig/status_changes/) |

Today the only place that answers "am I protected?" is the tray panel. Launching Glaze from
the Dock, Start or the app grid opens Settings › General, which doesn't answer it.

**Recommendation:** keep the "menu bar app + Settings" shape, but:
- Make the glance surface **native and modest**:
  - macOS: an NSMenu with a custom status header, plus a Pause submenu.
  - Windows: a flyout plus a right-click menu and a tooltip.
  - KDE and Ubuntu: a dbusmenu indicator.
  - Stock GNOME: Background portal `SetStatus` text plus notifications.
- Give status a **home in a window**: an **Overview** shown when the app is launched or
  reopened, with status, the one action, issues, the CPU sparkline and restores ready to
  download. This is the screen Glaze opens on whenever the glance surface is hidden or
  doesn't exist.
- Move **Restore and Activity out of Settings**. Settings holds options people rarely change
  (macOS HIG); a file browser and a log are tasks. Settings then drops to five panes: General,
  Account, Folders & Drives, Exclusions, Performance. On macOS that is a toolbar window; on
  Windows and GNOME it can stay a sidebar inside the main window.

### 2. Each platform's first run fails in a different place

Every platform has one setup step where users get stuck, and the mocks design none of them:

| Platform | The step that loses users |
|---|---|
| macOS | Full Disk Access: an explainer, "Open System Settings…", drag the app into the list, detect when it's granted. Plus login-item approval (SMAppService `requiresApproval`). |
| Windows | Getting the tray icon visible (point to `ms-settings:taskbar`). A one-time admin approval if Glaze installs a service. |
| Linux | Background portal consent (autostart plus status). Filesystem access if shipped as a Flatpak. |
| iOS | Notification permission at the right moment. Photos access, including limited access, only if phone backup is turned on. |

**Recommendation:** a short, platform-specific setup flow: Sign in → that platform's step →
start the first backup. Sign-in should not live only inside a Settings pane.

### 3. Controls must report the OS's real state, not ours

Two kinds of control are misleading:
- **Dead toggles:** "Show in menu bar / system tray / top bar" (`screens/settings/GeneralPane.svelte:17-18`)
  is hard-wired on, and on Windows and GNOME the app can't control this at all.
- **Settings the OS owns:** "Open at login" belongs to SMAppService, Windows Startup apps and
  the Background portal. The user can turn it off there, so the row must show that state ("Allow
  in System Settings…" / "Not allowed — change in Settings › Apps").

**Recommendation:** remove the tray toggle and model each OS-owned setting as a status with a
fix-it link.

### 4. Status must not rely on colour, and the icon must not animate

Status is shown by colour alone in three places: the orange badge
(`shells/TrayIcon.svelte:25`), the widget dots (`screens/ios/IosWidgetHome.svelte:27`) and the
tab dot. All three disappear in macOS template rendering, iOS tinted widgets and for colour-blind
users. The spinning badge (`TrayIcon.svelte:28`) also repaints constantly, which contradicts
the near-zero-CPU pitch.

**Recommendation:** distinct shapes per state (base, "!", pause, cloud-off), a static
"uploading" glyph, and accessibility labels that include the state ("Glaze, 2 issues").

### 5. The failure modes are written for the Mac

The issue library has macOS Full Disk Access and a Windows-style locked-file message, and
shows that message on Linux too. Each platform's real failures belong in the model:

| Platform | Real failures |
|---|---|
| Windows | Locked files (Outlook .pst, databases): VSS snapshots should make these rare. Controlled Folder Access blocking restores. Elevated apps can't send toasts. |
| Linux | Permission denied on root- or container-owned files. Out of inotify watches in continuous mode. Flatpak sandbox gaps, notably `~/.var/app`. |
| iOS | Background App Refresh off. Low Power Mode. Limited Photos access. iCloud originals not downloaded. |

### 6. Back up what people think of as "their files" (the OneDrive gap)

The same principle that added iCloud applies to OneDrive. On most Windows 11 PCs, Known Folder
Move redirects Documents, Desktop and Pictures into OneDrive, with Files On-Demand placeholders.
That is the most common Windows setup, and the mock doesn't cover it. Add a OneDrive source
with the same "download within a budget, back up, free it again" handling as iCloud Drive.

### 7. Honesty and trust (iOS)

- **Freshness:** the widget and Computers list look live but are snapshots. Add "Updated 2 min
  ago" and pull-to-refresh. A stale "Backed up" is the fastest way to lose trust.
- **"Notices when a computer goes quiet"** can't be promised without a push service, because
  background refresh is occasional. Either commit to a small push service or reword it to
  "checked a few times a day".
- **Restore:** the iOS mock still saves single files directly. The protocol only lets the app
  *download* restores created on the web (spec §6). Make iOS restore match desktop. The
  best-fitting design is a **File Provider** extension that puts a "Glaze" location in the
  Files app.
- **"Back up this iPhone"** is costly: it takes a licence, asks for Photos access and uploads.
  Turning it on should open a confirmation sheet first: what's covered, what isn't, the licence,
  "iOS decides when it runs", plus a "Back up now" that uses BGContinuedProcessingTask.

### 8. Native controls belong in the component library, not in each screen

Several controls look right but mean something else on the platform:
- Segmented choices render as Windows nav tabs and GNOME linked buttons, where Fluent uses a
  ComboBox and libadwaita uses AdwToggleGroup / AdwComboRow.
- Callouts should be a Fluent InfoBar or an AdwBanner / AdwToast.
- macOS buttons and menu items need Title Case.
- iOS sign-in fields need content types for AutoFill and one-time codes.

**Recommendation (architecture):** add semantic components (`Choice`, `Notice`, `Confirm`) to
`lib/ui/` that pick the native control per platform. Screens stay written once; this is the
same rule as tokens, applied to control choice.

### 9. Accessibility basics

- There is no `:focus-visible` styling anywhere in `ui/`.
- The iOS layout uses fixed pixel sizes, so Dynamic Type would break it.
- Keyboard paths into the tray and menu are undefined (Esc, Tab order, Win+B).

These are cheap now and expensive later.

## Must-fix by platform

| Platform | Must-fix |
|---|---|
| macOS | Menu instead of popover (custom header allowed); first-run setup with Full Disk Access; Restore and Activity out of Settings; Settings chrome (dimmed minimize/zoom, no back/forward, last pane remembered). |
| Windows | OneDrive source; tray-visibility onboarding; right-click menu, tooltip and toasts with actions; drive labels as `Photos SSD (E:)`. |
| Linux | Main window with an Overview; a dbusmenu indicator instead of a popover; the GNOME no-tray path (portal consent, `SetStatus` line, actionable notifications); sandbox and permission story. |
| iOS | No promise of timely alerts without push; freshness timestamps; confirmation sheet for phone backup; restore that matches the protocol; sign-in with AutoFill. |

## Decisions (made 2026-12-08)

1. **App window with an Overview: yes**, on all desktops. Restore and Activity live there.
   Settings keeps the five panes of options people rarely change.
2. **Push service: not now.** iOS says honestly that it checks a few times a day and shows how
   fresh its data is. Timely "computer went quiet" alerts are a separate backend project.
3. **Linux packaging: native first.** rpm/deb plus a systemd user service, with
   `CPUWeight`/`Nice`/idle IO enforcing the CPU promise. Flatpak follows, with the
   `~/.var/app` and removable-drive caveats documented.
4. **App Store:** check guideline 5.2.2 before any native iOS work. It doesn't block the mocks.

## Questions that were put to the product owner

1. **App window with an Overview.** Add it on all desktops, and move Restore and Activity
   there? Recommended. It keeps the menu bar + Settings shape, but the window people launch
   answers the status question.
2. **Push service.** Run a small service so the phone gets timely "computer went quiet"
   alerts? Without it, the iOS safety-net story weakens to "checked a few times a day".
3. **Linux packaging.** Flatpak (portals, sandbox permissions, `~/.var/app` caveat) or native
   rpm/deb with a systemd user service (simpler, and the cgroup *enforces* the CPU promise)?
4. **App Store.** An independent client signing in with Backblaze credentials may face App
   Review guideline 5.2.2 questions. Worth checking before investing in iOS.

## Platform-native ideas worth keeping

Grouped by how many reviewers raised them:

- **Restore from the file manager** (all four): Finder Sync, File Explorer context menu or
  Previous Versions, Nautilus and Dolphin extensions, iOS File Provider.
  "Restore Previous Version…" and "Is this backed up?" right where the file is.
- **Snapshots for consistency:** VSS on Windows, btrfs/LVM/ZFS on Linux, APFS on macOS. This
  removes the "couldn't read" issue class.
- **Shortcuts and controls:** App Intents and Control Center controls (macOS and iOS),
  "Back up now / Pause / Is my Mac backed up?".
- **Respect power modes:** Low Power Mode and thermal state, Windows Energy saver, GNOME Power
  Saver. Pause or switch to Gentle automatically.
- **Secrets in the OS store:** Keychain, Credential Manager, Secret Service.

## Suggested order of work

1. Shell model. Overview window, Restore and Activity as tasks, native glance surfaces,
   GNOME no-tray path.
2. First-run flows per platform. Real OS-owned states for login items and permissions.
3. Per-OS issue library, and the OneDrive source.
4. Semantic `Choice` / `Notice` / `Confirm` components; status by shape; focus styles.
5. iOS trust fixes: freshness, honest alert copy, protocol-true restore, phone-backup sheet.
