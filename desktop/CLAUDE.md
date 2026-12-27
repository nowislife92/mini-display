# Mac app

Rust workspace, edition 2021, Rust 1.92 or newer. Run everything from
`desktop/`.

## Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run -p mini-display-app -- --once     # real usage → payload, no board
```

The app builds only on a Mac; the core and flash crates also test on Linux. A
Mac without Xcode's Metal toolchain needs
`--features gpui_platform/runtime_shaders`.

**Tests must never run a real `launchctl`, `pmset` or other command that
changes the developer's Mac.** `keep_awake` tests run over the fakes of its
`Backend` and `clamshell::Lid` traits. Window tests use `gpui`'s
`test-support` (`#[gpui::test]`).

## Local signing on the owner's Mac

Every installed Mini Display build uses the same login-keychain identity
and bundle identifier `com.minidisplay.app`, so macOS recognizes the same app
after the executable changes ([code requirements](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/)).
Keep the official Clawdmeter bundle untouched.

Create **Mini Display Local Signing** just once on the development Mac.
The helper generates a non-exportable key in the login keychain. The
self-signed certificate is limited to code signing. Never export the key,
copy it to CI, or grant system-wide trust.

~~~sh
# From desktop/
work=$(mktemp -d)
xcrun swiftc ../tools/packaging/macos/local-identity.swift -o "$work/local-identity"
"$work/local-identity" --create
~~~

Sign and verify the staged bundle before replacing the installed copy, with
the same command on every build. A missing or ambiguous identity must stop
the installation.

~~~sh
../tools/packaging/macos/sign-local.sh "$stage/Mini Display.app"
codesign --display -r- "$stage/Mini Display.app"
~~~

The displayed designated requirement must be identical between builds, even
when the code hash changes. The owner handles any permission prompt.

After each installed release, verify it, then run `cargo clean` here and
remove `firmware/.pio`.

## Building with the board software

`CLAWDMETER_VERSION=X.Y.Z cargo build --release -p mini-display-app --locked`
runs PlatformIO for `waveshare_amoled_216` without uploading and embeds the
checked `mini-X.Y.Z` factory image. `--board-software` prints its target,
version and SHA-256. Debug and unversioned builds have no image, and
`MINI_DISPLAY_NO_FIRMWARE=1` leaves it out on purpose; such a build can't
install anything on the board.

`mini-display wifi-update IMAGE.bin mini-X.Y.Z` sends a local build through
the running tray app, a reinstall or an older version included. It takes an
application binary or a merged image and sends the application partition only.
The daemon checks partition, version, board and digest first, and never takes
the caller's path through IPC. Use a different version for each test build.

## Crates

- `mini-display-core`: pure logic, no Bluetooth and no window; its `lib.rs`
  lists the modules. The center is `engine`, an I/O-free state machine:
  `next_outgoing` / `mark_outgoing` hand out one write per tick, usage,
  account list and board v2 writes interleaved.
- `mini-display-ble`: the board's links. `bluetooth.rs` keeps one manager and
  adapter for good (each macOS `adapters()` call starts a CoreBluetooth thread
  that never exits). It connects only to devices the OS already knows (custom
  service, or HID and the exact name) or to the bonded board named by the
  address cache, and never clears the adapter's peripherals. `wifi.rs` is the
  paired WebSocket, `wifi/update.rs` updates over it, `ota.rs` updates over
  Bluetooth.
- `mini-display-flash`: writes the embedded image over USB with espflash.
  `device::app_image` cuts the application partition out of a merged image.
- `mini-display-app`: the `mini-display` binary: tray (`tray/`), window
  (`ui/`), daemon (`daemon.rs`), hooks (`hooks/`), chime, notifications, USB
  link (`cable.rs`).

## Processes and files

- No arguments = the tray app, with the daemon on its own thread. The tray
  process never runs GPUI: the window is a `--window [PAGE]` child process, one
  at a time (`<state>/window.lock`). `Page::parse` in `lib.rs` has the pages.
- State lives in `~/.config/mini-display/`: `config`, `events.log`,
  `attention`, `clear-<sid>`, `daemon.log`, `usage-blocks.json`,
  `usage-history.json`, app state, locks and command queues.
- The window saves through `ui::settings::write_settings`, which also queues
  `settings-changed` on `<state>/app-commands`; a device setting reaches the
  board within about a second. The daemon also re-reads the config every 5 s.
- `config.rs` is the list of settings and defaults. Unknown keys and comments
  in the file are kept.
- Env: `MINI_DISPLAY_LOG`, `MINI_DISPLAY_NO_TRAY`, `POLL_INTERVAL`,
  `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `CLAWDMETER_BLE_ADDRESS`.

## Menu bar and panel

- Each menu bar item owns an AppKit panel. `tray/header.rs` builds the data,
  `tray/mac_menu.rs` updates the controls, `tray/panel.m` places and draws.
  Closed panels keep the latest snapshot and draw just before opening.
- Keep attached controls when updating a row. On macOS 27, adding replacement
  views to the same panel again and again leaves AppKit key-value dependencies
  behind. `cargo test -p mini-display-app --test tray_panel` covers it with a
  hidden item and made-up data.
- A click while the panel is still opening never closes it (`toggle:`).
- `tray/watchdog.rs` restarts the app after two minutes without a turn of the
  main thread, since macOS can block a status item update for good; it waits
  for a running board update.
- The tray polls once per second. Panel actions and the global shortcut wake it
  at once; a Darwin notification does after a window writes a command, and the
  file queue still works if that is missed.
- To check the window process: open Board, press ⌘H, click the Claude
  percentage, choose Open Mini Display. Usage must come to the front and accept
  keys. Repeat with Codex.

## Board v2

Wire format: `docs/protocol.md` "Board v2". Sent only to a board whose INFO on
this connection says `"v2":1` (`DeviceInfo::takes_v2`).

- `orca.rs`: waiting chats from `orca agent list --json`. `WaitingTracker`
  keeps chats 90 s past the last good snapshot, remembers hidden and dinged
  episodes until a snapshot shows them gone, and shares one ding within 5 s
  with a hook alert.
- `desk.rs`: Desk Status (`GET /state`, `POST /set`, no redirects). A press is
  pending until a GET agrees.
- `icon.rs`: project icons, 36×36 RGB565A8 in 270-byte chunks.
- `runs_out.rs`: pace and run-out. `Restart` finds an extra reset inside a
  window, and every forecast then counts from it.
- `board_accounts.rs`: which accounts the board and the menu bar show.
- `board_v2.rs`: `encode_wc` trims to 480 B; `BoardV2` picks the next write.
- `board_v2_run.rs` in the app runs it all: Orca every 15 s, nudged by hook
  events at most every 2 s; Desk Status every 10 s; the Mac's lock every 2 s.

## Usage sources

Cost history (`cost.rs`) covers hundreds of thousands of requests. Stream
the receipts and session caches row by row; loading them whole once took
over 400 MB. The scan runs at utility priority (`background.rs`), every 15
minutes or when an account or its weekly reset changes.

GitHub Copilot is optional and Mac-only, read with a filtered `gh api` call
every five minutes and on manual refresh. Never log the response or CLI
diagnostics. An invalid quota keeps the last reading stale. Never send the
reserved Copilot ID to folder APIs, login hooks, the board or spend scanners.

Per Claude account (`probe.rs`, `oauth.rs`):

- **Probe**, only while the account's 5-hour window is known to be running: one
  short Haiku message with tools, hooks and auto memory off. It reads the
  `rate_limit_event` headers.
- **Idle source** otherwise, and on a probe miss unless backing off:
  `GET https://api.anthropic.com/api/oauth/usage` with the account's OAuth
  token, read-only. Token lookup: the Keychain first (`Claude
  Code-credentials`, plus `-<sha256(config dir)[..8]>` for a non-default dir),
  then `<config dir>/.credentials.json`; the first unexpired token wins.
- **The app never refreshes the token.** On an expired or rejected token, or
  none readable, it falls back to `claude -p /usage` (Claude Code refreshes its
  own token, and that doesn't start a window), under the same backoff. Neither
  `claude` call runs in a listed folder that doesn't exist.
- **A Keychain read is never ended early**: macOS may be showing its password
  window.
- **The probe must never start a window** (owner's rule). `choose_source`
  allows it only when the last known five-hour reset is more than 5 min away,
  or a prompt/tool event from that account came after it, within 5 h. A window
  that ends with no activity since becomes "not started" with no call. Anything
  uncertain uses the idle source, which sends no message. Spend-capped accounts
  and accounts with no 5-hour limit always use the idle source.
- **No 5-hour limit**: the endpoint answers `"five_hour": null`, where an
  account with the limit and no window running gets `{"utilization": 0,
  "resets_at": null}` (`usage::SessionLimit`). Only the endpoint can tell; a
  missing key is `Unknown` and keeps the last answer. An `Absent` answer while
  the last window still runs counts only once the next answer confirms it.
- When `meter_kind()` changes (session, week, spend) the selector forgets that
  account's last value and the rate tracker starts over, so the jump is never a
  rise.
- **Fable's weekly window** (`UsageReading::fable`, sent as `wf`) comes from the
  endpoint, the `/usage` line or the probe's header. A reading without it keeps
  the last one.
- `claude` is found via `claude_path`, then `PATH` and install dirs, then the
  newest build the Claude desktop app downloaded. Without it there is no probe.

## Codex accounts

`mini-display-core::codex`. A Codex home (`$CODEX_HOME` or `~/.codex` with an
`auth.json`, or one added on the Accounts page) is an account keyed by its path.

- **Source**: `GET chatgpt.com/backend-api/wham/usage` with the token in
  `auth.json`, 30 s timeout (the endpoint is slow). **Never refreshed**: an
  expired token isn't sent, a refused one backs off; both are no data. A 429
  parks it for its `retry-after`.
- **Account limit only**: the top-level `rate_limit`, never the per-model
  buckets. Windows are classified by length, never by `primary`/`secondary`.
- **Session-log fallback** on a transient miss: the newest `rate_limits` record,
  refused when over an hour old, when a window has reset since, or when not
  newer than the endpoint's last answer.
- **Reset credits** are read only; nothing ever consumes one.
- **Engine**: a track of its own (`codex::due_at`), so a slow call never holds
  up Claude's poll. Codex readings never feed the rate tracker: the mood is
  Claude's. `wf` and `fc` are never sent for a Codex account.

## Cadence and backoff

- `cadence.rs` has the table. With a window running: a prompt polls now, then
  every 3 min while working; ~10 s after a Stop; every 5 min until 10 quiet
  minutes have passed, then every 15. Other accounts every 10 min. With no
  window known, every 12 min.
- The two-minute gap applies to scheduled checks, hooks and board requests. A
  Mac Refresh click asks once at once. Wake, unlock, a route change or the first
  good connectivity check bypasses the gap and local backoffs, never a real 429
  pause.
- DNS and connect failures retry after 10, 20, 40 and then 60 seconds, TLS
  failures after 15, 30 and then 60. During an outage only the affected provider
  gets a lookup or an unauthenticated HTTPS HEAD.
- A 429 parks the account for its retry-after, across restarts
  (`<state>/usage-blocks.json`). Other misses wait 10, 20 and 30 minutes. An
  explicit Refresh can retry once.
- A failed poll keeps the last percentage with its age. At start the
  engine takes back its reset and forecast history from the saved readings, never
  a percentage as if it were fresh.
- Heartbeat replays (`rp:1`) every 60 s keep the board fresh and stop after 3
  misses, so the board shows stale. **A failed poll is never a zero.**

## Window

- `ui/app.rs` is the root: a sidebar and the page. Pages are `crate::Page`;
  child views ask for another page with `ui::Navigate`.
- Colours, type and spacing are in `ui/theme.rs`. Clawd orange is for Clawd, the usage bars and switches;
  notices are neutral unless they report a problem.
- Nothing competes for the serial port: `usb_install.rs` and the USB link share
  one lease, and the sidebar locks while a board is being written.
- The update offer compares the connected board only with the embedded image.
  Wi-Fi is the main way, USB the repair. Trial boot and rollback:
  `docs/protocol.md`.
