# Mini Display

A desk-side monitor for Claude and Codex limits, a fork of Clawdmeter.
ESP32-S3 firmware (`firmware/`) draws the board; a Rust Mac app (`desktop/`)
reads usage, follows Claude Code hooks and Orca chats, and writes to the
board over Wi-Fi, with Bluetooth as the backup.

## Repo map

- `firmware/`: PlatformIO firmware. Read `firmware/CLAUDE.md`; the board's
  pins and hardware gotchas are in
  `firmware/src/boards/waveshare_amoled_216/CLAUDE.md`.
- `desktop/`: Rust workspace for the Mac app. Read `desktop/CLAUDE.md`.
- `docs/`: `user-guide.md`, `development.md`, `protocol.md` (everything sent
  to the board), `simulator.md`, `clawd-director.md` (everything Clawd does),
  `hal-contract.md` and `capability-flags.md` (board code), `fonts.md`,
  `usability-test.md` (the test round on the real board and Mac).
- `docs/decisions/`: the design record and the owner's decisions, by date.
- `docs/images/`: the pictures the README and the user guide show.
- `tools/`: the Clawd converter, `ci/` (scripts the workflows run, with
  unittests), `packaging/` (icons, bundle, disk image, local signing).
- `research/clawd-official/`: the official Clawd animation archive.

Nested `CLAUDE.md` files load when you read or edit a file in their folder.

## Board

One board: the Waveshare ESP32-S3-Touch-AMOLED-2.16, env
`waveshare_amoled_216` (CO5300 480×480, CST9220 touch, AXP2101 power,
QMI8658 motion sensor, ES8311 sound, three buttons). Two more envs run on the
computer: `sim` (the SDL2 simulator) and `native` (host unit tests).

## Build and test

```bash
pio run -d firmware -e waveshare_amoled_216          # the board
pio test -d firmware -e native                       # host tests; always pass -e native
pio run -d firmware -e sim && (cd firmware && .pio/build/sim/program)   # simulator (SDL2 dev files)
(cd desktop && cargo test --workspace --locked)      # fmt/clippy: desktop/CLAUDE.md
python3 -m unittest discover -s tools/ci/tests        # CI scripts
```

One test: `pio test -d firmware -e native -f test_layout` (a `firmware/test/`
folder name), `(cd desktop && cargo test -p mini-display-core <name>)`. The
`native` env compiles only the Arduino-free sources listed in its
`build_src_filter`; add a new pure source file there before testing it.

Never leave a server running: one is for a test only. Show the owner mockups and pictures as HTML files opened
from disk, never at a localhost address.

A bare `pio test` includes the hardware env. If `pio` isn't on
PATH, use `~/.platformio/penv/bin/pio` (or `brew install platformio`). Flashing and serial
commands: `flashing-and-probing-boards` skill.

## Temporary files

Keep one copy of each capture while it is under review. Delete scratch
builds, raw simulator frames and allocation traces as soon as the needed
measurements are recorded. On sign-off, remove that task's proof directory
and remaining scratch files in the same turn. Preserve inputs that the next
installation still needs. Never commit exports or screenshots; the only
pictures in git are the ones the app, the board, the README or the guide show.
There is no design file: the app and the board are the design, and
`docs/decisions/` says why they look as they do. After verifying each installed release, run
`cargo clean` in `desktop/` and remove `firmware/.pio` in that worktree.

## Device protocol

The app writes one complete JSON object per write to RX
(`4c41555a-…-0002`); the firmware buffer is 512 B and the app caps writes at
500. Every write is a full update. Fields and UUIDs: `docs/protocol.md`.

`docs/protocol.md` explains every key. What to keep in mind:

- `{"ok":false}` means no data, and an absent key means unknown; neither is ever
  a zero. `sr`/`wr` = -1 means not started or unknown.
- `rp:1` marks numbers sent again (heartbeats, writes between polls): the rate
  math and the reset detector skip them, but a new event (`es`) in the same
  write still fires.
- `an` names the shown account. When a real sample comes from another account
  the rate math starts over, so a switch is never a reset or a rise.
- `pv:"codex"` marks a Codex account's numbers and keeps them out of Clawd's rate
  math. `wf` (Fable's weekly % of its own limit) and `fc` are Claude's and never
  sent with it. The board draws Fable as its own bar in the account detail; the
  Mac draws it inside the weekly bar at half its width.
- `acct:"ent"` is a spend-capped account, `acct:"week"` one without a 5-hour
  limit.
- `k1`/`k2`/`k3` are what the buttons do: 0 nothing, 6 Brightness, 7 Next
  account, 8 Desk Status, 9 Hide chats / night (`button_action.h`). The old
  keyboard and media codes mean nothing.
- `th` is exactly 11 hex colours. The board keeps the device settings in NVS
  (`clawd_prefs.cpp`), so they apply from boot.
- An alert (`b`, `m`) ends with a tap, `x`, or after 2 minutes.
- Updates: a Bluetooth update is written only after someone taps the board or
  double-presses a button. A new image is kept once the owner's Mac reconnects
  and a usage payload parses; without that it rolls back after 90 seconds.

Adding or renaming a key means changing both sides: `mini-display-core`'s
`keys_match_firmware_parser` test cross-checks the app's keys against
`doc["…"]` in `firmware/src/*.cpp`.

## Hard rules

- **No `#ifdef BOARD_*` in shared firmware code.** Use `BoardCaps`, the HAL
  or a per-board file.
- **One Clawd on screen, ever** (`firmware/CLAUDE.md` gotcha 2).
- **No data is never a zero.** The firmware feeds only `ok && !rp` payloads to
  the rate math and reset detector; in the app a failed poll is never a 0 %
  reading.
- **The usage probe must never start a 5-hour window** (owner's rule; how
  `choose_source` enforces it is in `desktop/CLAUDE.md`).
- **Tests never run a real `systemctl`, `launchctl` or `reg`** on the
  developer's machine.
- **The chime is described only by its note and envelope** (C#5, 554.5 Hz,
  attack/strike/ring) in code, docs, commits and PRs. Never name or hint at
  what inspired it, and add no credit line for it.
- **Clawd sprite art comes only from the official animations** in
  `research/clawd-official/`; never draw or retouch sprite frames. The
  palette's Clawd colour swaps his body orange at draw time
  (`theme_clawd_art`) and leaves the frames as published. The large
  screensaver face is the exception: it's built from LVGL shapes and may be
  embellished. Board illustrations are original SVGs, never copied photos.
- **Check UI changes yourself** before handing over: the
  `verifying-firmware-ui` skill for the board, `docs/usability-test.md` for
  the Mac app.
  Simulator captures don't count as hardware testing.
- Lint `.github/` changes with `actionlint` (and `shellcheck`) before pushing.

## Commits and checks

All work happens on `dev`, the only branch. Write a commit for a reader who
sees the change for the first time: what the product does now, and why.

- Each fix gets one independent check, never by its maker: a reader for
  behaviour and data, a walk through the screen for anything visible. A
  change with nothing to run says why it has no check.
- Only a real board counts as hardware testing; label simulator captures as
  such. Say when a change was not tested on hardware or not seen by a human.

## CI

Workflows in `.github/workflows/`:

- `firmware.yml`: builds the board and its merged image, runs the native
  tests, captures a headless simulator screenshot, runs `tools/ci` unittests.
- `desktop.yml`: fmt, clippy and the workspace tests on a Mac.
- `release.yml`: runs on `v*` tags; see the `cutting-a-release` skill.

## Skills

Shared skills on the owner's Mac: read `desk-status` before asking or showing
the owner anything, `orca-guide` before messaging another chat and
`shared-linux` before heavy checks
(`~/.agents/skills/<name>/SKILL.md`). This project's rules win where they
differ.

Project skills in `.claude/skills/`:

- `verifying-firmware-ui`: simulator screenshots and on-device `clawd <beat>` QA.
- `capturing-device-screenshots`: a connected board's screen as a PNG (bundled `screenshot.py`).
- `flashing-and-probing-boards`: flash a board and run serial commands (bundled `serial_cmd.py`).
- `cutting-a-release`: tags, what the release builds, pre-tag and packaging checks.
- `regenerating-firmware-assets`: fonts and the Clawd animation header.
- `hunting-clawd-animations`: find and archive new official Clawd animations.
