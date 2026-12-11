/**
 * The JSON contract between the app and the CLI/daemon, and the state the
 * macOS app derives from it. The mocks follow the implementation, not the
 * other way round:
 *
 *   - docs/approach/macos-app.md        the `status --all --json` and `signin --json` contract
 *   - apps/glaze-macos/Sources/GlazeCore/Models.swift         the decoded shapes
 *   - apps/glaze-macos/Sources/GlazeCore/OverallState.swift   `deriveOverall`
 *   - apps/glaze-macos/Sources/GlazeCore/Strings.swift        every sentence below
 *
 * Field names are the JSON field names (snake_case), so a fixture here can be
 * pasted next to the real `bzclient status --all --json` output.
 */

export type DaemonState = 'stopped' | 'idle' | 'scanning' | 'uploading' | 'paused';

/** Where a backup goes. `backblaze` is experimental and runs alongside the Backblaze app. */
export type DestinationKind = 'glaze' | 'backblaze';

export type RecoveryState = 'ready' | 'not_set_up' | 'unsupported' | 'unregistered';

/** The conditions `status --check` can report (packages/bzengine HEALTH_CONDITIONS). Empty list = healthy. */
export type HealthCondition =
  | 'unregistered' | 'recovery' | 'catalog' | 'unverified' | 'stale' | 'pending' | 'rejected' | 'unreadable' | 'drives'
  | 'moved' | 'full_disk_access' | 'drive_absent' | 'bzdone';

/** The engine's own verdict on an entry. Older engines don't send it: the app then classifies by name. */
export type HealthKind = 'problem' | 'progress' | 'info';

export interface HealthItem {
  condition: HealthCondition | (string & {});
  detail?: string | null;
  kind?: HealthKind | (string & {});
}

/** A recorded folder that isn't there now (an unplugged drive). */
export interface AbsentSource {
  path: string;
  /** A friendly volume name; can be the path itself. */
  label: string | null;
  since: number | null;
}

export interface DaemonInfo {
  running: boolean;
  pid: number | null;
  state: DaemonState;
  paused: boolean;
  started_at: number | null;
  last_error: string | null;
}

export interface BackupStatus {
  name: string;
  registered: boolean;
  server: string | null;
  /** The email signed in with, to tell several accounts apart. */
  account?: string | null;
  destination: DestinationKind;
  recovery: RecoveryState;
  sources: string[];
  files: number;
  uploaded: number;
  pending: number;
  rejected: number;
  /** Files deleted from the Mac whose backed-up versions are kept; also counted in `files` and `uploaded`. Absent from older engines. */
  deleted?: number;
  /** Epoch seconds of the last completed upload, or null. */
  last_backup_at: number | null;
  /** Epoch seconds of the last pass that finished with nothing left to do; absent from older engines. */
  last_complete_pass_at?: number | null;
  absent_sources?: AbsentSource[];
  health: HealthItem[];
}

export interface StatusReport {
  /** Contract version. The app understands 1; a larger one shows an “Update Glaze” note. */
  v: number;
  daemon: DaemonInfo;
  backups: BackupStatus[];
}

// ── Derived state: the one-glance answer to "am I protected?" ───────────────

export type Overall =
  | { kind: 'backed-up'; lastBackupAt: number | null }
  | { kind: 'backing-up'; filesLeft: number }
  /** Nothing has completed yet: “First backup in progress”. */
  | { kind: 'first-backup'; filesLeft: number }
  | { kind: 'paused' }
  /** A Glaze server backup plus a Backblaze upload: never green. */
  | { kind: 'backed-up-and-uploaded'; lastBackupAt: number | null; lastUploadAt: number | null }
  | { kind: 'moved'; backup: string }
  /** Registered, but setup stopped before any folder was chosen. */
  | { kind: 'needs-setup-finish'; backup: string }
  /** Every upload is to Backblaze, where restore is unverified: never shown as "backed up". */
  | { kind: 'uploaded-to-backblaze'; lastUploadAt: number | null }
  | { kind: 'needs-full-disk-access' }
  | { kind: 'needs-attention'; reason: string }
  | { kind: 'not-set-up' }
  | { kind: 'daemon-stopped' };

export type OverallKind = Overall['kind'];

/** Design-only states the implementation does not have yet (see Future in the gallery). */
export type FutureKind = 'seeding' | 'offline';

/** Everything a surface can show. */
export type Health = OverallKind | FutureKind;

/** Mirrors HealthProblem.kind in Models.swift. The engine's `kind` wins when it sends one; unknown conditions are problems. */
type ConditionKind = 'progress' | 'informational' | 'not-set-up' | 'problem';
function conditionKind(h: HealthItem): ConditionKind {
  if (h.condition === 'unregistered') return 'not-set-up';
  switch (h.kind) {
    case 'problem': return 'problem';
    case 'progress': return 'progress';
    case 'info': return 'informational';
  }
  switch (h.condition) {
    case 'pending': return 'progress';
    case 'unverified': case 'drive_absent': return 'informational';
    default: return 'problem'; // stale, rejected, unreadable, moved, full_disk_access, drives, recovery, catalog, unknown
  }
}
const isProblem = (h: HealthItem) => conditionKind(h) === 'problem';
const isMoved = (h: HealthItem) => h.condition === 'moved';
const isNoCompletedBackup = (h: HealthItem) =>
  h.condition === 'stale' && (h.detail ?? '').toLowerCase().includes('no completed backup recorded');
/** The engine's `full_disk_access`; the EPERM guess applies only to an older engine's `unreadable` (no `kind`). */
const isFullDiskAccess = (h: HealthItem) =>
  h.condition === 'full_disk_access'
  || (h.condition === 'unreadable' && !h.kind && /operation not permitted|eperm/i.test(h.detail ?? ''));
const leadingCount = (d?: string | null) => {
  const m = (d ?? '').trim().match(/^[\d,.]+/);
  return m ? Number(m[0].replace(/[^\d]/g, '')) : null;
};
const problemText = (h: HealthItem) => {
  if (h.condition === 'recovery') return 'Recovery key not set up';
  if (h.condition === 'catalog' && !h.detail) return 'Recovery catalog not published';
  if (isMoved(h)) return 'This backup belongs to another Mac';
  if (h.condition === 'full_disk_access') return 'Glaze needs Full Disk Access';
  if (h.condition === 'unreadable' && !isFullDiskAccess(h)) {
    const n = leadingCount(h.detail);
    return n === null ? 'Some files couldn’t be read' : `${plural(n, 'file', 'files')} couldn’t be read`;
  }
  if (h.condition === 'rejected') {
    const n = leadingCount(h.detail);
    return n === null ? 'Some files couldn’t be uploaded' : `${plural(n, 'file', 'files')} couldn’t be uploaded`;
  }
  if (h.condition === 'stale') {
    if (isNoCompletedBackup(h)) return 'No completed backup yet';
    // The engine writes “last backup 2d0h ago >24h”.
    const m = /(\d+)d(\d+)h ago/.exec(h.detail ?? '');
    if (!m) return 'No recent backup';
    const hours = Number(m[1]) * 24 + Number(m[2]);
    return `No backup for ${hours < 48 ? plural(hours, 'hour', 'hours') : plural(Math.floor(hours / 24), 'day', 'days')}`;
  }
  return h.detail ? h.detail : h.condition.replaceAll('_', ' ');
};
const isRegistered = (b: BackupStatus) => b.registered && !b.health.some((h) => conditionKind(h) === 'not-set-up');
/** When the Mac was last known to be fully backed up: the engine's last complete pass, else the last upload (older engines). */
export const lastProtectedAt = (b: BackupStatus) => b.last_complete_pass_at ?? b.last_backup_at;
/** “No completed backup recorded” is progress while files wait or a backup runs. */
const problems = (b: BackupStatus, working = false) =>
  b.health.filter((h) => isProblem(h) && !(isNoCompletedBackup(h) && (b.pending > 0 || working) && lastProtectedAt(b) === null));
const hasPermissionProblem = (b: BackupStatus) => b.health.some(isFullDiskAccess);
const firstBackupInProgress = (b: BackupStatus, working: boolean) =>
  lastProtectedAt(b) === null && (b.pending > 0 || (working && b.health.some(isNoCompletedBackup)));

export function deriveOverall(report: StatusReport | null, fetchError: string | null = null): Overall {
  if (fetchError) return { kind: 'needs-attention', reason: fetchError };
  if (!report) return { kind: 'not-set-up' };
  const active = report.backups.filter(isRegistered);
  if (!active.length) return { kind: 'not-set-up' };

  const unfinished = active.find((b) => b.sources.length === 0);
  if (unfinished) return { kind: 'needs-setup-finish', backup: unfinished.name };
  const moved = active.find((b) => b.health.some(isMoved));
  if (moved) return { kind: 'moved', backup: moved.name };

  const d = report.daemon;
  if (d.running === false || d.state === 'stopped') return { kind: 'daemon-stopped' };
  if (d.paused || d.state === 'paused') return { kind: 'paused' };
  if (active.some(hasPermissionProblem)) return { kind: 'needs-full-disk-access' };

  const working = d.state === 'scanning' || d.state === 'uploading';
  const all = active.flatMap((b) => problems(b, working));
  if (all.length) {
    const extra = all.length - 1;
    return { kind: 'needs-attention', reason: extra > 0 ? `${problemText(all[0])} (and ${extra} more)` : problemText(all[0]) };
  }
  if (d.last_error) return { kind: 'needs-attention', reason: d.last_error };

  const pending = active.reduce((n, b) => n + b.pending, 0);
  if (active.some((b) => firstBackupInProgress(b, working))) return { kind: 'first-backup', filesLeft: pending };
  if (working) return { kind: 'backing-up', filesLeft: pending };

  const glaze = active.filter((b) => b.destination !== 'backblaze');
  const bb = active.filter((b) => b.destination === 'backblaze');
  const latest = (l: BackupStatus[]) => Math.max(0, ...l.map((b) => lastProtectedAt(b) ?? 0)) || null;
  // A Glaze backup that never completed isn't "backed up", whatever sits beside it.
  if (glaze.some((b) => lastProtectedAt(b) === null)) return { kind: 'first-backup', filesLeft: pending };
  // Green only when every registered backup is a Glaze destination (Backblaze restore is unverified).
  if (!bb.length) return { kind: 'backed-up', lastBackupAt: latest(glaze) };
  if (!glaze.length) return { kind: 'uploaded-to-backblaze', lastUploadAt: latest(bb) };
  return { kind: 'backed-up-and-uploaded', lastBackupAt: latest(glaze), lastUploadAt: latest(bb) };
}

// ── Wording (Strings.swift) ─────────────────────────────────────────────────

export const backblazeNote = 'Running alongside Backblaze (verification pending)';
export const backblazeStillProtects = 'Backblaze app still protects this Mac';
export const fullDiskAccessHint =
  'In Privacy & Security → Full Disk Access, turn on Glaze. If Glaze isn’t listed, click + and choose Glaze from Applications.';
export const recoveryKeyNotSavedTitle = 'Your recovery key hasn’t been saved yet';
export const recoveryKeyNotSavedDetail =
  'Without it you can’t restore your files on a new Mac. Cancel to go back to the key, or close now and find it under Show Recovery Key… in the Glaze menu until you’ve saved it.';
export const newRecoveryKeyTitle = 'Create a new recovery key?';
export const newRecoveryKeyDetail =
  'Your current recovery key will stop working as soon as the new one is created. The new key is shown once, so have somewhere ready to save it.';
export const newRecoveryKeyExplanation =
  'Your previous recovery key no longer works. Keep this one somewhere safe, like a password manager.';
export const menuBarHint = 'Find Glaze in the menu bar, at the top right of your screen.';
export const catalogRepublishPending =
  'The new key works, but Glaze couldn’t update your backup’s catalog yet. It will try again on the next backup.';
export const updateGlazeNote = 'This Mac’s backup engine is newer than Glaze. Update Glaze to see everything.';

export function count(n: number): string {
  return n.toLocaleString('en-US');
}

export function plural(n: number, one: string, many: string): string {
  return `${count(n)} ${n === 1 ? one : many}`;
}

/** "just now", "5 minutes ago", "yesterday", "3 days ago"… */
export function relativeTime(epochSeconds: number, nowMs: number): string {
  const s = Math.floor(nowMs / 1000 - epochSeconds);
  if (s < 60) return 'just now';
  const m = Math.floor(s / 60);
  if (m < 60) return m === 1 ? '1 minute ago' : `${m} minutes ago`;
  const h = Math.floor(m / 60);
  if (h < 24) return h === 1 ? '1 hour ago' : `${h} hours ago`;
  const d = Math.floor(h / 24);
  if (d === 1) return 'yesterday';
  if (d < 30) return `${d} days ago`;
  const mo = Math.floor(d / 30);
  if (mo < 12) return mo === 1 ? '1 month ago' : `${mo} months ago`;
  const y = Math.floor(d / 365);
  return y <= 1 ? '1 year ago' : `${y} years ago`;
}

export function lastBackup(at: number | null, nowMs: number): string {
  return at === null ? 'Not backed up yet' : `Backed up ${relativeTime(at, nowMs)}`;
}

export const filesLeft = (n: number) => `${plural(n, 'file', 'files')} left`;
export const pendingText = (n: number) => (n > 0 ? `${plural(n, 'file', 'files')} waiting` : null);

/** The headline of every state, including the design-only future ones. */
export const headlines: Record<Health, string> = {
  'backed-up': 'Your files are backed up',
  'backing-up': 'Backing up…',
  'first-backup': 'First backup in progress',
  'backed-up-and-uploaded': 'Backed up to your server',
  moved: 'This backup belongs to another Mac',
  'needs-setup-finish': 'Setup isn’t finished',
  paused: 'Backups are paused',
  'uploaded-to-backblaze': 'Uploaded to Backblaze',
  'needs-full-disk-access': 'Glaze needs Full Disk Access',
  'needs-attention': 'Needs attention',
  'not-set-up': 'Glaze isn\'t set up yet',
  'daemon-stopped': 'Glaze backups are stopped',
  seeding: 'First backup in progress',
  offline: 'Waiting for network',
};

export function detailOf(o: Overall, nowMs: number): string {
  switch (o.kind) {
    case 'backed-up': return lastBackup(o.lastBackupAt, nowMs);
    // The headline already says “Backing up…”: the subtitle adds the count, not the same words.
    case 'backing-up': return o.filesLeft > 0 ? filesLeft(o.filesLeft) : 'Looking for changes…';
    case 'first-backup': return o.filesLeft > 0 ? filesLeft(o.filesLeft) : 'Getting ready…';
    case 'backed-up-and-uploaded': {
      const up = o.lastUploadAt === null ? 'Uploaded to Backblaze' : `Uploaded to Backblaze ${relativeTime(o.lastUploadAt, nowMs)}`;
      return `${lastBackup(o.lastBackupAt, nowMs)} · ${up}`;
    }
    case 'moved': return 'Take over this backup to back up this Mac';
    case 'needs-setup-finish': return 'Choose the folders to back up to start';
    case 'paused': return 'Resume to keep your files protected';
    case 'uploaded-to-backblaze': {
      const when = o.lastUploadAt === null ? 'Nothing uploaded yet' : `Uploaded ${relativeTime(o.lastUploadAt, nowMs)}`;
      return `${when} · ${backblazeStillProtects}`;
    }
    case 'needs-full-disk-access': return 'Some of your files can\'t be read yet';
    case 'needs-attention': return o.reason;
    case 'not-set-up': return 'Sign in to start your first backup';
    case 'daemon-stopped': return 'Backups are not running.';
  }
}

/** The shape (SF Symbol in the app) each state uses; status never relies on colour alone. */
export const symbols: Record<Health, string> = {
  'backed-up': 'check-circle',
  'backing-up': 'upload',
  'first-backup': 'clock',
  'backed-up-and-uploaded': 'cloud',
  moved: 'refresh',
  'needs-setup-finish': 'list',
  paused: 'pause-circle',
  'uploaded-to-backblaze': 'info',
  'needs-full-disk-access': 'shield',
  'needs-attention': 'alert-triangle',
  'not-set-up': 'help-circle',
  'daemon-stopped': 'cloud-off',
  seeding: 'upload',
  offline: 'cloud-off',
};

export type Tone = 'ok' | 'busy' | 'warn' | 'error' | 'muted';

export const tones: Record<Health, Tone> = {
  'backed-up': 'ok',
  'backing-up': 'busy',
  'first-backup': 'busy',
  'backed-up-and-uploaded': 'busy',
  moved: 'warn',
  'needs-setup-finish': 'warn',
  paused: 'muted',
  'uploaded-to-backblaze': 'busy',
  'needs-full-disk-access': 'warn',
  'needs-attention': 'warn',
  'not-set-up': 'muted',
  'daemon-stopped': 'muted',
  seeding: 'busy',
  offline: 'muted',
};

/** A backup row in the menu: "Backed up 5 minutes ago · 45 files waiting" (Uploaded … for Backblaze). */
export function backupDetailLine(b: BackupStatus, nowMs: number): string {
  const base = lastBackup(lastProtectedAt(b), nowMs);
  return [b.destination === 'backblaze' ? base.replace('Not backed up yet', 'Nothing uploaded yet').replace('Backed up', 'Uploaded') : base, pendingText(b.pending)]
    .filter(Boolean)
    .join(' · ');
}

export const backupProblems = (b: BackupStatus, working = false) =>
  problems(b, working).map(problemText).map((t) => (b.destination === 'backblaze' ? t.replace(/^No (completed |recent )?backup/, 'No $1upload') : t));

/** The calm line for an unplugged drive. */
export const driveNotConnected = (name: string) => `${name} not connected — will back up when plugged in`;

const absentName = (a: AbsentSource) => {
  if (a.label && !a.label.startsWith('/')) return a.label;
  return a.path.split('/').filter(Boolean).pop() ?? a.path;
};

/** Unplugged drives within the grace period, as calm info lines. One that's been gone too long is a `drives` problem and isn't repeated. */
export const absentDriveTexts = (b: BackupStatus) => {
  const overdue = b.health.filter((h) => h.condition === 'drives').map((h) => h.detail ?? '').join(' ');
  return (b.absent_sources ?? []).map(absentName).filter((n) => !overdue.includes(n)).map(driveNotConnected);
};

/** What Back Up Now says when it finishes: never “Backup” for a Backblaze upload. */
export const backUpNowFinished = (anyBackblaze: boolean) => (anyBackblaze ? 'Upload finished' : 'Backup finished');

// ── Setup wording ───────────────────────────────────────────────────────────

export const glazeChoiceTitle = 'My Glaze server';
export const backblazeChoiceTitle = 'Backblaze (experimental — runs alongside the Backblaze app)';
export const serverPlaceholder = 'https://backup.example.com';
export const recoveryKeyExplanation =
  'Keep this somewhere safe, like a password manager. With your sign-in, it restores your files on a new Mac.';
export const setupDoneTitle = 'Glaze is backing up in the background.';
export const setupDoneTitleBackblaze = 'Glaze is uploading in the background.';
export const setupDoneDetailGlaze =
  'You can close this window. Glaze lives in your menu bar and tells you if anything needs attention.';
export const setupDoneDetailBackblaze =
  'Glaze runs alongside the Backblaze app. Your Backblaze backup keeps protecting this Mac while Glaze does its work.';

export function challengePrompt(type: string): string {
  switch (type) {
    case 'password': return 'Enter your password';
    case 'totp': return 'Enter the 6-digit code from your authenticator app';
    case 'sms': return 'We texted you a code';
    case 'email': return 'We emailed you a code';
    default: return 'Enter your verification code';
  }
}

export const badPasswordMessage = 'That password didn\'t work. Please try again.';
/** Design: shown above the code field. */
export const badCodeMessage = 'That code didn\'t work. Please try again.';
export const badServerMessage = 'Enter the address of your Glaze server, starting with https://';

/** "ABCD-EFGH-…" (8 groups) -> rows of groups: 8 groups read as 4 + 4, 6 as 3 + 3. */
export function recoveryKeyRows(key: string): string[][] {
  const groups = key.split('-').filter(Boolean);
  const per = groups.length <= 6 ? 3 : 4;
  const rows: string[][] = [];
  for (let i = 0; i < groups.length; i += per) rows.push(groups.slice(i, i + per));
  return rows;
}

/** Example recovery key: 32 base32 characters in 8 groups of 4 (docs/approach/recovery.md). */
export const exampleRecoveryKey = 'ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567';

/** An http(s) URL with a host, or null (SetupCoordinator.validateServerURL). */
export function validateServerURL(text: string): string | null {
  const t = text.trim();
  if (!t || t.includes(' ')) return null;
  try {
    const u = new URL(t);
    return (u.protocol === 'http:' || u.protocol === 'https:') && u.hostname ? t : null;
  } catch {
    return null;
  }
}

export function looksLikeEmail(text: string): boolean {
  const t = text.trim();
  const parts = t.split('@');
  return parts.length === 2 && parts[0].length > 0 && parts[1].includes('.') && !t.includes(' ');
}

// ── Fixtures in the contract's shape ────────────────────────────────────────
// The first seven mirror apps/glaze-macos/Sources/GlazeSnapshot/main.swift, so each one
// renders the same sentences as snapshots/<name>.png.

export type ContractFixture = 'backed-up' | 'backing-up' | 'paused' | 'needs-attention' | 'full-disk-access'
  | 'daemon-stopped' | 'not-set-up' | 'backblaze' | 'finish-setup' | 'mixed' | 'first-backup' | 'moved' | 'drive-absent' | 'multiple';

const HOME = ['/Users/me'];
const SERVER = 'https://backup.example.com';

const daemon = (over: Partial<DaemonInfo> = {}, nowS: number): DaemonInfo => ({
  running: true, pid: 4242, state: 'idle', paused: false, started_at: nowS - 86_400, last_error: null, ...over,
});

const backup = (over: Partial<BackupStatus>): BackupStatus => ({
  name: 'Mum\'s MacBook', registered: true, server: SERVER, destination: 'glaze', recovery: 'ready', sources: HOME,
  files: 120_345, uploaded: 120_345, pending: 0, rejected: 0, last_backup_at: null, health: [], ...over,
});

/** The status report for a fixture, with times relative to `nowMs`. */
export function fixtureReport(id: ContractFixture, nowMs = Date.now()): StatusReport {
  const now = Math.floor(nowMs / 1000);
  const ago = (s: number) => now - s;
  const wrap = (d: Partial<DaemonInfo>, backups: BackupStatus[]): StatusReport => ({ v: 1, daemon: daemon(d, now), backups });
  switch (id) {
    case 'backed-up':
      return wrap({}, [backup({ last_backup_at: ago(300) })]);
    case 'backing-up':
      return wrap({ state: 'uploading' }, [backup({
        uploaded: 120_300, pending: 45, last_backup_at: ago(3 * 3600),
        health: [{ condition: 'pending', detail: '45 files waiting', kind: 'progress' }],
      })]);
    case 'paused':
      return wrap({ state: 'paused', paused: true }, [backup({
        uploaded: 120_258, pending: 87, last_backup_at: ago(3 * 3600 + 720),
        health: [{ condition: 'pending', detail: '87 files waiting', kind: 'progress' }],
      })]);
    case 'needs-attention':
      return wrap({}, [backup({
        uploaded: 120_300, pending: 45, rejected: 3, last_backup_at: ago(2 * 86_400 + 600),
        health: [
          { condition: 'stale', detail: 'last backup 2d0h ago >24h', kind: 'problem' },
          { condition: 'rejected', detail: '3 file(s) rejected', kind: 'problem' },
          { condition: 'pending', detail: '45 files waiting', kind: 'progress' },
        ],
      })]);
    case 'full-disk-access':
      return wrap({}, [backup({
        uploaded: 90_000, pending: 30_345, last_backup_at: ago(3600),
        health: [
          { condition: 'full_disk_access', detail: 'macOS is blocking access to Mail and Photos', kind: 'problem' },
          { condition: 'pending', detail: '30,345 files waiting', kind: 'progress' },
        ],
      })]);
    case 'daemon-stopped':
      return wrap({ running: false, pid: null, state: 'stopped' }, [backup({ last_backup_at: ago(5 * 3600) })]);
    case 'not-set-up':
      return wrap({ running: false, pid: null, state: 'stopped' }, []);
    case 'finish-setup':
      return wrap({ running: false, pid: null, state: 'stopped' }, [backup({ sources: [], files: 0, uploaded: 0 })]);
    case 'multiple':
      // Everything to the NAS at home, photos duplicated off-site, documents also to Backblaze.
      return wrap({}, [
        backup({ name: 'Home NAS', server: 'https://nas.local', account: 'anna@example.com', last_backup_at: ago(300) }),
        backup({
          name: 'Photos offsite', server: 'https://backup.dads-house.net', account: 'anna@example.com',
          sources: ['/Users/me/Pictures', '/Volumes/Photos SSD'], files: 41_208, uploaded: 41_208, last_backup_at: ago(2 * 3600),
        }),
        backup({
          name: 'Work documents', destination: 'backblaze', recovery: 'unsupported', server: null, account: 'anna@work.example',
          sources: ['/Users/me/Documents'], files: 9_870, uploaded: 9_870, last_backup_at: ago(1500),
          health: [{ condition: 'unverified', detail: 'Backblaze destination: restore is unverified', kind: 'info' }],
        }),
      ]);
    case 'mixed':
      return wrap({}, [
        backup({ last_backup_at: ago(300) }),
        backup({
          name: 'Backblaze', destination: 'backblaze', recovery: 'unsupported', server: null, files: 98_000, uploaded: 98_000,
          last_backup_at: ago(1500), health: [{ condition: 'unverified', detail: 'Backblaze destination: restore is unverified', kind: 'info' }],
        }),
      ]);
    case 'first-backup':
      return wrap({ state: 'uploading' }, [backup({
        uploaded: 75_000, pending: 45_345, last_backup_at: null,
        health: [{ condition: 'pending', detail: 'first backup in progress: 45,345 files waiting', kind: 'progress' }],
      })]);
    case 'moved':
      return wrap({}, [backup({ last_backup_at: ago(9 * 86_400), health: [{ condition: 'moved', detail: 'this backup belongs to another Mac', kind: 'problem' }] })]);
    case 'drive-absent':
      return wrap({}, [backup({
        sources: [...HOME, '/Volumes/Photos SSD'], last_backup_at: ago(86_400), last_complete_pass_at: ago(600),
        absent_sources: [{ path: '/Volumes/Photos SSD', label: 'Photos SSD', since: ago(3 * 86_400) }],
        health: [{ condition: 'drive_absent', detail: 'Photos SSD not connected for 3d0h', kind: 'info' }],
      })]);
    case 'backblaze':
      return wrap({}, [backup({
        destination: 'backblaze', recovery: 'unsupported', server: null, files: 98_000, uploaded: 98_000, last_backup_at: ago(1500),
        health: [{ condition: 'unverified', detail: 'Backblaze destination: restore is unverified', kind: 'info' }],
      })]);
  }
}

// ── Several backups (design) ────────────────────────────────────────────────

/** Where a backup goes, in a few words. */
export const destinationName = (b: BackupStatus) =>
  b.destination === 'backblaze' ? 'Backblaze' : (b.server ?? '').replace(/^https?:\/\//, '').replace(/\/$/, '') || 'Glaze server';

const covers = (root: string, path: string) => path === root || path.startsWith(`${root}/`);

/** “Also in Photos offsite”: which other backups hold a folder, wholly or in part. Null if only this one does. */
export function alsoIn(path: string, others: BackupStatus[]): string | null {
  const whole = others.filter((o) => o.sources.some((s) => covers(s, path))).map((o) => o.name);
  const partly = others.filter((o) => !whole.includes(o.name) && o.sources.some((s) => covers(path, s))).map((o) => o.name);
  return [whole.length ? `Also in ${whole.join(', ')}` : null, partly.length ? `Partly in ${partly.join(', ')}` : null]
    .filter(Boolean).join(' · ') || null;
}

export const shortPath = (path: string) => (path === '/Users/me' ? 'Home folder' : path.replace(/^\/Users\/me/, '~'));
