# Development

Run commands from the repository root unless shown otherwise.

## Build from source

Firmware uses PlatformIO. Select the environment for your board:

```bash
pio run -d firmware -e waveshare_amoled_216
pio run -d firmware -e waveshare_amoled_216 -t upload --upload-port /dev/ttyACM0
pio test -d firmware -e native
```

Environments are listed in `firmware/platformio.ini`. macOS ports use
`/dev/cu.usbmodem*`; Windows ports use `COMn`. A bare `pio run -d firmware`
builds the default hardware environments and simulator.

If a build fails on a framework header that exists, such as
`SD.cpp: fatal error: ff.h`, an env with `lib_ignore` has left the shared
framework package edited (a metadata scan, which the VS Code extension runs
whenever it loads such an env, applies the edit without undoing it). Run
`python3 tools/ci/restore_pio_build_scripts.py` before building the failing
env; the next scan of a `lib_ignore` env edits it again.

The desktop app builds on a Mac with Rust 1.92 or newer:

```bash
cd desktop
cargo run -p mini-display-app --release
cargo test --workspace
```

The workspace separates usage/configuration (`mini-display-core`), Bluetooth
and Wi-Fi (`mini-display-ble`), USB installs (`mini-display-flash`), and the
menu bar, window and hook integration (`mini-display-app`).

## Simulator and releases

Use the [firmware simulator](simulator.md) to review layouts and Clawd's
behavior without hardware. See [font generation](fonts.md) for font builds.
Desktop reference images are in
[desktop/docs/screenshots](../desktop/docs/screenshots/).

The [release workflow](../.github/workflows/release.yml) accepts tags in the
form `vMAJOR.MINOR.PATCH`. It builds the Mac app with its board software
inside and publishes it as a disk image with checksums.

Firmware CI builds the board, runs the native tests and captures the
simulator. Desktop CI runs formatting, linting and the workspace tests on a
Mac.
