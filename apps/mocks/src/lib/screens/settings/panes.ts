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
 * macOS splits settings like Mail does: app-wide tabs, and one Backups tab where everything that
 * belongs to a single backup lives. If removing a backup should take a setting with it, it goes there.
 */
export const macPanes = [
  { id: 'general', label: 'General', icon: 'settings' },
  { id: 'backups', label: 'Backups', icon: 'hard-drive' },
  { id: 'performance', label: 'Performance', icon: 'gauge' },
] as const;

export type PaneId = (typeof panes)[number]['id'] | (typeof macPanes)[number]['id'];

/** Where a pane id lands on macOS: the other platforms' account, folder and exclusion panes are all in Backups. */
export const macPane = (id: PaneId): (typeof macPanes)[number]['id'] =>
  id === 'general' || id === 'performance' ? id : 'backups';
