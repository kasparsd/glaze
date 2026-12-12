/** The Settings window's sections, in the order people need them. */
export const panes = [
  { id: 'general', label: 'General', icon: 'settings', tone: 'none' },
  { id: 'account', label: 'Account', icon: 'user', tone: 'busy' },
  { id: 'folders', label: 'Folders & Drives', icon: 'hard-drive', tone: 'busy' },
  { id: 'exclusions', label: 'Exclusions', icon: 'eye-off', tone: 'warn' },
  { id: 'performance', label: 'Performance', icon: 'gauge', tone: 'ok' },
  { id: 'activity', label: 'Activity', icon: 'list', tone: 'error' },
  { id: 'restore', label: 'Restore', icon: 'history', tone: 'busy' },
] as const;

/**
 * macOS: a sidebar with the app-wide panes, then one row per backup, where everything that belongs
 * to that backup lives. If removing a backup should take a setting with it, it goes there.
 */
export const macPanes = [
  { id: 'general', label: 'General', icon: 'settings', tone: 'none' },
  { id: 'performance', label: 'Performance', icon: 'gauge', tone: 'ok' },
  { id: 'activity', label: 'Activity', icon: 'list', tone: 'error' },
  // Built (Sparkle, docs/approach/app-updates.md); the three above are Future.
  { id: 'updates', label: 'Updates', icon: 'download', tone: 'none' },
  // Not built yet (docs/approach/licensing.md): the supporter license.
  { id: 'license', label: 'License', icon: 'heart', tone: 'none' },
] as const;

export type PaneId = (typeof panes)[number]['id'] | 'backups' | 'updates' | 'license';

/** Where a pane id lands on macOS: the other platforms' account, folder and exclusion panes belong to a backup. */
export const macPane = (id: PaneId): (typeof macPanes)[number]['id'] | 'backups' =>
  id === 'general' || id === 'performance' || id === 'activity' || id === 'updates' || id === 'license' ? id : 'backups';
