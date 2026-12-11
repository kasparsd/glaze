import type { ExcludeRule, Platform } from './types';

/**
 * What gets skipped, for the Exclusions pane: a readable summary of the engine's list
 * (packages/bzengine/src/official_excludes.tsv), which is the official Backblaze client's.
 * `fixed` entries always apply; `defaults` can be turned off (`--exclude '!pattern'`).
 */

export interface SkipGroup {
  id: string;
  label: string;
  /** What the person sees: extensions or paths, in this OS's form. */
  patterns: string;
  /** Test on a lowercase, `/`-separated path. */
  matches: (path: string) => boolean;
}

export interface SkipList {
  fixed: SkipGroup[];
  defaults: SkipGroup[];
}

type Os = 'macos' | 'windows' | 'linux';
const os = (p: Platform): Os => (p === 'ios' ? 'macos' : p);

const has = (...parts: string[]) => (q: string) => parts.some((s) => q.includes(s));
const ends = (...parts: string[]) => (q: string) => parts.some((s) => q.endsWith(s));
const group = (id: string, label: string, patterns: string, matches: SkipGroup['matches']): SkipGroup => ({ id, label, patterns, matches });
const type = (id: string, label: string, list: string[]): SkipGroup =>
  group(id, label, list.map((x) => `.${x}`).join(' '), ends(...list.map((x) => `.${x}`)));

/** The 44 default file types, the same on every OS. */
const defaultTypes = [
  type('programs', 'Programs and system files', ['exe', 'dll', 'dl_', 'msi', 'cab', 'sys', 'appicon', 'appinfo']),
  type('images', 'Disk images', ['dmg', 'iso', 'sparseimage', 'wim']),
  type('vms', 'Virtual machines', ['vmdk', 'vdi', 'vhd', 'vhdx', 'vmc', 'vmem', 'vmsd', 'vmsn', 'vmss', 'vmx', 'vmxf', 'vsv', 'vud', 'pva', 'pvi', 'pvm', 'pvs', 'hdd', 'hds', 'fdd', 'vo1', 'vo2', 'nvram']),
  type('other', 'Logs, caches and other', ['log', 'ost', 'o', 'mem', 'menudata', 'ithmb', 'qtch', 'drk', 'wab~']),
];

export function skippedTypes(p: Platform): SkipList {
  return {
    fixed: os(p) === 'macos' ? [type('mac-types', 'Xcode downloads and lock files', ['xip', 'ithmb', 'lockn'])] : [],
    defaults: defaultTypes,
  };
}

const folders: Record<Os, SkipList> = {
  macos: {
    fixed: [
      group('system', 'macOS and installed apps', '/System, /Library, /Applications, /private, /usr, /opt', (q) => /^\/(system|library|applications|private|usr|opt)\//.test(q)),
      group('caches', 'Caches and logs', '~/Library/Caches, ~/Library/Logs', has('/library/caches/', '/library/logs/')),
      group('trash', 'Trash', '~/.Trash, .Trashes on drives', has('/.trash/', '/.trashes/')),
      group('cloud', 'Cloud storage folders', '~/Library/CloudStorage', has('/library/cloudstorage/')),
      group('developer', 'Developer data', '~/Library/Developer', has('/library/developer/')),
      group('apps', 'Some app data', 'Google, Firefox and BraveSoftware in Application Support', has('/application support/google/', '/application support/firefox/', '/application support/bravesoftware/')),
      group('containers', 'Containers', '~/.colima, ~/.local/share/containers, ~/OrbStack', has('/.colima/', '/.local/share/containers/', '/orbstack/docker/')),
      group('timemachine', 'Time Machine backups', 'Backups.backupdb', has('/backups.backupdb/')),
      group('metadata', 'Finder and Spotlight files', '.DS_Store, .Spotlight-V100, .fseventsd', (q) => has('/.spotlight-v100/', '/.fseventsd/')(q) || q.endsWith('/.ds_store')),
    ],
    defaults: [group('podcasts', 'Podcasts', 'iTunes podcasts', has('/itunes media/podcasts/', '/itunes music/podcasts/'))],
  },
  windows: {
    fixed: [
      group('system', 'Windows and installed programs', 'Windows, Windows.old, Program Files', has(':/windows/', ':/windows.old/', ':/program files/', ':/program files (x86)/')),
      group('recycle', 'Recycle Bin and restore points', '$Recycle.Bin, System Volume Information', has('/$recycle.bin/', '/system volume information/')),
      group('swap', 'Memory swap files', 'pagefile.sys, hiberfil.sys, swapfile.sys', ends('/pagefile.sys', '/hiberfil.sys', '/swapfile.sys')),
      group('thumbs', 'Thumbnail and icon caches', 'Thumbs.db, thumbcache, IconCache.db', ends('/thumbs.db', '/iconcache.db')),
      group('security', 'Antivirus and driver data', 'Parts of ProgramData', has(':/programdata/mcafee/', ':/programdata/norton/', ':/programdata/nvidia/')),
    ],
    defaults: [
      group('temp', 'Temporary files', 'AppData\\Local\\Temp', has('/appdata/local/temp/')),
      group('browsers', 'Browser caches and history', 'Chrome, Firefox and Internet Explorer in AppData', has('/appdata/local/google/', '/appdata/local/mozilla/')),
      group('registry', 'Windows registry files', 'ntuser.dat, usrclass.dat', ends('/ntuser.dat', '/usrclass.dat')),
      group('podcasts', 'Podcasts', 'iTunes podcasts', has('/itunes media/podcasts/', '/itunes music/podcasts/')),
    ],
  },
  // There is no official Linux client: these two are Glaze's own.
  linux: {
    fixed: [
      group('caches', 'App caches', '~/.cache', has('/.cache/')),
      group('trash', 'Trash', '~/.local/share/Trash', has('/.local/share/trash/')),
    ],
    defaults: [],
  },
};

export const skippedFolders = (p: Platform) => folders[os(p)];

export type Verdict = { skipped: boolean; why: string };

/** "Is this file skipped?" `off` holds the ids of defaults the person turned off. */
export function check(p: Platform, input: string, own: ExcludeRule[], off: string[]): Verdict {
  const q = input.trim().toLowerCase().replaceAll('\\', '/');
  const mine = own.find((r) => r.enabled && (r.kind === 'type' ? q.endsWith(r.pattern) : q.includes(`/${r.pattern}/`)));
  if (mine) return { skipped: true, why: `Your exclusion: ${mine.pattern}` };
  const lists = [skippedTypes(p), skippedFolders(p)];
  const fixed = lists.flatMap((l) => l.fixed).find((g) => g.matches(q));
  if (fixed) return { skipped: true, why: `Always skipped: “${fixed.label}”.` };
  const matching = lists.flatMap((l) => l.defaults).filter((g) => g.matches(q));
  const on = matching.find((g) => !off.includes(g.id));
  if (on) return { skipped: true, why: `Skipped by default: “${on.label}”. You can turn this off below.` };
  return { skipped: false, why: 'No rule matches it.' };
}
