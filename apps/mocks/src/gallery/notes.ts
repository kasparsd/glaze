import type { Platform } from '../lib/model/types';
import type { Surface } from '../lib/platforms/Mock.svelte';

/**
 * Where each mock stands against the code. The mocks follow the implementation:
 *   implemented       built in apps/glaze-macos; the mock reproduces it
 *   future            designed, not built (kept so the idea isn't lost)
 *   not-implemented   this platform has no native app yet; the mock is design guidance aligned with macOS
 */
export type Availability = 'implemented' | 'future' | 'not-implemented';

export const availabilityLabel: Record<Availability, string> = {
  implemented: 'Implemented',
  future: 'Future',
  'not-implemented': 'Not implemented yet',
};

/** Short form for tight places (matrix cells, tabs); the side panel spells it out. */
export const availabilityShort: Record<Availability, string> = {
  implemented: 'Implemented',
  future: 'Future',
  'not-implemented': 'Not built yet',
};

export interface SurfaceNotes {
  availability: Availability;
  /** One sentence under the tag. */
  summary: string;
  notes: string[];
}

export const NATIVE_PENDING = 'Not implemented yet: the engine and CLI run on Windows and Linux; native UI pending.';
const IOS_PENDING = 'Not implemented yet: native UI pending. iOS would be a viewer of other computers; the engine has not been ported to iOS.';

/** What each platform is, for the column headers. */
export const platformAvailability: Record<Platform, Availability> = {
  macos: 'implemented', windows: 'not-implemented', linux: 'not-implemented', ios: 'not-implemented',
};

const aligned = (what: string) =>
  `Aligned with the macOS app: ${what} Same state names, headlines and buttons; only the casing and OS words differ.`;

/** Why each surface looks the way it does. Shown next to the focused mock. */
export const notes: Record<Platform, Partial<Record<Surface, SurfaceNotes>>> = {
  macos: {
    menubar: {
      availability: 'implemented',
      summary: 'Source: apps/glaze-macos (MenuView.swift, Strings.swift, OverallState.swift), snapshots/*.png.',
      notes: [
        'A SwiftUI MenuBarExtra panel, 330 pt wide. The menu bar icon is the state’s own shape (check, upload arrow, pause, info, shield, warning, question mark, cloud-off), so status never relies on colour.',
        'Twelve states (plus a calm unplugged-drive line), derived from `bzclient status --all --json`: backed up, backing up, first backup, paused, uploaded to Backblaze, server + Backblaze (never green), needs Full Disk Access, moved to another Mac, needs attention, daemon stopped, finish setup, not set up. Switch between them with the Scenario menu. Green requires every registered backup to be a Glaze server and healthy.',
        'Order: status header, one row per backup (last upload, files waiting, problems), a hint (Full Disk Access only), the one primary button, then Back Up Now (Full Disk Access only), Pause Backups (hidden while paused), Restore Files…, Open Logs…, Quit Glaze.',
        'Primary button by state: Set Up Glaze… (not set up), Finish setting up Glaze (registered, no folders), Take Over Backup… (moved), Start Glaze Backups (daemon stopped; never for a backup with no folders), Open Privacy Settings… (Full Disk Access), Resume Backups (paused), otherwise Back Up Now. A secondary section holds Show Recovery Key… (only while a key is unconfirmed), Choose Folders… and New Recovery Key….',
        'Backblaze safety rule: a Backblaze destination reads “Uploaded to Backblaze … Backblaze app still protects this Mac”, never “backed up”, and never suggests removing the Backblaze app. Restore for Glaze uploads there is unverified.',
        'With several backups, each row shows where it goes and opens it in Settings, and Add Backup… and Manage Backups… replace Choose Folders… and New Recovery Key….',
        'Not in the app yet, so removed from this mock: progress bar, CPU sparkline, “Pause for 1 hour” durations, Open Glaze, a “Review issues” button.',
      ],
    },
    setup: {
      availability: 'implemented',
      summary: 'Source: apps/glaze-macos (SetupView.swift, SetupCoordinator.swift) and the `signin --json` protocol in docs/approach/macos-app.md.',
      notes: [
        'A 500 pt wide window sized to each step: destination, email, password, code, recovery key (right after sign-in, before folders), folders, finishing, done. Use the Setup step menu to jump to any of them, or click through (a password of “wrong” shows the retry error).',
        'Destination: “My Glaze server” (an https:// address, validated) or “Backblaze (experimental — runs alongside the Backblaze app)”. Backblaze uses `--server production` and texts a code.',
        'Password and code are two `challenge` events from `signin --json`. After 3 failed attempts the CLI ends the session and the app returns to the email step.',
        'Folders default to the home folder. The app then runs `sources set <folders>` (records them without scanning or uploading, keeps exclusions) and `service install`.',
        'Recovery key (Glaze server only): shown the moment the backup is registered. 32 base32 characters in 8 groups of 4, two rows of four. Copy, Save as Text… (only where the user chooses), and a required “I’ve saved my recovery key” before Continue. Shown once, never written to disk by the app. Closing the window before confirming asks “Your recovery key hasn’t been saved yet”; Close Anyway keeps it in memory for Show Recovery Key… in the menu. Backblaze has no recovery key (`recovery: unsupported`).',
        'Done: a summary (folders, server, “Recovery key saved ✓”, where to find Glaze). “Glaze is backing up in the background.” The Backblaze variant says “uploading”, uses an info glyph, and notes the Backblaze app keeps protecting this Mac.',
        'The same window resumes an interrupted setup (folders step), changes folders later (Choose Folders…, via `sources set <folders>`) and creates a new recovery key (`recovery setup --json`; warns first that the old key stops working, and shows the engine’s `warning`, for example a pending catalog republish, under the key).',
        'Adding another backup (Add Backup…) asks for a name first and offers the folders of an existing one.',
        'Not in the app yet: Full Disk Access and Open at Login steps (the menu offers Open Privacy Settings… when needed), naming the computer.',
      ],
    },
    restore: {
      availability: 'implemented',
      summary: 'Source: apps/glaze-macos (RestoreBrowser.swift, RestoreView.swift); data from `bzclient --profile N ls --under <dir> --json`.',
      notes: [
        'A native window (860 × 560) built from standard components: a NavigationSplitView (sidebar of backed-up folders when there are several), a Table (Name, Date Modified, Size) and an inspector with a grouped Form. The toolbar has back, forward, refresh, a Details toggle and the system search field (.searchable); a backup picker joins them when more than one Glaze backup can restore. The system draws the toolbar and sidebar as glass on macOS 26; the window chrome here follows light and dark.',
        'Browse by folder: one backed-up folder opens straight away, several show a list first (try the Drive not connected scenario). A folder opens with a double-click or Return, like Finder’s list view. Search looks at file names in the current folder and the folders inside it.',
        'Deleted files (gone from the Mac, still in the backup) are greyed with a “Deleted” tag. A file the engine hasn’t uploaded yet says “Not backed up yet” and can’t be restored.',
        'Choosing a file lists its versions, newest first (`restore --version <uploaded_at>`). The latest is chosen by default.',
        'Restore copies into ~/Downloads/Restored from Glaze by default (Change… picks another folder). It never overwrites: a name that is taken gets a number, and an older version is named by its date. bzclient’s own error text is shown if a restore fails; on success, Show in Finder.',
        'Backups that upload to Backblaze are not offered: restoring from them is unverified.',
      ],
    },
    settings: {
      availability: 'future',
      summary: 'Partly built. The app has the Backups tab with Destination and Folders (SettingsView.swift). General, Performance, per-backup Exclusions, schedule and pause are the design only. Pick the “Several backups” scenario.',
      notes: [
        'Laid out like Mail: a SwiftUI Settings window with toolbar tabs. General and Performance apply to the app. Backups has a list with + and −, and Destination, Folders and Exclusions for the selected one.',
        'The rule for where a setting goes: if removing a backup should take it with it, it belongs to that backup. Notifications, upload speed and battery rules stay app-wide, because there is one Mac and one connection.',
        'A backup is one destination (a Glaze server or a Backblaze account) plus its folders and exclusions. The engine already runs several side by side, each with its own sign-in, keys, index and exclusions.',
        'Per-backup schedule and pause are Future: today the engine only pauses everything and has no schedule setting.',
        'Duplicating is explicit: Copy to Another Destination… starts Add Backup with the same folders filled in. Each folder says which other backups also hold it.',
        'A backup’s name is a label you can type freely; underneath it has a short id made from it, which the command line uses.',
        'Remove stops backing up from this Mac. Files already uploaded stay on the server, and the keys are moved aside rather than deleted.',
        'Restore is its own window (Restore Files… in the menu). Full Disk Access is its own state in the menu, not a Settings row.',
      ],
    },
  },
  windows: {
    menubar: {
      availability: 'not-implemented',
      summary: NATIVE_PENDING,
      notes: [
        aligned('the same eight states, backup rows, Backblaze wording and button set as the macOS menu.'),
        'A notification-area flyout above the taskbar. Windows hides new tray icons in the overflow, so onboarding should ask to pin it. Sentence-case labels; Quit is “Exit Glaze”.',
        'Full Disk Access does not exist on Windows. Unreadable files read as “Needs attention” with the OS’s own wording.',
      ],
    },
    settings: {
      availability: 'not-implemented',
      summary: NATIVE_PENDING,
      notes: [
        'Windows 11 Settings-style window: account card, NavigationView with an accent pill, settings cards. The macOS design splits this into app tabs and a per-backup tab; Windows has not been reworked to match.',
        'When not set up, Account shows the same setup steps as macOS: destination, email, password, code, folders, recovery key, done.',
      ],
    },
  },
  linux: {
    menubar: {
      availability: 'not-implemented',
      summary: NATIVE_PENDING,
      notes: [
        aligned('the same eight states and button set in a libadwaita-sized popover.'),
        'Uses StatusNotifierItem (AppIndicator). KDE and most distros show it out of the box; stock GNOME needs the AppIndicator extension, so a native app must also work from Preferences and notifications.',
      ],
    },
    settings: {
      availability: 'not-implemented',
      summary: NATIVE_PENDING,
      notes: [
        'libadwaita split view with boxed lists. When not set up, Account shows the same setup steps as macOS.',
        'Systemd user service in place of the LaunchAgent: `bzclient service install` already writes it.',
      ],
    },
  },
  ios: {
    menubar: {
      availability: 'not-implemented',
      summary: IOS_PENDING,
      notes: [
        'There is no menu bar on iOS. The glance is a widget listing the computers on the account, each with the macOS state names (“Your files are backed up”, “Needs attention”, …).',
        'A computer that uploads only to Backblaze reads “Uploaded to Backblaze”, never “backed up”.',
      ],
    },
    settings: {
      availability: 'not-implemented',
      summary: IOS_PENDING,
      notes: [
        'The phone does not back itself up. It is the safety net: it shows every computer and gets files back from anywhere.',
        'Sign-in uses the macOS steps up to the verification code (destination, email, password, code). No folders or recovery key: those belong to the computer being backed up.',
        'Restoring from a Glaze server on the phone needs the recovery key (8 groups of 4), entered once and kept behind Face ID.',
      ],
    },
  },
};
