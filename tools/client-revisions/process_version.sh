#!/bin/bash
# Deterministic per-version extraction for Backblaze macOS installers.
#
# usage: process_version.sh <installer.zip|installer.dmg> <workdir> <version>
#
# Produces, idempotently:
#   <workdir>/x/<version>/        unpacked archive + expanded pkgs
#   <workdir>/norm/<version>/     the key binaries under fixed names + SOURCES
#   <workdir>/str/<version>/*.txt sorted-unique strings of each binary's arm64 slice
#                                 (x86_64 if the binary has no arm64 slice)
#   <workdir/manifest/<version>.json  per-binary sha256, size, archs, source path,
#                                 signature check, and a list of anomalies
#
# Binary selection is a fixed priority list so every version is treated the same:
#   modern payload pkg  >  installer app's MacOS/  >  any other pkg  >  legacy payload pkg
# (bztransmit_legacy prefers the legacy payload, then MacOS/bztransmit_legacy).
# Exit 0 = processed (check manifest anomalies); exit 2 = archive could not be unpacked.
set -uo pipefail
ARCH_IN="${1:?archive}"; W="${2:?workdir}"; V="${3:?version}"
X="$W/x/$V"; N="$W/norm/$V"; T="$W/str/$V"; M="$W/manifest"
mkdir -p "$W/x" "$M"
anomalies=()

# ---- 1. unpack (zip via unzip, dmg via 7z: no mounting, no Finder) -------------------
if [ ! -f "$X/.unpacked" ]; then
  rm -rf "$X"; mkdir -p "$X/raw"
  case "$ARCH_IN" in
    *.zip) unzip -q -o "$ARCH_IN" -d "$X/raw" || { echo "unzip failed" >&2; exit 2; } ;;
    *.dmg) 7z x -y -o"$X/raw" "$ARCH_IN" >/dev/null || { echo "7z failed" >&2; exit 2; } ;;
    *) echo "unknown archive type" >&2; exit 2 ;;
  esac
  # expand every .pkg found inside the installer (flat pkgs; nested ones are expanded by --expand-full)
  i=0
  while IFS= read -r p; do
    i=$((i+1)); name=$(basename "$p" .pkg)
    pkgutil --expand-full "$p" "$X/pkg_${name}" >/dev/null 2>&1 || anomalies+=("pkg_expand_failed:$name")
  done < <(find "$X/raw" -type f -name '*.pkg' 2>/dev/null | sort)
  # unpack nested zips that carry binaries (instfiles.zip etc.)
  while IFS= read -r z; do
    d="$X/zip_$(basename "$z" .zip)"; mkdir -p "$d"; unzip -q -o "$z" -d "$d" 2>/dev/null || anomalies+=("nested_zip_failed:$(basename "$z")")
  done < <(find "$X/raw" -type f -name '*.zip' 2>/dev/null | sort)
  touch "$X/.unpacked"
fi

APP=$(find "$X/raw" -type d -name '*.app' -path '*bzdoinstall*' -prune 2>/dev/null | head -1)
[ -z "$APP" ] && APP=$(find "$X/raw" -maxdepth 3 -type d -name '*.app' 2>/dev/null | head -1)
[ -z "$APP" ] && anomalies+=("no_installer_app")
MACOS="$APP/Contents/MacOS"
MODERN=$(ls -d "$X"/pkg_modernPayload 2>/dev/null)
LEGACY=$(ls -d "$X"/pkg_legacyPayload 2>/dev/null)
OTHERPKG=$(ls -d "$X"/pkg_* 2>/dev/null | grep -v -E 'pkg_(modern|legacy)Payload$' | tr '\n' ' ')

# ---- 2. pick binaries by fixed priority --------------------------------------------
rm -rf "$N"; mkdir -p "$N"; : > "$N/SOURCES"
first_macho(){ # first Mach-O file named $1 under the given roots, skipping Frameworks
  local name="$1"; shift
  for root in "$@"; do
    [ -n "$root" ] && [ -e "$root" ] || continue
    while IFS= read -r f; do
      file -b "$f" | grep -q 'Mach-O' && { echo "$f"; return; }
    done < <(find "$root" -type f -name "$name" 2>/dev/null | grep -v '/Frameworks/' | sort)
  done
}
put(){ local as="$1" src="$2"; [ -n "$src" ] && [ -f "$src" ] || return 1; cp "$src" "$N/$as"; echo "$as <- ${src#$X/}" >> "$N/SOURCES"; }

for b in bztransmit bzserv bzfilelist bzbmenu bzcli BackblazeRestore; do
  put "$b" "$(first_macho "$b" "$MODERN" "$MACOS" $OTHERPKG "$X"/zip_* "$LEGACY")" || true
done
put bztransmit_legacy "$(first_macho bztransmit "$LEGACY")" || put bztransmit_legacy "$(first_macho bztransmit_legacy "$MACOS" "$X"/zip_*)" || true
appbin=""
for root in "$MODERN" $OTHERPKG "$LEGACY"; do   # priority order, not a combined sort
  [ -n "$root" ] && [ -e "$root" ] || continue
  appbin=$(find "$root" -path '*/Applications/Backblaze.app/Contents/MacOS/Backblaze*' -type f 2>/dev/null | sort | head -1)
  [ -n "$appbin" ] && break
done
# pre-9.1 installers ship the app as a nested zip (backblaze11.zip); match Backblaze11 exactly,
# because zip_bzprefpanelauncher also holds a Backblaze.app whose binary is a thin launcher
[ -z "$appbin" ] && appbin=$(find "$X"/zip_* -path '*/Backblaze.app/Contents/MacOS/Backblaze11' -type f 2>/dev/null | sort | head -1)
put BackblazeApp "$appbin" || true
put bzdoinstall "$(first_macho bzdoinstall "$MACOS")" || true
put bzinstall_mate "$(first_macho bzinstall_mate "$MACOS")" || true
for req in bztransmit bzserv bzdoinstall; do [ -f "$N/$req" ] || anomalies+=("missing_required:$req"); done

# ---- 3. strings of the arm64 slice (x86_64 fallback) -------------------------------
rm -rf "$T"; mkdir -p "$T"
for f in "$N"/*; do
  b=$(basename "$f"); [ "$b" = SOURCES ] && continue
  tmp="$T/.thin_$b"
  if lipo -archs "$f" 2>/dev/null | grep -qw arm64; then lipo -thin arm64 "$f" -output "$tmp" 2>/dev/null || cp "$f" "$tmp"
  else cp "$f" "$tmp"; lipo -archs "$f" 2>/dev/null | grep -qw x86_64 && anomalies+=("x86_64_only:$b"); fi
  strings -a -n 4 "$tmp" | LC_ALL=C sort -u > "$T/$b.txt"; rm -f "$tmp"
done

# ---- 4. signature + manifest --------------------------------------------------------
sig="unchecked"
if [ -n "$APP" ]; then
  if codesign --verify --deep --strict "$APP" >/dev/null 2>&1; then
    team=$(codesign -dv "$APP" 2>&1 | sed -n 's/^TeamIdentifier=//p'); auth=$(codesign -dv --verbose=2 "$APP" 2>&1 | sed -n 's/^Authority=//p' | head -1)
    sig="valid:${team}:${auth}"
  else sig="INVALID"; anomalies+=("codesign_invalid"); fi
fi
{
  printf '{\n  "version": "%s",\n  "archive": "%s",\n  "archive_sha256": "%s",\n  "installer_signature": "%s",\n  "binaries": {\n' \
    "$V" "$(basename "$ARCH_IN")" "$(shasum -a 256 "$ARCH_IN" | cut -d' ' -f1)" "$sig"
  first=1
  while IFS= read -r line; do
    as="${line%% <- *}"; src="${line#* <- }"; f="$N/$as"
    [ $first = 1 ] || printf ',\n'; first=0
    printf '    "%s": {"sha256": "%s", "size": %s, "archs": "%s", "source": "%s", "strings": %s}' \
      "$as" "$(shasum -a 256 "$f" | cut -d' ' -f1)" "$(stat -f %z "$f")" "$(lipo -archs "$f" 2>/dev/null)" "$src" "$(wc -l < "$T/$as.txt" | tr -d ' ')"
  done < "$N/SOURCES"
  printf '\n  },\n  "anomalies": ['
  sep=""; for a in "${anomalies[@]+"${anomalies[@]}"}"; do printf '%s"%s"' "$sep" "$a"; sep=", "; done
  printf ']\n}\n'
} > "$M/$V.json"
echo "$V: $(grep -c ' <- ' "$N/SOURCES") binaries, signature=$sig, anomalies=${#anomalies[@]}"
