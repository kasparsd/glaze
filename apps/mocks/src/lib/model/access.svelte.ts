/**
 * Full Disk Access lab (Future, design only). A simulation of granting Full Disk Access to Glaze, so
 * the options for guiding someone through System Settings can be tried side by side. Nothing here is
 * in apps/glaze-macos yet; see docs/notes/2026-12-12-full-disk-access-onboarding.md.
 *
 * macOS has no API that asks for Full Disk Access: the app can only open System Settings and watch
 * for the grant. So the simulation covers both windows: Glaze's step and a stand-in for System Settings.
 *
 * Two System Settings flows:
 *   classic  macOS 13 to 27.2. The deep link opens the Full Disk Access list; Glaze is added with +
 *            (an open panel) or by dragging it in; one switch; “Quit & Reopen”.
 *   new      macOS 27.3 (release candidate as of 2026-12-12). The deep link stops at Privacy & Security;
 *            no drag and drop; + lists the apps asking; then Choose Folders (the default, a partial grant)
 *            or Bypass System Protections (an OK per kind of data, then the password); “Quit Now”.
 *            Apple’s developer news (16 Nov 2026) says backup apps can request an entitlement that keeps
 *            the old experience for new installs; its details aren’t published.
 */

export type AccessOption = 'link' | 'steps' | 'drag' | 'guided';
export type AccessContext = 'takeover' | 'setup' | 'lost';
export type OsFlow = 'classic' | 'new';
export type Grant = 'none' | 'folders' | 'full';
type Page = 'privacy' | 'fda';
type Sheet = null | 'chooser' | 'scope' | 'bypass' | 'folders' | 'password' | 'relaunch';

export const accessOptions: { id: AccessOption; label: string; blurb: string }[] = [
  {
    id: 'link', label: 'A. Text and a link',
    blurb: 'What the app does today: a sentence of instructions and a button that opens System Settings. The person finds their own way, then comes back and checks.',
  },
  {
    id: 'steps', label: 'B. Show the steps',
    blurb: 'Numbered steps written for this Mac’s macOS, with a small picture of the setting, and Glaze notices the grant by itself. No windows other than Glaze’s.',
  },
  {
    id: 'drag', label: 'C. Drag helper',
    blurb: 'A small panel follows System Settings with Glaze’s icon in it: drag it into the list. Carbon Copy Cloner and SuperDuper did this; macOS 27.3 reportedly removes dropping apps into the list.',
  },
  {
    id: 'guided', label: 'D. Recommended',
    blurb: 'B, plus: say exactly what can’t be read, explain the 27.3 choice before the person meets it, treat a folders-only grant as its own state, restart the daemon when access arrives, and never block the backup.',
  },
];

export const accessContexts: { id: AccessContext; label: string }[] = [
  { id: 'takeover', label: 'Taking over from the Backblaze app' },
  { id: 'setup', label: 'New backup, after choosing folders' },
  { id: 'lost', label: 'Access lost later' },
];

export const osFlows: { id: OsFlow; label: string }[] = [
  { id: 'classic', label: 'macOS 13 – 27.2' },
  { id: 'new', label: 'macOS 27.3 (RC)' },
];

/** What the daemon’s probe found it can’t read. Illustrative figures. */
export const blockedPlaces = [
  { icon: 'mail', name: 'Mail', detail: '6,912 messages' },
  { icon: 'image', name: 'Photos library', detail: '5,310 files' },
  { icon: 'file', name: 'Messages, Safari, Notes', detail: '1,988 files' },
];
export const blockedTotal = '14,210 files';

/** The kinds of data macOS 27.3 asks about one by one under Bypass System Protections. Illustrative. */
export const bypassKinds = ['Mail', 'Messages', 'Safari', 'Photos', 'Time Machine backups'];

/** Folders a folders-only grant covers in the simulation. */
export const chosenFolders = ['Desktop', 'Documents', 'Downloads'];

/** Other apps already in the Full Disk Access list. Neutral stand-ins, no real artwork. */
export const otherApps = [
  { name: 'Backblaze', on: true, hue: 4 },
  { name: 'bzbmenu', on: true, hue: 4 },
  { name: 'Terminal', on: false, hue: 220 },
];

class AccessLab {
  option = $state<AccessOption>('guided');
  context = $state<AccessContext>('takeover');
  os = $state<OsFlow>('classic');
  /** Glaze is already in the list, switched off (it isn’t on a fresh install). Classic flow only. */
  preListed = $state(false);

  settingsOpen = $state(false);
  page = $state<Page>('fda');
  sheet = $state<Sheet>(null);
  /** Glaze is in the Full Disk Access list. */
  listed = $state(false);
  grant = $state<Grant>('none');
  /** Bypass System Protections: how many kinds have been OK’d. */
  bypassOk = $state(0);
  /** Glaze has noticed the current grant. */
  detected = $state<Grant>('none');
  /** The drag helper is shown next to System Settings. */
  helper = $state(false);
  /** Something is being dragged over the list. */
  dropping = $state(false);
  /** A drop the list refused (27.3). */
  refused = $state(false);
  skipped = $state(false);
  front = $state<'glaze' | 'settings'>('glaze');
  /** Classic “Check Again” found nothing. */
  checkedEmpty = $state(false);

  private timers: ReturnType<typeof setTimeout>[] = [];
  private later(ms: number, fn: () => void) { this.timers.push(setTimeout(fn, ms)); }

  get newFlow() { return this.os === 'new'; }
  /** Glaze sees changes by itself (every option but A). */
  get detects() { return this.option !== 'link'; }
  /** Dropping an app on the list works (before 27.3). */
  get dropWorks() { return !this.newFlow; }

  reset() {
    this.timers.forEach(clearTimeout);
    this.timers = [];
    this.settingsOpen = false;
    this.page = 'fda';
    this.sheet = null;
    this.listed = this.preListed && !this.newFlow;
    this.grant = 'none';
    this.bypassOk = 0;
    this.detected = 'none';
    this.helper = false;
    this.dropping = false;
    this.refused = false;
    this.skipped = false;
    this.front = 'glaze';
    this.checkedEmpty = false;
  }

  /** Whether this option shows the drag panel right now. D never does: see the notes. */
  get offersHelper() { return this.option === 'drag' && !this.listed; }

  /** The deep link. Before 27.3 it opens the list; on 27.3 it stops at Privacy & Security. */
  openSettings() {
    this.settingsOpen = true;
    this.front = 'settings';
    this.skipped = false;
    this.checkedEmpty = false;
    this.page = this.newFlow ? 'privacy' : 'fda';
    if (this.offersHelper) this.later(350, () => (this.helper = this.offersHelper && this.settingsOpen));
  }

  closeSettings() {
    this.settingsOpen = false;
    this.helper = false;
    this.sheet = null;
    this.front = 'glaze';
  }

  dropped() {
    this.dropping = false;
    if (!this.dropWorks) { this.refused = true; this.later(1600, () => (this.refused = false)); return; }
    this.choose();
  }

  /** Glaze chosen in the + list, or dropped. */
  choose() {
    if (this.newFlow) { this.sheet = 'scope'; return; }
    this.sheet = 'password';
  }

  toggle(on: boolean) {
    if (on) this.sheet = this.newFlow ? 'scope' : 'password';
    else { this.grant = 'none'; this.notice(); }
  }

  /** 27.3: Choose Folders (the default button). */
  chooseFolders() { this.sheet = 'folders'; }
  confirmFolders() { this.sheet = 'password'; this.pending = 'folders'; }
  /** 27.3: Bypass System Protections, then an OK per kind of data. */
  bypass() { this.sheet = 'bypass'; this.bypassOk = 0; }
  okKind() { this.bypassOk += 1; }
  confirmBypass() { this.sheet = 'password'; this.pending = 'full'; }

  private pending: Grant = 'full';

  /** Touch ID or the password went through. */
  authenticate() {
    const g = this.newFlow ? this.pending : 'full';
    this.pending = 'full';
    this.listed = true;
    this.grant = g;
    this.helper = false;
    // System Settings offers to quit the running app (“Quit & Reopen”, on 27.3 “Quit Now”). The
    // reading happens in the daemon, which Glaze restarts itself, so Later is fine.
    this.sheet = 'relaunch';
    this.notice();
  }

  /** Glaze polls the daemon’s probe while the step is open, so it notices within a second or two. */
  private notice() {
    if (!this.detects) return;
    const g = this.grant;
    this.later(1400, () => { if (this.grant === g) this.detected = g; });
  }

  cancelSheet() { this.sheet = null; }

  answerRelaunch(quit: boolean) {
    this.sheet = null;
    if (quit) { this.settingsOpen = false; this.front = 'glaze'; this.detected = this.grant; }
  }

  /** A only: the person comes back and asks. */
  checkAgain() {
    this.detected = this.grant;
    this.checkedEmpty = this.grant === 'none';
  }

  returnToGlaze() {
    this.front = 'glaze';
    this.settingsOpen = false;
    this.helper = false;
    this.sheet = null;
  }

  skip() {
    this.skipped = true;
    this.closeSettings();
  }
}

export const access = new AccessLab();
