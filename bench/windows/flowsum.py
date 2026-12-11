#!/usr/bin/env python3
"""Summarize mitmproxy flows (inside a glaze-bzwine container; needs the mitmproxy package).

  flowsum.py FLOWS.mitm START_OFFSET [T0 T1]

Reads the capture from START_OFFSET (the file size when the window began; flows are
self-delimiting) and, if T0/T1 are given, keeps flows whose request started in [T0, T1].
Prints one JSON object: request count, request/response body and header bytes, a count by
endpoint (the last path segment), HTTP status counts, and the request count by status class.
Only counts and sizes are printed: no URLs with query strings, headers or bodies.
"""
import collections, json, sys
from mitmproxy import io
from mitmproxy.exceptions import FlowReadException

path, off = sys.argv[1], int(sys.argv[2])
t0 = float(sys.argv[3]) if len(sys.argv) > 3 else None
t1 = float(sys.argv[4]) if len(sys.argv) > 4 else None
n = req_body = resp_body = req_hdr = resp_hdr = 0
kinds, status, hosts = collections.Counter(), collections.Counter(), collections.Counter()
kind_bytes = collections.Counter()
errors = 0
with open(path, "rb") as f:
    f.seek(off)
    try:
        for fl in io.FlowReader(f).stream():
            req = getattr(fl, "request", None)
            if req is None:
                continue
            ts = req.timestamp_start
            if (t0 and ts < t0) or (t1 and ts > t1):
                continue
            n += 1
            rb = len(req.raw_content or b"")
            sb = len(fl.response.raw_content or b"") if fl.response else 0
            req_body += rb
            resp_body += sb
            req_hdr += sum(len(k) + len(v) + 4 for k, v in req.headers.fields) + len(req.method) + len(req.path) + 12
            if fl.response:
                resp_hdr += sum(len(k) + len(v) + 4 for k, v in fl.response.headers.fields) + 16
            seg = req.path.split("?")[0].rstrip("/").split("/")[-1] or "/"
            kinds[seg] += 1
            kind_bytes[seg] += rb
            hosts[req.host.split(".")[0] if req.host.count(".") else req.host] += 1
            status[str(fl.response.status_code) if fl.response else "none"] += 1
    except FlowReadException:
        errors += 1      # a partially written tail record
print(json.dumps({"requests": n, "req_body": req_body, "resp_body": resp_body, "req_hdr": req_hdr,
                  "resp_hdr": resp_hdr, "endpoints": kinds.most_common(30),
                  "endpoint_req_bytes": kind_bytes.most_common(8), "status": dict(status),
                  "host_prefix": hosts.most_common(10), "tail_error": errors}))
