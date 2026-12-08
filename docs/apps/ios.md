# iOS companion app

Shared concepts are in [client-apps.md](client-apps.md). Why it looks like this:
[UX review, 2026-12-08](../notes/2026-12-08-mocks-ux-review.md) and
[iOS backup options](../notes/2026-12-08-ios-backup-options.md). Mock entry:
`apps/mocks/src/lib/screens/ios/IosApp.svelte` inside `shells/ios/Phone.svelte`.

**Status: Not implemented yet: native UI pending. There is no iOS app, and the engine has not been ported to iOS.** The mock is
guidance, aligned with the macOS app ([`apps/glaze-macos`](../../apps/glaze-macos/README.md),
[macos-app.md](../approach/macos-app.md)): each computer shows the macOS state names and headlines ("Your files
are backed up", "Needs attention", …), a computer that only uploads to Backblaze reads "Uploaded to Backblaze"
and never "backed up", and sign-in is the macOS setup flow up to the verification code (destination, email,
password, code). The macOS app is the source of truth.

## What the app is

A viewer. It watches every computer on the account and gets files back from anywhere. The
phone itself is covered by the computer: a Mac or Windows PC with Glaze backs up iCloud
Photos, iCloud Drive and the encrypted iPhone backups. The phone cannot back up the whole
device. iOS gives a third-party app only Photos, folders the person picks, and Contacts and
Calendar with permission.

## Platform conventions that matter

- **No push service** (decision 2026-12-08). Background refresh is occasional, so the app
  checks a few times a day. It cannot promise timely alerts.
- Snapshots look live, so each says how old it is: "Updated 2 min ago", pull to refresh.
- Tab bar with its own navigation stack and scroll state per tab, like a UITabBarController.
- Sign-in fields use content types for AutoFill and one-time codes.
- Destructive actions (Sign Out) are red and confirmed.
- Title Case for buttons and alerts, as on macOS; status is shape plus colour.
- Widgets render tinted, so state must not rely on colour.

## Surfaces

### Glance: home screen widget

Per-computer health as a shape glyph (check, upload, "!", pause, shield, info, question mark, cloud-off)
plus the macOS state headline, with a freshness line. Tapping opens the app.

### App

Three tabs: **Computers**, **Restores**, **Settings**.

- **Computers:** list with health and "Updated" time, then a computer, its files, a file and its
  versions. Pull to refresh. The tab badge shows a count with the shape, and its accessibility
  label says so ("Computers, 1 needs attention"). A Mac's detail screen shows when the iPhone
  last backed up to it.
- **Restores (Future; the mock's second tab is a Files browser):** the shared lifecycle (requested on the web → preparing → ready → downloading
  → done). The app lists prepared restores and downloads them. To start one it sends the person
  to backblaze.com.
- **Settings:** account, notifications, the experimental phone backup, Sign Out.

### Setup

Setup starts with the shared destination steps (where backups go, connect, sign in, name this computer; see [destinations.md](destinations.md#setup-step-by-step)). The steps below follow sign-in.

Sign in with the shared setup steps up to the code (destination, email, password, code; the mock's
`SetupFlow` in viewer mode, which skips folders and the recovery key because those belong to the computer being
backed up), with AutoFill and one-time codes, then notification permission at a useful moment. Photos
access is requested only if phone backup is turned on, including the limited-access case.

### Experimental: Back up this iPhone

Off by default, behind a flag. Turning it on opens a confirmation sheet: what is covered
(Photos, folders picked in Files), what is not (apps, messages, settings, Health), that it
takes a licence, that iOS decides when it runs, and a **Back Up Now** that uses
BGContinuedProcessingTask. Whether Backblaze accepts a phone as a host is untested.

## Platform-specific issues

| Issue | Surfaced as |
|---|---|
| Background App Refresh off | Row in Settings: freshness will be poorer; link to iOS Settings |
| Low Power Mode | Notice that background work is paused |
| Limited Photos access | Notice in phone backup, link to change selection |
| iCloud originals not downloaded | Handled by download-on-request in PhotoKit, shown as progress |
| Stale data | "Updated N min ago" and refresh |

## OS integration points

- **File Provider extension:** a "Glaze" location in Files, the best fit for restores
  because the protocol only allows downloading restores created on the web.
- **Save to Files** for downloaded restores.
- **AutoFill** and password managers on sign-in.
- **BGTask limits:** BGProcessingTask is opportunistic (typically overnight, charging), background
  URLSession uploads need request bodies already on disk, BGContinuedProcessingTask serves a run
  the person started.
- **PhotoKit** for photos including iCloud originals; **document picker with security-scoped
  bookmarks** for folders.
- **App Intents and Control Center controls:** "Is my Mac backed up?".
- **App Store guideline 5.2.2:** an independent client signing in with Backblaze credentials may
  face review questions. Check before any native work.
- **Experimental phone backup counts as a licence.**

## Must-fixes from the review

These were drawn against an earlier mock revision. Nothing here is implemented; read every row as design status,
not code status.

| Item | Status |
|---|---|
| Freshness timestamps and pull to refresh | Addressed in mocks |
| No promise of timely alerts | Addressed in mocks |
| Status by shape and tab badge | Addressed in mocks |
| Restore matches the protocol (list and download) | Addressed in mocks |
| Confirmation sheet for phone backup | Addressed in mocks |
| State kept per tab | Addressed in mocks |
| Sign-in with AutoFill | Addressed in mocks |
| Red Sign Out | Addressed in mocks |
| Dynamic Type | Open: layout uses fixed sizes |
| App Store 5.2.2 check | Open, before native work |
| File Provider extension | Open (native) |
| Capturing the web Create Restore request | Open |

## Native ideas worth keeping

- **File Provider** for restores.
- **App Intents and Control Center controls.**
- **Respect Low Power Mode** and thermal state.
- A small **push service** later, as a separate backend project, for timely "computer went quiet" alerts.
