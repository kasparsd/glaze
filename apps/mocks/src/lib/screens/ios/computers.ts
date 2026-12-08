import { store } from '../../model/store.svelte';
import { status } from '../../model/status';
import { iosPrimary, thisComputer } from '../../model/platform';
import type { Computer } from '../../model/types';

/**
 * On iOS there is no "this computer": the phone watches the account's
 * computers. The primary one follows the live scenario; the rest are fixtures.
 */
export function accountComputers(): Computer[] {
  const s = status(iosPrimary);
  const primary: Computer = {
    ...thisComputer(iosPrimary), os: iosPrimary, isThis: false,
    lastBackup: store.engine.lastCompleted,
    health: s.health === 'signed-out' ? 'paused' : s.health,
    files: store.filesOn(iosPrimary), bytes: store.bytesOn(iosPrimary),
  };
  return [primary, ...store.others];
}

export const toneFor = (h: Computer['health']) =>
  h === 'protected' ? 'ok' : h === 'running' || h === 'seeding' ? 'busy' : h === 'attention' ? 'warn' : 'muted';

export const healthLabel = (h: Computer['health']) =>
  ({ protected: 'Backed up', running: 'Backing up', seeding: 'First backup', attention: 'Needs attention', paused: 'Paused', offline: 'Offline' })[h];

export const osIcon = (c: Computer) => (c.os === 'linux' && c.model.includes('Server') ? 'server' : c.os === 'windows' && !c.model.includes('Laptop') ? 'monitor' : c.model.includes('iMac') ? 'monitor' : 'laptop');
