# Official request shapes from a mitmproxy capture: run through mitmdump (the mitmproxy Python
# module is only importable there):
#
#   CAPTURE=machine3 SHAPES_OUT=e2e/fixtures/official/machine3.json \
#     mitmdump -nq -r captures/wine-machine3/flows-....mitm -s e2e/fixtures/shape.py
#
# or `e2e/fixtures/make-fixtures.sh`, which runs every capture. The output keeps, per endpoint, the
# field names and their order, value FORMATS (hex24, digits14, enum:<allow-listed literal>, text),
# multipart part names, filenames (digit and hex runs replaced) and content types, header names in
# order, and the order of calls in named flows. It keeps no value: strings outside the small
# allow-list of enum keys become a format token, so no token, key, email, hguid or password can reach
# the file. `e2e/fixtures/check-secrets.ts` checks that again on what is committed.
import json, os, re, collections

CAPTURE = os.environ.get('CAPTURE', 'capture')
OUT = os.environ['SHAPES_OUT']

# Keys whose string value is a protocol constant, kept literally (a short, plain token only).
ENUM_KEYS = {
    'action', 'credentialsType', 'challengeType', 'clientType', 'identityType', 'os', 'method', 'dataType',
    'bzauthenticatemethod', 'bzchk', 'version', 'beginBackupTime', 'lastBackupTime', 'hexTopLevelDriveName',
    'backup_stage', 'bz_comb_version', 'reason', 'plat', 'result', 'enableTrustedClient', 'infoRequested',
    'restoreSuccess', 'missingChunks', 'cluster_num', 'clusterNum', 'is_speed_test',
}
# Random hex ids are told by field name: a value of only digits would class as 'digits'.
HEX_ID_KEYS = {'accountId', 'hexAccountId', 'hex_account_id', 'nqhostHex', 'nqhost_hex'}
TEXT_KEYS = {'bzsanity'}  # 4 random hex characters: all digits about 15% of the time
SAFE_ENUM = re.compile(r'^[A-Za-z0-9_./:+-]{1,40}$')

def leaf(key, v):
    if v is None: return 'null'
    if isinstance(v, bool): return 'bool'
    if isinstance(v, int): return 'int'
    if isinstance(v, float): return 'float'
    s = str(v)
    if s == '': return 'empty'
    if re.fullmatch(r'[^@\s]+@[^@\s]+\.[^@\s]+', s): return 'email'
    if key in ('cluster_num', 'clusterNum') and re.fullmatch(r'[0-9]{3}', s): return 'cluster'
    if key in ENUM_KEYS and SAFE_ENUM.match(s) and not re.fullmatch(r'[0-9a-f]{16,}', s):
        return 'enum:' + s
    if key in TEXT_KEYS: return 'text'
    if key in HEX_ID_KEYS and re.fullmatch(r'[0-9a-f]{8,}', s): return ('hex%d' % len(s)) if len(s) in (16, 24, 32, 40, 64) else 'hex'
    if re.fullmatch(r'[0-9]+', s): return 'digits14' if len(s) == 14 else 'digits'
    if re.fullmatch(r'[0-9a-f]{8,}', s): return ('hex%d' % len(s)) if len(s) in (16, 24, 32, 40, 64) else 'hex'
    if re.fullmatch(r'-----BEGIN [A-Z ]+-----[\s\S]*', s): return 'pem'
    if re.fullmatch(r'[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}', s): return 'uuid'
    if re.fullmatch(r'[A-Za-z0-9+/=_-]{40,}', s): return 'b64'
    return 'text'

def shape(key, v):
    if isinstance(v, dict): return {k: shape(k, x) for k, x in v.items()}
    if isinstance(v, list):
        if not v: return ['array']
        out = shape(key, v[0])
        for x in v[1:]: out = merge(out, shape(key, x))
        return ['array', out]
    return leaf(key, v)

def norm_name(n):
    n = re.sub(r'[0-9a-f]{12,}', lambda m: '<hex%d>' % len(m.group(0)), n)
    return re.sub(r'[0-9]{4,}', lambda m: '<d%d>' % len(m.group(0)), n)

def norm_host(h):
    return re.sub(r'[0-9]+', 'N', h)

def norm_path(p):
    p = p.split('?')[0]
    if p.startswith('/file/'): return '/file/*'
    return p

def multipart(body, ctype):
    m = re.search(r'boundary=(?:"([^"]+)"|([^;]+))', ctype)
    if not m: return None
    delim = ('--' + (m.group(1) or m.group(2))).encode('latin1')
    parts = []
    pos = body.find(delim)
    while pos >= 0:
        nxt = body.find(delim, pos + len(delim))
        if nxt < 0: break
        raw = body[pos + len(delim) + 2: nxt - 2]
        sep = raw.find(b'\r\n\r\n')
        if sep >= 0:
            head = raw[:sep].decode('latin1'); val = raw[sep + 4:]
            name = re.search(r'name="([^"]*)"', head)
            fn = re.search(r'filename="([^"]*)"', head)
            ct = re.search(r'content-type:\s*([^\r\n]+)', head, re.I)
            nm = name.group(1) if name else ''
            e = {'name': nm}
            if fn: e['filename'] = norm_name(fn.group(1))
            if ct: e['content_type'] = ct.group(1).strip()
            if fn or len(val) > 200 or not re.fullmatch(rb'[\x20-\x7e]*', val):
                e['value'] = 'binary'
            else:
                e['value'] = leaf(nm, val.decode('ascii'))
            parts.append(e)
        pos = nxt
    return parts

def body_shape(req):
    raw = req.raw_content or b''
    ct = req.headers.get('content-type', '')
    if not raw: return 'empty'
    if ct.startswith('multipart/form-data'):
        return {'multipart': multipart(raw, ct)}
    try:
        j = json.loads(raw.decode('utf-8'), object_pairs_hook=collections.OrderedDict)
        return {'json': shape('', j)}
    except Exception:
        pass
    if len(raw) < 4096 and re.fullmatch(rb'[\x09\x0a\x0d\x20-\x7e]*', raw):
        return {'text': 'text'}
    return 'binary'

def union(a, b):
    xs = a.split('|') if isinstance(a, str) else [a]
    ys = b.split('|') if isinstance(b, str) else [b]
    alts = sorted(set(xs) | set(ys))
    return '|'.join(alts) if len(alts) <= 6 else 'text'

def merge(a, b):
    if isinstance(a, dict) and isinstance(b, dict):
        ka = [k for k in a if k != '?']; kb = [k for k in b if k != '?']
        out = collections.OrderedDict((k, a[k]) for k in ka)
        for k in kb:
            out[k] = merge(out[k], b[k]) if k in out else b[k]
        opt = set(a.get('?', [])) | set(b.get('?', [])) | (set(ka) ^ set(kb))
        if opt: out['?'] = sorted(opt)
        return out
    if isinstance(a, list) and isinstance(b, list) and a and b and a[0] == 'array' and b[0] == 'array':
        return a if len(a) < 2 or len(b) < 2 else ['array', merge(a[1], b[1])]
    if isinstance(a, str) and isinstance(b, str):
        return a if a == b else union(a, b)
    if a == b: return a
    return 'variant'

def merge_parts(pa, pb):
    names = [p['name'] for p in pa]
    out = [dict(p) for p in pa]
    for p in pb:
        if p['name'] in names:
            i = names.index(p['name'])
            out[i]['value'] = merge(out[i]['value'], p['value'])
        else:
            out.append(dict(p, optional=True)); names.append(p['name'])
    for i, p in enumerate(out):
        if p['name'] not in [q['name'] for q in pb]: p['optional'] = True
    return out

def merge_body(a, b):
    if a == b: return a
    if isinstance(a, dict) and isinstance(b, dict):
        if 'json' in a and 'json' in b: return {'json': merge(a['json'], b['json'])}
        if 'multipart' in a and 'multipart' in b:
            return {'multipart': merge_parts(a['multipart'], b['multipart'])}
    return a

endpoints = collections.OrderedDict()
seq = []          # (key, time)
count = 0

def response(flow):
    global count
    req = flow.request
    key = req.method + ' ' + norm_path(req.path)
    seq.append((key, req.timestamp_start))
    e = endpoints.get(key)
    shp = {
        'host': norm_host(req.host),
        'headers': [k for k, _ in req.headers.fields and [(a.decode('latin1'), b) for a, b in req.headers.fields]],
        'content_type': re.sub(r';\s*boundary=.*', '', req.headers.get('content-type', '')),
        'user_agent': re.sub(r'[0-9]+(\.[0-9]+)+', 'N.N', req.headers.get('user-agent', '')) if False else req.headers.get('user-agent', ''),
        'query': sorted(k for k, _ in req.query.items()),
        'body': body_shape(req),
    }
    # Cookie / Authorization values never leave: only the names do. Header order is kept.
    status = flow.response.status_code if flow.response else None
    if e is None:
        endpoints[key] = {'count': 0, 'statuses': {}, 'request': shp, 'variants': 0}
        e = endpoints[key]
    e['count'] += 1
    e['statuses'][str(status)] = e['statuses'].get(str(status), 0) + 1
    if shp != e['request']:
        e['variants'] += 1
        e['request']['body'] = merge_body(e['request']['body'], shp['body'])
        if shp['headers'] != e['request']['headers']:
            e['request']['other_header_orders'] = True

def compress(keys):
    out = []
    for k in keys:
        if out and out[-1] == k: continue
        out.append(k)
    return out

FLOWS = {
    'signin': ('POST /b2api/v1/b2_create_session', 'POST /api2/at_install_time_add_host'),
    'catalog': ('POST /api/host_testimony', 'POST /api/filecheck'),
    'takeover': ('POST /api/inherit_backup_state_info_secure', 'POST /api/inherit_backup_state_download_commit'),
    'restore': ('POST /api2/list_b1_computers', 'POST /api2/upload_restore_stats'),
}

def done():
    keys = [k for k, _ in seq]
    flows = {}
    for name, (a, b) in FLOWS.items():
        if a in keys:
            i = keys.index(a)
            if b in keys[i:]:
                j = keys.index(b, i)
                flows[name] = compress(keys[i:j + 1])[:60]
    # Gaps between consecutive calls of the endpoints whose timing matters (seconds, rounded).
    timing = {}
    for k in ('POST /api/clientversion.xml', 'POST /api/sync_host_info', 'POST /api/filecheck', 'POST /api/bz_comb_inventory', 'POST /api/host_testimony'):
        ts = [t for kk, t in seq if kk == k]
        if len(ts) > 1:
            gaps = sorted(round(b - a) for a, b in zip(ts, ts[1:]))
            timing[k] = {'calls': len(ts), 'gap_s_min': gaps[0], 'gap_s_median': gaps[len(gaps) // 2], 'gap_s_max': gaps[-1]}
        elif ts:
            timing[k] = {'calls': 1}
    # What sits between two clientversion calls (counts of the pass endpoints).
    cv = [i for i, k in enumerate(keys) if k == 'POST /api/clientversion.xml']
    cvctx = []
    for a, b in zip(cv, cv[1:]):
        c = collections.Counter(k.split(' ', 1)[1] for k in keys[a + 1:b])
        cvctx.append({'sync_host_info': c.get('/api/sync_host_info', 0), 'batches': c.get('/api/upload_batch_of_files', 0)})
    out = {'capture': CAPTURE, 'calls': len(seq), 'endpoints': endpoints, 'flows': flows, 'timing': timing, 'between_clientversion': cvctx[:12]}
    with open(OUT, 'w') as f:
        json.dump(out, f, indent=1)
        f.write('\n')
