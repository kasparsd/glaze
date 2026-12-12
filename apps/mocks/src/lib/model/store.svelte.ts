import * as fx from './fixtures';
import { license, licenseScenarios } from './license.svelte';
import {
  backUpNowFinished, deriveOverall, fixtureReport, type ContractFixture, type Health, type Overall, type StatusReport,
} from './contract';
import type {
  Account, ActivityEvent, BackupSource, Computer, EngineState, ExcludeRule, FileNode, Issue,
  Platform, Settings,
} from './types';

const { MIN, HOUR, DAY, GB, MB, ago, ahead } = fx;

/**
 * Scenarios are the states a person actually lands in. The first thirteen are
 * the states the macOS app derives today (contract.ts, OverallState.swift);
 * every surface on every platform must answer "am I protected, and what should
 * I do?" in each of them. The last two are design-only (Future).
 */
export const scenarios = {
  'backed-up': { label: 'Backed up', future: false, blurb: 'Up to date. “Your files are backed up”, with the time of the last upload.' },
  'backing-up': { label: 'Backing up', future: false, blurb: 'The daemon is scanning or uploading; the subtitle counts the files left.' },
  paused: { label: 'Paused', future: false, blurb: 'Paused by the user (bzclient pause). One button resumes.' },
  'needs-attention': { label: 'Needs attention', future: false, blurb: 'A health condition other than “pending”; the first one is the subtitle.' },
  'full-disk-access': { label: 'Full Disk Access', future: false, blurb: 'Files can’t be read: macOS needs Full Disk Access. Opens the Full Disk Access page.' },
  'daemon-stopped': { label: 'Daemon stopped', future: false, blurb: 'The background daemon isn’t running. “Start Glaze Backups” installs the service.' },
  'not-set-up': { label: 'Not set up', future: false, blurb: 'No registered backup yet. “Set Up Glaze…” opens setup.' },
  backblaze: { label: 'Backblaze upload', future: false, blurb: 'Destination backblaze: “Uploaded to Backblaze”, never “backed up”.' },
  mixed: { label: 'Server + Backblaze', future: false, blurb: 'A Glaze server backup and a Backblaze upload side by side: “Backed up to your server · Uploaded to Backblaze”, with a blue (never green) badge.' },
  'first-backup': { label: 'First backup', future: false, blurb: 'Nothing has completed yet: “First backup in progress” with the files left. The engine reports it as pending progress; a legacy “no completed backup recorded” is progress too.' },
  'finish-setup': { label: 'Finish setup', future: false, blurb: 'Registered, but setup stopped before any folder was chosen. The primary action is “Finish Setting Up Glaze…”, which opens setup at the folders step.' },
  moved: { label: 'Moved to another Mac', future: false, blurb: 'The backup belongs to another Mac. “Take Over Backup…” runs `bzclient --profile N takeover`.' },
  'drive-absent': { label: 'Drive not connected', future: false, blurb: 'A recorded folder lives on an unplugged drive. A calm line, “Photos SSD not connected — will back up when plugged in”: still green, no warning. After the grace period the engine reports `drives`, a problem.' },
  seeding: { label: 'First backup (ETA)', future: true, blurb: 'Future: the implemented first-backup state plus bytes, an ETA and a progress bar. The app shows only the files left.' },
  multiple: { label: 'Several backups', future: true, blurb: 'Future: three backups to three places. Everything to a NAS at home, photos duplicated off-site, work documents to a Backblaze account. Manage them in Settings › Backups.' },
  offline: { label: 'Offline', future: true, blurb: 'Future: no network. The app has no offline state yet; a failed status read shows “Needs attention”.' },
  // The supporter license (docs/approach/licensing.md): built (LicenseView.swift). Backups read as “Backed up”; the menu line and Settings › License change.
  unregistered: { label: 'Unregistered', future: false, blurb: 'No license. The menu ends with “Unregistered · Support Glaze…” and Settings › License says so. Glaze works fully.' },
  supporter: { label: 'Supporter license', future: false, blurb: 'A valid Family license. The menu line is gone; Settings › License shows the plan, the end date and the name on it.' },
  'license-ended': { label: 'Supporter license ended', future: false, blurb: 'The license ran out. Same quiet marking as Unregistered; renewing removes it.' },
  'license-other-app': { label: 'License for another app', future: false, blurb: 'A valid license that doesn’t cover Glaze. Glaze stays unregistered and nothing else changes.' },
  'license-invalid': { label: 'License can’t be read', future: false, blurb: 'A pasted license whose signature doesn’t match. The pane says so and what to do.' },
  'license-entry-error': { label: 'Enter License, error', future: false, blurb: 'The Enter License field filled, and Add License couldn’t read the text: the reason shows under the field.' },
  'license-from-link': { label: 'License from a link, replacing', future: false, blurb: 'A glaze://license link was opened while another valid license is stored. Its text is in the Enter License field with “From the license link you opened. Add it to replace the current license?”. Nothing is replaced until Add License.' },
  'license-link-added': { label: 'License added from a link', future: false, blurb: 'A glaze://license link was opened with no license stored (or one that doesn’t count). It was added at once, and a line under the status says “License added from the link you opened.”.' },
  'license-check-up-to-date': { label: 'Check License, up to date', future: false, blurb: 'After Check License found nothing newer: “Up to date. Paid through 20 December 2027.” under the status. A newer license reads “License renewed through …”; a server that doesn’t answer or doesn’t know the license shows an error at the top.' },
  'license-replace': { label: 'Use a Different License…', future: false, blurb: 'The Enter License field shown over a stored license, with Cancel and Add License; adding replaces the current license.' },
  // Windows only: states of the WinUI Settings › License page that the macOS pane has no counterpart for.
  'license-ending-soon': { label: 'License ending soon (Windows)', future: false, pending: true, blurb: 'Windows only: a supporter license with under 30 days left. An informational bar offers Manage subscription…; the status card is unchanged.' },
  'license-check-failed': { label: 'Check license, no connection (Windows)', future: false, pending: true, blurb: 'Windows only: Check license couldn’t reach the license server. A closable error bar says so and that the license is unchanged.' },
} as const;

export type ScenarioId = keyof typeof scenarios;

/** The shape every scenario shares; `pending` marks the ones whose design is not built yet. */
export const scenarioInfo: Record<ScenarioId, { label: string; future: boolean; pending?: boolean; blurb: string }> = scenarios;

const idleCpu = () => Array.from({ length: 40 }, () => +(Math.random() * 0.4).toFixed(2));
const busyCpu = () => Array.from({ length: 40 }, () => +(6 + Math.random() * 9).toFixed(2));

/** The contract fixture behind a scenario. Future scenarios reuse a nearby real one. */
const fixtureOf = (id: ScenarioId): ContractFixture =>
  id === 'seeding' ? 'first-backup' : id === 'offline' || id in licenseScenarios ? 'backed-up' : (id as ContractFixture);

function engineFor(id: ScenarioId): EngineState {
  const base: EngineState = {
    phase: 'idle', run: null, pausedReason: null, pausedUntil: null,
    lastCompleted: ago(5 * MIN), pendingChanges: 0, cpu: idleCpu(), firstBackup: false,
  };
  switch (id) {
    case 'backing-up':
      return {
        ...base, phase: 'uploading', cpu: busyCpu(), lastCompleted: ago(3 * HOUR), pendingChanges: 45,
        run: {
          filesDone: 0, filesTotal: 45, bytesDone: 0, bytesTotal: 45 * 1.7 * MB, rate: 9 * MB,
          current: ['Pictures', '2026', 'IMG_5103.MOV'], deduped: 0,
        },
      };
    case 'seeding':
      return {
        ...base, phase: 'uploading', cpu: busyCpu(), lastCompleted: null, firstBackup: true,
        run: {
          filesDone: 61_028, filesTotal: 508_534, bytesDone: 141 * GB, bytesTotal: 1198 * GB, rate: 38 * MB,
          current: ['Documents', 'Writing', 'novel — chapter 11.docx'], deduped: 4_210,
        },
      };
    case 'first-backup':
      return {
        ...base, phase: 'uploading', cpu: busyCpu(), lastCompleted: null, pendingChanges: 45_345,
        run: { filesDone: 0, filesTotal: 45_345, bytesDone: 0, bytesTotal: 45_345 * 1.7 * MB, rate: 9 * MB, current: ['Documents', 'Writing', 'outline.md'], deduped: 0 },
      };
    case 'moved':
      return { ...base, lastCompleted: ago(9 * DAY) };
    case 'needs-attention':
      return { ...base, lastCompleted: ago(2 * DAY), pendingChanges: 45 };
    case 'full-disk-access':
      return { ...base, lastCompleted: ago(1 * HOUR), pendingChanges: 30_345 };
    case 'paused':
      return { ...base, phase: 'paused', pausedReason: 'user', lastCompleted: ago(3 * HOUR + 12 * MIN), pendingChanges: 87 };
    case 'offline':
      return { ...base, phase: 'offline', lastCompleted: ago(5 * HOUR), pendingChanges: 312 };
    case 'daemon-stopped':
      return { ...base, lastCompleted: ago(5 * HOUR) };
    default:
      return base;
  }
}

/** Issues for the Future Activity pane; the menu shows the report's health items instead. */
function issuesFor(id: ScenarioId): Issue[] {
  if (id === 'full-disk-access') return [{ ...fx.issueLibrary.fda }];
  if (id === 'needs-attention') return [fx.issueLibrary.drive, fx.issueLibrary.locked].map((i) => ({ ...i }));
  return [];
}

class MockStore {
  scenario = $state<ScenarioId>('backed-up');
  /** The `bzclient status --all --json` report; the single source of truth for state. */
  report = $state<StatusReport>(fixtureReport('backed-up'));
  engine = $state<EngineState>(engineFor('backed-up'));
  issues = $state<Issue[]>([]);
  /** The line under the menu's buttons: "Backups paused", or a red error. */
  message = $state<{ text: string; isError: boolean } | null>(null);
  /** A recovery key the user hasn’t confirmed saving. Memory only: shown again from the menu until confirmed. */
  pendingKey = $state<string | null>(null);
  /** A bzclient command is running (the app's `isWorking`): buttons read "Working…" and are disabled. */
  working = $state(false);
  sources = $state<BackupSource[]>(fx.sources());
  rules = $state<ExcludeRule[]>(fx.rules());
  /** Ids of default exclusions the person turned off. */
  keptDefaults = $state<string[]>([]);
  settings = $state<Settings>(fx.settings());
  account = $state<Account>(fx.account());
  activity = $state<ActivityEvent[]>(fx.activity());
  others = $state<Computer[]>(fx.otherComputers());
  tree = $state<FileNode>(fx.homeTree());
  /** Wall clock, ticked so relative times ("5 minutes ago") stay live. */
  now = $state(new Date());

  load(id: ScenarioId) {
    this.scenario = id;
    license.load(id);
    this.report = fixtureReport(fixtureOf(id), Date.now());
    this.engine = engineFor(id);
    this.issues = issuesFor(id);
    this.message = null;
    this.working = false;
    this.pendingKey = null;
    this.sources = fx.sources();
    if (id === 'needs-attention') {
      const photos = this.sources.find((s) => s.id === 's-photos')!;
      photos.connected = false;
      photos.lastSeen = ago(21 * DAY);
    }
    this.rules = fx.rules();
    this.keptDefaults = [];
    this.exclusionSets.clear();
    this.exclusionOwner = null;
    this.settings = fx.settings();
    this.settings.destination = id === 'backblaze' ? 'backblaze' : 'glaze';
    if (id === 'finish-setup') this.sources.forEach((s) => (s.included = false));
    this.account = fx.account();
    this.activity = fx.activity();
    this.others = fx.otherComputers();
  }

  private exclusionSets = new Map<string, { rules: ExcludeRule[]; kept: string[] }>();
  private exclusionOwner: string | null = null;

  /** Each backup has its own exclusions: swap that backup's list into `rules` / `keptDefaults`. */
  showExclusionsOf(name: string) {
    if (name === this.exclusionOwner) return;
    if (this.exclusionOwner !== null) {
      this.exclusionSets.set(this.exclusionOwner, { rules: this.rules, kept: this.keptDefaults });
      const next = this.exclusionSets.get(name);
      this.rules = next?.rules ?? fx.rules();
      this.keptDefaults = next?.kept ?? [];
    }
    this.exclusionOwner = name;
  }

  /** Visible issues for a platform (some issues only exist on one OS). */
  issuesOn(p: Platform) {
    return this.issues.filter((i) => !i.platforms || i.platforms.includes(p));
  }

  get future() {
    return scenarios[this.scenario].future;
  }

  /**
   * The state the app derives from the report. Full Disk Access is a macOS
   * concept: elsewhere the same unreadable files read as “Needs attention”.
   */
  overall(p: Platform): Overall | { kind: 'seeding' | 'offline' } {
    if (this.scenario === 'seeding' || this.scenario === 'offline') return { kind: this.scenario };
    const o = deriveOverall(this.report);
    if (o.kind === 'needs-full-disk-access' && p !== 'macos') {
      return { kind: 'needs-attention', reason: this.report.backups[0]?.health.find((h) => h.condition === 'unreadable')?.detail?.replace('Operation not permitted', 'Permission denied') ?? 'Some files can’t be read' };
    }
    return o;
  }

  health(p: Platform): Health {
    return this.overall(p).kind;
  }

  get signedIn() {
    return deriveOverall(this.report).kind !== 'not-set-up';
  }

  get isPaused() {
    return deriveOverall(this.report).kind === 'paused';
  }

  /** The app's `canAct`: Back Up Now and Pause need a backup and a running daemon. */
  get canAct() {
    const k = deriveOverall(this.report).kind;
    return !['not-set-up', 'daemon-stopped', 'needs-setup-finish', 'moved'].includes(k) && !this.working;
  }

  get anyBackblaze() {
    return this.report.backups.some((b) => b.registered && b.destination === 'backblaze');
  }

  /** A registered backup with no folders: nothing may start a daemon for it. */
  get incomplete() {
    return this.report.backups.some((b) => b.registered && b.sources.length === 0);
  }

  get updateNeeded() {
    return this.report.v > 1;
  }

  get protectedBytes() {
    return this.sources.filter((s) => s.included).reduce((n, s) => n + s.bytes, 0);
  }

  get protectedFiles() {
    return this.sources.filter((s) => s.included).reduce((n, s) => n + s.files, 0);
  }

  // ── actions (each one is a bzclient command in the app) ────────────────

  /** `bzclient backup --all` */
  backUpNow() {
    if (!this.canAct) return;
    const b = this.report.backups[0];
    const files = Math.max(b.pending, 24);
    this.working = true;
    this.message = null;
    this.report.daemon.state = 'uploading';
    b.pending = files;
    this.engine.phase = 'uploading';
    this.engine.run = {
      filesDone: 0, filesTotal: files, bytesDone: 0, bytesTotal: files * 1.7 * MB, rate: 9 * MB,
      current: ['Documents', 'Writing', 'novel — chapter 12.docx'], deduped: 0,
    };
  }

  /** `bzclient pause` / `bzclient resume` */
  togglePause() {
    if (!this.canAct) return;
    const d = this.report.daemon;
    const pausing = !this.isPaused;
    d.paused = pausing;
    d.state = pausing ? 'paused' : 'idle';
    this.engine.phase = pausing ? 'paused' : 'idle';
    this.engine.pausedReason = pausing ? 'user' : null;
    this.message = { text: pausing ? 'Backups paused' : 'Backups resumed', isError: false };
  }

  /** `bzclient service install`: (re)starts the background daemon. */
  startService() {
    if (this.working) return;
    // Never start a daemon for a backup with no folders: the menu routes to finishing setup instead.
    if (this.incomplete) { this.message = { text: 'Choose the folders to back up first.', isError: false }; return; }
    const d = this.report.daemon;
    d.running = true; d.pid = 4242; d.state = 'idle'; d.paused = false;
    this.message = { text: 'Backups started', isError: false };
  }

  /** `bzclient --profile N takeover` */
  takeOver() {
    const b = this.report.backups[0];
    b.health = b.health.filter((h) => h.condition !== 'moved');
    this.message = { text: `This Mac now owns ${b.name}`, isError: false };
  }

  /** Design: `bzclient --profile N remove`. Uploaded files stay on the server. */
  removeBackup(name: string) {
    this.report.backups = this.report.backups.filter((b) => b.name !== name);
    this.message = null;
  }

  /** Design: a backup added to the ones already there. */
  addBackup(b: { name: string; destination: 'glaze' | 'backblaze'; server: string; account: string; sources: string[] }) {
    const glaze = b.destination === 'glaze';
    this.report.backups.push({
      name: b.name, registered: true, server: glaze ? b.server : null, account: b.account, destination: b.destination,
      recovery: glaze ? 'ready' : 'unsupported', sources: b.sources, files: 0, uploaded: 0, pending: 0, rejected: 0,
      last_backup_at: null, health: [],
    });
  }

  /** The user confirmed they saved the key. */
  confirmKey() { this.pendingKey = null; }

  /** Setup finished (or folders changed): the backup now has folders. */
  foldersSaved(folders: string[], name?: string) {
    const b = this.report.backups.find((x) => x.name === name) ?? this.report.backups[0];
    b.sources = folders;
    if (this.report.daemon.state === 'stopped') { const d = this.report.daemon; d.running = true; d.pid = 4242; d.state = 'idle'; }
  }

  /** Restore Files…: macOS opens the restore window (restore.svelte.ts); the other mocks have no browser yet. */
  restoreFile() {
    this.message = { text: 'Opens the Restore Files window', isError: false };
  }

  /** Open Logs…: opens daemon.log in the default app. */
  openLogs() {
    this.message = { text: 'Opened ~/.bzclient/daemon.log', isError: false };
  }

  /** The setup flow finished: the app refreshes status and now shows a registered backup. */
  completeSetup(destination: 'glaze' | 'backblaze') {
    this.load(destination === 'backblaze' ? 'backblaze' : 'backing-up');
    this.message = null;
  }

  /** Future (Settings window): not in the app yet. */
  signOut() {
    this.load('not-set-up');
  }

  resolve(id: string) {
    this.issues = this.issues.filter((i) => i.id !== id);
    if (id === 'drive') {
      const photos = this.sources.find((s) => s.id === 's-photos');
      if (photos) { photos.connected = true; photos.lastSeen = new Date(); }
    }
  }

  toggleDefault(id: string) {
    this.keptDefaults = this.keptDefaults.includes(id) ? this.keptDefaults.filter((k) => k !== id) : [...this.keptDefaults, id];
  }

  /** A new exclusion of the person's own. A file type gets its dot if typed without one. */
  addRule(kind: ExcludeRule['kind'], input: string) {
    let pattern = input.trim().toLowerCase().replace(/^\*/, '');
    if (!pattern) return;
    if (kind === 'type' && !pattern.startsWith('.')) pattern = `.${pattern}`;
    if (this.rules.some((r) => r.kind === kind && r.pattern === pattern)) return;
    const label = kind === 'type' ? `${pattern.slice(1).toUpperCase()} files` : pattern;
    this.rules.push({ id: `r-${kind}-${pattern}`, label, kind, pattern, enabled: true });
  }

  toggleRule(id: string) {
    const r = this.rules.find((r) => r.id === id);
    if (r) r.enabled = !r.enabled;
  }

  toggleSource(id: string) {
    const s = this.sources.find((s) => s.id === id);
    if (s) s.included = !s.included;
  }

  /** One simulation step: called about once a second by the gallery. */
  tick() {
    this.now = new Date();
    const e = this.engine;
    const sample = e.phase === 'uploading' ? 5 + Math.random() * 10 : Math.random() * 0.4;
    e.cpu = [...e.cpu.slice(1), +sample.toFixed(2)];

    if (e.phase !== 'uploading' || !e.run) return;
    const r = e.run;
    const step = e.firstBackup ? 37 : Math.max(1, Math.round(r.filesTotal / 30));
    r.filesDone = Math.min(r.filesTotal, r.filesDone + step);
    r.bytesDone = Math.min(r.bytesTotal, r.bytesDone + (e.firstBackup ? r.rate : r.bytesTotal / 30));
    r.deduped += Math.random() < 0.3 ? 1 : 0;
    r.rate = r.rate * (0.92 + Math.random() * 0.16);
    if (r.filesDone >= r.filesTotal) this.finishRun();
  }

  private finishRun() {
    const e = this.engine;
    const r = e.run!;
    this.activity = [
      {
        id: `a${Date.now()}`, at: new Date(), kind: 'backup',
        title: `Backed up ${r.filesTotal.toLocaleString()} changed files`,
        detail: `${(r.bytesTotal / MB).toFixed(0)} MB · ${r.deduped} already on server`,
      },
      ...this.activity,
    ];
    e.phase = 'idle';
    e.run = null;
    e.pendingChanges = 0;
    e.lastCompleted = new Date();
    e.firstBackup = false;
    // The daemon goes idle; the pass uploaded everything that was waiting.
    const b = this.report.backups[0];
    if (b) {
      b.uploaded = b.files;
      b.pending = 0;
      b.last_backup_at = Math.floor(Date.now() / 1000);
      b.health = b.health.filter((h) => h.condition !== 'pending' && h.condition !== 'stale');
    }
    if (this.report.daemon.state === 'uploading') this.report.daemon.state = 'idle';
    if (this.working) {
      this.working = false;
      this.message = { text: backUpNowFinished(this.anyBackblaze), isError: false };
    }
  }
}

export const store = new MockStore();
export { GB };
