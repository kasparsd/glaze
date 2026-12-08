#!/bin/bash
# Reproduce docs/protocol/client-revisions.md evidence: download every macOS Backblaze
# Computer Backup installer still published, unpack it, pull out the key
# binaries, dump strings (arm64 slice) and diff consecutive versions.
#
# usage: tools/client-revisions/run.sh <workdir>
#
# Needs only stock macOS tools: curl, unzip, pkgutil, lipo, strings, python3.
# Installers/binaries stay in <workdir> (proprietary — never commit them).
set -euo pipefail
W="${1:?usage: run.sh <workdir>}"
HERE="$(cd "$(dirname "$0")" && pwd)"
B=https://f000.backblazeb2.com/file/b2-computer-backup-public/macos/computerbackup
# Versions from the official Mac release notes; older 9.0.x builds 404 on the bucket.
VERSIONS="9.1.0.818 9.1.0.832 9.2.0.836 9.2.1.852 9.2.1.860 9.2.2.878 9.2.2.884
9.2.2.888 9.2.2.896 9.2.2.898 10.0.0.1030 10.0.1.1038 10.0.2.1048 10.0.3.1076 10.0.4.1082"

mkdir -p "$W/dl" "$W/x" "$W/norm" "$W/str" "$W/out"

echo "== download"
for v in $VERSIONS; do
  f="$W/dl/bzinstall-mac-$v.zip"
  [ -s "$f" ] && unzip -tq "$f" >/dev/null 2>&1 && continue
  curl -sf -m 900 -o "$f" "$B/bzinstall-mac-$v.zip" || echo "missing $v"
done

echo "== extract + normalise"
for v in $VERSIONS; do
  z="$W/dl/bzinstall-mac-$v.zip"; [ -f "$z" ] || continue
  x="$W/x/$v"; n="$W/norm/$v"
  if [ ! -d "$x/modernPayload" ]; then
    rm -rf "$x"; mkdir -p "$x/raw"; unzip -q -o "$z" -d "$x/raw"
    R="$x/raw/bzdoinstall.app/Contents/Resources"
    for p in modernPayload legacyPayload; do
      [ -f "$R/$p.pkg" ] && pkgutil --expand-full "$R/$p.pkg" "$x/$p" >/dev/null 2>&1 || true
    done
  fi
  rm -rf "$n"; mkdir -p "$n"; : > "$n/SOURCES"
  M="$x/modernPayload"; L="$x/legacyPayload"; RM="$x/raw/bzdoinstall.app/Contents/MacOS"
  put(){ [ -n "$2" ] && [ -f "$2" ] && cp "$2" "$n/$1" && echo "$1 <- ${2#$x/}" >> "$n/SOURCES" || true; }
  fm(){ find "$1" -type f -name "$2" 2>/dev/null | grep -v /Frameworks/ | head -1 || true; }
  t=$(fm "$M" bztransmit); [ -z "$t" ] && t="$RM/bztransmit"; put bztransmit "$t"
  t=$(fm "$L" bztransmit); [ -z "$t" ] && t="$RM/bztransmit_legacy"; put bztransmit_legacy "$t"
  for b in bzserv bzfilelist bzbmenu bzcli BackblazeRestore; do put $b "$(fm "$M" $b)"; done
  put BackblazeApp "$(find "$M" -path '*/Applications/Backblaze.app/Contents/MacOS/Backblaze*' -type f | head -1)"
  put bzdoinstall "$RM/bzdoinstall"; put bzinstall_mate "$RM/bzinstall_mate"
done

echo "== strings"
for v in $VERSIONS; do
  [ -d "$W/norm/$v" ] || continue
  mkdir -p "$W/str/$v"
  for f in "$W/norm/$v"/*; do
    b=$(basename "$f"); [ "$b" = SOURCES ] && continue
    tmp="$W/str/$v/.thin"
    lipo -thin arm64 "$f" -output "$tmp" 2>/dev/null || cp "$f" "$tmp"
    strings -a -n 4 "$tmp" | LC_ALL=C sort -u > "$W/str/$v/$b.txt"; rm -f "$tmp"
  done
done

echo "== analyse"
python3 -I "$HERE/analyze.py" "$W/str" "$W/out"
echo "done: $W/out (facets_evolution.md, endpoint_matrix.tsv, strdiff/, strdiff_counts.tsv)"
