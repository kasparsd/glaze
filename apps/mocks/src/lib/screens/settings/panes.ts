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

export type PaneId = (typeof panes)[number]['id'];
