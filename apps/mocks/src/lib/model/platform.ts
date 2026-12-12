import { getContext, setContext } from 'svelte';
import type { BackupSource, Computer, DesktopPlatform, Platform } from './types';

/**
 * Platform presentation: names, paths and words differ per OS; the product
 * does not. Screens ask this module instead of branching on platform inline.
 */

const KEY = Symbol('platform');

export function providePlatform(p: Platform) {
  setContext(KEY, p);
}

export function usePlatform(): Platform {
  return getContext<Platform>(KEY) ?? 'macos';
}

export const platformNames: Record<Platform, string> = {
  macos: 'macOS',
  windows: 'Windows',
  linux: 'Linux',
  ios: 'iOS',
};

const thisComputers: Record<DesktopPlatform, Pick<Computer, 'id' | 'name' | 'model'>> = {
  macos: { id: 'h-this-mac', name: 'Mum’s MacBook', model: 'MacBook Pro 14″' },
  windows: { id: 'h-this-win', name: 'ALEX-LAPTOP', model: 'Surface Laptop 7' },
  linux: { id: 'h-this-linux', name: 'thinkpad', model: 'ThinkPad X1 · Fedora 43' },
};

export function thisComputer(p: DesktopPlatform) {
  return thisComputers[p];
}

/** The desktop computer the iOS app treats as "primary". */
export const iosPrimary: DesktopPlatform = 'macos';

export function sourcePath(p: Platform, s: BackupSource): string {
  if (s.kind === 'home') return homePath(p, []);
  const vol = s.path[0];
  switch (p) {
    case 'windows': return vol === 'Photos SSD' ? `E:\\ (${vol})` : `F:\\ (${vol})`;
    case 'linux': return `/run/media/alex/${vol}`;
    default: return `/Volumes/${vol}`;
  }
}

export function homePath(p: Platform, segments: string[]): string {
  switch (p) {
    case 'windows': return ['C:', 'Users', 'alex', ...segments].join('\\');
    case 'linux':
    case 'macos': return ['~', ...segments].join('/');
    default: return segments.join(' › ') || 'Home';
  }
}

interface Terms {
  settings: string;
  fileManager: string;
  trash: string;
  quit: string;
  folder: string;
  revealIn: string;
  mod: string;
  tray: string;
}

export const terms: Record<Platform, Terms> = {
  macos: {
    settings: 'Settings…', fileManager: 'Finder', trash: 'Trash', quit: 'Quit Glaze', folder: 'folder',
    revealIn: 'Show in Finder', mod: '⌘', tray: 'menu bar',
  },
  windows: {
    settings: 'Settings', fileManager: 'File Explorer', trash: 'Recycle Bin', quit: 'Exit', folder: 'folder',
    revealIn: 'Show in File Explorer', mod: 'Ctrl+', tray: 'system tray',
  },
  linux: {
    settings: 'Preferences', fileManager: 'Files', trash: 'Trash', quit: 'Quit', folder: 'folder',
    revealIn: 'Open Containing Folder', mod: 'Ctrl+', tray: 'top bar',
  },
  ios: {
    settings: 'Settings', fileManager: 'Files', trash: 'Recently Deleted', quit: '', folder: 'folder',
    revealIn: 'Show in Files', mod: '', tray: '',
  },
};

/**
 * The glance menu's buttons, in the macOS app's wording (MenuView.swift).
 * macOS uses Title Case; the other platforms use sentence case for the same
 * actions (client-apps.md, Copy and labels). The set is identical everywhere.
 */
export interface MenuLabels {
  setUp: string; start: string; starting: string; openPrivacy: string; resume: string;
  backUpNow: string; working: string; pause: string; restore: string; logs: string; quit: string;
  finishSetup: string; takeOver: string; chooseFolders: string; newKey: string; showKey: string;
}

const titleCase: MenuLabels = {
  setUp: 'Set Up Glaze…', start: 'Start Glaze Backups', starting: 'Starting…', openPrivacy: 'Allow Full Disk Access…',
  resume: 'Resume Backups', backUpNow: 'Back Up Now', working: 'Working…', pause: 'Pause Backups',
  restore: 'Restore Files…', logs: 'Open Logs…', quit: 'Quit Glaze',
  finishSetup: 'Finish Setting Up Glaze…', takeOver: 'Take Over Backup…', chooseFolders: 'Choose Folders…',
  newKey: 'New Recovery Key…', showKey: 'Show Recovery Key…',
};

const sentenceCase: MenuLabels = {
  setUp: 'Set up Glaze…', start: 'Start Glaze backups', starting: 'Starting…', openPrivacy: 'Open privacy settings…',
  resume: 'Resume backups', backUpNow: 'Back up now', working: 'Working…', pause: 'Pause backups',
  restore: 'Restore files…', logs: 'Open logs…', quit: 'Quit Glaze',
  finishSetup: 'Finish setting up Glaze…', takeOver: 'Take over backup…', chooseFolders: 'Choose folders…',
  newKey: 'New recovery key…', showKey: 'Show recovery key…',
};

export function menuLabels(p: Platform): MenuLabels {
  switch (p) {
    case 'macos': return titleCase;
    case 'windows': return { ...sentenceCase, quit: 'Exit Glaze' };
    case 'linux': return { ...sentenceCase, quit: 'Quit' };
    default: return sentenceCase;
  }
}

/** Wording is the macOS app's; the other platforms swap the OS words. */
export function osText(p: Platform, text: string): string {
  if (p === 'macos') return text;
  return text.replaceAll('new Mac', 'new computer').replaceAll('this Mac', 'this computer')
    .replaceAll('your menu bar', `your ${terms[p].tray}`).replaceAll('the Glaze menu', `the Glaze ${p === 'windows' ? 'tray menu' : 'menu'}`);
}

/** A title-case button label, in sentence case on Windows. */
export function buttonLabel(p: Platform, text: string): string {
  return p === 'windows' ? (text[0] + text.slice(1).toLowerCase()).replaceAll('glaze', 'Glaze') : text;
}

/** Folder paths are authored as on macOS; show each OS its own form. */
export function folderLabel(p: Platform, path: string): string {
  const vol = path.match(/^\/Volumes\/([^/]+)(\/.*)?$/);
  if (p === 'windows') {
    if (vol) return `E:\\${vol[1]}${(vol[2] ?? '').replaceAll('/', '\\')}`;
    return path.replace(/^~/, 'C:\\Users\\alex').replaceAll('/', '\\');
  }
  if (p === 'linux' && vol) return `/run/media/alex/${vol[1]}${vol[2] ?? ''}`;
  return path;
}
