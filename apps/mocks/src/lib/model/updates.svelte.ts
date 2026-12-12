/**
 * What Settings › Updates shows on Windows (apps/glaze-windows: Glaze.Core/Updates.cs, UpdateLicenseFixtures.cs; Settings/UpdatesPage.xaml).
 * Fixture data only: nothing here talks to an updater. The WinUI page maps one `UpdatesPaneModel` to controls; this store holds the same
 * fields, so the Windows pane and the navigation badge (a dot on Updates while an update waits) read one source. The macOS pane keeps
 * its own state.
 */
export type NoteBlock = { kind: 'p' | 'li' | 'h'; text: string; label?: string };

export type Release = { version: string; date: string; blocks: NoteBlock[] };

export type UpdatePhaseId = 'idle' | 'checking' | 'up-to-date' | 'available' | 'downloading' | 'preparing' | 'ready' | 'installing' | 'failed';

/** The scenarios of `--update <name>` in the app, in its order. */
export const updateStates = [
  'idle', 'checking', 'available', 'downloading', 'preparing', 'ready', 'installing', 'up-to-date', 'after-update',
  'unavailable', 'long-notes', 'important', 'failed', 'engine-newer',
] as const;
export type UpdateStateId = (typeof updateStates)[number];

const notes020: NoteBlock[] = [
  { kind: 'p', text: 'Glaze now updates itself, and shows you what changed before you install.' },
  { kind: 'li', text: 'Backups switch to the new version on their own, after finishing what they’re doing.' },
  { kind: 'li', label: 'Fixed:', text: 'the menu no longer shows an old upload time after waking from sleep.' },
];
const notes010: NoteBlock[] = [
  { kind: 'p', text: 'The first test release of Glaze for Windows.' },
  { kind: 'li', text: 'Take over from the Backblaze app: Glaze carries on uploading the same folders to the same account.' },
  { kind: 'li', text: 'Restore files… browses everything Glaze uploaded, including earlier versions.' },
  { kind: 'li', text: 'The notification area icon shows at a glance whether your files are safe.' },
];

/** The changelog the fixtures ship, newest first. */
const changelog: Release[] = [
  { version: '0.2.0', date: '20 Dec 2026', blocks: notes020 },
  { version: '0.1.0', date: '12 Dec 2026', blocks: notes010 },
];

type Offer = { version: string; build: string; date: string; blocks: NoteBlock[]; critical?: boolean };

const offers = {
  normal: { version: '0.2.0', build: '420', date: '20 Dec 2026', blocks: notes020 },
  important: {
    version: '0.2.1', build: '425', date: '21 Dec 2026', critical: true,
    blocks: [
      { kind: 'p', text: 'Fixes a problem that could stop uploads to Backblaze after the computer woke from sleep.' },
      { kind: 'li', label: 'Important:', text: 'install this soon if Glaze uploads to Backblaze.' },
    ],
  },
  long: {
    version: '0.3.0', build: '460', date: '14 Jan 2027',
    blocks: [
      { kind: 'p', text: 'Restores are faster, and your own server can now keep more versions.' },
      { kind: 'li', text: 'Restore files… opens large backups in a moment instead of a minute.' },
      { kind: 'li', text: 'Choose how long your own server keeps deleted files.' },
      { kind: 'li', label: 'Fixed:', text: 'a drive that was unplugged mid-upload no longer shows as missing.' },
      { kind: 'h', text: 'For your own server' },
      { kind: 'li', text: 'Recovery keys can be printed from Settings.' },
      { kind: 'li', text: 'The server checks its storage once a week and tells you if something is wrong.' },
    ],
  },
} satisfies Record<string, Offer>;

/** What the info bar at the top says, from the phase (UpdateText.OfferNotice). */
export type Notice = {
  severity: 'informational' | 'success' | 'warning' | 'error'; title: string; message: string;
  primary?: 'download' | 'restart' | 'cancel' | 'retry'; skip?: boolean; closable?: boolean;
  /** 0..100, null while unknown, undefined for no bar. */
  progress?: number | null;
};

export const reassurance = 'Backups keep running during the update. Your folders, settings and recovery keys stay as they are.';
export const footer = 'Glaze checks about once a day and asks before installing, unless you turn on automatic installs. Every update must carry the developer’s signature, or it isn’t installed. Checks go only to Glaze’s own releases and send the app’s version, nothing about your backups.';
export const engineNote = 'This computer’s backup engine is newer than Glaze. Update Glaze to see everything.';

class WinUpdates {
  phase = $state<UpdatePhaseId>('available');
  offer = $state<Offer | null>(offers.normal);
  progress = $state<number | null>(null);
  error = $state('');
  version = $state('0.1.0');
  build = $state('412');
  /** Right after an update: the version this computer had before. The “updated” bar shows until it is closed or the page is left. */
  updatedFrom = $state<string | null>(null);
  /** The bar was closed (Later, or the × on a success bar). */
  newsClosed = $state(false);
  engineNewer = $state(false);
  unavailable = $state(false);
  autoCheck = $state(true);
  autoDownload = $state(false);
  private timers: ReturnType<typeof setTimeout>[] = [];

  private later(ms: number, fn: () => void) { this.timers.push(setTimeout(fn, ms)); }
  private clear() { this.timers.forEach(clearTimeout); this.timers = []; }

  /** The fixtures of the app, by name. */
  load(name: string) {
    this.clear();
    const id = (updateStates as readonly string[]).includes(name) ? (name as UpdateStateId) : 'available';
    this.phase = 'idle'; this.offer = null; this.progress = null; this.error = ''; this.version = '0.1.0'; this.build = '412';
    this.updatedFrom = null; this.newsClosed = false; this.engineNewer = false; this.unavailable = false;
    switch (id) {
      case 'checking': this.phase = 'checking'; break;
      case 'available': this.phase = 'available'; this.offer = offers.normal; break;
      case 'downloading': this.phase = 'downloading'; this.offer = offers.normal; this.progress = 40; break;
      case 'preparing': this.phase = 'preparing'; this.offer = offers.normal; this.progress = null; break;
      case 'ready': this.phase = 'ready'; this.offer = offers.normal; break;
      case 'installing': this.phase = 'installing'; this.offer = offers.normal; break;
      case 'up-to-date': this.phase = 'up-to-date'; break;
      case 'after-update': this.version = '0.2.0'; this.build = '420'; this.updatedFrom = '0.1.0'; break;
      case 'unavailable': this.unavailable = true; break;
      case 'long-notes': this.version = '0.2.0'; this.build = '420'; this.phase = 'available'; this.offer = offers.long; break;
      case 'important': this.phase = 'available'; this.offer = offers.important; break;
      case 'failed': this.phase = 'failed'; this.error = 'The update server couldn’t be reached.'; break;
      case 'engine-newer': this.engineNewer = true; break;
    }
  }

  get busy() { return ['checking', 'downloading', 'preparing', 'installing'].includes(this.phase); }
  /** The dot on the Updates item in the navigation pane: accent for an update, caution for an important one. */
  get badge(): 'none' | 'update' | 'important' {
    if (this.unavailable || !this.offer) return 'none';
    return this.offer.critical ? 'important' : 'update';
  }
  get hasOffer() { return this.offer !== null; }

  /** What the version card's description says (UpdateText.Status). */
  get status() {
    if (this.unavailable) return 'This build of Glaze doesn’t check for updates.';
    if (this.phase === 'checking') return 'Checking for updates…';
    if (this.phase === 'up-to-date') return 'Glaze is up to date. Checked just now.';
    return 'Last checked 3 hours ago';
  }
  get versionHeader() { return `Glaze ${this.version} (${this.build})`; }

  /** The bar at the top (UpdateText.OfferNotice, and the failed and updated bars of UpdatesPaneModel.From). */
  get news(): Notice | null {
    if (this.unavailable) return null;
    const o = this.offer;
    if (o) {
      switch (this.phase) {
        case 'downloading': return { severity: 'informational', title: `Downloading Glaze ${o.version}…`, message: '', primary: 'cancel', progress: this.progress };
        case 'preparing': return { severity: 'informational', title: `Checking and preparing Glaze ${o.version}…`, message: '', progress: null };
        case 'installing': return { severity: 'informational', title: `Installing Glaze ${o.version}…`, message: 'Glaze will reopen.', progress: null };
        case 'ready': return {
          severity: 'success', title: `Glaze ${o.version} is ready to install`,
          message: 'Glaze reopens in a few seconds. If you choose Later, it installs the next time Glaze quits.', primary: 'restart', closable: true,
        };
        default: return o.critical
          ? { severity: 'warning', title: `Important update: Glaze ${o.version}`, message: `Marked important: please install it soon. ${reassurance}`, primary: 'download', skip: true, closable: true }
          : { severity: 'informational', title: `Glaze ${o.version} is available`, message: reassurance, primary: 'download', skip: true, closable: true };
      }
    }
    if (this.phase === 'failed') return { severity: 'error', title: 'Couldn’t check for updates', message: this.error, primary: 'retry' };
    if (this.updatedFrom) return { severity: 'success', title: `Glaze was updated to ${this.version}`, message: `You had ${this.updatedFrom}. Here’s what changed.`, closable: true };
    return null;
  }
  /** Closing the bar is “Later” on an offer; the notes under it go with it. */
  get showsNews() { return this.news !== null && !(this.newsClosed && this.news.closable); }

  /** The notes under the bar: the offer’s, or what changed since the last version after an update. */
  get newsNotes(): { header: string; description?: string; blocks: NoteBlock[]; empty?: string }[] {
    if (!this.showsNews) return [];
    if (this.offer) return [{ header: `What’s new in Glaze ${this.offer.version}`, description: `Released ${this.offer.date}.`, blocks: this.offer.blocks }];
    if (this.updatedFrom) {
      const since = changelog.filter((r) => r.version > this.updatedFrom! && r.version <= this.version);
      return since.map((r) => ({ header: releaseTitle(r), blocks: r.blocks }));
    }
    return [];
  }

  /** Every release up to the one that runs. */
  get history() { return changelog.filter((r) => r.version <= this.version); }

  get checkEnabled() { return !this.busy && !this.hasOffer && !this.unavailable; }

  check() {
    if (!this.checkEnabled) return;
    this.phase = 'checking';
    this.later(900, () => { this.phase = 'up-to-date'; });
  }
  /** The accent button of the bar: Download and install, Restart to update, Try again, Cancel. */
  respond(action: 'download' | 'restart' | 'cancel' | 'retry' | 'skip') {
    this.clear();
    switch (action) {
      case 'download':
        this.phase = 'downloading'; this.progress = 40;
        this.later(1500, () => { this.phase = 'ready'; });
        break;
      case 'cancel': this.phase = 'available'; break;
      case 'skip': this.offer = null; this.phase = 'idle'; break;
      case 'restart':
        this.phase = 'installing';
        this.later(1200, () => {
          this.updatedFrom = this.version; this.version = this.offer?.version ?? this.version; this.build = this.offer?.build ?? this.build;
          this.offer = null; this.phase = 'idle'; this.newsClosed = false;
        });
        break;
      case 'retry': this.check(); break;
    }
  }
  closeNews() { this.newsClosed = true; }
}

export const releaseTitle = (r: Release) => `Glaze ${r.version} — ${r.date}`;
export const winUpdates = new WinUpdates();
