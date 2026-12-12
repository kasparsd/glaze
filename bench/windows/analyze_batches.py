#!/usr/bin/env python3
"""Per-batch shape of upload_batch_of_files requests in a mitmproxy flow window (runs inside a container).

  analyze_batches.py FLOWS START_OFFSET T0 T1

Prints one JSON object: for each batch the status, chunk count, batch bytes and the bytes and count of
chunks by type digit (bzff32<digit>); no tokens, urls or file names. Totals are split into accepted (200)
and refused/other, because a refused batch still costs its request body.
"""
import collections, glob, json, os, re, sys
from mitmproxy import io
from mitmproxy.exceptions import FlowReadException

path, off, t0, t1 = sys.argv[1], int(sys.argv[2]), float(sys.argv[3]), float(sys.argv[4])
# Optional BZDONE=<dir with bz_done_*.dat>: label each chunk by the data set its file belongs to (fileId -> path).
label = {}
if os.environ.get("BZDONE"):
    for fn in glob.glob(os.path.join(os.environ["BZDONE"], "bz_done_*.dat")):
        for ln in open(fn, errors="replace"):
            c = ln.rstrip("\n").split("\t")
            if len(c) > 13 and c[1] == "+":
                m = re.search(r"\\bench\\([a-z]+-r\d+|incr)\\", c[-1])
                label[c[6]] = m.group(1) if m else "other"
batches = []
sets = collections.defaultdict(lambda: [0, 0])   # label -> [chunks, chunk bytes] of ACCEPTED batches
with open(path, "rb") as f:
    f.seek(off)
    try:
        for fl in io.FlowReader(f).stream():
            req = getattr(fl, "request", None)
            if req is None or not (t0 <= req.timestamp_start <= t1):
                continue
            seg = req.path.split("?")[0].rstrip("/").split("/")[-1]
            if seg != "upload_batch_of_files":
                continue
            b = req.raw_content or b""
            st = fl.response.status_code if fl.response else 0
            try:
                n = int(b[16 + 83:16 + 83 + 4], 16)
                p = 16 + 83 + 4 + 8
                idx = []
                for i in range(n):
                    e = b[p + 44 * i:p + 44 * i + 44]
                    idx.append((e[:16].decode(), int(e[16:24], 16)))
                pos = p + 44 * n + 20
                dig = collections.Counter(); dbytes = collections.Counter()
                for fid, ln in idx:
                    if st == 200:
                        sets[label.get(fid, "unlabelled" if fid != "0" * 16 else "-")][0] += 1
                        sets[label.get(fid, "unlabelled" if fid != "0" * 16 else "-")][1] += ln
                    d = chr(b[pos + 6]) if b[pos:pos + 6] == b"bzff32" else "?"
                    dig[d] += 1; dbytes[d] += ln
                    pos += ln
                batches.append({"t": round(req.timestamp_start - t0, 1), "status": st, "bytes": len(b), "chunks": n,
                                "digits": dict(dig), "digit_bytes": dict(dbytes),
                                "nonzero_fileids": sum(1 for fid, _ in idx if fid != "0" * 16)})
            except Exception as e:
                batches.append({"t": round(req.timestamp_start - t0, 1), "status": st, "bytes": len(b), "parse_error": str(e)[:60]})
    except FlowReadException:
        pass
acc = [x for x in batches if x["status"] == 200]
oth = [x for x in batches if x["status"] != 200]
def tot(xs):
    d = collections.Counter(); db = collections.Counter(); c = 0; by = 0
    for x in xs:
        c += x.get("chunks", 0); by += x["bytes"]
        d.update(x.get("digits", {})); db.update(x.get("digit_bytes", {}))
    return {"batches": len(xs), "chunks": c, "bytes": by, "digits": dict(d), "digit_bytes": dict(db)}
print(json.dumps({"accepted": tot(acc), "not_accepted": tot(oth), "accepted_by_set": dict(sets), "statuses": dict(collections.Counter(x["status"] for x in batches)),
                  "batches": batches}))
