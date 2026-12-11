import { store } from './store.svelte';

/**
 * The "Restore Files" window (apps/glaze-macos/Sources/GlazeCore/RestoreBrowser.swift,
 * GlazeUI/RestoreView.swift). Everything it shows is `bzclient --profile N ls --under <dir> --json`;
 * Restore runs `bzclient --profile N restore <path> --to <dest> [--version <uploaded_at>]`.
 * The file list below stands in for what `ls --json` returns.
 */
export interface RestoreVersion { uploadedAt: number; size: number }
export interface RestorableFile {
  path: string;
  size: number;
  mtime: number;
  existsLocally: boolean;
  state: 'uploaded' | 'pending' | 'rejected';
  /** Newest first. */
  versions: RestoreVersion[];
}
export interface Row {
  path: string;
  name: string;
  /** Where it lives, shown under the name in search results. */
  parent: string | null;
  folder: boolean;
  fileCount: number;
  file: RestorableFile | null;
  deleted: boolean;
}

const HOME = '/Users/me';
const DAY = 86_400;
const now = () => Math.floor(Date.now() / 1000);

function file(path: string, size: number, daysOld: number, opts: { deleted?: boolean; versions?: number[]; state?: RestorableFile['state'] } = {}): RestorableFile {
  const t = now();
  const versions = (opts.versions ?? [DAY * Math.max(1, daysOld - 1)]).map((s) => ({ uploadedAt: t - s, size }));
  return { path, size, mtime: t - DAY * daysOld, existsLocally: !opts.deleted, state: opts.state ?? 'uploaded', versions };
}

/** What `ls --json` would list for the demo Mac. */
export function demoFiles(): RestorableFile[] {
  return [
    file(`${HOME}/Documents/Taxes/2025 return.pdf`, 1_200_000, 200, { versions: [DAY * 3] }),
    file(`${HOME}/Documents/Taxes/2024 return.pdf`, 1_100_000, 560, { deleted: true, versions: [DAY * 400] }),
    file(`${HOME}/Documents/Letters/Dear Anna.pages`, 220_000, 90),
    file(`${HOME}/Documents/Budget 2026.xlsx`, 84_000, 2, { versions: [7200, DAY * 2, DAY * 9] }),
    file(`${HOME}/Documents/Cover letter.pdf`, 132_000, 12, { deleted: true, versions: [DAY * 12, DAY * 20, DAY * 41] }),
    file(`${HOME}/Documents/Holiday plans.pages`, 3_400_000, 60),
    file(`${HOME}/Documents/Recipe ideas.txt`, 2_300, 400),
    file(`${HOME}/Documents/Notes for later.txt`, 100, 0, { state: 'pending', versions: [] }),
    file(`${HOME}/Pictures/Holiday/IMG_0001.jpg`, 4_200_000, 120),
    file(`${HOME}/readme.md`, 1_800, 30),
    file('/Volumes/Photos SSD/Trip/IMG_1001.jpg', 5_100_000, 40),
    file('/Volumes/Photos SSD/Trip/IMG_1002.jpg', 4_900_000, 40),
  ];
}

const dirname = (p: string) => p.slice(0, p.lastIndexOf('/')) || '/';
const basename = (p: string) => p.slice(p.lastIndexOf('/') + 1);
const inside = (root: string, path: string) => root === '/' || path === root || path.startsWith(root + '/');
const byName = (a: Row, b: Row) => a.name.localeCompare(b.name, 'en', { numeric: true, sensitivity: 'base' });

class RestoreStore {
  files = $state<RestorableFile[]>(demoFiles());
  /** nil = the top, listing the backed-up folders (when there are several). */
  folder = $state<string | null>(null);
  search = $state('');
  selection = $state<string | null>(null);
  /** null means the latest. */
  selectedVersion = $state<number | null>(null);
  destination = $state('~/Downloads/Restored from Glaze');
  outcome = $state<{ text: string; isError: boolean; restored: boolean } | null>(null);
  restoring = $state(false);
  loadError = $state<string | null>(null);

  /** Future: another computer's backup, unlocked just to get files from. */
  borrowed = $state<{ name: string; sources: string[] } | null>(null);
  /** Glaze backups that can restore (Backblaze can't yet). */
  get backups(): { name: string; sources: string[] }[] {
    return this.borrowed ? [this.borrowed] : store.report.backups.filter((b) => b.registered && b.destination === 'glaze');
  }
  get roots(): string[] { return this.backups[0]?.sources ?? []; }

  /** Start at the top of the backup: one folder opens straight away, several show a list. */
  reset() {
    this.folder = this.roots.length === 1 ? this.roots[0] : null;
    this.search = ''; this.selection = null; this.selectedVersion = null; this.outcome = null; this.loadError = null; this.backStack = []; this.forwardStack = [];
  }

  get title() {
    if (this.folder === null) return this.borrowed ? `Restore from ${this.borrowed.name}` : 'Restore Files';
    return this.folder === HOME ? 'Home folder' : basename(this.folder) || this.folder;
  }
  private display(p: string) { return p === HOME ? 'Home folder' : basename(p) || p; }

  /** Places visited and left, newest last. `null` is the top. */
  backStack = $state<(string | null)[]>([]);
  forwardStack = $state<(string | null)[]>([]);
  get canGoBack() { return this.backStack.length > 0; }
  get canGoForward() { return this.forwardStack.length > 0; }
  /** The toolbar's Details button shows or hides the inspector. */
  showInspector = $state(true);
  /** The backed-up folder the sidebar highlights ('' = all folders). */
  get sidebarSelection(): string | null {
    if (this.folder === null) return this.roots.length > 1 ? '' : null;
    return this.roots.find((r) => inside(r, this.folder!)) ?? this.folder;
  }
  private show(folder: string | null) { this.folder = folder; this.search = ''; this.selection = null; this.outcome = null; }
  private visit(folder: string | null) {
    if (folder === this.folder) return this.show(folder);
    this.backStack = [...this.backStack, this.folder];
    this.forwardStack = [];
    this.show(folder);
  }
  openTop() { if (this.roots.length > 1) this.visit(null); }
  open(path: string) { this.visit(path); }
  goBack() {
    if (!this.canGoBack) return;
    const to = this.backStack.at(-1)!;
    this.backStack = this.backStack.slice(0, -1);
    this.forwardStack = [...this.forwardStack, this.folder];
    this.show(to);
  }
  goForward() {
    if (!this.canGoForward) return;
    const to = this.forwardStack.at(-1)!;
    this.forwardStack = this.forwardStack.slice(0, -1);
    this.backStack = [...this.backStack, this.folder];
    this.show(to);
  }
  displayName(p: string) { return this.display(p); }

  get searching() { return this.search.trim().length > 0; }

  get rows(): Row[] {
    const q = this.search.trim().toLowerCase();
    const scope = this.folder !== null ? [this.folder] : q ? this.roots : [];
    if (this.folder === null && !q) {
      return this.roots.map((r) => ({
        path: r, name: this.display(r), parent: null, folder: true, file: null, deleted: false,
        fileCount: this.files.filter((f) => inside(r, f.path)).length,
      }));
    }
    const files = this.files.filter((f) => scope.some((s) => inside(s, f.path) && f.path !== s));
    if (q) {
      return files.filter((f) => basename(f.path).toLowerCase().includes(q))
        .map((f): Row => ({ path: f.path, name: basename(f.path), parent: this.display(dirname(f.path)), folder: false, fileCount: 0, file: f, deleted: !f.existsLocally }))
        .sort(byName).slice(0, 500);
    }
    const prefix = this.folder === '/' ? '/' : `${this.folder}/`;
    const folders = new Map<string, { n: number; live: boolean }>();
    const direct: Row[] = [];
    for (const f of files) {
      const rel = f.path.slice(prefix.length);
      const slash = rel.indexOf('/');
      if (slash >= 0) {
        const name = rel.slice(0, slash);
        const e = folders.get(name) ?? { n: 0, live: false };
        e.n++; e.live = e.live || f.existsLocally;
        folders.set(name, e);
      } else {
        direct.push({ path: f.path, name: basename(f.path), parent: null, folder: false, fileCount: 0, file: f, deleted: !f.existsLocally });
      }
    }
    const dirs: Row[] = [...folders].map(([name, e]) => ({ path: prefix + name, name, parent: null, folder: true, fileCount: e.n, file: null, deleted: !e.live }));
    return [...dirs.sort(byName), ...direct.sort(byName)];
  }

  get selectedFile(): RestorableFile | null {
    return this.selection ? this.rows.find((r) => r.path === this.selection)?.file ?? null : null;
  }
  get chosenVersion(): RestoreVersion | null {
    const f = this.selectedFile;
    if (!f) return null;
    return f.versions.find((v) => v.uploadedAt === this.selectedVersion) ?? f.versions[0] ?? null;
  }
  get canRestore() { return !!this.selectedFile?.versions.length && !this.restoring; }

  select(path: string) { this.selection = path; this.selectedVersion = null; this.outcome = null; }

  /** `restore <path> --to <dest> [--version …]`; never overwrites. */
  restore() {
    const f = this.selectedFile;
    const v = this.chosenVersion;
    if (!f || !v || this.restoring) return;
    this.restoring = true; this.outcome = null;
    setTimeout(() => {
      this.restoring = false;
      this.outcome = { text: `Restored “${basename(f.path)}”`, isError: false, restored: true };
    }, 700);
  }
}

export const restore = new RestoreStore();
