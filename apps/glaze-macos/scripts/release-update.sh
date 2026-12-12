#!/bin/bash
# Add build/Glaze.app to a folder of releases and (re)write its signed Sparkle appcast
# (docs/approach/app-updates.md#publishing-on-github-releases).
#
#   scripts/release-update.sh <releases-dir> [--github <owner/repo>] [--ed-key-file <file>]
#
# <releases-dir> keeps every published Glaze-<version>-<build>.zip. For the new one this script
#   1. takes its notes from the CHANGELOG.md bundled in the app (the `## <version>` section) and
#      writes them next to the zip, where generate_appcast embeds them in the feed as Markdown;
#   2. zips the app;
#   3. runs generate_appcast, which signs each archive with the EdDSA key (login keychain, or
#      --ed-key-file in CI) and writes <releases-dir>/appcast.xml;
#   4. with --github, points each archive at its own release, v<version>, and re-signs the feed
#      (the app sets SURequireSignedFeed: an unsigned or edited feed is refused).
# It publishes nothing: it prints the `gh release create` command to run.
#
# Build the app first with GLAZE_VERSION, GLAZE_FEED_URL and GLAZE_SPARKLE_PUBLIC_KEY set, and (for
# a real release) Developer ID-signed and notarized: generate_appcast doesn't check either.
set -euo pipefail

HERE="$(cd "$(dirname "$0")/.." && pwd)"
APP="$HERE/build/Glaze.app"
[ $# -ge 1 ] || { sed -n 2,19p "$0" | sed 's/^# \{0,1\}//'; exit 2; }
OUT="$1"; shift
GITHUB=""; KEY_ARGS=()
while [ $# -gt 0 ]; do
  case "$1" in
    --github) GITHUB="$2"; shift 2 ;;
    --ed-key-file) KEY_ARGS=(--ed-key-file "$2"); shift 2 ;;
    *) echo "Unknown option $1" >&2; exit 2 ;;
  esac
done

[ -d "$APP" ] || { echo "No $APP: run scripts/build-app.sh first." >&2; exit 1; }
PLIST="$APP/Contents/Info.plist"
plist() { /usr/libexec/PlistBuddy -c "Print :$1" "$PLIST" 2>/dev/null; }
if [ -z "$(plist SUPublicEDKey)" ]; then
  echo "$APP has no SUPublicEDKey: it could never install this update's successor." >&2
  echo "Rebuild with GLAZE_FEED_URL and GLAZE_SPARKLE_PUBLIC_KEY set." >&2
  exit 1
fi
VERSION="$(plist CFBundleShortVersionString)"
BUILD="$(plist CFBundleVersion)"
NAME="Glaze-$VERSION-$BUILD"

# Sparkle's tools come with the Swift package (resolved by `swift build`).
TOOLS="$HERE/.build/artifacts/sparkle/Sparkle/bin"
[ -x "$TOOLS/generate_appcast" ] || (cd "$HERE" && swift package resolve >/dev/null)
[ -x "$TOOLS/generate_appcast" ] || { echo "Can't find generate_appcast in $TOOLS" >&2; exit 1; }

mkdir -p "$OUT"
[ -e "$OUT/$NAME.zip" ] && { echo "$OUT/$NAME.zip exists: bump GLAZE_BUILD." >&2; exit 1; }

echo "==> release notes for $VERSION"
# The section under `## <version>` (or `## [<version>]`), up to the next `## `, from the copy the
# app ships, so the feed says exactly what Settings › Updates will show after the update.
awk -v v="$VERSION" '
  /^## / { if (found) exit; h=$0; sub(/^## \[?/, "", h); split(h, w, /[] ]/); if (w[1] == v) { found=1; next } }
  found { print }
' "$APP/Contents/Resources/CHANGELOG.md" | sed -e '/./,$!d' > "$OUT/$NAME.md"
if ! grep -q '^[-*] ' "$OUT/$NAME.md"; then
  rm -f "$OUT/$NAME.md"
  echo "CHANGELOG.md has no list under '## $VERSION': rename '## Unreleased' to '## $VERSION — $(date +%F)'," >&2
  echo "then rebuild the app so it ships the notes too." >&2
  exit 1
fi
sed 's/^/    /' "$OUT/$NAME.md"

echo "==> $OUT/$NAME.zip"
# ditto keeps the bundle's symlinks, extended attributes and code signature intact.
ditto -c -k --sequesterRsrc --keepParent "$APP" "$OUT/$NAME.zip"

echo "==> appcast"
PREFIX=()
[ -n "$GITHUB" ] && PREFIX=(--download-url-prefix "https://github.com/$GITHUB/releases/download/v$VERSION/")
# No deltas: each GitHub release holds only its own archive. Notes are embedded as Markdown.
"$TOOLS/generate_appcast" ${KEY_ARGS[@]+"${KEY_ARGS[@]}"} ${PREFIX[@]+"${PREFIX[@]}"} \
  --maximum-deltas 0 --embed-release-notes "$OUT"

if [ -n "$GITHUB" ]; then
  # generate_appcast gives every item the one prefix; each archive lives in its own release.
  sed -E -i '' "s#(https://github.com/$GITHUB/releases/download/)v[^/]+/Glaze-([^-]+)-#\1v\2/Glaze-\2-#g" "$OUT/appcast.xml"
  "$TOOLS/sign_update" ${KEY_ARGS[@]+"${KEY_ARGS[@]}"} "$OUT/appcast.xml" >/dev/null
fi
"$TOOLS/sign_update" --verify ${KEY_ARGS[@]+"${KEY_ARGS[@]}"} "$OUT/appcast.xml" >/dev/null 2>&1 \
  && echo "==> appcast signature verifies" || { echo "appcast.xml is not signed" >&2; exit 1; }
echo "Wrote $OUT/appcast.xml"

if [ -n "$GITHUB" ]; then
  cat <<EOF

To publish (the app's GLAZE_FEED_URL is https://github.com/$GITHUB/releases/latest/download/appcast.xml):

  gh release create v$VERSION --repo $GITHUB --title "Glaze $VERSION" --notes-file "$OUT/$NAME.md" \\
    "$OUT/$NAME.zip" "$OUT/appcast.xml"
EOF
fi
