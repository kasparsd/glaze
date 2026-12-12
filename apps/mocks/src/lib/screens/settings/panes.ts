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
 * macOS mirrors the app (SettingsView.swift): Updates and License, then one row per backup, where
 * everything that belongs to that backup lives. Only what is built appears here.
 */
export const macPanes = [
  { id: 'updates', label: 'Updates', icon: 'download' },
  { id: 'license', label: 'License', icon: 'heart' },
] as const;

export type PaneId = (typeof panes)[number]['id'] | 'backups' | 'updates' | 'license';

/** Where a pane id lands on macOS: the other platforms' panes that it doesn't have show the backup. */
export const macPane = (id: PaneId): 'updates' | 'license' | 'backups' => (id === 'updates' || id === 'license' ? id : 'backups');
