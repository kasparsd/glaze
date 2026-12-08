# Reverse-engineering methodology

How the protocol in [../protocol/spec.md](../protocol/spec.md) was recovered. The
project is interoperability/research on a protocol the author backs up their own
data with; all live tests used the author's own account and authorized files.

## 1. Static analysis

Disassembly and string/symbol analysis of the macOS and Windows clients
(v10.0.4.108x) mapped the endpoint surface, the `bz_v5` auth scheme, the
`bzff`/`bzcomb` container names, and the `set_pek` key structure. This produced a
first reconstruction (see [../protocol/api-verification.md](../protocol/api-verification.md)),
some of which later capture corrected.

## 2. Wire capture via a Wine bridge

The background service ignores `HTTPS_PROXY` and does its own DNS in libcurl
"direct" mode, so a plain proxy cannot see it. The capture chain routes it anyway:

```
Backblaze client (Wine)
  → wildcard DNS + SNI TCP forwarder (reads TLS SNI, CONNECTs upstream)
  → mitmproxy upstream mode (trusted CA installed in Wine) ── cleartext ──►
  → agent proxy → Backblaze production
```

This captured the genuine install → register → session → upload chain end-to-end
([../protocol/capture-log.md](../protocol/capture-log.md) §1–5).

## 3. Known-plaintext capture

Planting a file of known repeating plaintext and forcing a backup exposed the
pipeline (compress → encrypt → frame) and the client's cleartext bookkeeping
(`bzfileids.dat`, `bz_done_*.dat`), tying plaintext SHA-1s to assigned fileIds.

## 4. Black-box probing

Replaying and mutating real chunks against a pod, one controlled change per POST,
isolated exactly what the pod validates — framing, the two SHA-1s, the header and
JAMCRC trailer, and the single trailing `0x71` payload byte (spec §4). Each result
was a real request; the conclusion is the minimal rule consistent with all of them.

## 5. Cross-language conformance

The canonical TS codec round-trips the captured batch byte-for-byte. Vectors
generated from it ([../../conformance](../../conformance)) pin the Rust and Swift
ports to the same bytes, so a reconstruction error surfaces as a failing check in
every language rather than as silent drift.
