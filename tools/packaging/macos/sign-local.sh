#!/bin/bash
# Sign the installed Mac build with the owner's persistent login identity.
# Never substitute an ad hoc signature or alter another application's bundle.
set -euo pipefail

app="${1:?Pass the path to Mini Display.app}"
name='Mini Display Local Signing'
id='com.minidisplay.app'
login="$HOME/Library/Keychains/login.keychain-db"
if [[ "${app##*/}" != 'Mini Display.app' || -L "$app" || -L "$app/Contents" ||
      ! -f "$app/Contents/Info.plist" || -L "$app/Contents/Info.plist" ||
      ! -x "$app/Contents/MacOS/mini-display" || -L "$app/Contents/MacOS/mini-display" ]]; then
    echo 'Expected a Mini Display bundle with its own executable.' >&2
    exit 1
fi
plist() { /usr/libexec/PlistBuddy -c "Print :$1" "$app/Contents/Info.plist"; }
[[ "$(plist CFBundleIdentifier)" == "$id" && "$(plist CFBundleExecutable)" == mini-display ]] || {
    echo 'The bundle identity is not Mini Display.' >&2
    exit 1
}
# Use an exact fingerprint even if another keychain has a similar name.
sha="$(/usr/bin/security find-certificate -a -Z -c "$name" "$login" |
    /usr/bin/awk '/^SHA-1 hash:/ {print $3}')"
if ! [[ "$sha" =~ ^[0-9A-Fa-f]{40}$ ]]; then
    echo 'Expected one Mini Display Local Signing certificate in the login keychain. See desktop/CLAUDE.md.' >&2
    exit 1
fi
requirement="identifier \"$id\" and certificate leaf = H\"$sha\""
/usr/bin/codesign --force --deep --keychain "$login" --sign "$sha" --timestamp=none \
    --identifier "$id" --requirements "=designated => $requirement" "$app"
/usr/bin/codesign --verify --deep --strict --verbose=2 -R "=$requirement" "$app"
/usr/bin/codesign --display -r- "$app"
