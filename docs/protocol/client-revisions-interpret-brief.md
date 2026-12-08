# Client revisions: brief for interpreting string diffs of one version range

You are given a version range of the Backblaze macOS backup client and a workdir
produced by `tools/client-revisions/process_version.sh` + `analyze.py`. Your job is
to say **what changed in the network protocol and on-the-wire formats** across
that range, with evidence. Do not speculate beyond the strings.

## Inputs (all read-only)

- `<W>/out/strdiff/<binary>__<from>__<to>.diff`: lines prefixed `- ` (string
  removed) or `+ ` (string added), with build stamps masked as `<VER>`/`<DATE>`.
- `<W>/out/facets_evolution.md`: per-transition add/remove of endpoints, hosts,
  wire-format markers, auth strings, crypto/library versions and source files.
- `<W>/out/strdiff_counts.tsv`: size of each diff.
- `<W>/str/<version>/<binary>.txt`: full sorted strings, if you need to check
  whether something existed earlier or later (`grep -c` it across versions).
- `<W>/manifest/<version>.json`: which binaries exist for each version.
- Reference for what is already known: `docs/protocol/spec.md`, `docs/protocol/capture-log.md` and
  `docs/protocol/client-revisions.md` in the repo.
- The scripts live in `tools/client-revisions/`; `<W>` is the workdir passed to them.

Binaries in priority order: `bztransmit` (uploader, most protocol), `bzdoinstall`
and `bzinstall_mate` (installer: auth and registration), `bzserv`, `bzcli`,
`bztransmit_legacy`, then UI binaries (`bzbmenu`, `BackblazeApp`,
`BackblazeRestore`).

## Method (follow it the same way for every transition)

1. For each consecutive pair in your range, open the `bztransmit`, `bzdoinstall`
   and `bzserv` diffs. Grep them with:
   `grep -i -E '(api/|api2/|b2api|b2_|bz_auth|bzff|bzcf|bz_many|comb|cvt|fguid|hguid|session|pod|vault|multipart|batch|fileid|url|token|pek|priv|credential|challenge|mfa|sms|totp|sso|encrypt|compress|chunk|inventory|"[a-zA-Z_]+" ?:|content/|@[a-z_]+|user-agent|header|OpenSSL|libcurl)'`
   and drop library noise: lines matching
   `(_ZN|St3__|NSt|ossl|OSSL|EVP_|SSL_|X509|ASN1|asn1|\.c$|provider|cipher|PROV|digest|nlohmann|basic_json|pugi|CURLOPT|curl_|CURLE|Curl_|nghttp|sqlite)`.
2. Classify each real change into exactly one category:
   `endpoint` (added/removed URL path), `request-shape` (JSON/form field or
   template), `response-parsing` (attributes/XPaths/keys the client reads),
   `wire-format` (bz_many_files / bzff / bzcf / bz_done / markers), `auth`,
   `crypto/keys`, `transport/library`, `self-heal/maintenance`,
   `debug-surface` (CLI verbs), `other`.
3. Before saying something was "added" or "removed", confirm across the full
   strings files that it is not just a reworded log line and that it does not
   reappear in the next version.
4. Ignore pure UI text, localisation, help URLs and Swift UI framework churn
   unless it names a protocol feature.

## Output (exactly this structure, markdown, no preamble)

```
## <from> → <to>  (one heading per consecutive pair; write "no protocol change" if none)
- [category] one-sentence finding — evidence: `exact string` (binary, +/-)
...

## Range summary
- 3–8 bullets: what changed in the protocol across the whole range, ordered by importance.

## Stable across the range
- Wire markers/endpoints you checked and found unchanged (name the strings checked).

## Open questions
- Anything you could not settle from strings alone.
```

Every finding must quote at least one exact string from a diff or strings file.
Do not write files. Return the report as your final message.
