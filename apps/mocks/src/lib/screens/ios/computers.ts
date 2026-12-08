import * as f from '../../model/format';
import { store } from '../../model/store.svelte';
import { status } from '../../model/status';
import { iosPrimary, thisComputer } from '../../model/platform';
import { existingBackups } from '../../model/fixtures';
import type { Computer, Destination } from '../../model/types';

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

/**
 * The computers a destination has for this account. Backblaze lists the whole
 * account; the own-server fixture has two of them (mock: whether a Glaze server
 * can list computers to the phone is an open question).
 */
export function computersFor(d: Destination): Computer[] {
  const all = accountComputers();
  if (d.kind === 'backblaze') return all;
  const names = existingBackups('glaze');
  return all.filter((c) => names.includes(c.name));
}

export const toneFor = (h: Computer['health']) =>
  h === 'protected' ? 'ok' : h === 'running' || h === 'seeding' ? 'busy' : h === 'attention' ? 'warn' : 'muted';

export const healthLabel = (h: Computer['health']) =>
  ({ protected: 'Backed up', running: 'Backing up', seeding: 'First backup', attention: 'Needs attention', paused: 'Paused', offline: 'Offline' })[h];

export const osIcon = (c: Computer) => (c.os === 'linux' && c.model.includes('Server') ? 'server' : c.os === 'windows' && !c.model.includes('Laptop') ? 'monitor' : c.model.includes('iMac') ? 'monitor' : 'laptop');

/** Status by shape, not only colour: each health state has its own glyph. */
export const glyphFor = (h: Computer['health']) =>
  ({ protected: 'check-circle', running: 'upload', seeding: 'upload', attention: 'alert-triangle', paused: 'pause-circle', offline: 'cloud-off' })[h];

/** "Updated 2 min ago": the phone shows snapshots, so say how old they are. */
export const updated = () => {
  const a = f.ago(store.lastChecked, store.now);
  return a === 'just now' ? 'Updated just now' : `Updated ${a}`;
};
