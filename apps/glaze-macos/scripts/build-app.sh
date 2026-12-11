#!/bin/bash
# Build build/Glaze.app: the SwiftUI menu bar app plus the bundled Rust bzclient, both universal
# (arm64 + x86_64, macOS 13+).
# Set BZCLIENT_BUILD_PROFILE=debug to bundle a debug bzclient (faster, for assembly checks).
set -euo pipefail

HERE="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
PROFILE="${BZCLIENT_BUILD_PROFILE:-release}"
APP="$HERE/build/Glaze.app"

# One deployment target for everything: the app and bzclient both run on macOS 13 and later.
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-13.0}"
ARCHS=(arm64 x86_64)

echo "==> swift build -c release (universal: ${ARCHS[*]})"
(cd "$HERE" && swift build -c release --arch arm64 --arch x86_64)
SWIFT_BIN="$(cd "$HERE" && swift build -c release --arch arm64 --arch x86_64 --show-bin-path)/Glaze"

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
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$SWIFT_BIN" "$APP/Contents/MacOS/Glaze"
cp "$BZ_BIN" "$APP/Contents/Resources/bzclient"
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
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

echo "==> architectures and minimum macOS"
for f in "$APP/Contents/MacOS/Glaze" "$APP/Contents/Resources/bzclient"; do
  lipo -info "$f"
  for a in arm64 x86_64; do
    echo "  $(basename "$f") $a: $(vtool -arch $a -show-build "$f" | awk '/minos/ {print "minos " $2}')"
  done
done

echo "==> ad-hoc codesign"
codesign -s - --force --deep "$APP"
plutil -lint "$APP/Contents/Info.plist"
codesign -v "$APP"
echo "Built $APP"
