#!/bin/bash
# Build build/Glaze.app: the SwiftUI menu bar app plus the bundled Rust bzclient, both universal
# (arm64 + x86_64, macOS 13+).
# Set BZCLIENT_BUILD_PROFILE=debug to bundle a debug bzclient (faster, for assembly checks).
#
# Versions and updates (docs/approach/app-updates.md):
#   GLAZE_VERSION             CFBundleShortVersionString (default: the Cargo workspace version)
#   GLAZE_BUILD               CFBundleVersion, which Sparkle compares (default: commit count on HEAD)
#   GLAZE_FEED_URL            the appcast URL (SUFeedURL)
#   GLAZE_SPARKLE_PUBLIC_KEY  the EdDSA public key (SUPublicEDKey) from Sparkle's generate_keys
# Without both GLAZE_FEED_URL and GLAZE_SPARKLE_PUBLIC_KEY the app never checks for updates.
set -euo pipefail

HERE="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
PROFILE="${BZCLIENT_BUILD_PROFILE:-release}"
APP="$HERE/build/Glaze.app"

# One deployment target for everything: the app and bzclient both run on macOS 13 and later.
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-13.0}"
ARCHS=(arm64 x86_64)

VERSION="${GLAZE_VERSION:-$(awk -F'"' '/^\[workspace.package\]/ {w=1} w && /^version/ {print $2; exit}' "$REPO/Cargo.toml")}"
BUILD="${GLAZE_BUILD:-$(git -C "$REPO" rev-list --count HEAD 2>/dev/null || echo 1)}"
# bzengine compiles it in (`bzengine::version()`: "0.1.0+412"), so the app can tell a daemon
# still running the binary an update replaced.
export GLAZE_BUILD="$BUILD"
FEED_URL="${GLAZE_FEED_URL:-}"
ED_KEY="${GLAZE_SPARKLE_PUBLIC_KEY:-}"
if { [ -n "$FEED_URL" ] && [ -z "$ED_KEY" ]; } || { [ -z "$FEED_URL" ] && [ -n "$ED_KEY" ]; }; then
  echo "Set both GLAZE_FEED_URL and GLAZE_SPARKLE_PUBLIC_KEY, or neither." >&2
  exit 1
fi

echo "==> swift build -c release (universal: ${ARCHS[*]})"
(cd "$HERE" && swift build -c release --arch arm64 --arch x86_64)
SWIFT_BIN_DIR="$(cd "$HERE" && swift build -c release --arch arm64 --arch x86_64 --show-bin-path)"
SWIFT_BIN="$SWIFT_BIN_DIR/Glaze"

# Use rustup's toolchain when there is one: it carries both Apple targets. A Homebrew rustc has only
# the host's std, so it can't cross-build the other architecture.
CARGO=cargo
if command -v rustup >/dev/null 2>&1; then
  TC_BIN="$(dirname "$(rustup which --toolchain stable cargo 2>/dev/null || true)")"
  if [ -x "$TC_BIN/cargo" ]; then
    export PATH="$TC_BIN:$PATH" RUSTC="$TC_BIN/rustc"
    CARGO="$TC_BIN/cargo"
  fi
  rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null 2>&1 || true
fi

echo "==> cargo build ($PROFILE) -p bzclient for aarch64 + x86_64"
FLAG=(); [ "$PROFILE" = "release" ] && FLAG=(--release)
BZ_SLICES=()
for T in aarch64-apple-darwin x86_64-apple-darwin; do
  (cd "$REPO" && "$CARGO" build ${FLAG[@]+"${FLAG[@]}"} -p bzclient --target "$T")
  BZ_SLICES+=("$REPO/target/$T/$PROFILE/bzclient")
done
BZ_BIN="$HERE/build/bzclient-universal"
mkdir -p "$HERE/build"
lipo -create "${BZ_SLICES[@]}" -output "$BZ_BIN"

echo "==> assembling $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Frameworks"
cp "$SWIFT_BIN" "$APP/Contents/MacOS/Glaze"
cp "$BZ_BIN" "$APP/Contents/Resources/bzclient"
# Release notes the app shows in Settings › Updates (GlazeCore/Changelog.swift).
cp "$REPO/CHANGELOG.md" "$APP/Contents/Resources/CHANGELOG.md"
# Sparkle, the updater. ditto keeps the framework's symlinks and its helper apps and XPC services.
ditto "$SWIFT_BIN_DIR/Sparkle.framework" "$APP/Contents/Frameworks/Sparkle.framework"
if ! otool -l "$APP/Contents/MacOS/Glaze" | grep -q "@executable_path/../Frameworks"; then
  install_name_tool -add_rpath "@executable_path/../Frameworks" "$APP/Contents/MacOS/Glaze"
fi
# Compiles the Icon Composer file into Assets.car (Liquid Glass, macOS 26+) and AppIcon.icns
# (older releases). Needs Xcode 26 or later.
echo "==> app icon"
xcrun actool "$HERE/Resources/AppIcon.icon" --app-icon AppIcon --compile "$APP/Contents/Resources" \
  --platform macosx --minimum-deployment-target "$MACOSX_DEPLOYMENT_TARGET" \
  --output-partial-info-plist "$HERE/build/icon-info.plist" --errors --warnings >/dev/null
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>net.glaze.app</string>
  <key>CFBundleName</key><string>Glaze</string>
  <key>CFBundleDisplayName</key><string>Glaze</string>
  <key>CFBundleExecutable</key><string>Glaze</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleIconName</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$BUILD</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
if [ -n "$ED_KEY" ]; then
  # Automatic checks are left unset on purpose: Sparkle asks on the second launch.
  plutil -insert SUFeedURL -string "$FEED_URL" "$APP/Contents/Info.plist"
  plutil -insert SUPublicEDKey -string "$ED_KEY" "$APP/Contents/Info.plist"
  # The feed itself, release notes included, must carry the same EdDSA signature as the archives:
  # a tampered appcast can't show false notes or point at another download.
  plutil -insert SURequireSignedFeed -bool YES "$APP/Contents/Info.plist"
  # Sparkle won't start with a signed feed unless archives are also checked before unpacking.
  # This also means every update must carry the EdDSA signature: no Developer ID-only key rotation.
  plutil -insert SUVerifyUpdateBeforeExtraction -bool YES "$APP/Contents/Info.plist"
  echo "==> updates from $FEED_URL"
else
  echo "==> no GLAZE_SPARKLE_PUBLIC_KEY: this build doesn't check for updates"
fi

echo "==> architectures and minimum macOS"
for f in "$APP/Contents/MacOS/Glaze" "$APP/Contents/Resources/bzclient"; do
  lipo -info "$f"
  for a in arm64 x86_64; do
    echo "  $(basename "$f") $a: $(vtool -arch $a -show-build "$f" | awk '/minos/ {print "minos " $2}')"
  done
done

# Ad-hoc for now. Developer ID (roadmap M1) signs inside out instead of --deep: Sparkle's XPC
# services, Autoupdate and Updater.app, then the framework, bzclient and the app, each with
# --options runtime. Updates need Developer ID: an ad-hoc identity changes with every build, so
# Full Disk Access would not survive an update.
echo "==> ad-hoc codesign"
codesign -s - --force --deep "$APP"
plutil -lint "$APP/Contents/Info.plist"
codesign -v "$APP"
echo "Built $APP ($VERSION, build $BUILD)"
