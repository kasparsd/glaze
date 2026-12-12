# Full Disk Access onboarding: options, best practice and a prototype

2026-12-12. Status: option D is built in `apps/glaze-macos` (the `.fullDiskAccess` setup page,
`bzclient access --json`, `bzclient service restart`; contract in
[macos-app.md](../approach/macos-app.md#full-disk-access-page)). Seen in snapshots only; not yet tried on a
real Mac. The other options are design only. The App Store question is at the end.

Prototype: the mocks gallery, **Full Disk Access** tab (`#/access`): `apps/mocks/src/gallery/AccessLab.svelte`,
`src/lib/screens/access/`, `src/lib/shells/macos/MacPrivacySettings.svelte`, `src/lib/model/access.svelte.ts`.
It puts Glaze's setup step and a stand-in for System Settings on one simulated Mac, for four options and
two macOS flows (13–27.2 and 27.3).

## Why it matters

Taking over from the Backblaze app only works if Glaze can read what Backblaze read: Mail, Photos,
Messages, Safari and the Backblaze app's own state. Backblaze already has Full Disk Access (FDA), and Glaze
starts without it. If the grant fails, the takeover fails or quietly uploads less than Backblaze did.

## The change that matters most: macOS 27.3

Apple posted developer news on 16 Nov 2026 alongside macOS 27.3 beta 2. Both Apple's news and its support
article confirm that turning on FDA now opens a sheet. The default is to choose folders. Full access is
**Bypass System Protections**, which takes an OK for each kind of data and then the password. A
folders-only grant ends up under Files & Folders, not Full Disk Access.
([Apple developer news](https://developer.apple.com/news?id=oqng0zjk),
[Apple support 149699](https://support.apple.com/149699)).

The following comes from reports, not from Apple's own pages:

- Dropping an app into the list was removed. SuperDuper's developer: "you can't even drag and drop the
  application into the list" ([Michael Tsai, updated through 9 Dec](https://mjtsai.com/blog/2026/11/17/full-disk-access-in-macos-27-3/)).
- `x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles` now opens only the top of
  Privacy & Security. Apple DTS says to plan on the RC behaviour shipping
  ([forum 858112](https://developer.apple.com/forums/thread/858112)).
- "Quit & Reopen" became "Quit Now": the person reopens the app themselves (Tsai, 20 Nov update).

Apple also says this, and it is the most important line for Glaze: backup apps "can request entitlements to
deliver the same experience for new installations that they offered before macOS 27.3". Existing grants stay
in place, and "known apps aren't affected" ([developer news](https://developer.apple.com/news?id=oqng0zjk)). So
Backblaze keeps its smooth path and Glaze, as a new app, doesn't. The entitlement's details aren't published
yet.

As of today 27.3 is a release candidate; its final behaviour is unconfirmed.

## How other apps do it

| App | Approach | Source |
|---|---|---|
| Backblaze | Written steps: turn on **Backblaze** and **bzbmenu** (add with + or drag from Applications), then restart the Mac | [docs](https://www.backblaze.com/computer-backup/docs/install-the-backup-client-mac) |
| Carbon Copy Cloner | Drag the app icon; starting the drag opens Settings. Adds the app and its helper. Detects access by test reads, then resumes. Manual + route for people who can't drag | [Bombich KB](https://bombich.com/kb/ccc6/granting-full-disk-access-ccc-and-its-helper-tool) |
| Arq 7 | The agent needs access; the person adds Arq.app with + | [Arq docs](https://www.arqbackup.com/documentation/arq7/English.lproj/permissionRequirements.html) |
| SuperDuper | Had a drag overlay; on 27.3 replaced it with steps that follow where the person is | Tsai (above) |
| CrashPlan | Quit & Reopen, and the service restarts | [Stanford](https://uit.stanford.edu/service/crashplan/permissions) |

Open-source helpers: [PermissionFlow](https://github.com/jaywcjlove/PermissionFlow) (MIT; floating drag
panel that follows the Settings window using Accessibility data), [inket/FullDiskAccess](https://github.com/inket/FullDiskAccess)
(MIT; check, prompt and open Settings), [MacPaw/PermissionsKit](https://github.com/MacPaw/PermissionsKit)
(MIT, 2018; probes protected files). Most of these tricks rely on the drop and the deep link, which 27.3 removes.

Not researched: Dropbox, Google Drive, iDrive, CleanMyMac, Raycast, Bartender and others.

## Technical facts that shape the design

- **No API asks for FDA.** The app can only open System Settings and detect the result by trying to read
  protected files.
- **Detect from the process that reads.** The daemon (`bzclient`) already probes protected places and
  reports `full_disk_access` only on EPERM (docs/approach/macos-app.md). Keep that: the menu bar app's own
  access proves nothing. On 27.3 a folders-only grant is possible, so the probe must report *which* places
  are readable, not just yes or no.
- **Which entry unlocks the daemon is unsettled (roadmap M3).** Since M2 the daemon is an `SMAppService` agent of Glaze.app, which may make Glaze the responsible process; check this first on a real Mac. Apple DTS: an agent installed with
  `SMAppService` makes the app "the responsible code". Otherwise `AssociatedBundleIdentifiers` helps
  ([forum 756510](https://developer.apple.com/forums/thread/756510)). In Oct 2026 DTS added that this tracing
  "is rather limited" ([forum 853725](https://developer.apple.com/forums/thread/853725)). Backblaze and CCC
  both have users grant the helper too. Test on a clean Mac before writing the final wording. Finishing the
  `SMAppService` move (M2) first makes a single "Glaze" entry more likely to work.
- **Relaunch.** A running process may keep its old answer. Glaze should restart the daemon itself when the
  probe flips, so "Later" on the quit prompt is fine and the menu bar app never needs to quit.
- **Signing.** Ad-hoc builds lose their grant on every rebuild because TCC can't match the identity. Use
  Developer ID even for test builds that exercise this (M1).

## HIG

[Privacy](https://developer.apple.com/design/human-interface-guidelines/privacy): ask at the moment of need,
say why in plain words, don't mislead, and don't show a picture of a system alert. Asking during setup is
justified, because a backup that can't read Mail and Photos is the core feature failing, not an optional extra.

## Options compared

| | A. Text and a link (today) | B. Show the steps | C. Drag helper | D. Recommended |
|---|---|---|---|---|
| What | One sentence plus Open Privacy Settings | Numbered steps for this macOS, a small picture of the list, automatic detection | Floating panel with Glaze's icon to drag into the list | B, plus what can't be read, 27.3 preparation, partial state, daemon restart, never blocks |
| 13–27.2 | Works; the person has to come back and check | Good | Best single step, but custom UI | Good |
| 27.3 | Broken: the link lands on the wrong page and the wording is wrong | OK if the steps are per OS | Broken: the drop is refused | Good |
| AGENTS.md | System UI only | Picture is informational (rule 6) | Custom panel next to another app's window; needs Accessibility to follow it; rule 2 risk | System components only |
| Accessibility | Fine | Fine | Drag has no keyboard path | Fine |

## Recommendation

1. **Apply for Apple's backup entitlement as soon as the details are published.** On 27.3 it is the only way
   to give new installs the experience Backblaze still has. Track it on the roadmap (new M item, P0).
2. **Build D as a setup page**, shown where it is needed:
   - Takeover: before Check Backup, because reading the Backblaze app's state needs it.
   - New backup: after folders, only if they include protected places.
   - Later loss (menu "Glaze needs Full Disk Access"): Open Privacy Settings… opens this page, not just the
     link.
3. **On the page:**
   - Say what can't be read, using the daemon's probe ("Mail, 6,912 messages").
   - Give steps written for this Mac's macOS. On 27.3, explain why Bypass System Protections and not Choose
     Folders: the Backblaze app could read everything.
   - Open System Settings: use the old link up to 27.2. On 27.3, use the link that works, and test
     `Privacy_FilesAndFolders` too.
   - Detect by polling the daemon's probe while the page is open, and when Glaze becomes active.
   - Restart the daemon when access appears.
   - Post a user notification so the person knows to come back (Glaze can't take focus from System Settings,
     and shouldn't).
   - Treat a folders-only grant as its own state, with "Upload What Glaze Can Read".
   - Offer Not Now, which never blocks the backup: everything else uploads, and the menu bar keeps the state.
4. **Don't build the drag helper.** It is reportedly gone on 27.3, it needs custom UI that tracks another
   app's window, and it has no keyboard path.
5. **Settle M3 first** on a clean Mac, on 26 and on 27.3: which entry (Glaze, or Glaze plus bzclient) unlocks
   the daemon. Then fix `Strings.fullDiskAccessHint`, which today matches neither 27.3 nor a two-entry answer.

### What was built (2026-12-12)

- **Engine:** `bzclient access [--json]` probes Mail, Messages, Safari and the Photos library. Each is
  readable, refused (EPERM) or not there (ENOENT, inconclusive). `service restart` kicks the LaunchAgent.
- **App:** the setup page appears before Check Backup when a place is refused, and before starting folders
  that contain a refused place. It also opens from the menu's **Allow Full Disk Access…** (it used to be
  Open Privacy Settings…). The steps follow the Mac (`FullDiskAccess.Flow`: 13–27.2, or 27.3's
  choose-or-bypass). While the page is up it polls about every 1.5 s, and it restarts the daemon when
  access arrives.
- **Different from the plan:**
  - **Counts:** no "6,912 messages". The probe says only readable or not, and counting would mean walking
    protected folders.
  - **Partial grant:** the button reads "Continue Without Them", because the longer label was cut off.
  - **Notification:** none posted. UserNotifications isn't set up yet (roadmap M10).
  - **Deep link:** it is the same on every version. On 27.3 it may stop at Privacy & Security, and the
    steps say so.
- **Still open:**
  - M3: which entry the daemon needs.
  - Detecting access when Glaze becomes active, which today happens only while the page is open.
  - The real 27.3 wording.

## Open questions

- The exact 27.3 sheet wording, and what the + list shows (Apple: "selecting the requesting app from a
  list"). The lab's 27.3 wording is approximate. Capture screenshots on the RC.
- Whether a folders-only grant covers the Backblaze app's state and the Photos library, both of which
  takeover needs.
- Whether 27.3's Live Activity indicator for apps that bypass protections ([Daring Fireball](https://daringfireball.net/2026/12/macos_27-3_live_activity_protection_override))
  shows all the time for a backup daemon, and how to explain it.

## App Store edition: selective access in a sandbox

Question (2026-12-12): could an App Store edition reach the same files, through folder grants, the Photos
library and other apps' data? Short answer: **no, not with Backblaze's coverage.** A sandboxed edition can
cover the home folder, external volumes and possibly the Photos package. Mail, Messages, Safari and some
app data need Full Disk Access as well, and Apple expects App Store apps to work without it. The
direct-download edition stays the one that matches the Backblaze app. An App Store edition would be a
reduced "selected folders" product, as DaisyDisk's and ChronoSync Express's App Store editions are.
[V] means verified against a source, [I] means inferred, [U] means unconfirmed.

### Rules that apply

- **Guideline 2.4.5** ([App Review Guidelines](https://developer.apple.com/app-store/review/guidelines/)) [V]:
  - The app must be sandboxed.
  - Nothing may run as root, so no daemon.
  - Updates come only from the App Store, so no Sparkle.
  - Nothing may run at login without the user's consent.
- **Launch agents are fine** when they are sandboxed and registered with `SMAppService.agent`
  ([forum 750484](https://developer.apple.com/forums/thread/750484)) [V].
  - The agent must sit in its own app-like wrapper, with an app group, and talk to the app over XPC
    ([835003](https://developer.apple.com/forums/thread/835003)) [V].
  - A plain `inherit` command-line tool works only as a child of the app, and crashes when launchd starts
    it ([706390](https://developer.apple.com/forums/thread/706390)) [V].
  - So `bzclient` would need its own sandboxed wrapper bundle [I].
- **Temporary-exception entitlements are, in practice, rejected**
  ([709333](https://developer.apple.com/forums/thread/709333)) [V]. No exemption for backup apps was found [U].

### Sandbox and Full Disk Access are separate layers

- Full Disk Access doesn't lift the sandbox ([807142](https://developer.apple.com/forums/thread/807142)) [V].
- A folder grant doesn't get past privacy protection either: access to `~/Library` doesn't include
  `~/Library/Mail` ([678819](https://developer.apple.com/forums/thread/678819)) [V].
- A sandboxed app therefore needs a folder grant (a security-scoped bookmark) **and** Full Disk Access to
  read Mail. The combination hasn't been tested [I].

### Passing access to a background agent

- A bookmark made with no options can be handed to a launch agent or an XPC service, which extends its own
  sandbox when it uses it
  ([Apple: accessing files from the sandbox](https://developer.apple.com/documentation/security/accessing-files-from-the-macos-app-sandbox)) [V].
- A URL sent over `NSXPCConnection` carries its access scope ([756502](https://developer.apple.com/forums/thread/756502)) [V].
- Security-scoped bookmarks belong to the app that made them, so the agent should make its own
  ([66259](https://developer.apple.com/forums/thread/66259)) [V]. Whether it can keep those bookmarks [U].
- There is an undocumented limit of about 1,000–2,500 open grants
  ([823369](https://developer.apple.com/forums/thread/823369)) [V]. Hold folder roots only, never one grant
  per file [I].
- Bookmarks can be lost: a macOS 26 bug made DaisyDisk forget its grants
  ([DaisyDisk](https://daisydiskapp.com/blog/macos-tahoe/)) [V].
- Rust can call `CFURLStartAccessingSecurityScopedResource` and resolve bookmarks through Core Foundation [I].

### Coverage by kind of data

| Data | How | Covered? |
|---|---|---|
| Home folder (Desktop, Documents, Downloads) | Open panel, then a bookmark | Yes, except the protected parts of `~/Library` |
| Photos library as files | Pick the package, plus `assets.pictures.read-only` ([133239](https://developer.apple.com/forums/thread/133239)) | Unclear on 26/27 [U]; needs a test |
| Photos through PhotoKit | Photos entitlement | Yes, but the paths and bytes differ from Backblaze's |
| Mail, Messages, Safari | Full Disk Access plus a home bookmark | Only if the user grants Full Disk Access |
| Other apps' containers | Prompt (macOS 14+), or Full Disk Access | Partly; the prompts repeat |
| External and network volumes | Bookmark of the volume root | Yes, while mounted |
| Contacts, Calendars | Their frameworks | Records only, not the files Backblaze uploads |
| Backblaze app's state (`/Library/Backblaze.bzpkg`) | Open panel | Probably not: likely root-only [U] |
| Other users, system files | None | No |

### What it would take

1. **Agent:** `bzclient` as a sandboxed agent in a wrapper bundle, registered with `SMAppService.agent`
   behind a visible consent step, and reached over XPC through an app group.
2. **Onboarding:** the open panel grants the home folder, each volume root and the Photos package. The app
   passes each URL to the agent, which keeps its own bookmarks and asks again when one goes stale.
3. **Full Disk Access as an optional extra:** the page built here, worded as optional and never required.
4. **Prototype first:** check that the agent can resolve URLs it receives over XPC, and that its bookmarks
   survive a reboot and an App Store update.

### Risks

- **App Review.** It rejects apps that require Full Disk Access, use any temporary exception, or start a
  helper without consent.
- **Parity.** AGENTS.md requires that a Backblaze destination receives exactly what the official client
  uploads.
  - PhotoKit exports and Contacts or Calendar records can't match that.
  - Only the raw files in the Photos package keep parity.
  - An App Store edition on Backblaze would therefore back up less than the Backblaze app does.
  - The interface must name what is left out, never call it backed up.
- **Takeover.** Reading the Backblaze app's root-owned state from the sandbox is probably impossible. Check
  the real file permissions on a Mac that has it installed.
- **macOS 27.3.** It is not known whether the backup entitlement will be open to sandboxed apps. Ask Apple
  (forums or a DTS request) once the details are out.
- **Fragility.** Lost bookmarks, signing changes, and the limit on open grants.

### Recommendation

Keep the direct-download edition as the product. Don't start an App Store edition until two things are
true: Apple publishes the backup entitlement and it covers sandboxed apps, and a prototype shows a
sandboxed agent can keep folder bookmarks it received from the app. If an App Store edition does ship, it
is a separate "selected folders" product with its own wording. It never takes over from the Backblaze app.
