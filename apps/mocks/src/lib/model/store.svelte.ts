import * as fx from './fixtures';
import type {
  Account, ActivityEvent, BackupSource, Computer, EngineState, ExcludeRule, FileNode, Health, Issue,
  PauseReason, PhoneBackup, Platform, PreparedRestore, Settings,
} from './types';

const { MIN, HOUR, DAY, GB, MB, ago, ahead } = fx;

/**
 * Scenarios are the states a person actually lands in. Every surface on every
 * platform must answer "am I protected, and what should I do?" in each one.
 */
export const scenarios = {
  protected: { label: 'Protected', blurb: 'Up to date, watching for changes, nearly zero CPU.' },
  running: { label: 'Backing up', blurb: 'An everyday incremental run after a burst of edits.' },
  seeding: { label: 'First backup', blurb: 'Day one: hundreds of GB to upload. Set expectations.' },
  attention: { label: 'Needs attention', blurb: 'A drive about to age out, plus each OS’s own problem: Full Disk Access, Controlled folder access, root-owned files.' },
  paused: { label: 'Paused', blurb: 'On battery. Make it obvious and easy to resume.' },
  offline: { label: 'Offline', blurb: 'No network. Changes queue up locally; nothing is lost.' },
  'signed-out': { label: 'Signed out', blurb: 'Fresh install: sign in from the menu bar or Settings.' },
} as const;

export type ScenarioId = keyof typeof scenarios;

const idleCpu = () => Array.from({ length: 40 }, () => +(Math.random() * 0.4).toFixed(2));
const busyCpu = () => Array.from({ length: 40 }, () => +(6 + Math.random() * 9).toFixed(2));

function engineFor(id: ScenarioId): EngineState {
  const base: EngineState = {
    phase: 'idle', run: null, pausedReason: null, pausedUntil: null,
    lastCompleted: ago(2 * MIN), pendingChanges: 0, cpu: idleCpu(), firstBackup: false,
  };
  switch (id) {
    case 'running':
      return {
        ...base, phase: 'uploading', cpu: busyCpu(), lastCompleted: ago(47 * MIN),
        run: {
          filesDone: 212, filesTotal: 1_204, bytesDone: 1.4 * GB, bytesTotal: 4.1 * GB, rate: 11.8 * MB,
          current: ['Pictures', '2026', 'IMG_5103.MOV'], deduped: 64,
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
    case 'attention':
      return { ...base, lastCompleted: ago(1 * HOUR), pendingChanges: 14_210 };
    case 'paused':
      return {
        ...base, phase: 'paused', pausedReason: 'battery', lastCompleted: ago(3 * HOUR + 12 * MIN),
        pendingChanges: 87,
      };
    case 'offline':
      return { ...base, phase: 'offline', lastCompleted: ago(5 * HOUR), pendingChanges: 312 };
    default:
      return base;
  }
}

function issuesFor(id: ScenarioId): Issue[] {
  if (id !== 'attention') return [];
  return ['fda', 'cfa', 'perms', 'inotify', 'drive'].map((k) => ({ ...fx.issueLibrary[k] }));
}

class MockStore {
  scenario = $state<ScenarioId>('protected');
  signedIn = $state(true);
  engine = $state<EngineState>(engineFor('protected'));
  issues = $state<Issue[]>([]);
  sources = $state<BackupSource[]>(fx.sources());
  rules = $state<ExcludeRule[]>(fx.rules());
  settings = $state<Settings>(fx.settings());
  account = $state<Account>(fx.account());
  activity = $state<ActivityEvent[]>(fx.activity());
  others = $state<Computer[]>(fx.otherComputers());
  tree = $state<FileNode>(fx.homeTree());
  restores = $state<PreparedRestore[]>(fx.restores());
  phone = $state<PhoneBackup>(fx.phoneBackup());
  /** When the phone last refreshed what it shows about the account's computers. */
  lastChecked = $state<Date>(ago(2 * MIN));
  /** Wall clock, ticked so relative times ("2 min ago") stay live. */
  now = $state(new Date());

  load(id: ScenarioId) {
    this.scenario = id;
    this.signedIn = id !== 'signed-out';
    this.engine = engineFor(id);
    this.issues = issuesFor(id);
    this.sources = fx.sources();
    if (id === 'attention') {
      const photos = this.sources.find((s) => s.id === 's-photos')!;
      photos.connected = false;
      photos.lastSeen = ago(21 * DAY);
    }
    this.rules = fx.rules();
    this.settings = fx.settings();
    this.account = fx.account();
    this.activity = fx.activity();
    this.others = fx.otherComputers();
    this.restores = id === 'signed-out' ? [] : fx.restores();
    this.phone = fx.phoneBackup();
    this.lastChecked = ago(2 * MIN);
  }

  /** Visible issues for a platform (some issues only exist on one OS). */
  issuesOn(p: Platform) {
    return this.issues.filter((i) => !i.platforms || i.platforms.includes(p));
  }

  health(p: Platform): Health | 'signed-out' {
    const e = this.engine;
    if (!this.signedIn) return 'signed-out';
    if (e.phase === 'offline') return 'offline';
    if (e.phase === 'paused') return 'paused';
    if (this.issuesOn(p).some((i) => i.severity !== 'info')) return 'attention';
    if (e.phase === 'uploading') return e.firstBackup ? 'seeding' : 'running';
    return 'protected';
  }

  /** Sources this platform can offer (iCloud needs macOS or iCloud for Windows). */
  sourcesOn(p: Platform) {
    return this.sources.filter((s) => !s.platforms || s.platforms.includes(p));
  }

  bytesOn(p: Platform) {
    return this.sourcesOn(p).filter((s) => s.included).reduce((n, s) => n + s.bytes, 0);
  }

  filesOn(p: Platform) {
    return this.sourcesOn(p).filter((s) => s.included).reduce((n, s) => n + s.files, 0);
  }

  get excludedBytes() {
    return this.rules.filter((r) => r.enabled).reduce((n, r) => n + r.bytes, 0);
  }

  // ── actions ────────────────────────────────────────────────────────────

  backUpNow() {
    if (this.engine.phase === 'uploading') return;
    const files = Math.max(this.engine.pendingChanges, 24);
    this.engine.phase = 'uploading';
    this.engine.pausedReason = null;
    this.engine.pausedUntil = null;
    this.engine.run = {
      filesDone: 0, filesTotal: files, bytesDone: 0, bytesTotal: files * 1.7 * MB, rate: 9 * MB,
      current: ['Documents', 'Writing', 'novel — chapter 12.docx'], deduped: 0,
    };
  }

  pause(reason: PauseReason = 'user', forMs: number | null = HOUR) {
    this.engine.phase = 'paused';
    this.engine.pausedReason = reason;
    this.engine.pausedUntil = forMs ? ahead(forMs) : null;
  }

  resume() {
    this.engine.pausedReason = null;
    this.engine.pausedUntil = null;
    if (this.engine.run) this.engine.phase = 'uploading';
    else if (this.engine.pendingChanges > 0) this.backUpNow();
    else this.engine.phase = 'idle';
  }

  signIn() {
    this.signedIn = true;
    this.engine = { ...engineFor('seeding') };
  }

  signOut() {
    this.signedIn = false;
    this.engine = { ...engineFor('protected'), lastCompleted: null };
    this.issues = [];
  }

  goOnline() {
    this.engine.phase = 'idle';
    this.backUpNow();
  }

  resolve(id: string) {
    this.issues = this.issues.filter((i) => i.id !== id);
    if (id === 'drive') {
      const photos = this.sources.find((s) => s.id === 's-photos');
      if (photos) { photos.connected = true; photos.lastSeen = new Date(); }
    }
    if (id === 'fda' && this.engine.pendingChanges) this.backUpNow();
  }

  toggleRule(id: string) {
    const r = this.rules.find((r) => r.id === id);
    if (r) r.enabled = !r.enabled;
  }

  toggleSource(id: string) {
    const s = this.sources.find((s) => s.id === id);
    if (s) s.included = !s.included;
  }

  /**
   * Creating a restore is a website action today (not on the client token), so
   * the app opens backblaze.com; restoreinfo then lists the job here.
   */
  requestRestore(name: string, bytes: number, files: number) {
    this.restores = [
      { id: `r-${Date.now()}`, name, bytes, files, requested: new Date(), state: 'preparing', progress: 0, encrypted: this.account.encryption === 'private-key' },
      ...this.restores,
    ];
  }

  downloadRestore(id: string) {
    const r = this.restores.find((r) => r.id === id);
    if (r && r.state === 'ready') { r.state = 'downloading'; r.progress = 0; }
  }

  removeRestore(id: string) {
    this.restores = this.restores.filter((r) => r.id !== id);
  }

  setPhoneBackup(on: boolean) {
    this.phone.enabled = on;
    if (on) this.phone.lastRun = null;
  }

  /** Phone: start an immediate run (a continued background task on iOS). */
  backUpPhoneNow() {
    if (!this.phone.enabled || this.phone.running) return;
    this.phone.running = true;
    this.phone.progress = 0;
  }

  /** Phone: pull-to-refresh of the computers list. */
  refresh() {
    this.lastChecked = new Date();
  }

  private tickPhone() {
    const p = this.phone;
    if (!p.running) return;
    p.progress = Math.min(100, p.progress + 8);
    if (p.progress >= 100) {
      p.running = false;
      p.lastRun = new Date();
      p.pending = 0;
    }
  }

  private tickRestores() {
    for (const r of this.restores) {
      if (r.state === 'preparing' && Date.now() - r.requested.getTime() > 6000) r.state = 'ready';
      if (r.state === 'downloading') {
        r.progress = Math.min(100, r.progress + 9);
        if (r.progress >= 100) r.state = 'done';
      }
    }
  }

  /** One simulation step: called about once a second by the gallery. */
  tick() {
    this.now = new Date();
    const e = this.engine;
    const sample = e.phase === 'uploading' ? 5 + Math.random() * 10 : Math.random() * 0.4;
    e.cpu = [...e.cpu.slice(1), +sample.toFixed(2)];
    this.tickRestores();
    this.tickPhone();

    if (e.phase !== 'uploading' || !e.run) return;
    const r = e.run;
    const step = e.firstBackup ? 37 : Math.max(1, Math.round(r.filesTotal / 30));
    r.filesDone = Math.min(r.filesTotal, r.filesDone + step);
    r.bytesDone = Math.min(r.bytesTotal, r.bytesDone + (e.firstBackup ? r.rate : r.bytesTotal / 30));
    r.deduped += Math.random() < 0.3 ? 1 : 0;
    r.rate = r.rate * (0.92 + Math.random() * 0.16);
    if (r.filesDone >= r.filesTotal) {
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
    }
  }
}

export const store = new MockStore();
export { GB };
