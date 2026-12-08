/**
 * The product model: what Glaze knows about, independent of any platform.
 *
 * Screens render this; platforms only change how it looks and is worded.
 * Shapes mirror the real client where one exists (hosts/hguids, exclude
 * rules, the inherit_backup_state flow, private encryption key), so the mocks
 * stay honest about what the engine can actually report.
 */

export type Platform = 'macos' | 'windows' | 'linux' | 'ios';
export type DesktopPlatform = Exclude<Platform, 'ios'>;

/** The one answer every surface leads with: "am I protected?" */
export type Health = 'protected' | 'running' | 'seeding' | 'attention' | 'paused' | 'offline';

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
  /**
   * 'cloud': iCloud Drive / iCloud Photos, whose files may be placeholders that
   * must be downloaded (within a local disk budget) before they can be read.
   * 'device-backup': encrypted iPhone/iPad backups the OS writes to this computer.
   */
  kind: 'home' | 'drive' | 'cloud' | 'device-backup';
  /** Display label, e.g. "Home" or "Photos SSD". */
  label: string;
  /** Segments under the user's home ('home') or the volume name ('drive'). */
  path: string[];
  bytes: number;
  files: number;
  included: boolean;
  connected: boolean;
  /** Only offered on these platforms (iCloud sources need macOS or iCloud for Windows). */
  platforms?: Platform[];
  /** One line on how this source is handled, shown under its name. */
  note?: string;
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
  /** Set when the issue belongs to one destination and goes away with it. */
  destination?: DestinationKind;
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
  server: 'production' | 'emulator';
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

/**
 * A prepared restore, as listed by `restoreinfo` on the client token.
 * Creating one is a website action today; downloading is all client API.
 */
export interface PreparedRestore {
  id: string;
  name: string;
  bytes: number;
  files: number;
  requested: Date;
  state: 'preparing' | 'ready' | 'downloading' | 'done';
  /** 0–100 while downloading. */
  progress: number;
  /** Accounts with a private passphrase get an encrypted zip unwrapped locally. */
  encrypted: boolean;
}

/** The iPhone backing up its own photos and chosen folders (experimental). */
export interface PhoneBackup {
  enabled: boolean;
  photos: boolean;
  /** Folders picked in the Files app, e.g. from iCloud Drive or a USB drive. */
  folders: string[];
  lastRun: Date | null;
  pending: number;
  /** A "Back Up Now" run is in progress. */
  running: boolean;
  /** 0–100 while running. */
  progress: number;
}

export type DestinationKind = 'glaze' | 'backblaze';
export type SecondFactor = 'totp' | 'sms';

/**
 * Where backups go. Screens read these capabilities and never test "is this
 * Backblaze?" (docs/apps/destinations.md). Fields after `readsPaths` are
 * presentation details, not capabilities.
 */
export interface Destination {
  kind: DestinationKind;
  /** "Home server", "Backblaze". */
  name: string;
  /** Glaze servers only. */
  url?: string;
  factors: SecondFactor[];
  /** Create account / forgot password live on the provider's website. */
  accountLinks: boolean;
  restore: 'direct' | 'web-request' | 'unavailable';
  licencePerBackup: boolean;
  /** Continue an old computer's backup. */
  adoptBackup: boolean;
  /** Does the server see file names. */
  readsPaths: boolean;
  /** Where "Create account" and "Forgot password" go, when accountLinks. */
  accountUrl?: string;
  /** Glaze servers: owner = exactly one account; replica = admin-provisioned. */
  mode?: 'owner' | 'replica';
  version?: string;
  /** SHA-256 of a self-signed certificate the person chose to trust. */
  fingerprint?: string;
}

/** What `GET /glaze/v1/info` answered, shown before anything secret is asked. */
export interface ServerInfo {
  url: string;
  name: string;
  version: string;
  fingerprint?: string;
  /** Plain http on localhost or a private network. */
  insecure?: boolean;
}
