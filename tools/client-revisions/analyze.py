#!/usr/bin/env python3
"""Cross-version string analysis of Backblaze macOS client binaries.
usage: analyze.py <strdir> <outdir>
strdir/<version>/<binary>.txt = sorted unique strings (arm64 slice)
"""
import os, re, sys, json
from collections import OrderedDict

strdir, outdir = sys.argv[1], sys.argv[2]
os.makedirs(outdir, exist_ok=True)

def vkey(v): return tuple(int(x) for x in v.split('.'))
versions = sorted(os.listdir(strdir), key=vkey)
KEY_BINS = ['bztransmit', 'bztransmit_legacy', 'bzserv', 'bzfilelist', 'bzdoinstall',
            'bzinstall_mate', 'bzcli', 'bzbmenu', 'BackblazeApp', 'BackblazeRestore']

def load(v, b):
    p = os.path.join(strdir, v, b + '.txt')
    if not os.path.exists(p): return None
    with open(p, encoding='latin-1') as f:
        return set(l.rstrip('\n') for l in f)

# --- volatile-noise normaliser (so diffs show real changes, not build stamps)
VER_RE = re.compile(r'\b\d+\.\d+\.\d+\.\d{3,4}\b')
DATE_RE = re.compile(r'\b(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) [ 0-9]\d 20\d\d\b|\b\d\d:\d\d:\d\d\b')
HEXJUNK = re.compile(r'^[\x20-\x7e]{4,}$')
def norm(s):
    s = VER_RE.sub('<VER>', s)
    s = DATE_RE.sub('<DATE>', s)
    return s
def interesting(s):
    if not HEXJUNK.match(s): return False
    if len(s) < 6: return False
    # drop likely random byte runs: low ratio of letters
    letters = sum(c.isalpha() for c in s)
    if letters < len(s) * 0.5: return False
    if re.fullmatch(r'[A-Za-z0-9+/=]{6,}', s) and not re.search(r'[a-z]{3}', s): return False
    if s.startswith(('_$s', '$s', '_OBJC_', '__swift', '_symbolic', '$ss')): return False
    return True

# --- protocol facets
FACETS = OrderedDict([
    ('endpoints', re.compile(r'(/?b2api/v\d+/[a-z_0-9]+|(?<![A-Za-z0-9])/?api2?/[a-z_0-9]+(?:\.xml)?|\bb2_[a-z_]{4,}\b)')),
    ('hosts', re.compile(r'([a-z0-9%_\-]+\.(?:backblaze|backblazeb2)\.com[^\s"\'<>]*|%[A-Z0-9_]+_HOST%[^\s"\'<>]*)')),
    ('formats', re.compile(r'(bz_many_files[_0-9a-z]*|bzff[0-9a-z_]*|bzcf_[a-z0-9]+|bzcomb[a-z_]*|bzend|_zxq[a-z_0-9]*|bz_done[a-z_]*|bzdataz[a-z_.]*|BzVault[A-Za-z]+Format|bz_tofix[a-z_]*|bzfileids[a-z_.]*)')),
    ('user_agents', re.compile(r'(User-Agent:[^\r\n]*|backblaze_agent[^\s"]*|BackblazeInstaller[^\s"]*|bz[a-z_]+/%s)')),
    ('auth', re.compile(r'(bz_auth_token|bz_v\d|authToken|clientToken|challenge[A-Za-z_]*|credentialsType|identityType|accountEmail|totp|sms|emailMfa|email_mfa|backupCode|sso[A-Za-z_]*|bzchk|bzauthenticatemethod|actualkey|bzsanity[a-z_]*|groupToken)', re.I)),
    ('crypto', re.compile(r'(OpenSSL \d[\w.\- ]*|libcurl/\d[\w.]*|curl \d+\.\d+\.\d+|zlib[ /]?\d[\w.]*|SQLite[ format]*\d[\w.]*|AES[-_]?\d{3}[-_A-Za-z]*|RSA[-_ ]OAEP|PKCS#?\d+|pek[a-z_]*|SHA-?(?:1|256|512))', re.I)),
    ('xml_attrs', re.compile(r'\b(bz[a-z_]{3,})="')),
    ('form_fields', re.compile(r'name="([a-z_0-9]+)"')),
    ('source_files', re.compile(r'([A-Za-z_0-9]+\.(?:cpp|mm|swift|c))\b')),
])

def facets_for(strings):
    out = {k: set() for k in FACETS}
    for s in strings:
        for k, rx in FACETS.items():
            for m in rx.findall(s):
                if isinstance(m, tuple): m = m[0]
                out[k].add(norm(m).lstrip('/') if k=='endpoints' else norm(m))
    return out

summary = OrderedDict()
facet_by_ver = {}
for v in versions:
    allf = {k: set() for k in FACETS}
    perbin = {}
    for b in KEY_BINS:
        S = load(v, b)
        if S is None: continue
        f = facets_for(S)
        perbin[b] = f
        for k in FACETS: allf[k] |= f[k]
    facet_by_ver[v] = (allf, perbin)

# facet evolution (union over all binaries), consecutive diffs
with open(os.path.join(outdir, 'facets_evolution.md'), 'w') as o:
    o.write('# Protocol facet evolution (union of key binaries)\n\n')
    for k in FACETS:
        o.write(f'\n## {k}\n\n')
        first = facet_by_ver[versions[0]][0][k]
        o.write(f'**{versions[0]} baseline ({len(first)})**: ' + ', '.join(sorted(first)) + '\n\n')
        for a, b in zip(versions, versions[1:]):
            A, B = facet_by_ver[a][0][k], facet_by_ver[b][0][k]
            add, rem = sorted(B - A), sorted(A - B)
            if add or rem:
                o.write(f'- **{a} → {b}**\n')
                if add: o.write('  - `+` ' + ', '.join(f'`{x}`' for x in add) + '\n')
                if rem: o.write('  - `-` ' + ', '.join(f'`{x}`' for x in rem) + '\n')

# endpoint matrix per binary
with open(os.path.join(outdir, 'endpoint_matrix.tsv'), 'w') as o:
    eps = sorted(set().union(*[facet_by_ver[v][0]['endpoints'] for v in versions]))
    o.write('endpoint\t' + '\t'.join(versions) + '\n')
    for e in eps:
        row = []
        for v in versions:
            bins = [b for b, f in facet_by_ver[v][1].items() if e in f['endpoints']]
            row.append(','.join(x.replace('bztransmit', 'tx').replace('_legacy', 'L') for x in bins) or '.')
        o.write(e + '\t' + '\t'.join(row) + '\n')

# full normalised string diffs per binary
dd = os.path.join(outdir, 'strdiff'); os.makedirs(dd, exist_ok=True)
counts = []
for b in KEY_BINS:
    for a, c in zip(versions, versions[1:]):
        A, C = load(a, b), load(c, b)
        if A is None or C is None: continue
        An = {norm(s) for s in A if interesting(s)}
        Cn = {norm(s) for s in C if interesting(s)}
        add, rem = sorted(Cn - An), sorted(An - Cn)
        counts.append((b, a, c, len(add), len(rem)))
        with open(os.path.join(dd, f'{b}__{a}__{c}.diff'), 'w') as o:
            for s in rem: o.write('- ' + s + '\n')
            for s in add: o.write('+ ' + s + '\n')
with open(os.path.join(outdir, 'strdiff_counts.tsv'), 'w') as o:
    o.write('binary\tfrom\tto\tadded\tremoved\n')
    for r in counts: o.write('\t'.join(map(str, r)) + '\n')
print('versions:', versions)
print('wrote', outdir)
