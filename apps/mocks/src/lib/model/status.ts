import * as f from './format';
import { store } from './store.svelte';
import type { Health, Platform } from './types';

export type Tone = 'ok' | 'busy' | 'warn' | 'error' | 'muted';

export interface Status {
  health: Health | 'signed-out';
  tone: Tone;
  icon: string;
  headline: string;
  detail: string;
  /** 0–100 when a run is in progress. */
  progress: number | null;
}

/**
 * One sentence of product language per state, shared by every surface so the
 * menu bar, the settings window and the phone never disagree.
 */
export function status(p: Platform): Status {
  const e = store.engine;
  const now = store.now;
  const h = store.health(p);
  const r = e.run;
  const progress = r ? f.pct(r.bytesDone, r.bytesTotal) : null;
  const eta = r ? f.duration((r.bytesTotal - r.bytesDone) / Math.max(1, r.rate)) : '';

  switch (h) {
    case 'signed-out':
      return { health: h, tone: 'muted', icon: 'user', headline: 'Not backing up', detail: 'Sign in to start protecting this computer.', progress: null };
    case 'protected':
      return { health: h, tone: 'ok', icon: 'check-circle', headline: 'Backed up', detail: `Everything up to date · ${f.ago(e.lastCompleted, now)}`, progress: null };
    case 'running':
      return { health: h, tone: 'busy', icon: 'upload', headline: 'Backing up', detail: `${f.count(r!.filesTotal - r!.filesDone)} files left · about ${eta}`, progress };
    case 'seeding':
      return { health: h, tone: 'busy', icon: 'upload', headline: 'First backup in progress', detail: `${f.bytes(r!.bytesDone)} of ${f.bytes(r!.bytesTotal)} · about ${eta} left`, progress };
    case 'attention': {
      const list = store.issuesOn(p);
      const dest = list.length === 1 ? list[0] : null;
      // A lone destination problem says what it is; an unreachable server is not "offline".
      if (dest?.destination) {
        return {
          health: h, tone: dest.severity === 'error' ? 'error' : 'warn',
          icon: dest.id === 'server-unreachable' ? 'cloud-off' : 'alert-triangle',
          headline: dest.title, detail: `Last backup ${f.ago(e.lastCompleted, now)}`, progress: null,
        };
      }
      const n = list.length;
      return { health: h, tone: 'warn', icon: 'alert-triangle', headline: `${n} ${n === 1 ? 'thing needs' : 'things need'} attention`, detail: `Last backup ${f.ago(e.lastCompleted, now)}`, progress: null };
    }
    case 'paused': {
      const why = e.pausedReason === 'battery' ? 'On battery power' : e.pausedReason === 'metered' ? 'On a metered network' : e.pausedUntil ? `Resumes in ${f.until(e.pausedUntil, now)}` : 'Paused by you';
      return { health: h, tone: 'muted', icon: 'pause-circle', headline: 'Backup paused', detail: `${why} · ${f.count(e.pendingChanges)} changes waiting`, progress };
    }
    case 'offline':
      return { health: h, tone: 'muted', icon: 'cloud-off', headline: 'Waiting for network', detail: `${f.count(e.pendingChanges)} changes saved locally · last backup ${f.ago(e.lastCompleted, now)}`, progress: null };
  }
}
