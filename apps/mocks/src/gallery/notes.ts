import type { Platform } from '../lib/model/types';
import type { Surface } from '../lib/platforms/Mock.svelte';

/** Why each surface looks the way it does. Shown next to the focused mock. */
export const notes: Record<Platform, Record<Surface, string[]>> = {
  macos: {
    menubar: [
      'A menu bar extra, not a Dock app. Glaze runs as an agent (LSUIElement), and the window only opens for Settings.',
      'The template icon carries health: a spinner while uploading, an orange dot for issues, a pause glyph when paused.',
      'Shows one primary action for the current state. Everything else is in Settings.',
    ],
    app: [
      'The main window opens from the menu bar extra\'s "Open Glaze". Overview, Restore and Activity are things you do, so they live here and not in Settings.',
      'Settings keeps only options you rarely change.',
    ],
    setup: ['First-run setup flow. Not designed yet.'],
    settings: [
      'Sidebar layout like System Settings, because there are seven panes. A toolbar of tabs would be too crowded.',
      'Inset grouped forms. The pane title sits in the toolbar, not repeated in the content.',
      'Full Disk Access is a macOS-only issue, so it only appears here.',
    ],
  },
  windows: {
    menubar: [
      'A notification-area flyout that opens above the taskbar. Windows hides new tray icons in the overflow, so onboarding should ask to pin it.',
      'Acrylic background, 8px radius, Segoe UI Variable.',
    ],
    app: [
      'The main Glaze window: Overview, Restore and Activity. Opens from the tray flyout.',
      'Settings holds only the options you rarely change.',
    ],
    setup: ['First-run setup flow. Not designed yet.'],
    settings: [
      'Follows the Windows 11 Settings app: account card, search, NavigationView with an accent pill, settings cards.',
      'Toggles show On/Off labels, as Fluent expects.',
    ],
  },
  linux: {
    menubar: [
      'Uses StatusNotifierItem (AppIndicator). KDE and most distros show it out of the box. Stock GNOME needs the AppIndicator extension, so the app still works fully from Preferences, the Background portal and notifications.',
      'The popover uses libadwaita metrics.',
    ],
    app: [
      'The main Glaze window: Overview, Restore and Activity. Opens from the indicator menu, or from the launcher where there is no indicator.',
      'Preferences holds only the options you rarely change.',
    ],
    setup: ['First-run setup flow. Not designed yet.'],
    settings: [
      'libadwaita split view with boxed lists and the content clamped to 600px.',
      'The headerbar has only a close button, the GNOME default.',
    ],
  },
  ios: {
    menubar: [
      'There is no menu bar on iOS. The equivalent glance is a widget showing every computer on the account.',
      'Tapping it opens the companion app.',
    ],
    app: ['The companion app is the iOS equivalent of the desktop app window.'],
    setup: ['Sign-in on the phone uses the same flow as desktop.'],
    settings: [
      'By default the phone is the safety net, not a backup source: it shows every computer, warns when one goes quiet, and gets files back from anywhere.',
      'The whole iPhone is captured through the Mac: Finder makes encrypted backups over Wi-Fi, and Glaze uploads them. iCloud Photos and iCloud Drive are also backed up from the Mac. Neither is a separate backup, so neither needs an extra licence where licences are per computer.',
      '“Back up this iPhone” is experimental. It covers photos and folders picked in Files only, runs overnight while charging, and counts as a computer where backups are licensed per computer. See docs/notes/2026-12-08-ios-backup-options.md.',
      'Sign-in uses the same flow as desktop. Decrypting files asks for the private key and is behind Face ID.',
    ],
  },
};
