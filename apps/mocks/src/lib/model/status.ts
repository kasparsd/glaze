import * as f from './format';
import { detailOf, headlines, symbols, tones, type Health, type Overall, type Tone } from './contract';
import { store } from './store.svelte';
import type { Platform } from './types';

export type { Tone } from './contract';

export interface Status {
  health: Health;
  tone: Tone;
  icon: string;
  headline: string;
  detail: string;
  /** 0–100 while a run is in progress (drives the iOS ring), else null. The macOS menu shows no progress bar. */
  progress: number | null;
}

/**
 * One sentence of product language per state, shared by every surface so the
 * menu bar, the settings window and the phone never disagree. The sentences
 * are the macOS app's (`Strings.swift`, via contract.ts); the two Future states
 * (first backup, offline) keep their design wording.
 */
export function status(p: Platform): Status {
  const e = store.engine;
  const o = store.overall(p);
  const now = store.now;
  const r = e.run;
  const progress = r && o.kind === 'backing-up' ? f.pct(r.bytesDone, r.bytesTotal) : null;
  const base = { health: o.kind, tone: tones[o.kind], icon: symbols[o.kind], headline: headlines[o.kind] } as const;

  if (o.kind === 'seeding') {
    const eta = f.duration((r!.bytesTotal - r!.bytesDone) / Math.max(1, r!.rate));
    return { ...base, detail: `${f.bytes(r!.bytesDone)} of ${f.bytes(r!.bytesTotal)} · about ${eta} left`, progress: f.pct(r!.bytesDone, r!.bytesTotal) };
  }
  if (o.kind === 'offline') {
    return { ...base, detail: `${f.count(e.pendingChanges)} changes saved locally · last backup ${f.ago(e.lastCompleted, now)}`, progress: null };
  }
  return { ...base, detail: detailOf(o as Overall, now.getTime()), progress };
}
