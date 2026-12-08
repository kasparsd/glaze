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
  | 'unregistered' | 'recovery' | 'catalog' | 'unverified' | 'stale' | 'pending' | 'rejected' | 'unreadable' | 'drives';

export interface HealthItem {
  condition: HealthCondition | (string & {});
  detail?: string | null;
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
  destination: DestinationKind;
  recovery: RecoveryState;
  sources: string[];
  files: number;
  uploaded: number;
  pending: number;
  rejected: number;
  /** Epoch seconds of the last completed upload, or null. */
  last_backup_at: number | null;
  health: HealthItem[];
}

export interface StatusReport {
  v: 1;
  daemon: DaemonInfo;
  backups: BackupStatus[];
}

// ── Derived state: the one-glance answer to "am I protected?" ───────────────

export type Overall =
  | { kind: 'backed-up'; lastBackupAt: number | null }
  | { kind: 'backing-up'; filesLeft: number }
  | { kind: 'paused' }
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

/** Mirrors HealthProblem.kind in Models.swift: every HEALTH_CONDITIONS entry is classified. */
type ConditionKind = 'progress' | 'informational' | 'not-set-up' | 'problem';
function conditionKind(h: HealthItem): ConditionKind {
  switch (h.condition) {
    case 'pending': return 'progress';
    case 'unverified': return 'informational';
    // The engine reports `catalog` only when publication is overdue.
    case 'unregistered': return 'not-set-up';
    default: return 'problem'; // stale, rejected, unreadable, drives, recovery, and unknown ones
  }
}
const isProblem = (h: HealthItem) => conditionKind(h) === 'problem';
const problemText = (h: HealthItem) =>
  h.condition === 'recovery' ? 'Recovery key not set up'
  : h.condition === 'catalog' && !h.detail ? 'Recovery catalog not published'
  : h.detail ? h.detail : h.condition.replaceAll('_', ' ');
const isRegistered = (b: BackupStatus) => b.registered && !b.health.some((h) => conditionKind(h) === 'not-set-up');
const problems = (b: BackupStatus) => b.health.filter(isProblem);

/** Files Glaze can't read: macOS needs Full Disk Access granted. */
function hasPermissionProblem(b: BackupStatus) {
  return b.health.some((h) => {
    if (h.condition === 'unreadable') return true;
    const d = (h.detail ?? '').toLowerCase();
    return d.includes('permission') || d.includes('operation not permitted');
  });
}

export function deriveOverall(report: StatusReport | null, fetchError: string | null = null): Overall {
  if (fetchError) return { kind: 'needs-attention', reason: fetchError };
  if (!report) return { kind: 'not-set-up' };
  const active = report.backups.filter(isRegistered);
  if (!active.length) return { kind: 'not-set-up' };

  const d = report.daemon;
  if (d.running === false || d.state === 'stopped') return { kind: 'daemon-stopped' };
  if (d.paused || d.state === 'paused') return { kind: 'paused' };
  if (active.some(hasPermissionProblem)) return { kind: 'needs-full-disk-access' };

  const all = active.flatMap(problems);
  if (all.length) {
    const extra = all.length - 1;
    return { kind: 'needs-attention', reason: extra > 0 ? `${problemText(all[0])} (and ${extra} more)` : problemText(all[0]) };
  }
  if (d.last_error) return { kind: 'needs-attention', reason: d.last_error };

  if (d.state === 'scanning' || d.state === 'uploading') {
    return { kind: 'backing-up', filesLeft: active.reduce((n, b) => n + b.pending, 0) };
  }
  // Green only if a glaze-destination backup has uploaded; Backblaze restore is unverified.
  const bb = active.filter((b) => b.destination === 'backblaze');
  if (bb.length && !active.some((b) => b.destination !== 'backblaze' && b.last_backup_at !== null)) {
    const at = Math.max(0, ...bb.map((b) => b.last_backup_at ?? 0));
    return { kind: 'uploaded-to-backblaze', lastUploadAt: at || null };
  }
  const last = Math.max(0, ...active.map((b) => b.last_backup_at ?? 0));
  return { kind: 'backed-up', lastBackupAt: last || null };
}

// ── Wording (Strings.swift) ─────────────────────────────────────────────────

export const backblazeNote = 'Running alongside Backblaze (verification pending)';
export const backblazeStillProtects = 'Backblaze app still protects this Mac';
export const fullDiskAccessHint = 'Add Glaze (and bzclient) in Full Disk Access, then click Back Up Now.';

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
    case 'backing-up': return o.filesLeft > 0 ? `Backing up — ${filesLeft(o.filesLeft)}` : 'Backing up — looking for changes';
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
  const base = lastBackup(b.last_backup_at, nowMs);
  return [b.destination === 'backblaze' ? base.replace('Backed up', 'Uploaded') : base, pendingText(b.pending)]
    .filter(Boolean)
    .join(' · ');
}

export const backupProblems = (b: BackupStatus) => problems(b).map(problemText);

// ── Setup wording ───────────────────────────────────────────────────────────

export const glazeChoiceTitle = 'My Glaze server';
export const backblazeChoiceTitle = 'Backblaze (experimental — runs alongside the Backblaze app)';
export const serverPlaceholder = 'https://backup.example.com';
export const recoveryKeyExplanation =
  'Keep this somewhere safe, like a password manager. With your sign-in, it restores your files on a new Mac.';
export const setupDoneTitle = 'Glaze is backing up in the background.';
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
  | 'daemon-stopped' | 'not-set-up' | 'backblaze';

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
        health: [{ condition: 'pending', detail: '45 files waiting' }],
      })]);
    case 'paused':
      return wrap({ state: 'paused', paused: true }, [backup({
        uploaded: 120_258, pending: 87, last_backup_at: ago(3 * 3600 + 720),
        health: [{ condition: 'pending', detail: '87 files waiting' }],
      })]);
    case 'needs-attention':
      return wrap({}, [backup({
        uploaded: 120_300, pending: 45, rejected: 3, last_backup_at: ago(2 * 86_400 + 600),
        health: [
          { condition: 'stale', detail: 'last backup 2d0h ago >24h' },
          { condition: 'rejected', detail: '3 file(s) rejected' },
          { condition: 'pending', detail: '45 files waiting' },
        ],
      })]);
    case 'full-disk-access':
      return wrap({}, [backup({
        uploaded: 90_000, pending: 30_345, last_backup_at: ago(3600),
        health: [
          { condition: 'unreadable', detail: '1,204 files can\'t be read (Operation not permitted)' },
          { condition: 'pending', detail: '30,345 files waiting' },
        ],
      })]);
    case 'daemon-stopped':
      return wrap({ running: false, pid: null, state: 'stopped' }, [backup({ last_backup_at: ago(5 * 3600) })]);
    case 'not-set-up':
      return wrap({ running: false, pid: null, state: 'stopped' }, []);
    case 'backblaze':
      return wrap({}, [backup({
        destination: 'backblaze', recovery: 'unsupported', server: null, files: 98_000, uploaded: 98_000, last_backup_at: ago(1500),
        health: [{ condition: 'unverified', detail: 'Backblaze destination: restore is unverified' }],
      })]);
  }
}
