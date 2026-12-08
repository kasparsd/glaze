#!/bin/bash
# Build build/Glaze.app: the SwiftUI menu bar app plus the bundled Rust bzclient.
# Set BZCLIENT_PROFILE=debug to bundle a debug bzclient (faster, for assembly checks).
set -euo pipefail

HERE="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
PROFILE="${BZCLIENT_PROFILE:-release}"
APP="$HERE/build/Glaze.app"

echo "==> swift build -c release"
(cd "$HERE" && swift build -c release)
SWIFT_BIN="$(cd "$HERE" && swift build -c release --show-bin-path)/Glaze"

echo "==> cargo build ($PROFILE) -p bzclient"
if [ "$PROFILE" = "release" ]; then
  (cd "$REPO" && cargo build --release -p bzclient)
else
  (cd "$REPO" && cargo build -p bzclient)
fi
BZ_BIN="$REPO/target/$PROFILE/bzclient"

echo "==> assembling $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$SWIFT_BIN" "$APP/Contents/MacOS/Glaze"
cp "$BZ_BIN" "$APP/Contents/Resources/bzclient"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>net.glaze.app</string>
  <key>CFBundleName</key><string>Glaze</string>
  <key>CFBundleDisplayName</key><string>Glaze</string>
  <key>CFBundleExecutable</key><string>Glaze</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

echo "==> ad-hoc codesign"
codesign -s - --force --deep "$APP"
plutil -lint "$APP/Contents/Info.plist"
codesign -v "$APP"
echo "Built $APP"
