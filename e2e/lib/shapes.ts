// Request shapes: the same classification as e2e/fixtures/shape.py, applied to what Glaze sent
// (the emulator's journal), and a comparison against the committed official fixtures.

import fs from 'node:fs';
import path from 'node:path';

export interface Journal {
  seq: number; at?: number; ms?: number | null; inflight?: number; method: string; path: string; pod: number | null; status: number | null; fault: boolean;
  headers: { names: string[]; contentType: string; userAgent: string; authorization: string; accountId: boolean };
  query: string[];
  body: { kind: string; len: number; json?: unknown; text?: string; parts?: Array<{ name: string; filename: string | null; contentType: string | null; size: number; value?: string }> };
}

const ENUM_KEYS = new Set(['action', 'credentialsType', 'challengeType', 'clientType', 'identityType', 'os', 'method', 'dataType',
  'bzauthenticatemethod', 'bzchk', 'version', 'beginBackupTime', 'lastBackupTime', 'hexTopLevelDriveName', 'backup_stage', 'bz_comb_version',
  'reason', 'plat', 'result', 'enableTrustedClient', 'infoRequested', 'restoreSuccess', 'missingChunks', 'cluster_num', 'clusterNum', 'is_speed_test']);
/**
 * Fields that carry a random hex id (account id, host id). Their format is told by the field,
 * not the value: a random 12-character hex id is all digits about once in 1,000 draws, and
 * would class as `digits` and flake the snapshot.
 */
const HEX_ID_KEYS = new Set(['accountId', 'hexAccountId', 'hex_account_id', 'nqhostHex', 'nqhost_hex']);
/** Fields whose value is a short hash (4 hex characters): the official shape says `text`; by value, an all-digit draw would class as `digits`. */
const TEXT_KEYS = new Set(['bzsanity']);
const SAFE_ENUM = /^[A-Za-z0-9_./:+-]{1,40}$/;

/** The format token of one value (port of `leaf` in shape.py). */
export function leaf(key: string, v: unknown): string {
  if (v === null || v === undefined) return 'null';
  if (typeof v === 'boolean') return 'bool';
  if (typeof v === 'number') return Number.isInteger(v) ? 'int' : 'float';
  const s = String(v);
  if (s === '') return 'empty';
  if (/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(s)) return 'email';
  if ((key === 'cluster_num' || key === 'clusterNum') && /^[0-9]{3}$/.test(s)) return 'cluster';
  if (ENUM_KEYS.has(key) && SAFE_ENUM.test(s) && !/^[0-9a-f]{16,}$/.test(s)) return `enum:${s}`;
  if (TEXT_KEYS.has(key)) return 'text';
  if (HEX_ID_KEYS.has(key) && /^[0-9a-f]{8,}$/.test(s)) return [16, 24, 32, 40, 64].includes(s.length) ? `hex${s.length}` : 'hex';
  if (/^[0-9]+$/.test(s)) return s.length === 14 ? 'digits14' : 'digits';
  if (/^[0-9a-f]{8,}$/.test(s)) return [16, 24, 32, 40, 64].includes(s.length) ? `hex${s.length}` : 'hex';
  if (/^-----BEGIN [A-Z ]+-----/.test(s)) return 'pem';
  if (/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(s)) return 'uuid';
  if (/^[A-Za-z0-9+/=_-]{40,}$/.test(s)) return 'b64';
  return 'text';
}

export type Shape = string | { [k: string]: Shape } | Shape[];
export function shapeOf(key: string, v: unknown): Shape {
  if (Array.isArray(v)) {
    if (v.length === 0) return ['array'];
    const toks = new Set(v.map((x) => JSON.stringify(shapeOf(key, x))));
    const first = shapeOf(key, v[0]);
    return toks.size === 1 || typeof first !== 'string' ? ['array', first] : ['array', [...new Set(v.map((x) => String(shapeOf(key, x))))].sort().join('|')];
  }
  if (v !== null && typeof v === 'object') return Object.fromEntries(Object.entries(v as Record<string, unknown>).map(([k, x]) => [k, shapeOf(k, x)]));
  return leaf(key, v);
}

export interface EndpointShape {
  count: number;
  request: {
    host: string; headers: string[]; content_type: string; user_agent: string; query: string[];
    body: 'empty' | 'binary' | { json: Shape } | { text: string } | { multipart: Array<{ name: string; filename?: string; content_type?: string; value: string; optional?: boolean }> };
  };
}
export interface Fixture { capture: string; calls: number; endpoints: Record<string, EndpointShape>; flows: Record<string, string[]>; timing: Record<string, Record<string, number>>; between_clientversion: Array<{ sync_host_info: number; batches: number }> }

export const fixturesDir = path.join(import.meta.dirname, '..', 'fixtures', 'official');
export function loadFixtures(): Fixture[] {
  return fs.readdirSync(fixturesDir).filter((f) => f.endsWith('.json')).sort().map((f) => JSON.parse(fs.readFileSync(path.join(fixturesDir, f), 'utf8')) as Fixture);
}

const normName = (n: string): string => n.replace(/[0-9a-f]{12,}/g, (m) => `<hex${m.length}>`).replace(/[0-9]{4,}/g, (m) => `<d${m.length}>`);

/** The leaf alternatives: `a|b` → set. */
const alts = (t: string): Set<string> => new Set(t.split('|'));

/** Keys whose value is the host's own (platform, volume name): only the key and its presence are compared. */
const HOST_VALUE_KEYS = new Set(['plat', 'top_level_drive_name_hex']);

/** Problems of `actual` against `expected` (a merged official shape); `path` names where. */
export function compare(actual: Shape, expected: Shape, at: string): string[] {
  if (typeof expected === 'string') {
    if (typeof actual !== 'string') return [`${at}: want ${expected}, got a structure`];
    return expected === 'variant' || HOST_VALUE_KEYS.has(at.split('.').pop() ?? '') || alts(expected).has(actual) || alts(expected).has('text') ? [] : [`${at}: want ${expected}, got ${actual}`];
  }
  if (Array.isArray(expected)) {
    if (!Array.isArray(actual)) return [`${at}: want an array`];
    if (expected.length < 2 || actual.length < 2) return [];
    const e = expected[1]!;
    const a = actual[1]!;
    if (typeof e === 'string' && typeof a === 'string') return [...alts(a)].every((x) => alts(e).has(x)) ? [] : [`${at}[]: want ${e}, got ${a}`];
    return compare(a, e, `${at}[]`);
  }
  if (typeof actual !== 'object' || Array.isArray(actual)) return [`${at}: want an object`];
  const optional = new Set<string>((expected['?'] as unknown as string[] | undefined) ?? []);
  const eKeys = Object.keys(expected).filter((k) => k !== '?');
  const aKeys = Object.keys(actual);
  const out: string[] = [];
  for (const k of aKeys) if (!eKeys.includes(k)) out.push(`${at}.${k}: not in the official request`);
  for (const k of eKeys) if (!aKeys.includes(k) && !optional.has(k)) out.push(`${at}.${k}: missing (official always sends it)`);
  const common = aKeys.filter((k) => eKeys.includes(k));
  if (JSON.stringify(common) !== JSON.stringify(eKeys.filter((k) => aKeys.includes(k)))) out.push(`${at}: key order ${common.join(',')} (official ${eKeys.join(',')})`);
  for (const k of common) out.push(...compare((actual as Record<string, Shape>)[k]!, (expected as Record<string, Shape>)[k]!, `${at}.${k}`));
  return out;
}

const MEANINGFUL = ['authorization', 'account-id', 'content-type', 'user-agent'];

/** Problems of one journal entry against an official endpoint shape. */
export function compareRequest(j: Journal, e: EndpointShape['request']): string[] {
  const out: string[] = [];
  const have = j.headers.names.map((n) => n.toLowerCase());
  const want = e.headers.map((n) => n.toLowerCase());
  for (const h of MEANINGFUL) {
    if (want.includes(h) !== have.includes(h)) out.push(`header ${h}: official ${want.includes(h) ? 'sends' : 'omits'} it, Glaze ${have.includes(h) ? 'sends' : 'omits'} it`);
  }
  const ct = j.headers.contentType.replace(/;\s*boundary=.*/, '');
  if (e.content_type !== ct) out.push(`content-type: official ${JSON.stringify(e.content_type)}, Glaze ${JSON.stringify(ct)}`);
  if (JSON.stringify([...j.query].sort()) !== JSON.stringify(e.query)) out.push(`query: official [${e.query}], Glaze [${[...j.query].sort()}]`);
  const body = e.body;
  if (typeof body === 'object' && 'json' in body) {
    let v: unknown = j.body.json;
    if (v === undefined) return [...out, 'body: official sends JSON, Glaze sent none'];
    if (typeof v === 'string') { try { v = JSON.parse(v); } catch { /* shape of a string */ } }
    out.push(...compare(shapeOf('', v), body.json, 'body'));
  } else if (typeof body === 'object' && 'multipart' in body) {
    if (j.body.kind !== 'multipart' || !j.body.parts) return [...out, 'body: official sends multipart, Glaze did not'];
    const parts = j.body.parts;
    const eNames = body.multipart.map((p) => p.name);
    const aNames = parts.map((p) => p.name);
    for (const n of aNames) if (!eNames.includes(n)) out.push(`part ${n}: not in the official request`);
    for (const p of body.multipart) if (!aNames.includes(p.name) && !p.optional) out.push(`part ${p.name}: missing (official always sends it)`);
    const common = aNames.filter((n) => eNames.includes(n));
    if (JSON.stringify(common) !== JSON.stringify(eNames.filter((n) => aNames.includes(n)))) out.push(`part order ${common.join(',')} (official ${eNames.join(',')})`);
    for (const p of parts) {
      const w = body.multipart.find((x) => x.name === p.name);
      if (!w) continue;
      if ((w.filename === undefined) !== (p.filename === null) || (w.filename !== undefined && p.filename !== null && normName(p.filename) !== w.filename)) out.push(`part ${p.name}: filename ${p.filename} (official ${w.filename})`);
      if ((w.content_type ?? null) !== (p.contentType ?? null)) out.push(`part ${p.name}: content-type ${p.contentType} (official ${w.content_type})`);
      if (w.value !== 'binary' && p.value !== undefined) {
        const tok = leaf(p.name, p.value);
        if (!alts(w.value).has(tok) && !alts(w.value).has('text') && w.value !== 'variant' && !HOST_VALUE_KEYS.has(p.name)) out.push(`part ${p.name}: value ${tok} (official ${w.value})`);
      }
    }
  }
  return out;
}

/** The official shape of an endpoint, from the first fixture that has it. */
export function officialShape(fixtures: Fixture[], key: string): { fixture: string; shape: EndpointShape } | null {
  for (const f of fixtures) if (f.endpoints[key]) return { fixture: f.capture, shape: f.endpoints[key]! };
  return null;
}

/** Problems of `j` against the best-matching fixture that has the endpoint (fewest problems), and which fixture. */
export function bestCompare(fixtures: Fixture[], key: string, j: Journal): { fixture: string; problems: string[] } | null {
  let best: { fixture: string; problems: string[] } | null = null;
  for (const f of fixtures) {
    const e = f.endpoints[key];
    if (!e) continue;
    const problems = compareRequest(j, e.request);
    if (best === null || problems.length < best.problems.length) best = { fixture: f.capture, problems };
  }
  return best;
}

/**
 * The redacted shape of every request in an NDJSON journal (BZ_DEBUG_JOURNAL_FILE), per endpoint:
 * the distinct shapes in a stable order. Values never appear, only format tokens.
 */
/** Values that depend on the machine the client runs on: the snapshot says `host`, so Linux and macOS agree. */
const MACHINE_KEYS = new Set(['plat', 'os', 'top_level_drive_name_hex', 'hexTopLevelDriveName', 'deviceName', 'osVersion']);
function machineNeutral(v: Shape, key = ''): Shape {
  if (typeof v === 'string') return MACHINE_KEYS.has(key) ? 'host' : v;
  if (Array.isArray(v)) return v.map((x) => machineNeutral(x, key));
  return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, machineNeutral(x, k)]));
}

export function shapesOfJournal(ndjson: string): Record<string, unknown[]> {
  const out = new Map<string, Map<string, unknown>>();
  for (const line of ndjson.split('\n')) {
    if (!line.trim()) continue;
    const e = JSON.parse(line) as Journal & { fault: boolean };
    if (e.fault || e.path === '/healthz' || e.path.startsWith('/debug/')) continue;
    // A catalog segment is named by the volume: a UUID on macOS, a mount id on Linux.
    const key = `${e.method} ${normName(e.path.replace(/\/(uuid-[0-9a-f-]{36}|mnt-[0-9a-f]+)/g, '/<volume>'))}`;
    let body: unknown = 'empty';
    if (e.body.kind === 'json') { let v = e.body.json; if (typeof v === 'string') { try { v = JSON.parse(v); } catch { /* keep */ } } body = { json: machineNeutral(shapeOf('', v)) }; }
    else if (e.body.kind === 'multipart') {
      body = { multipart: (e.body.parts ?? []).map((p) => ({ name: p.name, ...(p.filename !== null ? { filename: normName(p.filename) } : {}), ...(p.contentType ? { content_type: p.contentType } : {}), value: p.value !== undefined ? String(machineNeutral(leaf(p.name, p.value), p.name)) : 'binary' })) };
    } else if (e.body.kind !== 'empty') body = { [e.body.kind]: e.body.kind === 'text' ? 'text' : 'binary' };
    const shape = {
      headers: e.headers.names.map((n) => n.toLowerCase()).filter((n) => !['host', 'connection', 'content-length', 'accept-encoding', 'accept', 'user-agent'].includes(n)),
      content_type: e.headers.contentType.replace(/;\s*boundary=.*/, ''),
      query: [...e.query].sort(), body,
    };
    const m = out.get(key) ?? new Map<string, unknown>();
    m.set(JSON.stringify(shape), shape);
    out.set(key, m);
  }
  return Object.fromEntries([...out.entries()].sort(([a], [b]) => a.localeCompare(b)).map(([k, m]) => [k, [...m.entries()].sort(([a], [b]) => a.localeCompare(b)).map(([, v]) => v)]));
}
