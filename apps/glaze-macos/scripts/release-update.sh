#!/bin/bash
# Add build/Glaze.app to a folder of releases and (re)write its Sparkle appcast
# (docs/approach/app-updates.md).
#
#   scripts/release-update.sh <releases-dir> [--ed-key-file <file>] [--download-url-prefix <url>]
#
# <releases-dir> keeps every published Glaze-<version>-<build>.zip; generate_appcast reads them all,
# signs each with the EdDSA private key (from the login keychain, or --ed-key-file in CI), makes
# deltas against earlier builds and writes <releases-dir>/appcast.xml. Upload the new zip, its
# deltas and appcast.xml so the URLs match GLAZE_FEED_URL and --download-url-prefix.
#
# Build the app first with GLAZE_FEED_URL and GLAZE_SPARKLE_PUBLIC_KEY set, and (for a real
# release) Developer ID-signed and notarized: generate_appcast doesn't check either.
set -euo pipefail

HERE="$(cd "$(dirname "$0")/.." && pwd)"
APP="$HERE/build/Glaze.app"
[ $# -ge 1 ] || { sed -n 2,14p "$0" | sed 's/^# \{0,1\}//'; exit 2; }
OUT="$1"; shift

[ -d "$APP" ] || { echo "No $APP: run scripts/build-app.sh first." >&2; exit 1; }
PLIST="$APP/Contents/Info.plist"
if ! /usr/libexec/PlistBuddy -c "Print :SUPublicEDKey" "$PLIST" >/dev/null 2>&1; then
  echo "$APP has no SUPublicEDKey: it could never install this update's successor." >&2
  echo "Rebuild with GLAZE_FEED_URL and GLAZE_SPARKLE_PUBLIC_KEY set." >&2
  exit 1
fi
VERSION="$(/usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" "$PLIST")"
BUILD="$(/usr/libexec/PlistBuddy -c "Print :CFBundleVersion" "$PLIST")"

# Sparkle's tools come with the Swift package (resolved by `swift build`).
TOOLS="$HERE/.build/artifacts/sparkle/Sparkle/bin"
[ -x "$TOOLS/generate_appcast" ] || (cd "$HERE" && swift package resolve >/dev/null)
[ -x "$TOOLS/generate_appcast" ] || { echo "Can't find generate_appcast in $TOOLS" >&2; exit 1; }

mkdir -p "$OUT"
ZIP="$OUT/Glaze-$VERSION-$BUILD.zip"
[ -e "$ZIP" ] && { echo "$ZIP exists: bump GLAZE_BUILD." >&2; exit 1; }
echo "==> $ZIP"
# ditto keeps the bundle's symlinks, extended attributes and code signature intact.
ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP"

echo "==> appcast"
"$TOOLS/generate_appcast" "$@" "$OUT"
echo "Wrote $OUT/appcast.xml"
