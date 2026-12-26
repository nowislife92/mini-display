---
name: cutting-a-release
description: Prepares and publishes a Mini Display release - version tags (vX.Y.Z), what release.yml builds (a Mac disk image with the board software inside, SHA256SUMS), and the local packaging and icon checks to run first. Use when asked to cut, tag or publish a release, check a release is ready, or debug the release workflow or packaging.
---

# Cutting a release

Pushing a tag publishes a GitHub Release. Never push a tag without the owner's
explicit go-ahead for that exact tag. Tags are `vMAJOR.MINOR.PATCH` and
nothing else: the board software inside the app takes a plain version.

## Before tagging

```
Release checks:
- [ ] dev is green: firmware.yml and desktop.yml passed on the commit
- [ ] python3 tools/packaging/make_icons.py --check
- [ ] python3 -m unittest discover -s tools/ci/tests
- [ ] Packaging changed? Run the local check below
- [ ] .github/ changed? actionlint (+ shellcheck) passes
```

The local packaging check needs no build: it can wrap the installed binary.
Use an empty scratch folder, and delete it afterwards.

```bash
T=$(mktemp -d)
tools/packaging/bundle.sh "/Applications/Mini Display.app/Contents/MacOS/mini-display" 2.10.3 "$T"
codesign --force --sign - "$T/Mini Display.app"
tools/packaging/dmg.sh "$T/Mini Display.app" "$T/test.dmg"
```

## What release.yml builds

- `mini-display-<version>-macos-arm64.dmg`: `Mini Display.app` for Apple
  silicon beside an Applications link. `tools/packaging/bundle.sh` makes the
  app and its Info.plist, `tools/packaging/dmg.sh` the image. `build.rs` runs
  PlatformIO and puts the matching `mini-<version>` board software inside.
- `SHA256SUMS`.

It has only an ad-hoc signature. The owner's own Mac uses a login-keychain
identity instead (`desktop/CLAUDE.md`, "Local signing on the owner's Mac"), so
don't install a release build over it: macOS would ask for the permissions
again.
