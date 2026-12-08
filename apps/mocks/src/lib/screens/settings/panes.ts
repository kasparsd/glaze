import type { Platform } from '../../model/types';

/**
 * Two homes, by intent:
 *  - pages: things you do (check status, restore, review) — the Glaze window;
 *  - panes: options you rarely change — Settings / Preferences.
 */
export const pages = [
  { id: 'overview', label: 'Overview', icon: 'shield-check', tone: 'ok' },
  { id: 'restore', label: 'Restore', icon: 'history', tone: 'busy' },
  { id: 'activity', label: 'Activity', icon: 'list', tone: 'none' },
] as const;

export const panes = [
  { id: 'general', label: 'General', icon: 'settings', tone: 'none' },
  { id: 'account', label: 'Destination', icon: 'user', tone: 'busy' },
  { id: 'folders', label: 'Folders & Drives', icon: 'hard-drive', tone: 'busy' },
  { id: 'exclusions', label: 'Exclusions', icon: 'eye-off', tone: 'warn' },
  { id: 'performance', label: 'Performance', icon: 'gauge', tone: 'ok' },
] as const;

export type PageId = (typeof pages)[number]['id'];
export type PaneId = (typeof panes)[number]['id'];
export type Target = PageId | PaneId;

/** The sidebar label for a pane on a platform: the Destination pane is "Backup destination" off macOS. */
export function paneLabel(p: Platform, id: PaneId): string {
  const base = panes.find((x) => x.id === id)!.label;
  return id === 'account' && p !== 'macos' ? 'Backup destination' : base;
}

export const isPage = (t: string): t is PageId => pages.some((p) => p.id === t);
