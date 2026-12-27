# Development

Run commands from the repository root unless shown otherwise.

## Build from source

Firmware uses PlatformIO:

```bash
pio run -d firmware -e waveshare_amoled_216
pio run -d firmware -e waveshare_amoled_216 -t upload --upload-port /dev/cu.usbmodem101
pio test -d firmware -e native
```

The board's port on a Mac is `/dev/cu.usbmodem*`. The `sim` environment builds
the simulator and `native` the tests that run on the computer.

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

The [release workflow](../.github/workflows/release.yml) accepts tags in the
form `vMAJOR.MINOR.PATCH`. It builds the Mac app with its board software
inside and publishes it as a disk image with checksums.

Firmware CI builds the board, runs the native tests and captures the
simulator. Desktop CI runs formatting, linting and the workspace tests on a
Mac.
