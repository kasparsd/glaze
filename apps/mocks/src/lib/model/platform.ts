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
  macos: { id: 'h-this-mac', name: 'Alex’s MacBook Pro', model: 'MacBook Pro 14″' },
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
    case 'windows': return `${vol} (${vol === 'Photos SSD' ? 'E:' : 'F:'})`;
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

/** Rule patterns are authored in macOS form; show each OS its own paths. */
export function rulePattern(p: Platform, pattern: string): string {
  if (p === 'windows') {
    return pattern
      .replace('/Library/Caches/', '\\AppData\\Local\\Temp\\')
      .replace('/.Trash/', '\\$Recycle.Bin\\')
      .replace('/node_modules/', '\\node_modules\\')
      .replace('.iso, .dmg', '.iso, .vhdx');
  }
  if (p === 'linux') {
    return pattern
      .replace('/Library/Caches/', '/.cache/')
      .replace('/.Trash/', '/.local/share/Trash/')
      .replace('.iso, .dmg', '.iso, .img');
  }
  return pattern;
}

/** What a source is called on this platform (Windows has no "Home"). */
export function sourceLabel(p: Platform, s: BackupSource): string {
  if (s.kind === 'home' && p === 'windows') return 'Your user folder';
  return s.label;
}

const small = new Set(['a', 'an', 'and', 'as', 'at', 'but', 'by', 'for', 'in', 'of', 'on', 'or', 'the', 'to', 'up']);

/**
 * Button and menu labels: macOS uses title case ("Back Up Now"), everyone else
 * sentence case. Write labels in sentence case and pass them through this.
 */
export function label(p: Platform, text: string): string {
  if (p !== 'macos') return text;
  return text
    .split(' ')
    .map((w, i, all) => {
      const bare = w.toLowerCase();
      // "Back up" is a phrasal verb: "up" is capitalised there.
      const phrasal = bare === 'up' && all[i - 1]?.toLowerCase() === 'back';
      if (i > 0 && small.has(bare) && !phrasal) return bare;
      return w.charAt(0).toUpperCase() + w.slice(1);
    })
    .join(' ');
}
