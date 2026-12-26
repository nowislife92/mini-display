#!/usr/bin/env bash
# Build the macOS disk image: Mini Display.app beside an Applications link.
#
#   tools/packaging/dmg.sh <Mini Display.app> <out.dmg> [workdir]
#
# The app must already be signed; the image carries it as it is. Uses only
# what macOS ships (ditto, hdiutil, codesign).
set -euo pipefail

app=$1
out=$2
work=${3:-}

scratch=
if [ -z "$work" ]; then
  work=$(mktemp -d)
  scratch=$work
fi
# Absolute, since the image is mounted inside it.
mkdir -p "$work"
work=$(cd "$work" && pwd)
mnt="$work/mnt"
attached=0

# hdiutil sometimes reports "Resource busy" on hosted runners.
retry() {
  local i
  for i in 1 2 3; do
    "$@" && return 0
    [ "$i" = 3 ] || sleep 5
  done
  return 1
}

detach() {
  retry hdiutil detach "$mnt" -quiet || hdiutil detach "$mnt" -force -quiet
}

# shellcheck disable=SC2329  # run by the EXIT trap
cleanup() {
  if [ "$attached" = 1 ]; then
    detach || echo "couldn't unmount $mnt" >&2
  fi
  if [ -n "$scratch" ]; then
    rm -rf "$scratch"
  fi
}
trap cleanup EXIT

volname="Mini Display"
root="$work/dmgroot"
rm -rf "$root"
mkdir -p "$root" "$(dirname "$out")"
ditto "$app" "$root/Mini Display.app"
ln -s /Applications "$root/Applications"

retry hdiutil create -volname "$volname" -srcfolder "$root" -fs HFS+ \
  -format UDZO -ov "$out"
hdiutil verify -quiet "$out"

# What the image holds: the app with its signature intact, and the link.
mkdir -p "$mnt"
retry hdiutil attach "$out" -readonly -nobrowse -noautoopen -quiet -mountpoint "$mnt"
attached=1
status=0
codesign --verify --verbose "$mnt/Mini Display.app" || status=$?
[ -L "$mnt/Applications" ] || { echo "the image has no Applications link" >&2; status=1; }
detach
attached=0
exit "$status"
