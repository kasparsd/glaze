import type {
  Destination, DestinationKind, Account, ActivityEvent, BackupSource, Computer, ExcludeRule, FileNode, FileVersion, Issue, PhoneBackup,
  PreparedRestore, Settings,
} from './types';

const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;
const GB = 1024 ** 3;
const MB = 1024 ** 2;

export const ago = (ms: number) => new Date(Date.now() - ms);
export const ahead = (ms: number) => new Date(Date.now() + ms);
export { MIN, HOUR, DAY, GB, MB };

export const account = (): Account => ({
  email: 'alex@example.com',
  plan: 'Personal Backup · Unlimited',
  retention: '1 year',
  renews: ahead(142 * DAY),
  encryption: 'private-key',
});

export const settings = (): Settings => ({
  performance: 'balanced',
  pauseOnBattery: true,
  pauseOnMetered: true,
  bandwidthLimit: null,
  schedule: 'continuous',
  notifyOnIssues: true,
  notifyOnComplete: false,
  notifyStale: true,
  launchAtLogin: true,
  server: 'production',
});

/** Other computers on the account. The "this computer" entry is added per platform. */
export const otherComputers = (): Computer[] => [
  {
    id: 'h-studio', name: 'Studio iMac', os: 'macos', model: 'iMac 24″', isThis: false,
    lastBackup: ago(6 * MIN), health: 'protected', files: 802_114, bytes: 1.21 * 1024 * GB,
  },
  {
    id: 'h-gaming', name: 'Living Room PC', os: 'windows', model: 'Custom desktop', isThis: false,
    lastBackup: ago(9 * DAY), health: 'attention', files: 211_908, bytes: 640 * GB,
  },
  {
    id: 'h-nas', name: 'homelab', os: 'linux', model: 'Fedora Server', isThis: false,
    lastBackup: ago(2 * HOUR), health: 'protected', files: 1_402_771, bytes: 2.4 * 1024 * GB,
  },
];

export const sources = (): BackupSource[] => [
  {
    id: 's-home', kind: 'home', label: 'Home', path: [], bytes: 386 * GB, files: 412_330,
    included: true, connected: true, lastSeen: new Date(),
  },
  {
    id: 's-photos', kind: 'drive', label: 'Photos SSD', path: ['Photos SSD'], bytes: 812 * GB,
    files: 96_204, included: true, connected: true, lastSeen: new Date(),
  },
  {
    id: 's-scratch', kind: 'drive', label: 'Scratch', path: ['Scratch'], bytes: 120 * GB,
    files: 8_120, included: false, connected: true, lastSeen: new Date(),
  },
  {
    id: 's-icloud-drive', kind: 'cloud', label: 'iCloud Drive', path: ['iCloud Drive'], bytes: 148 * GB,
    files: 61_402, included: true, connected: true, lastSeen: new Date(), platforms: ['macos', 'windows'],
    note: 'Downloads files that are only in iCloud, backs them up, then frees the space again. Uses up to 20 GB at a time.',
  },
  {
    id: 's-icloud-photos', kind: 'cloud', label: 'iCloud Photos', path: ['iCloud Photos'], bytes: 512 * GB,
    files: 88_310, included: true, connected: true, lastSeen: new Date(), platforms: ['macos', 'windows'],
    note: 'Full-resolution originals and edits, including photos taken on your iPhone that this computer never stored.',
  },
  {
    id: 's-onedrive', kind: 'cloud', label: 'OneDrive', path: ['OneDrive'], bytes: 214 * GB,
    files: 120_480, included: true, connected: true, lastSeen: new Date(), platforms: ['windows'],
    note: 'Documents, Desktop and Pictures live in OneDrive on this PC. Online-only files are downloaded within a 20 GB budget, backed up, then set back to online-only.',
  },
  {
    id: 's-iphone', kind: 'device-backup', label: 'iPhone backups', path: ['MobileSync'], bytes: 96 * GB,
    files: 2, included: true, connected: true, lastSeen: new Date(), platforms: ['macos', 'windows'],
    note: 'The encrypted backups your iPhone makes to this computer: apps, messages, settings and Health data.',
  },
];

/** Restores prepared on backblaze.com, listed by restoreinfo. */
export const restores = (): PreparedRestore[] => [
  {
    id: 'r-1472221258', name: 'Writing folder (Dec 6)', bytes: 312 * MB, files: 214,
    requested: ago(40 * MIN), state: 'ready', progress: 0, encrypted: true,
  },
];

export const phoneBackup = (): PhoneBackup => ({
  enabled: false, photos: true, folders: ['iCloud Drive › Documents', 'Scans'], lastRun: null, pending: 1_204, running: false, progress: 0,
});

export const rules = (): ExcludeRule[] => [
  { id: 'r-cache', label: 'App caches', pattern: 'contains /Library/Caches/', enabled: true, builtin: true, bytes: 18.4 * GB },
  { id: 'r-trash', label: 'Trash', pattern: 'contains /.Trash/', enabled: true, builtin: true, bytes: 3.1 * GB },
  { id: 'r-node', label: 'node_modules folders', pattern: 'contains /node_modules/', enabled: true, builtin: true, bytes: 27.9 * GB },
  { id: 'r-vm', label: 'Virtual machine disks', pattern: 'extension .vmdk, .vdi, .qcow2', enabled: true, builtin: true, bytes: 64 * GB },
  { id: 'r-tmp', label: 'Temporary files', pattern: 'ends with .tmp', enabled: true, builtin: true, bytes: 0.4 * GB },
  { id: 'r-iso', label: 'Disk images', pattern: 'extension .iso, .dmg', enabled: false, builtin: false, bytes: 22 * GB },
];

/** Issues by id so scenarios can pick from them. */
export const issueLibrary: Record<string, Issue> = {
  fda: {
    id: 'fda', severity: 'error', platforms: ['macos'],
    title: 'Glaze can’t read Mail, Messages and Safari',
    detail: 'macOS needs Full Disk Access before these folders can be backed up. 14,210 files are waiting.',
    action: { label: 'Open Privacy Settings', kind: 'grant-access' },
  },
  drive: {
    id: 'drive', severity: 'warning',
    title: 'Photos SSD hasn’t been connected for 21 days',
    detail: 'Backups of a drive that stays disconnected for 30 days are deleted. Connect it within 9 days to keep 812 GB of photos.',
    action: { label: 'Remind me tomorrow', kind: 'connect-drive' },
  },
  cfa: {
    id: 'cfa', severity: 'warning', platforms: ['windows'],
    title: 'Windows Security blocked a restore to Documents',
    detail: 'Controlled folder access protects Documents from unknown apps. Allow Glaze, or restore to Downloads instead.',
    action: { label: 'Allow Glaze…', kind: 'grant-access' },
  },
  perms: {
    id: 'perms', severity: 'warning', platforms: ['linux'],
    title: 'Glaze can’t read 212 files',
    detail: 'They belong to root or a container. Give your user read access, or exclude the folder.',
    action: { label: 'Show files', kind: 'view-files' },
  },
  inotify: {
    id: 'inotify', severity: 'warning', platforms: ['linux'],
    title: 'Too many folders to watch',
    detail: 'Linux limits how many folders one app can watch. Glaze checks the rest every hour until the limit is raised.',
    action: { label: 'Raise limit…', kind: 'open-settings' },
  },
};

const versions = (base: number, n: number, bytes: number): FileVersion[] =>
  Array.from({ length: n }, (_, i) => ({
    id: `v${i}`,
    at: ago(base + i * (i + 1) * 0.9 * DAY),
    bytes: Math.round(bytes * (1 - i * 0.04)),
  }));

const file = (name: string, bytes: number, modifiedAgo: number, nVersions = 1, deleted = false): FileNode => ({
  name, kind: 'file', bytes, modified: ago(modifiedAgo), versions: versions(modifiedAgo, nVersions, bytes), deleted,
});

const folder = (name: string, children: FileNode[]): FileNode => ({ name, kind: 'folder', children });

/** A small, believable slice of a home folder, browsable in the restore screens. */
export const homeTree = (): FileNode =>
  folder('Home', [
    folder('Desktop', [
      file('Screenshot 2026-12-07 at 18.04.12.png', 2.1 * MB, 14 * HOUR),
      file('invoice-draft.pdf', 340_000, 3 * DAY, 2),
    ]),
    folder('Documents', [
      folder('Taxes', [
        file('2025 return.pdf', 1.8 * MB, 210 * DAY, 1),
        file('receipts.xlsx', 96_000, 12 * DAY, 6),
      ]),
      folder('Writing', [
        file('novel — chapter 12.docx', 88_000, 2 * HOUR, 23),
        file('novel — chapter 11.docx', 91_000, 6 * DAY, 14),
        file('outline.md', 12_000, 1 * DAY, 9),
        file('old-ending.docx', 64_000, 19 * DAY, 3, true),
      ]),
      file('Lease agreement.pdf', 2.4 * MB, 340 * DAY, 1),
      file('budget-2027.numbers', 410_000, 5 * HOUR, 11),
    ]),
    folder('Pictures', [
      folder('2026', [
        file('IMG_4821.HEIC', 3.2 * MB, 30 * DAY),
        file('IMG_4822.HEIC', 3.0 * MB, 30 * DAY),
        file('IMG_5103.MOV', 212 * MB, 8 * DAY),
      ]),
      file('wedding-album.zip', 4.2 * GB, 400 * DAY, 1),
    ]),
    folder('Music', [file('demo-mix-v3.wav', 61 * MB, 22 * DAY, 4)]),
    folder('Projects', [
      folder('glaze', [file('README.md', 3_284, 40 * MIN, 31), file('notes.txt', 900, 3 * HOUR, 5)]),
    ]),
  ]);

export const activity = (): ActivityEvent[] => [
  { id: 'a1', at: ago(2 * MIN), kind: 'backup', title: 'Backed up 38 changed files', detail: '214 MB · 31 already on server' },
  { id: 'a2', at: ago(47 * MIN), kind: 'backup', title: 'Backed up 4 changed files', detail: '1.2 MB' },
  { id: 'a3', at: ago(3 * HOUR), kind: 'restore', title: 'Restored “outline.md”', detail: 'Version from Dec 6, 21:40' },
  { id: 'a4', at: ago(26 * HOUR), kind: 'drive', title: 'Photos SSD connected', detail: '1,204 new photos queued' },
  { id: 'a5', at: ago(3 * DAY), kind: 'settings', title: 'Excluded “Disk images”', detail: 'Saves 22 GB' },
];

const backblaze: Destination = {
  kind: 'backblaze', name: 'Backblaze', factors: ['sms', 'totp'], accountLinks: true,
  // Glaze uploads can't be restored from Backblaze until the engine uses its key scheme.
  restore: 'unavailable', licencePerBackup: true, adoptBackup: true, readsPaths: true,
  accountUrl: 'https://www.backblaze.com/',
};

const homeServer: Destination = {
  kind: 'glaze', name: 'Home server', url: 'https://backup.example.com', factors: ['totp'], accountLinks: false,
  restore: 'direct', licencePerBackup: false, adoptBackup: false, readsPaths: false,
  mode: 'owner', version: '0.9.2',
};

/** A fresh copy of a destination, with optional overrides (a connected server's own name and address). */
export const destination = (kind: DestinationKind, overrides: Partial<Destination> = {}): Destination => ({
  ...(kind === 'backblaze' ? backblaze : homeServer),
  ...overrides,
});

/** Backups the account already has, so naming this computer can offer to continue one. */
export const existingBackups = (kind: DestinationKind): string[] =>
  kind === 'backblaze'
    ? ['Alex’s MacBook Pro', 'ALEX-LAPTOP', 'thinkpad', 'Studio iMac', 'Living Room PC', 'homelab']
    : ['Studio iMac', 'homelab'];

/** Issues that only exist for one destination. */
export const destinationIssues = (name: string): Record<string, Issue> => ({
  'server-unreachable': {
    id: 'server-unreachable', severity: 'warning', destination: 'glaze',
    title: `Can’t reach ${name}`,
    detail: 'Your internet connection is fine, but the server isn’t answering. Backups resume when it’s back.',
    action: { label: 'Try again', kind: 'retry' },
  },
  'cert-changed': {
    id: 'cert-changed', severity: 'error', destination: 'glaze',
    title: `${name}’s identity changed`,
    detail: 'Its certificate no longer matches the one you trusted, so uploads are stopped. This can be a renewed certificate, or someone intercepting the connection.',
    action: { label: 'Review certificate…', kind: 'open-settings' },
  },
});

export const SELF_SIGNED_FINGERPRINT = '3A:9F:C2:71:0B:5E:D8:44:A6:19:E3:7C:52:B0:8D:F1:26:C4:9A:37:6E:01:BB:58:D2:4F:93:AC:15:E7:60:2D';
