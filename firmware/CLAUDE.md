# Firmware

PlatformIO project for the device; build and test commands are in the root
`CLAUDE.md`. Every board folder `src/boards/<env>/` has a `CLAUDE.md` with its
pins and hardware gotchas, which loads when you work in that folder.

## Structure

- **Shared code** (`src/*.cpp`) is board-independent. It calls the HAL in
  `src/hal/` (display, touch, input, power, IMU, sound, board info) and reads
  `BoardCaps` (runtime) and `BOARD_HAS_*` (compile time). Contract:
  `docs/porting/hal-contract.md`; flags: `docs/porting/capability-flags.md`.
- **Board folders** hold `board.h` (pins, I2C addresses, `BOARD_HAS_*`),
  `board_init.cpp` (Wire, IO expanders, power rails), the HAL sources,
  `caps.cpp` (the `BoardCaps` instance), private drivers and `CLAUDE.md`.
  Each env's `build_src_filter` compiles the shared code plus exactly one
  board folder. Start new ports from `boards/template/`. `boards/sim/` is the
  SDL2 simulator (HAL against SDL2, Arduino shims in `shim/`, BLE playback
  from `firmware/sim/*.jsonl`).
- **Data path** (`main.cpp`): BLE payload → `payload.cpp` (JSON → `UsageData`)
  → `signals.cpp` (fast clock: activity, events, sessions; feeds
  `usage_rate.cpp`, the slow clock that turns a 15-min window of real samples
  into Idle/Normal/Active/Heavy) → the director. Buttons and serial commands
  are in `main.cpp` too.
- **Clawd**: `clawd_director.cpp` owns the rooms and runs the beats;
  `clawd_policy.cpp` holds the pure rules and every timing (`ClawdTuning`,
  `clawd_tuning_fast()` under `SIM_FAST`). There is no separate stage:
  `performer.cpp` plays the full-size scenes on the meters, in front of the
  panels (PSRAM boards; C6 plays corner acts instead). Liveliness (`lv`,
  1 No-nonsense … 5 All-nonsense, kept in NVS by `clawd_prefs.cpp`) acts
  only through `clawd_tuning_scaled()`; add new behaviour to the tuning
  rather than checking the level elsewhere. The module map, every beat, the
  tunables and the C6 differences are in `docs/clawd-director.md`: read it
  before changing what Clawd does, and update it with the change.
- **Panel sleep**: `idle.cpp` owns the panel's brightness and fades it; when
  it is dark is decided by the pure rules in `display_sleep.cpp` (the idle
  timeout on battery, plus the app's `ds`: quiet hours counted down from
  `qs`/`qe`, or the BLE link gone for a while). Timings are in `idle_cfg.h`.
- **Meters**: `ui.cpp` draws only the meters, where `layout.cpp` says.
  `layout_compute()` derives every position and font from `BoardCaps`'
  width, height and `round_panel`: the largest of four tuned designs that
  fits, then shape rules (narrow, tall, short, round). Strings it sizes for
  are in `ui_text.h`. Never branch on a board or exact size; add a shape rule
  and a `test_layout` panel (`docs/porting/adding-a-board.md`).
- **Account cards**: a list-only write (`{"ma":[…]}`, `multi_account.cpp`,
  pure, native `test_multi_account`) is caught in `main.cpp` before
  `parse_json`, kept 5 min and dropped on disconnect. `ui.cpp`'s
  `ui_multi_show()` puts one card per account (`build_multi_cards`) over the
  usage cards, which sit in `stock_group`; `layout.cpp` `fit_multi()` sizes
  them (`Layout.multi_ok` false keeps the usage cards). INFO says `"ma":1`.
  This build also hides the battery icon (`SHOW_BATTERY_ICON`) and blanks the
  status line while all is well (`SHOW_IDLE_VERBS`).
- **Board v2** (this fork; `docs/protocol.md` "Board v2"): `main.cpp`
  routes the `wc`/`dk`/`ic`/`nc`/`br` writes by top-level key to
  `board_v2_run.cpp` (the controller: input, TX, brightness per mode, the
  sound gate `v2_sound_ok`), which keeps state in the pure `board_v2.cpp`
  (parsers, chats with their 90 s TTL), `icon_store.cpp` (36×36 RGB565A8,
  LRU with pins, caller-supplied PSRAM) and `night.cpp` (the clock's drift
  and brightness levels); native `test_board_v2`. `ui_v2.cpp` draws the rows,
  waiting chats (one big, or a list over the whole screen), header pill,
  toasts and the night clock on a layer over the
  stock screen, only while `ui_v2_capable()` (layout `fit_v2`) and a live
  `ma` list of 2+ accounts is held; INFO says `"v2":1` only then. Buttons
  presets 8 (Desk Status) and 9 (hide chats / night clock). Clawd sits in
  the seat on these screens: hook alerts wave there instead of
  `director_alert`, and he never draws over the night clock. `ui.cpp` adds a
  60 KB PSRAM pool to LVGL (one TLSF pool must stay under 64 KB). Sim
  scenario: `sim/board_v2.jsonl`. Casing taps: the 2.16's `imu.cpp` streams
  the QMI8658 at 448 Hz through its FIFO into the pure `tap_detect.cpp`
  (`imu_hal_take_taps`; weak defaults in `imu_hal_defaults.cpp` for boards
  without), `main.cpp` vetoes taps near a touch, a button or the chime
  (`sound_hal_busy`), and `board_v2_run.cpp` runs the pure `desk_picker.cpp`
  (`ui_v2_picker` draws it, in the 96 px Styrene subset). v2 TX is
  owner-only (`ble_send_json`); list and v2 writes are acked `{"aux":true}`.
- **Codex (a trial)**: a `pv:"codex"` payload draws the Codex screen in
  `ui.cpp` (white bars, "Codex" pill); the Resets card is all in
  `draw_resets_card()`, its grid sized by `layout.cpp` `fit_resets()`. `signals` treats its numbers as a replay, so Clawd
  never reacts to them.
- **Updates over Wi-Fi** use the paired WebSocket with an explicit Mac
  confirmation. Only the current authenticated peer can send the binary
  frames. Flash writes run on the loop. See `docs/protocol.md` and
  `test_ota_install` for power checks, interrupted writes and rollback.
- **Updates over Bluetooth**: `ota_proto.cpp` holds the frames, the receive
  window and ring (pure, native `test_ota`); `ota.cpp` asks on the board
  first (CONFIRMING, decided by the pure `OtaGate` in `ota_proto`: a tap via
  `ota_ui_take_tap`, or a double press through `ota_button_press()` in
  `main.cpp`'s button handling, which takes every press while the question
  is up),
  then does the flash work on
  the loop task (the BLE callback only fills the ring and asks for resends)
  and overrides `verifyRollbackLater`, so a new image stays pending until the
  owner's computer reconnects and a usage payload parses on that transport
  (`ota_on_payload`). A missing confirmation triggers rollback after 90 s.
  `ota_ui.cpp` is the progress screen on
  `lv_layer_top` (serial `ota_ui <pct>|confirm|off` shows it, `ota_allow`
  allows a waiting update; in the sim too, which
  stubs `ota.h` in `boards/sim/ota_sim.cpp`). While the screen is up it
  takes every tap and button press (the director, both re-pair holds and
  the button actions skip them), stays
  in front of the screensaver face (`ota_ui_tick`) and keeps the panel lit
  through display sleep. `BoardCaps::rgb_panel` boards report no update slot
  (USB only) until one has been tested. Protocol: `docs/protocol.md`.
  A change to the GATT table bumps `GATT_REVISION` in `ble.cpp`.
- **Sound**: `ding.cpp` synthesizes the one sound (a C#5 ding, mirrored by
  the desktop's `chime.rs`); `chime.cpp` streams it through the ES8311, or
  straight to a plain I2S amp on a board with no codec (`es8311_addr` 0, the
  Core2), which can also pick the softer `DING_SOFT` envelope.
- **Generated, never hand-edited**: `splash_animations.h` (only
  `clawd_anim.cpp` includes it), `font_*.c`. Regenerate with the
  `regenerating-firmware-assets` skill.
- **Tests**: `firmware/test/test_*`, native, run with
  `pio test -d firmware -e native`. Keep pure logic (parsing, signals,
  policy, geometry, synthesis) out of LVGL/Arduino code so it stays testable
  there.

**C6 boards have no PSRAM.** Shared code gates on `BOARD_HAS_PSRAM` (absent on
C6) and allocates LVGL and animation buffers with `MALLOC_CAP_INTERNAL`. The
`screenshot` serial command is compiled out (`LV_USE_SNAPSHOT=0`), so C6 UI
changes must be eyeballed on hardware.

UI changes: check them yourself with the `verifying-firmware-ui` skill. The
simulator grid (`tools/simgrid/`, `docs/sim-grid.md`) shows every panel at
once from one script; the sim's controller mode behind it is
`src/boards/sim/sim_ctrl.cpp`.

## Critical gotchas

1. **No `#ifdef BOARD_*` in shared code.** Add a `BoardCaps` field, a HAL
   function or a per-board file instead (`docs/porting/capability-flags.md`).
2. **One Clawd on screen, ever.** Corner sprite, full-size sprite, performer
   and face are never visible together; beats wait for `mascot_away()` /
   `performer_visible()` / the face's drop before the next appears.
   `test/test_director` fuzzes the real director against fake actors and
   fails on any tick with two. Don't add a second creature (stale data dims
   the meters instead).
3. **"No data" is not a 0 % sample.** `signals` feeds only `ok && !rp`
   payloads to the rate ring and the reset detector; anything else makes the
   reset chime fire falsely.
4. **`board_init()` runs before `display_hal_init()`.** It brings up `Wire`
   and releases any IO expander or power rail gating the panel and touch.
   Skip it and they silently fail to probe (AMOLED-1.8, LCD-4, C6 1.8).
5. **Touch is read in one place**: each board's `touch.cpp`, through
   `touch_hal_read()`, called once per loop from `my_touch_cb`; the board owns
   the latched `touch_pressed/x/y`. Never read the controller elsewhere: a
   read is a full I2C transaction and concurrent readers consume each
   other's events.
6. **Touch axis swap/mirror is per board**, applied in that board's
   `touch_hal_init()`.
7. **Flush regions are even-aligned** by each board's `display_hal_round_area`
   (called from `rounder_cb`). Required on CO5300, harmless on SH8601.
8. **CO5300 cannot rotate in hardware.** Its MADCTL only flips axes; it can't
   exchange rows and columns. The AMOLED-2.16 rotates by CPU pixel remapping
   in `display_hal_draw_bitmap` (PARTIAL render mode, 480×40 strips) and
   forces a redraw on a rotation change (`display_hal_tick`).
9. **S3 needs OPI PSRAM**: `board_build.arduino.memory_type = qio_opi`.
   Without it `MALLOC_CAP_SPIRAM` returns NULL and the screen stays black.
10. **pioarduino platform, pinned** (`pioarduino/platform-espressif32`
    61.04.00, Arduino 4 on ESP-IDF 6.1): GFX Library for Arduino needs
    Arduino Core 3 or later (`esp32-hal-periman.h`), which stock
    `espressif32` doesn't ship. Crypto goes through PSA (`mini_crypto.h`).
    A WebSocket handler runs for frames only, never for the handshake.
    Its USB driver can lose a receive interrupt (always for a packet that
    arrives before `Serial.begin()`), and the board is then deaf on USB until a
    bus reset. `usb_keep_listening()` in `main.cpp` clears that; a build with
    `-DMINI_TEST_USB_JAM` boots jammed to test it. After a Mac
    restart the port can instead be listed and dead both ways, for esptool too,
    and a reboot doesn't help. Then the app sends `{"md":{"usb":1}}` over Wi-Fi
    and `usb_reattach()` lets go of D+ for half a second, like a pulled cable.
11. **Fonts need an LVGL 9 patch** after `lv_font_conv`, or they compile and
    render invisible (`regenerating-firmware-assets` skill).
12. **LVGL RGB565A8 is planar**: `w*h` RGB565 pixels, then `w*h` alpha bytes
    (`data_size = w*h*3`, `stride = w*2`). Icons over non-uniform
    backgrounds use it via `init_icon_dsc_rgb565a8()`; Lucide PNGs must be
    tinted white or they render invisible.
13. **RGB parallel panels need SRAM bounce buffers** (LCD-4):
    `Arduino_RGB_Display` DMA-scans PSRAM, so pass
    `bounce_buffer_size_px = LCD_WIDTH * 10`, and never call
    `getFrameBuffer()` after `gfx->begin()` (it builds a second panel and
    crashes). Set `rgb_panel` in its `caps.cpp`: the bounce-buffer refills
    stop while flash is written, so such boards take updates over USB only
    until a Bluetooth update has been tested on one.
