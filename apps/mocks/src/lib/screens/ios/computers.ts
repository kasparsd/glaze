import { store } from '../../model/store.svelte';
import { status } from '../../model/status';
import { headlines, tones } from '../../model/contract';
import { iosPrimary, thisComputer } from '../../model/platform';
import type { Computer } from '../../model/types';

/**
 * On iOS there is no "this computer": the phone watches the account's
 * computers. The primary one follows the live scenario; the rest are fixtures.
 * Design only: there is no iOS app yet.
 */
export function accountComputers(): Computer[] {
  const s = status(iosPrimary);
  const primary: Computer = {
    ...thisComputer(iosPrimary), os: iosPrimary, isThis: false,
    lastBackup: store.engine.lastCompleted,
    health: s.health,
    files: store.protectedFiles, bytes: store.protectedBytes,
  };
  return [primary, ...store.others];
}

export const toneFor = (h: Computer['health']) => tones[h];

/** The same state names and headlines as the macOS menu. */
export const healthLabel = (h: Computer['health']) => headlines[h];

/** Both “Needs attention” kinds raise the tab badge and the widget warning. */
export const isAttention = (h: Computer['health']) => h === 'needs-attention' || h === 'needs-full-disk-access';

export const osIcon = (c: Computer) => (c.os === 'linux' && c.model.includes('Server') ? 'server' : c.os === 'windows' && !c.model.includes('Laptop') ? 'monitor' : c.model.includes('iMac') ? 'monitor' : 'laptop');
