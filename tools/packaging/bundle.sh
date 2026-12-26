#!/usr/bin/env bash
# Make Mini Display.app from a release binary. Not signed: sign it afterwards.
#
#   tools/packaging/bundle.sh <mini-display binary> <version> <out dir>
#
# CoreBluetooth, location and the local network need their usage texts in the
# Info.plist, or macOS stops the app. LSUIElement keeps it out of the Dock.
set -euo pipefail

bin=$1
version=$2
out=$3
here=$(cd "$(dirname "$0")" && pwd)

app="$out/Mini Display.app"
[ ! -e "$app" ] || { echo "$app already exists" >&2; exit 1; }
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$bin" "$app/Contents/MacOS/mini-display"
cp "$here/icons/mini-display.icns" "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleDisplayName</key><string>Mini Display</string>
  <key>CFBundleExecutable</key><string>mini-display</string>
  <key>CFBundleIconFile</key><string>mini-display</string>
  <key>CFBundleIdentifier</key><string>com.minidisplay.app</string>
  <key>CFBundleName</key><string>Mini Display</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSUIElement</key><true/>
  <key>NSBluetoothAlwaysUsageDescription</key><string>Mini Display sends usage to your board over Bluetooth.</string>
  <key>NSBonjourServices</key><array><string>_minidisplay._tcp</string></array>
  <key>NSLocalNetworkUsageDescription</key><string>Mini Display connects to your board over your Wi-Fi.</string>
  <key>NSLocationUsageDescription</key><string>Mini Display uses your approximate location for local weather and sunrise and sunset times on your board.</string>
  <key>NSLocationWhenInUseUsageDescription</key><string>Mini Display uses your approximate location for local weather and sunrise and sunset times on your board.</string>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
