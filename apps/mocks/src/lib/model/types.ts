/**
 * The product model: what Glaze knows about, independent of any platform.
 *
 * Screens render this; platforms only change how it looks and is worded.
 * The state model is `contract.ts` (the `status --all --json` contract and the
 * states the macOS app derives from it). Everything else here (exclusions,
 * versions, performance, activity) is design that the implementation does not
 * have yet, and is marked Future in the gallery.
 */

import type { Health } from './contract';
export type { Health } from './contract';

export type Platform = 'macos' | 'windows' | 'linux' | 'ios';
export type DesktopPlatform = Exclude<Platform, 'ios'>;

export type PauseReason = 'user' | 'battery' | 'metered' | 'schedule';

export interface BackupRun {
  filesDone: number;
  filesTotal: number;
  bytesDone: number;
  bytesTotal: number;
  /** Bytes per second, smoothed. */
  rate: number;
  /** Path segments relative to home of the file being uploaded. */
  current: string[];
  /** Files skipped because the server already had the content (dedup). */
  deduped: number;
}

export interface EngineState {
  phase: 'idle' | 'uploading' | 'paused' | 'offline';
  run: BackupRun | null;
  pausedReason: PauseReason | null;
  pausedUntil: Date | null;
  lastCompleted: Date | null;
  /** Changes noticed by the file watcher and queued for the next upload. */
  pendingChanges: number;
  /** Recent CPU samples, percent of one core. Our differentiator: keep it near zero. */
  cpu: number[];
  firstBackup: boolean;
}

export interface Computer {
  id: string;
  name: string;
  os: DesktopPlatform;
  model: string;
  isThis: boolean;
  lastBackup: Date | null;
  health: Health;
  files: number;
  bytes: number;
}

export interface BackupSource {
  id: string;
  kind: 'home' | 'drive';
  /** Display label, e.g. "Home" or "Photos SSD". */
  label: string;
  /** Segments under the user's home ('home') or the volume name ('drive'). */
  path: string[];
  bytes: number;
  files: number;
  included: boolean;
  connected: boolean;
  /** For drives: last time the engine saw it mounted. */
  lastSeen: Date | null;
}

export interface ExcludeRule {
  id: string;
  label: string;
  /** Human-readable predicate, matching the bzexcluderules shape. */
  pattern: string;
  enabled: boolean;
  builtin: boolean;
  /** Space the rule keeps out of the backup. */
  bytes: number;
}

export type IssueAction =
  | 'grant-access'
  | 'connect-drive'
  | 'view-files'
  | 'retry'
  | 'renew'
  | 'open-settings';

export interface Issue {
  id: string;
  severity: 'warning' | 'error' | 'info';
  title: string;
  detail: string;
  action: { label: string; kind: IssueAction } | null;
  /** Only shown on these platforms (e.g. Full Disk Access is macOS-only). */
  platforms?: Platform[];
}

export interface ActivityEvent {
  id: string;
  at: Date;
  kind: 'backup' | 'restore' | 'issue' | 'settings' | 'drive';
  title: string;
  detail: string;
}

export type Performance = 'gentle' | 'balanced' | 'fast';
export type Schedule = 'continuous' | 'daily' | 'manual';

export interface Settings {
  performance: Performance;
  pauseOnBattery: boolean;
  pauseOnMetered: boolean;
  /** Upload limit in Mbit/s; null means no limit. */
  bandwidthLimit: number | null;
  schedule: Schedule;
  notifyOnIssues: boolean;
  notifyOnComplete: boolean;
  notifyStale: boolean;
  launchAtLogin: boolean;
  /** Where backups go (docs/approach/macos-app.md: destination glaze | backblaze). */
  destination: 'glaze' | 'backblaze';
}

export interface Account {
  email: string;
  plan: string;
  retention: '30 days' | '1 year' | 'Forever';
  renews: Date;
  encryption: 'standard' | 'private-key';
}

export interface FileVersion {
  id: string;
  at: Date;
  bytes: number;
}

export interface FileNode {
  name: string;
  kind: 'folder' | 'file';
  bytes?: number;
  modified?: Date;
  versions?: FileVersion[];
  children?: FileNode[];
  /** Deleted locally, still restorable from the backup. */
  deleted?: boolean;
}
