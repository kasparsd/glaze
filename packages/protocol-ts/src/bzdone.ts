// bzdone.ts — the `bz_done_YYYYMMDD_0.dat` version 5 line codec (canonical).
//
// One line = 14 tab-separated columns (docs/protocol/spec.md §4, "bz_done v5"):
//   5 | action | flags | timestamp | fguid | thread | fileId | chunkInfo | plaintextSha1 |
//   createTimeMs | modTimeMs | chunkFileRef | sizeBytes | path
//
// Evidence: the column order comes from public parsers and the client author's decoder ring;
// `k0_n00000` and the real fguid are CONFIRMED on disk (capture-log §7). Everything that no source
// shows is labelled ASSUMED below, and lives in this file and its Rust and Swift ports only.

export const BZDONE_VERSION = '5';
export const BZDONE_FIELDS = 14;

export type BzdoneAction = '+' | '=' | '-' | 'x' | '!';

/**
 * ASSUMED placeholders. No capture shows the flags, thread or "empty" column values the client
 * writes for each record kind, so Glaze picks the most plausible and keeps them here:
 * - `flags`: the spec lists `m--/d--/---/dp-/b--`; Glaze writes `---` for every line.
 * - `thread`: REPORTED `u--`. Every real upload line the client's author quotes (`+ k5` parts,
 *   `!` records) carries it (docs/plan/brianwski/archive/2022.md, 2023.md). `-` lines use it too.
 * - a column that does not apply is filled with `-` to its width (as `k-_n-----` and the `-`
 *   chunkFileRef show): 83 for the fguid, 40 for the SHA-1, 16 for a time.
 */
export const BZDONE_FLAGS_DEFAULT = '---';
export const BZDONE_THREAD_UPLOAD = 'u--';
export const BZDONE_THREAD_NONE = 'u--';
export const FGUID_NONE = '-'.repeat(83);
/**
 * REPORTED fguid column of a `!` reassembly record, from real lines quoted by the client's author:
 * `r_h<hguid>` with dashes for fileId, date, time, vault and tome, keeping the cluster.
 */
export function reassemblyFguid(hguid: string, cluster: string): string {
  return `r_h${hguid}_f${'-'.repeat(16)}_d${'-'.repeat(8)}_m${'-'.repeat(6)}_c${cluster}_v${'-'.repeat(7)}_t${'-'.repeat(4)}`;
}
const SHA1_NONE = '-'.repeat(40);
const TIME_NONE = '-'.repeat(16);

/** `k0_n00000` whole file, `k5_nXXXXX` part of a large file, `k1_nXXXXX` reassembly, `k-_n-----` none. */
export type BzdoneChunk =
  | { kind: 'whole' }
  | { kind: 'part'; index: number }
  | { kind: 'reassembly'; count: number }
  | { kind: 'none' };

export interface BzdoneLine {
  action: BzdoneAction;
  flags: string;
  /** 14 digits, YYYYMMDDHHMMSS, UTC (ASSUMED UTC: the fguid's date and time are). */
  timestamp: string;
  fguid: string;
  thread: string;
  fileId: bigint;
  chunk: BzdoneChunk;
  /** SHA-1 of the plaintext (of the part, for `k5`). Null prints 40 dashes. */
  sha1: string | null;
  createMs: bigint | null;
  modMs: bigint | null;
  /** The `cf<16hex>` id of a large-file part. Null prints `-`. */
  chunkFileId: bigint | null;
  size: bigint;
  path: string;
}

const hex = (n: bigint, width: number) => n.toString(16).padStart(width, '0');

function chunkText(c: BzdoneChunk): string {
  switch (c.kind) {
    case 'whole': return 'k0_n00000';
    case 'part': return `k5_n${hex(BigInt(c.index), 5)}`;
    case 'reassembly': return `k1_n${hex(BigInt(c.count), 5)}`;
    case 'none': return 'k-_n-----';
  }
}

function parseChunk(s: string): BzdoneChunk {
  if (s === 'k0_n00000') return { kind: 'whole' };
  if (s === 'k-_n-----') return { kind: 'none' };
  const m = /^k([51])_n([0-9a-f]{5})$/.exec(s);
  if (!m) throw new Error(`bz_done: bad chunkInfo ${JSON.stringify(s)}`);
  const n = parseInt(m[2]!, 16);
  return m[1] === '5' ? { kind: 'part', index: n } : { kind: 'reassembly', count: n };
}

/** Encode one line, without the trailing newline. */
export function encodeBzdoneLine(l: BzdoneLine): string {
  for (const [name, v] of [['flags', l.flags], ['fguid', l.fguid], ['thread', l.thread], ['path', l.path]] as const) {
    if (/[\t\r\n]/.test(v)) throw new Error(`bz_done: ${name} has a tab or newline`);
  }
  if (!/^[0-9]{14}$/.test(l.timestamp)) throw new Error('bz_done: timestamp must be 14 digits');
  if (l.sha1 !== null && !/^[0-9a-f]{40}$/.test(l.sha1)) throw new Error('bz_done: sha1 must be 40 lowercase hex');
  return [
    BZDONE_VERSION,
    l.action,
    l.flags,
    l.timestamp,
    l.fguid,
    l.thread,
    hex(l.fileId, 16),
    chunkText(l.chunk),
    l.sha1 ?? SHA1_NONE,
    l.createMs === null ? TIME_NONE : hex(l.createMs, 16),
    l.modMs === null ? TIME_NONE : hex(l.modMs, 16),
    l.chunkFileId === null ? '-' : `cf${hex(l.chunkFileId, 16)}`,
    l.size.toString(10),
    l.path,
  ].join('\t');
}

/** Parse one line (no trailing newline). The path is the last column and may not hold a tab. */
export function parseBzdoneLine(line: string): BzdoneLine {
  const f = line.split('\t');
  if (f.length !== BZDONE_FIELDS) throw new Error(`bz_done: ${f.length} columns, want ${BZDONE_FIELDS}`);
  if (f[0] !== BZDONE_VERSION) throw new Error(`bz_done: version ${JSON.stringify(f[0])} is not 5`);
  if (!['+', '=', '-', 'x', '!'].includes(f[1]!)) throw new Error(`bz_done: bad action ${JSON.stringify(f[1])}`);
  const optHex = (s: string, width: number): bigint | null => {
    if (s === '-'.repeat(width)) return null;
    if (!new RegExp(`^[0-9a-f]{${width}}$`).test(s)) throw new Error(`bz_done: bad hex column ${JSON.stringify(s)}`);
    return BigInt('0x' + s);
  };
  const chunkFile = f[11]!;
  let chunkFileId: bigint | null = null;
  if (chunkFile !== '-') {
    const m = /^cf([0-9a-f]{16})$/.exec(chunkFile);
    if (!m) throw new Error(`bz_done: bad chunkFileRef ${JSON.stringify(chunkFile)}`);
    chunkFileId = BigInt('0x' + m[1]!);
  }
  if (!/^[0-9]{14}$/.test(f[3]!)) throw new Error('bz_done: timestamp must be 14 digits');
  if (!/^[0-9a-f]{16}$/.test(f[6]!)) throw new Error('bz_done: fileId must be 16 lowercase hex');
  if (!/^[0-9]+$/.test(f[12]!)) throw new Error('bz_done: size must be decimal');
  const sha1 = f[8]! === SHA1_NONE ? null : f[8]!;
  if (sha1 !== null && !/^[0-9a-f]{40}$/.test(sha1)) throw new Error('bz_done: sha1 must be 40 lowercase hex');
  return {
    action: f[1] as BzdoneAction,
    flags: f[2]!,
    timestamp: f[3]!,
    fguid: f[4]!,
    thread: f[5]!,
    fileId: BigInt('0x' + f[6]!),
    chunk: parseChunk(f[7]!),
    sha1,
    createMs: optHex(f[9]!, 16),
    modMs: optHex(f[10]!, 16),
    chunkFileId,
    size: BigInt(f[12]!),
    path: f[13]!,
  };
}

/** The daily file a line belongs in: `bz_done_YYYYMMDD_0.dat`, dated by the line's timestamp. */
export function bzdoneFileName(timestamp: string): string {
  return `bz_done_${timestamp.slice(0, 8)}_0.dat`;
}
