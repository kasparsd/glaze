// Fails when a committed official-shape fixture holds anything that looks like a secret or an
// identity: a token, a key, an email, a long hex id (hguid, fileId, SHA-1), a long digit run, a
// long base64 run. The fixtures keep only format tokens, so a hit means shape.py kept a value.
//
//   node e2e/fixtures/check-secrets.ts            (checks e2e/fixtures/official/*.json)

import fs from 'node:fs';
import path from 'node:path';

const PATTERNS: Array<[string, RegExp]> = [
  ['an email address', /[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/],
  ['a long hex run (id, hash or key)', /[0-9a-fA-F]{20,}/],
  ['a long digit run', /[0-9]{9,}/],
  ['a PEM block', /-----BEGIN/],
  ['a Backblaze token (ct_1_ / 3_ / 5_ / 1_)', /\b(ct_1_|[1-5]_[0-9A-Za-z-]{8,})/],
  ['a long base64-like run', /[A-Za-z0-9+/=_-]{32,}/],
  ['a dotted IP address', /\b[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}\b/],
];

/** Strings that are protocol constants or endpoint names, not values. */
const ALLOWED = [/^(POST|GET) \/[A-Za-z0-9_./*]+$/, /^[a-z]+\/[a-z0-9.+-]+$/, /^enum:(0123456789|123456789|1234)$/];

/** Problems in `text` (the whole fixture as JSON text), each naming what was matched. */
export function secretProblems(text: string): string[] {
  const out: string[] = [];
  const strings: string[] = [];
  const walk = (v: unknown): void => {
    if (typeof v === 'string') strings.push(v);
    else if (Array.isArray(v)) v.forEach(walk);
    else if (v && typeof v === 'object') for (const [k, x] of Object.entries(v)) { strings.push(k); walk(x); }
  };
  walk(JSON.parse(text));
  for (const s of strings) {
    if (ALLOWED.some((re) => re.test(s))) continue;
    for (const [what, re] of PATTERNS) if (re.test(s)) out.push(`${what}: ${s.length > 60 ? s.slice(0, 20) + '...' : s}`);
  }
  return [...new Set(out)];
}

export function checkDir(dir: string): Array<{ file: string; problems: string[] }> {
  return fs.readdirSync(dir).filter((f) => f.endsWith('.json')).sort()
    .map((f) => ({ file: f, problems: secretProblems(fs.readFileSync(path.join(dir, f), 'utf8')) }));
}

if (import.meta.main) {
  const dir = path.join(import.meta.dirname, 'official');
  let bad = 0;
  for (const r of checkDir(dir)) {
    if (r.problems.length > 0) { bad++; console.error(`${r.file}:\n  ${r.problems.join('\n  ')}`); }
  }
  if (bad > 0) { console.error('fixtures hold values that look secret; fix shape.py, regenerate, and do not commit them'); process.exit(1); }
  console.log('fixtures hold only shapes');
}
