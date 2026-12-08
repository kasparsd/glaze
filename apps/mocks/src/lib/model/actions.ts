import { store } from './store.svelte';
import { label, terms } from './platform';
import { HOUR } from './fixtures';
import type { Platform } from './types';
import type { Target } from '../screens/settings/panes';

/**
 * The glance surface's verbs, decided once. Each platform draws them its own
 * way (an NSMenu, a flyout plus context menu, a dbusmenu, notification
 * actions), but they never disagree about what to offer in which state.
 */
export interface Action {
  id: string;
  label: string;
  icon?: string;
  shortcut?: string;
  submenu?: Action[];
  run?: () => void;
  open?: Target;
  separatorBefore?: boolean;
}

export function pauseOptions(p: Platform): Action[] {
  const tomorrow = new Date(); tomorrow.setHours(24 + 8, 0, 0, 0);
  return [
    { id: 'p1', label: label(p, 'For 1 hour'), run: () => store.pause('user', HOUR) },
    { id: 'p8', label: label(p, 'For 8 hours'), run: () => store.pause('user', 8 * HOUR) },
    { id: 'pt', label: label(p, 'Until tomorrow'), run: () => store.pause('user', tomorrow.getTime() - Date.now()) },
    { id: 'pr', label: label(p, 'Until I resume'), run: () => store.pause('user', null) },
  ];
}

/** The single action the current state calls for. */
export function primaryAction(p: Platform): Action | null {
  const e = store.engine;
  if (!store.signedIn) return { id: 'signin', label: label(p, 'Sign in…'), icon: 'user', open: 'account' };
  if (e.phase === 'paused') return { id: 'resume', label: label(p, 'Resume backup'), icon: 'play', run: () => store.resume() };
  if (e.phase === 'offline') return { id: 'retry', label: label(p, 'Try again'), icon: 'refresh', run: () => store.goOnline() };
  if (store.issuesOn(p).length) return { id: 'issues', label: label(p, 'Review issues…'), icon: 'alert-triangle', open: 'overview' };
  if (e.phase === 'uploading') return null;
  return { id: 'backup', label: label(p, 'Back up now'), icon: 'upload', run: () => store.backUpNow() };
}

export function glanceActions(p: Platform): Action[] {
  const t = terms[p];
  const e = store.engine;
  const items: Action[] = [];
  const primary = primaryAction(p);
  if (primary) items.push(primary);
  if (store.signedIn && e.phase !== 'paused' && e.phase !== 'offline') {
    items.push({ id: 'pause', label: label(p, 'Pause backups'), icon: 'pause', submenu: pauseOptions(p) });
  }
  const ready = store.restores.filter((r) => r.state === 'ready').length;
  items.push(
    { id: 'open', label: label(p, 'Open Glaze'), icon: 'shield-check', open: 'overview', separatorBefore: true },
    { id: 'restore', label: label(p, ready ? `Restore files (${ready} ready)…` : 'Restore files…'), icon: 'history', open: 'restore' },
    { id: 'settings', label: t.settings, icon: 'settings', open: 'general', shortcut: p === 'macos' ? '⌘,' : undefined, separatorBefore: true },
    { id: 'quit', label: p === 'windows' ? 'Exit Glaze' : t.quit, icon: 'power', shortcut: p === 'macos' ? '⌘Q' : undefined },
  );
  return items;
}
