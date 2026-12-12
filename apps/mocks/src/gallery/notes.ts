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

/** Windows: a WinUI 3 scaffold exists (apps/glaze-windows, fixture data only, no engine yet) and the mock follows it. */
export const WIN_SCAFFOLD = 'Not implemented yet: a WinUI 3 scaffold exists in apps/glaze-windows (fixture data only, no engine behind it yet). This mock follows the scaffold.';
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
        'A SwiftUI MenuBarExtra in menu style, so it is a system menu. The menu bar icon is the state’s own shape (check, upload arrow, pause, info, shield, warning, question mark, cloud-off), so status never relies on colour.',
        'Twelve states (plus a calm unplugged-drive line), derived from `bzclient status --all --json`: backed up, backing up, first backup, paused, uploaded to Backblaze, server + Backblaze (never green), needs Full Disk Access, moved to another Mac, needs attention, daemon stopped, finish setup, not set up. Switch between them with the Scenario menu. Green requires every registered backup to be a Glaze server and healthy.',
        'Order: status lines, one group per backup (last upload, files waiting, problems), a hint (Full Disk Access only), the one command the state calls for, Pause Backups, Restore Files…, Open Logs…, the backup commands, Settings…, Check for Updates… (Update Available… with a “Glaze 0.2.0 is available” line once a check finds one, and What’s New in Glaze… after an update; each opens Settings › Updates), Quit Glaze.',
        'While Glaze has no supporter license the menu has one standard item, “Unregistered · Support Glaze…”, just before Settings… (it opens Settings › License). It appears only in the license scenarios here (Unregistered, Supporter license ended, License for another app, License can’t be read, Enter License error); no other menu state shows it, and it disappears with a valid license. Never “Unlock”, “Pro”, “Trial” or “Expired”. See docs/approach/licensing.md.',
        'A short menu: a headline, a detail line only when it adds something the backup lines don’t (so none for backed up, Full Disk Access or stopped), then one line per backup (“Name · Backed up 5 minutes ago”, with progress while it runs). A problem the headline already names is not repeated under the backup; a different one still shows, one line each. With several backups each line opens that backup in Settings. Primary button by state: Set Up Glaze… (not set up), Finish Setting Up Glaze… (registered, no folders), Take Over Backup… (moved), Start Glaze Backups (daemon stopped; never for a backup with no folders), Allow Full Disk Access… (Full Disk Access; opens the setup window’s Full Disk Access page, which holds the instructions), Resume Backups (paused), otherwise Back Up Now (also in the Full Disk Access state). Then Pause Backups, Show Recovery Key… (only while a key is unconfirmed) and Restore Files…. Choose Folders…, New Recovery Key…, Open Logs…, Add Backup… and Manage Backups… are not in the menu; they are in Settings › Backups. There is no Check for Updates… item: the menu has an update item (Update Available…, Install Update…, What’s New…) only while an update is waiting or right after one, and Settings › Updates keeps the check (the mock menu has no update state to show). It is a system menu: status lines are dimmed items, Pause Backups has a checkmark, and Settings… (⌘,) sits above Quit.',
        'Backblaze safety rule: a Backblaze destination reads “Uploaded to Backblaze”, never “backed up”. Takeover is the usual way in: it asks to quit the Backblaze app, then Glaze uploads. Starting a new backup beside the app is the other way.',
        'With several backups, each backup’s line opens it in Settings › Backups, where Add Backup is in the toolbar.',
        'Not in the app yet, so removed from this mock: progress bar, CPU sparkline, “Pause for 1 hour” durations, Open Glaze, a “Review issues” button.',
      ],
    },
    setup: {
      availability: 'implemented',
      summary: 'A window of its own with sign-in on one page (SetupWindow.swift, SetupView.swift, SetupCoordinator.swift, the `signin --json` protocol in docs/approach/macos-app.md). A first run opens on a welcome screen where a new backup and taking over work; restore and replace are Future.',
      notes: [
        'A window of its own, headed like Apple’s Migration Assistant: icon above the title on every page. Cancel, Escape or the close button closes it. First run opens it at launch.',
        'The steps: sign in, recovery key (right after sign-in, before folders), folders. Start Backup (Start Upload for Backblaze) shows progress on that page, then the window closes. Use the Setup step menu to jump to any of them, or click through (a password of “wrong” shows the retry error).',
        'Sign in is one page: a radio group with Backblaze (the default) and My Glaze server, each with a description; a web link for the chosen one (the server one goes to docs/apps/server.md in the repo); and, indented under the chosen one, a grouped form with email and password, plus an https:// address for a server.',
        'First run opens with “What would you like to do?”: Back up this computer, Restore files, or Replace a computer. With the Backblaze app installed, Take over from the Backblaze app is added first, and Start a new backup stays available. The next page is headed by the choice. Take over is preselected when offered. In the app, Restore files and Replace a computer aren’t built: continuing with them shows “This isn’t built yet”.',
        'Two-factor: the code field appears on the same page once the server asks, because only then is it known whether there is a code and what kind. By text message (Backblaze) it offers Send a new code; from an authenticator app it doesn’t.',
        'Underneath, these are two `challenge` events from `signin --json`: the app answers the password one from the form. After 3 failed attempts the CLI ends the session.',
        'Folders default to the home folder. The app then runs `sources set <folders>` (records them without scanning or uploading, keeps exclusions) and `service install`.',
        'Recovery key (Glaze server only): shown the moment the backup is registered. 32 base32 characters in 8 groups of 4, two rows of four. Copy, Save as Text… (only where the user chooses), and a required “I’ve saved my recovery key” before Continue. Shown once, never written to disk by the app. Cancelling before confirming asks “Your recovery key hasn’t been saved yet”; Close Anyway keeps it in memory for Show Recovery Key… in the menu. Backblaze has no recovery key (`recovery: unsupported`).',
        'There is no Done page. Errors sit in the form right above the fields they are about, as plain red text with a symbol: try the password “wrong” or the code “000000”.',
        'The same window resumes an interrupted setup (folders step) and creates a new recovery key (`recovery setup --json`; warns first that the old key stops working, and shows the engine’s `warning`, for example a pending catalog republish, under the key).',
        'Adding another backup (Add Backup…) has an optional name on the sign-in page, and offers the folders of an existing one.',
        'Future: Restore files signs in, picks a computer (Backblaze, `bzclient restore-account`; not yet run against the real service, and computers with a private encryption key are refused) or a backup (Glaze server, `bzclient recover`, with its recovery key; one starting “AAAA” is refused in the mock), then opens its files. Replace a computer takes the same path, then asks where the files go and carries that backup on. Taking over another computer’s Backblaze backup from the server isn’t built in the engine.',
        'Take over reads the official app’s backup on this Mac (`bzclient inherit --dry-run`), carries it on once that app is stopped (`bzclient inherit`), then asks for the folders. The engine has done this on Windows; no run against a real Mac install is recorded.',
        'Full Disk Access page (Implemented, option D of the #/access lab): before taking over, before starting folders that include Mail, Messages, Safari or Photos, and from the menu. It lists what can’t be read, gives steps for this Mac’s System Settings, notices the grant by itself and restarts the daemon. Not in the app yet: an Open at Login step, naming the computer.',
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
        'Backups that upload to Backblaze are not offered here yet.',
      ],
    },
    settings: {
      availability: 'implemented',
      summary: 'Built (SettingsView.swift): a full-height sidebar with Updates, License and one row per backup, each with its Destination and Folders. Pick the “Several backups” scenario.',
      notes: [
        'A SwiftUI Window with a NavigationSplitView, not the Settings scene, whose preference-tabs title bar breaks a sidebar window. Settings… (⌘,) opens it, and the window title is the pane’s name. Updates is the one place for updates. News comes first, only when there is some (an update’s release notes as formatted text, then Install and Relaunch; or what changed right after an update), then the version with Release Notes… and Check Now, then the automatic-update toggles. Under Backups there is a row per backup. Add Backup is in the sidebar’s toolbar, beside the window controls; Remove Backup… is on the backup’s page and its row’s context menu. Each backup shows its Destination (with Open Logs…) and Folders as sections of one scrolling pane. Folders is the standard editable list: + chooses one or more folders, − removes the selected one after a confirmation (it is disabled for the last folder), and each change is saved at once with `sources set`; there is no Save button. A backup with no folders keeps Choose Folders… (finishing setup).',
        'License is a row after Updates (LicenseView.swift), opening a grouped form. Status first (Unregistered, Supporter license, Supporter license ended, a license for another app, or one that can’t be read; a token may omit the plan and name, then the line reads “Through 20 December 2027”), then Support Glaze (Personal and Family open a checkout page in the browser) and an Enter License field with Add License, both only while the Mac is unregistered, then Check License (in the status row; its result is a line under the status: “Up to date. Paid through …”, “License renewed through …”, or an error at the top for no connection or a license the server doesn’t know), Manage Subscription…, Use a Different License… (shows the Enter License field with Cancel; adding replaces the current license) and Remove License… (with an alert) when a license is stored, and Find My License… always. A glaze://license link is added at once when no license is stored or the stored one doesn’t count, and a line says “License added from the link you opened.”; when a supporter or ended license is stored, the link’s text fills the Enter License field with a note asking to replace it, and nothing changes until Add License. A link that can’t be read shows its reason. A license enforces nothing: Glaze works fully in every state. Pick the license scenarios.',
        'The rule for where a setting goes: if removing a backup should take it with it, it belongs to that backup. Notifications, upload speed and battery rules stay app-wide, because there is one Mac and one connection.',
        'A backup is one destination (a Glaze server or a Backblaze account) plus its folders and exclusions. The engine already runs several side by side, each with its own sign-in, keys, index and exclusions.',
        'Not in the app, so not in this mock: General, Performance and Activity panes, and per-backup exclusions, schedule and pause. The engine only pauses everything and has no schedule setting.',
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
      summary: WIN_SCAFFOLD,
      notes: [
        aligned('the same eight states, backup rows, Backblaze wording and button set as the macOS menu.'),
        'Follows apps/glaze-windows (Flyout/FlyoutWindow.xaml): a notification-area flyout above the taskbar, built from WinUI controls. Status glyph (28 px) with the headline in the Subtitle style (20 px semibold) and the detail under it; a block per backup (name in BodyStrong, “Backblaze” as plain caption text beside it, then the last backup, then problems as a warning glyph and text, never an InfoBar); the commands as full-width bordered Buttons (the state’s primary command is the accent button), Pause backups and Restore files… below it; and a footer on the layer colour with Settings and Exit Glaze side by side. Sentence-case labels; Quit is “Exit Glaze”.',
        'A new tray icon starts in the overflow (^) area on Windows 11 and stays there until the user pins it (Settings › Personalization › Taskbar), so onboarding should say where to find it and how to pin it. The mock draws the icon pinned, in the tray, for the showcase.',
        'Full Disk Access does not exist on Windows. Unreadable files read as “Needs attention” with the OS’s own wording.',
      ],
    },
    menu: {
      availability: 'not-implemented',
      summary: WIN_SCAFFOLD,
      notes: [
        'Right-click on the tray icon (Flyout/ContextMenuHost.cs): a WinUI MenuFlyout with a Fluent glyph on each item: the state’s primary command (Back up now), Pause backups, Restore files…, a separator, Settings and Exit Glaze. Left click opens the flyout instead; in the mock, right-click the tray icon to open this menu.',
        'Same commands and wording as the flyout. Items that don’t apply to the state are left out (no Pause before setup); Restore files… is dimmed until there is something to restore.',
      ],
    },
    settings: {
      availability: 'not-implemented',
      summary: WIN_SCAFFOLD,
      notes: [
        'Follows apps/glaze-windows (Settings/*.xaml): a WinUI NavigationView. The title bar has the pane-toggle (hamburger) button, the small app icon and “Glaze settings”. General, Performance, Activity and Restore apply to the app; the Backups section header lists one single-line item per backup (cloud glyph for Backblaze, drive glyph for a server or NAS) and “Add backup” with a + glyph. Warnings and counts on items are InfoBadges (a caution badge, a numeric badge). There is no search box. Pick the “Several backups” scenario.',
        'Pages: Title-style heading (28 px semibold), BodyStrong section labels above SettingsCard groups; a group’s footer text is the card’s description. Toggle switches say On or Off beside them; choices of three or more (schedule, speed) are ComboBoxes; Notifications is one SettingsExpander holding the three switches. Activity issues are InfoBars (with a success InfoBar when nothing needs attention). Restore uses a SelectorBar (All files, Deleted), a BreadcrumbBar for the path, an AutoSuggestBox for search and RadioButtons for versions. A backup’s Folders are a SettingsExpander with a Remove button per folder and an Add folder… button.',
        'Each backup’s page has Destination, Folders and Exclusions as sections. Adding one runs the same setup steps as macOS in a dialog over the window, with boxed text fields, sentence-case labels and the primary button first.',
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
        'libadwaita split view with boxed lists. General, Performance, Activity and Restore apply to the app; under Backups there is a row per backup and Add Backup….',
        'Each backup’s page has Destination, Folders and Exclusions as sections. Pick the “Several backups” scenario. Setup runs in a dialog over the window, with its fields as libadwaita entry rows.',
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
        'Sign-in is the same page as on the desktops: Backblaze or a Glaze server, email and password, then the code if asked. No folders or recovery key: those belong to the computer being backed up.',
        'Restoring from a Glaze server on the phone needs the recovery key (8 groups of 4), entered once and kept behind Face ID.',
      ],
    },
  },
};
