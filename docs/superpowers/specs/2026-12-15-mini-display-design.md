# Mini Display: dark-only polish, rebrand and Wi-Fi

Date: 2026-12-15 · Branch: `dev` · Mockups: `2026-12-15-mini-display/`
(`board.html`, `app.html`, `logo.html`, with a PNG of each)

## Why

The owner uses this fork every day on a Waveshare ESP32-S3-Touch-AMOLED-2.16
with four accounts (Personal, Side project, Client, Codex). The owner wants:

- **To read three things at a glance for every account**: when it resets,
  when it will run out, and the percentage left. All four accounts must fit
  cleanly on one screen.
- **Dark first, with Light as a choice.** Today's light mode "looks really bad". In
  this morning's photo the board was on its light day theme (cream background)
  because the board
  theme follows macOS appearance.
- **A board that doesn't depend on the computer.** The board should sit on
  any USB charger in the house and get its data over Wi-Fi. With no
  connection it shows just the time.
- **The owner's own product**, named Mini Display, with their own plain
  logo. The app looks and reads like theirs, not like the upstream
  Clawdmeter.
- **A reliable start.** After a restart the meter stayed blank for 10
  minutes (see "Bug: blank after restart").

Codex implements this. This document and the mockups are the brief.

## Goals

1. The board home screen becomes four tiles showing % left (mockup **H3**).
2. With no link for 2 minutes, the board shows a large clock with "Mac is
   offline" (**N1**).
3. New settings pop-ups and tap picker: **T1** brightness card, **T2**
   check pill, **T3** knock picker.
4. Wi-Fi link: the board joins home Wi-Fi, and the Mac app finds it and
   sends updates over the local network. Bluetooth stays as the backup
   (**W1**, **W2**, **A2**).
5. Dark is the designed default. Light and Dark are separate settings for the board (Light / Dark) and the Mac app (Light / Dark / Follow Mac), so you can, for example, keep the board dark while the Mac follows macOS.
6. Rebrand the app to **Mini Display**: name, logo **A2** (white on black,
   dot on the corner), app screens **A1**/**A2**, and menu bar **M1**.
7. Fix the blank-after-restart bug.

## Non-goals

- **The board does not fetch usage itself.** The Mac still reads every
  account. With the Mac asleep, the board shows the clock (N1).
- **No firmware updates over Wi-Fi** in this round. Updates stay on
  Bluetooth or USB.
- **No longer payloads over Wi-Fi.** Both links carry the same JSON and the
  same 500-byte cap, so the 16-character project name limit stays.
- **No new mascot.** Clawd stays on the board exactly as he is (the owner's
  call).
- **No board colour-theme picker** (Dracula, Nord and the rest) **and no custom colours.** Only the two Mini Display palettes, Light and Dark.

## Anti-goals (a failure even if it works)

- **The official Clawdmeter app and firmware must stay usable as a
  fallback.** Don't change the Bluetooth service, its UUIDs or payload keys.
  Don't delete or rewrite `~/.config/clawdmeter`. `update_check` stays on.
- **A LAN connection must not be a way in.** Nothing on the home network
  except the paired Mac may push data, chats or settings to the board.
- **No data is never a zero** (repo hard rule). Offline or unread accounts
  never show 0% or 100% left.
- Don't send the owner's account names, emails or usage to any outside
  service.

## Constraints

- **Repo hard rules** (`CLAUDE.md`):
  - No `#ifdef BOARD_*` in shared firmware.
  - One Clawd on screen.
  - Clawd art only from the official frames.
  - The usage probe never starts a 5-hour window.
  - Add new payload keys on both sides, with `keys_match_firmware_parser`
    passing.
- **Board fonts:** only the compiled Styrene sizes. Full ASCII: 48, 44, 36,
  28, 24, 20, 18, 16, 14, 12. Subsets: 32, 96, 132 (digits and a few
  symbols).
- **Display:** a 480 × 480 AMOLED panel with rounded corners (radius about
  40 px). Black is "off", so use pure black backgrounds and avoid grey
  panels.
- **Board memory:** the ESP32-S3 has 16 MB flash and OPI PSRAM, and NimBLE
  is already running. Wi-Fi and Bluetooth must run at the same time.
- **Wi-Fi band:** the ESP32-S3 joins 2.4 GHz networks only. The setup sheet
  says so.
- **Mac local network access:** macOS requires `NSLocalNetworkUsageDescription`
  and `NSBonjourServices` in `Info.plist` before an app may browse or
  connect on the local network. Without them, the connection silently
  fails.
- **Flashing:** always flash this branch's build over USB with a version
  that doesn't start with a digit. `/tmp/pio313` no longer exists; use
  `~/.platformio/penv/bin/pio` (6.1.19), for example:
  `PLATFORMIO_BUILD_FLAGS='-DCLAWD_VERSION=\"mini-2.9.0\"' ~/.platformio/penv/bin/pio run -d firmware -e waveshare_amoled_216 -t upload --upload-port /dev/cu.usbmodem213101`
  Then confirm with serial `info`, using `~/.platformio/penv/bin/python`,
  which has pyserial. Never flash from the app's Flash page or a release.

## Approaches considered (Wi-Fi)

| Approach | Trade-off | Verdict |
| --- | --- | --- |
| **Board joins home Wi-Fi; the Mac connects to it on the LAN** (discovered with Bonjour), and Bluetooth stays as backup | The Mac keeps all logic and credentials, and it's the same JSON as today. Needs LAN auth and the macOS local-network permission. | **Chosen.** |
| Board makes its own Wi-Fi hotspot | The Mac would have to leave home Wi-Fi to reach it. | Rejected |
| Relay through a cloud service | Usage leaves the house; needs a server and an account. | Rejected (anti-goal) |
| Board fetches usage itself | Account tokens would live on the board, and the logic would be duplicated. | Out of scope (the owner didn't ask for "works with the Mac asleep") |

## Design

### 1. Bug: blank after restart (do first)

**What happened.** At login (09:59:09) the app polled before the network
was up. Every account failed with `failed to lookup address information`.
`Backoff::on_miss` then parked each account for `RATE_LIMIT_FLOOR_SECS` =
600 s, and the device's refresh request was held as well. Usage returned
at 10:09.

**Fix** (`clawdmeter-core/src/backoff.rs`, `engine.rs` around line 848):
- **Treat a failure that never reached the endpoint as "offline", not as a
  miss.** That covers DNS lookup failures, connection refused or
  unreachable, and no route to host.
- **Offline retries:** 10 s, 20 s, 40 s, then every 60 s. No strikes are
  counted, and the 429 floor doesn't apply.
- **On wake or network change, poll at once.** The app already sees
  wake/unlock.
- **Keep the 429 ladder** for answers that came from the server.
- **App status while offline:** a new status, `offline` with
  `retry_at`. The overview shows an amber dot and "Offline: retrying in
  10 s" instead of "Waiting for usage" rows. The board keeps its last
  numbers, marked stale as it does today.
- **Tests:** a DNS-failure miss doesn't start a 600 s pause; a 429 still
  does.

### 2. Board: Light and Dark

- **One fixed dark palette:**

  | Role | Colour |
  | --- | --- |
  | Background | `#000000` |
  | Text | `#EEECE7` |
  | Dim | `#8F8D88` |
  | Faint | `#55544F` |
  | Bar track | `#1C1C1B` |
  | Bar fill and in-use dot | Clawd orange `#D97757` |
  | Amber, "Out in" | `#E0A458` |
  | Red, "Limit reached" | `#E07060` |
  | Spent bar | `#3A2420` |
  | Hairlines | `#1E1E1E` |

- **A Light palette too**, designed with the same roles. It's no longer cream, and the pure-white areas are kept small:

  | Role | Colour |
  | --- | --- |
  | Background | `#F5F4F1` |
  | Text | `#141413` |
  | Dim | `#6B6964` |
  | Faint | `#A8A6A0` |
  | Bar track | `#E4E2DD` |
  | Bar fill and in-use dot | `#C8603F` (Clawd orange, darkened for contrast on light) |
  | Amber | `#A86A12` |
  | Red | `#B8432F` |
  | Spent bar | `#EBD3CC` |
  | Hairlines | `#E2E0DB` |

- **The setting:** Board page → Screen → **Appearance: Dark / Light** (default Dark). It doesn't follow the Mac.
- **The app sends the chosen palette in `th`.** Drop the `system`, `solarized_*` and other named themes, and the theme picker page. Saved settings map to Mini Display Dark, or to Mini Display Light if the saved theme was a light one. The `th` format is unchanged (11 colours), so older firmware still parses it.
- **Night mode keeps its separate dim clock and brightness steps**, and is always dark, whatever the appearance.

### 3. Board home: H3 tiles (`board.html` section 1, H3)

**Header** (y 0–72):
- **Time:** 44 px, with AM/PM at 18 px in Dim.
- **Link mark:** 18 px, right after AM/PM. Wi-Fi in Dim, Bluetooth in Dim,
  none in Faint with a slash.
- **Clawd:** seated at x ≈ 262.
- **Desk-status pill:** an outline pill on the right, 32 px high, 16 px
  text.
- **Clawd's walk and lurk trips must stop short of the pill.** In the photo
  he walked over AWAY. Bound his x so his widest pose ends at least 8 px
  before `pill.x`.

**Tiles** (2 × 2, area x 22–458, y 78–462): split by 1 px hairlines, with
no fills or rounded boxes. Each tile has 14 px padding and contains:
- The name at 20 px with the orange in-use dot. Shrink to 18, then 16,
  rather than cut the name.
- The big **% left** at 48 px, with "left" at 18 px in Dim.
- A 6 px bar that **empties as the account is used**. The fill is the %
  left, and the pace marker sits at `100 - expected`.
- Two lines at 16 px:
  - Normal: `Resets 1d 0h` in Dim, then `Out in 12h` in Amber when the app
    sends `o`; otherwise "Won't run out" in Faint.
  - At the limit: `Back in 3d 18h` in Text, then `Limit reached` in Red,
    over a full spent bar.

**One to three accounts:** tiles grow to full width (one column), keeping
the same parts. **Exactly one account** keeps today's single-account
screen. Show `wf` (Fable) where the current rows draw it.

The app's Board page gets the setting **Number on the board: % left /
% used**, defaulting to % left. With % used, the number and bar show used,
and the reset lines stay the same.

### 4. No link: N1 (`board.html` section 2, N1)

- **When:** no payload or Wi-Fi heartbeat for 120 s, on both links.
- **Screen:**
  - The time in Styrene 132, centred at y ≈ 138.
  - The date in 24 Dim ("Tuesday, December 15").
  - At the bottom, 16 Faint: a crossed-out link icon and "Mac is offline".
  - No account data.
- **Leaving it:** the next real payload restores the home screen at once.
- **Time source:**
  - When on Wi-Fi, SNTP (`pool.ntp.org`), using the POSIX TZ string the
    app sends during Wi-Fi setup.
  - Otherwise, the last app time advanced by the board's own clock.
  - If neither exists, show "Mac is offline" alone, with no fake time.
- **Night mode** still applies on top of this screen (its dim brightness
  steps).

### 5. Pop-ups and taps (`board.html` section 3)

- **T1 Brightness:**
  - The screen behind is fully covered in black (an opaque scrim; a later decision, after the tiles and Clawd showed through, commit 90d1542).
  - A black card 360 px wide sits 40 px from the bottom: 1 px `#333`
    border, radius 22.
  - Inside: a sun icon and "Brightness" at 20 Dim, the value at 44 on the
    right, then 10 steps (26 × 10 px, radius 5).
  - It fades out 1.5 s after the last change.
- **T2 Any other setting change** (desk status, from the app, button
  presets):
  - A black band covers the header (y 0–72).
  - A pill on top: 52 px high, 1 px `#333` border, a green check
    `#9FBF7A`, and the text at 24 px.
  - It lasts 2 s and never covers the tiles.
  - Text examples: "Desk status: Phone", "Night clock on", "Brightness
    saved".
- **T3 Knock picker:**
  - A full black screen with "DESK STATUS" at 16 px, letter-spaced, in
    Dim.
  - Here, Phone and Away at 44 px, 72 px apart. The current one is in Text
    with an orange dot; the others are `#4A4946`.
  - A 4 px progress line, orange on `#1E1E1E`, shrinks over 3 s, then
    saves. A text line underneath reads "Knock to change · saves in N s".
  - The first knock opens the picker; each later knock moves down one,
    wrapping round; each knock restarts the 3 s.
  - The same picker opens from the buttons that open it today.

### 6. Wi-Fi

**Setup** (`app.html` A2 sheet; `board.html` W1):
- **On the Board page, under Connection, "Set up Wi-Fi"** opens a sheet.
  - The network field is pre-filled with the Mac's current SSID. If macOS
    won't give the name, the field is empty and editable.
  - The owner types the password.
- **"Send to board"** writes a new message over the existing bonded
  Bluetooth link, owner connection only:
  `{"wifi":{"ssid":…,"pass":…,"tz":"EST5EDT,M3.2.0,M11.1.0","key":"<32 random bytes, hex>"}}`.
  - The message is longer than 500 bytes when the password is long, so
    either send it as its own write with a larger cap on that write alone,
    or split it into two writes (`wifi1`/`wifi2`). The builder picks one
    and documents it in `docs/protocol.md`.
- **The board stores the SSID, password, TZ and key** in NVS, shows W1
  "Joining Wi-Fi / <ssid>", and replies on TX with
  `{"wifi":{"ok":true,"ip":"…"}}` or `{"wifi":{"ok":false,"err":"auth|notfound|timeout"}}`.
  The sheet shows the result.
- **Forgetting:** "Forget Wi-Fi" on the Board page, and the existing serial
  or pair-hold reset, clear these settings.

**Link:**
- **The board:**
  - Advertises Bonjour `_minidisplay._tcp` on port 4280, with TXT
    `id=<device_key>`.
  - Runs a single-client WebSocket server.
- **Auth:**
  - Both sides send a random 16-byte nonce.
  - Each frame is AES-128-GCM sealed with a session key: HKDF-SHA256 of
    `key`, salted with both nonces.
  - A frame that fails its check closes the socket.
  - **One client at a time:** a new authenticated client replaces the old
    one.
- **Frames:** the same JSON objects as Bluetooth writes, in both directions
  (dismiss, next, refresh request, chats, and so on), plus a heartbeat every
  30 s. The cap stays at 500 bytes.
- **The app:**
  - Keeps the board's IP cached from the setup reply, falling back to
    Bonjour browse.
  - Prefers Wi-Fi whenever it's authenticated. When Wi-Fi drops it falls
    back to Bluetooth, and it keeps trying Wi-Fi every 15 s.
  - **Never sends the same update on both links.** The board takes any
    authenticated source; with one writer at a time there's nothing to
    de-duplicate.
- **Board link marks** (W2) and the app's status line ("Board connected
  over Wi-Fi · <ssid>") show which link is in use.
- **`Info.plist`** gets `NSLocalNetworkUsageDescription` ("Mini Display
  connects to your board over your Wi-Fi.") and
  `NSBonjourServices = [_minidisplay._tcp]`.
- **Firmware:**
  - A new `wifi_link.cpp/.h`. Feed the existing payload path
    (`payload.cpp`) from a transport-neutral entry point so Bluetooth and
    Wi-Fi share parsing.
  - TX replies go through one `link_send_json()` that picks the active
    link.
  - It's a `BoardCaps`-style capability (`has_wifi`), not a board `#ifdef`.
    Boards without Wi-Fi or without PSRAM (the C6 envs, classic ESP32)
    compile it out through their env, not shared code.
- **Desktop:** a `wifi` module in a new crate `clawdmeter-lan` (or inside
  `clawdmeter-ble`, renamed to links later; the builder decides), behind
  the same write and event interface the daemon uses for Bluetooth.

### 7. App: Light, Dark or Follow Mac, and the Mini Display rebrand (`app.html`, `logo.html`)

**Name:** "Mini Display" everywhere a person reads it:
- the bundle name and menu bar title;
- window titles and notifications;
- every settings string;
- the setup guide, README and `docs/user-guide.md`.

**Logo A2:**
- **App icon:** a black tile (`#111`) with a white (`#F4F4F2`) rounded
  square, centred, and a white dot on the top-right corner cutting into the
  frame. Geometry in a 100-unit box:
  - frame: rect 28,28 44 × 44, rx 11, stroke 7;
  - dot: (69,31), r 8.5 (the owner chose D2, a touch smaller than the first 9.5);
  - knock-out around the dot: r 13.5 (the gap stays 5).
  - Source of truth: `logo.html`, row A, column 2.
- **Menu bar icon:** the mark alone as a template image, so macOS tints
  it.
- **Assets:** `.icns` and tray PNGs at 1× and 2×, plus the
  `assets/logo/` sources (SVG and PNG). Replace `tools/packaging/icons/`.
- **Mechanical names stay** (crates, binary, payload keys, Bluetooth UUIDs),
  to keep the diff and fallback safe.

**Identity:**
- A new bundle identifier, so it installs next to the official app.
- The app bundle path `/Applications/Mini Display.app`.
- On first launch, copy `~/.config/clawdmeter` to `~/.config/mini-display`
  (never move it) and use the new folder.
- Claude Code hooks point at the old binary path. The Hooks page detects
  that as "Out of date", and the app offers the update on first launch.
- **The board's advertised Bluetooth name becomes "Mini Display".** The
  official app accepts the board by its service UUID (`accept()` in
  `clawdmeter-ble`), so it still finds it. The builder confirms the
  service UUID is in the advertisement or scan response.

**Appearance:**
- **The setting:** Settings → General → **Appearance: Follow Mac / Light / Dark** (default Follow Mac). It's separate from the board's.
- **`Theme::for_appearance`** follows the setting. Keep both token sets and redo the light one in the new monochrome style:
  - Sidebar `#F2F2F2`, page `#FAFAFA`, card `#FFFFFF` with a 1 px `#E6E6E6` border.
  - Text `#111111`, dim `#5F5F5F`, mute `#8A8A8A`.
  - **The accent inverts:** black `#111111` with white text.
  - Status colours: OK `#4F7A2E`, warn `#A86A12`, bad `#B8432F`.
- **Windows:** set the window appearance explicitly when the setting isn't Follow Mac.

**Type:**
- The system UI font (SF Pro on macOS) replaces Tiempos and Styrene in the
  app.
- SF Mono replaces DejaVu Sans Mono where mono is used.
- The board keeps Styrene: it's compiled into its fonts.

**Colour:**
- White is the only accent: the selected segment is white with black text,
  and primary buttons are white with black text.
- Status colours only: OK `#9CC27A`, warn `#E3A857`, bad `#E57A6A`.
- Surfaces:

  | Surface | Colour |
  | --- | --- |
  | Sidebar | `#0E0E0E` |
  | Page | `#141414` |
  | Card | `#191919`, 1 px border `#242424` |
  | Rows | divided by `#222` |

**Window:** opens at **1020 × 720** (was 880 × 640); the minimum stays 720 × 540. Content scrolls inside it.

**Navigation:** Usage (was Overview), Board (was Device), Firmware (was
Flash), then "Claude and Codex": Accounts and Hooks. Settings sits at the
bottom.

**A1 Usage page:**
- **Status line:** a green, amber or red dot plus words: "Board connected
  over Wi-Fi · <ssid>" / "over Bluetooth" / "Offline: retrying in N s".
- **The desk-status control:** Here / Phone / Away on the right.
- **One card of account rows:**
  - Left: the name with an "In use" chip, then "Resets in …" and
    "Out in …" (amber) or "Back in …" with "Limit reached" (red).
  - Middle: the % left bar with the pace tick.
  - Right: the % left at 22 px.
- **Footer:** "Updated hh:mm" and "Refresh now".

**A2 Board page:**
- **Connection:**
  - Wi-Fi row: network, state, signal, "Change network" / "Set up Wi-Fi".
  - Bluetooth row: "Backup", with Paired or Not paired.
- **Screen:**
  - "Number on the board": % left / % used.
  - Brightness: 10 steps.
  - "When the Mac is away": "Show the time" (default) / "Keep last usage".
  - Then the existing board settings, regrouped (Clock, Night clock,
    Buttons, Clawd, Sound) and restyled.

**M1 Menu bar menu:**
- A header with "Mini Display" and the link.
- One line per account: "8% left · Out in 12h", "0% left · back in 3d
  18h", "96% left · resets 6d 9h".
- Then Desk status ›, Open Mini Display… ⌘O, Settings… ⌘,, and Quit ⌘Q.

**Every page needs a pass in the new tokens:** Setup, Firmware/Update,
Accounts, Hooks, Settings. No new layouts beyond A1, A2 and M1. Follow the
same rules: black-ish surfaces, white accent, status colours only for
status.

### 8. The Mac app, streamlined (`app2.html`, owner: "build as drawn")

**Four pages:** Usage, Board, Accounts, Settings.
- **Usage** (was Overview). Chats come first.
- **Board** (was Device; it also takes over the Flash page's rescue path):
  - **Connection.**
  - **Screen:** big number, brightness, clock, night clock, "When your Mac is off or asleep".
  - **Clawd:** Energy Calm/Normal/Lively, mapped to `lv` 1/3/5; "Big face when idle".
  - **Buttons and knocks:** a simple menu per button (Brightness, Desk status, Next account, Nothing), plus the knock switch.
  - **Sound:** chime for chats, chime when an account is back, quiet hours.
  - **Board software:** update, "Reinstall over USB…", "Forget this board".
- **Accounts** (Accounts + Hooks):
  - One switch per account, "Instant updates" (the hooks). Its review sheet shows the exact settings change before saving.
  - "The account in use": Same as Orca / Most recent.
  - Orca switches.
- **Settings:** open at login; menu bar Icon only / % left; Mac chime; updates; help (set up again, open log, show settings file); Quit.

**Removed:**
- the theme picker and custom colours;
- "Accounts on the board";
- the attention-animation length (fixed at 30 s);
- face on tap (a tap now opens the tile detail, §10);
- the usage-check interval (automatic);
- the Claude Code path, config and log rows (moved into Help);
- the separate Flash page and board catalogue;
- **the keyboard-shortcut and media-key editor** for buttons (owner: cut it). Old saved shortcut presets fall back to Nothing.

**Setup guide:** 3 steps: Connect the board (Bluetooth, then offer Wi-Fi) → Add accounts (and turn on instant updates) → Done.

**Words:** plain words everywhere. The table at the bottom of `app2.html` is the standard, e.g.:
- "Hooks" → "Instant updates"
- "Claude needs you" → "A chat is waiting for you"
- "Flash" → "Reinstall"
- "Session/Weekly/Spend" → "5-hour limit / Weekly limit / Monthly spend"

### 9. Bigger chat text on the board (`board.html` section 5, C1/C2)

- **One chat:**
  - Who's asking: 24 → 28.
  - The title stays 48, wrapping to two lines before shrinking to 44, then 36.
  - The icon: 56 → 72.
- **Several chats:**
  - Three rows of 112 px (was four of 88).
  - Icon 44.
  - Who's asking 24.
  - Title 44, then 36, never below 28. **One size for every row:** the largest that fits every title shown, so the rows match. The size isn't picked per row.
  - "+N more on your Mac" at 24.
- **Header:** the time at 36, Clawd, then "N CHATS WAITING" in orange 18, clear of Clawd as today.

### 10. New board features

- **"Back" alert.** When an account at its limit resets, the board:
  - chimes (outside quiet hours);
  - shows a T2-style pill, "Side project is back", for 4 s;
  - flashes that tile's % once.

  The app detects the reset and sends it as an event, so the firmware doesn't guess.
- **Tap a tile for detail.** Touching a tile fills the screen with that account:
  - its name;
  - the big % left;
  - the exact reset ("Resets Wed 11:00 AM");
  - "Out in";
  - the 5-hour and weekly bars when both exist, and the Fable bar;
  - a 7-day usage line.

  The 7-day line needs daily points the app sends for the account being viewed (a new payload key, ≤ 7 integers). Tap again, or wait 15 s, to go back. A tap with chats showing still hides them, as today.
- **Board warning.** The first time in a window that an account is on pace to run out before its reset:
  - its tile's % and run-out line turn amber;
  - one short chime plays (outside quiet hours);
  - it happens once per window.

### 11. CodexBar merged in (`app3.html`; the owner is replacing CodexBar)

The owner chose the product version: the four streamlined pages (§8), whose Usage page is this CodexBar-merged one.


- **Mini Display does what CodexBar did, for every account at once, with no tabs:**
  - **Pace:** "8% over pace · out in 10h 49m", "9% under pace · lasts until reset".
  - **Fable** as its own thin bar.
  - **The plan name** ("Max 20x"), from the credentials the app already reads.
  - **No renewal date by default.** It needs a claude.ai web cookie (for Codex, a chatgpt.com one), so it's a later opt-in.
  - **Spend at API prices** per account and in total: today, this window, last 30 days, tokens, a daily chart split by account, recent windows, and the most-used model.
- **The menu bar panel** stacks all accounts. The menu bar title shows the in-use account's % left.
- **The app needs nothing from CodexBar.** It never read CodexBar at runtime: "Out in" comes from `runs_out.rs`, extended with over/under pace. Once the spend totals are checked against CodexBar on the owner's real logs, the owner uninstalls CodexBar.
- **Its own spend history.** Claude Code deletes logs after about 30 days, so the app saves its own daily totals per account (tokens and spend by model, with the scan's watermark) in `~/.config/mini-display/usage-history.json`. History and the 30-day chart survive the logs being deleted. The file is append-only and compacted to daily rows.
- **Spend is computed locally** from each account's Claude logs and `~/.codex` sessions, ported from CodexBar's MIT-licensed Swift (scanner, pricing table, pace and warning rules) into Rust. Credit it in `NOTICE`.

  The porting brief, with exact files, rules and price tables, is `2026-12-15-codexbar-port-brief.md`.
- **Warnings** (all three wanted):
  - **Mac notifications:** at 80% and 95% used, and when on pace to run out before the reset.
  - **"Back" notifications.**
  - **The board warning** in §10.

  Each fires once per window per account.

### 12. Alert sounds (`2026-12-15-mini-display/sounds/`, the owner picked)

**One sound per event.** The Board page's Sound group has three pickers, each with a ▶ preview:
- **A chat is waiting:** default 1 · Strike (today's chime).
- **An account is back:** default 2 · Rise.
- **Running out:** default 3 · Fall.

Each picker lists all nine sounds plus **None**. The Mac chime uses the same picks. The ▶ plays the sound on the Mac, and on the board when it's connected.

**The nine sounds**, described only by note and envelope:

| # | Name | Notes | Envelope |
| --- | --- | --- | --- |
| 1 | Strike | C#5, 554.5 Hz | Today's ding, unchanged: 0.7 ms attack, a 9 ms fast decay into a 0.24 s ring, partials 3/2/5, a noise click |
| 2 | Rise | E5 659.3, then B5 987.8, 130 ms apart | 8 ms attack, 0.22 s ring, 2nd partial 0.05 |
| 3 | Fall | G5 784, E5 659.3, C5 523.25, 180 ms apart (changed 2026-12-17: the old B5 to E5 sounded the same as Rise on the board) | 8 ms attack, 2nd partial 0.05. Rings 0.07, 0.07, 0.26 s; levels 0.78, 0.78, 0.82 |
| 4 | Pluck | G5 784 | 2 ms attack, 12 ms fast and 0.09 s slow decay, partials 2 (0.25) and 3 (0.08) |
| 5 | Glass | A6 1760 | 3 ms attack, 0.55 s ring, inharmonic partials ×2.76 (0.18) and ×5.4 (0.05) |
| 6 | Double tap | C6 1046.5 twice, 140 ms apart | 2 ms attack, 0.05 s decay |
| 7 | Knock | A4 440 | 1 ms attack, 8 ms fast and 0.06 s slow decay, partials 2/3/4.2 |
| 8 | Chord | C5, E5, G5 rolled 60 ms apart | 10 ms attack, 0.35 s ring |
| 9 | Bell | E6 1318.5 (added 2026-12-23) | 5 ms attack, 0.167 s ring, 2nd partial 0.35, level 0.76 |

**Reference renders:** the WAVs in `sounds/` (44.1 kHz) and the preview page `sounds/index.html`. Their parameters are in the table above.

**Firmware:**
- Extend `ding.h`'s `DingStyle` to the nine sounds, keeping golden-frame tests for each, shared with the app as today.
- Render at the board's own rate. The glass partials stay under Nyquist at 11025 Hz (4.86 kHz).

**Settings:**
- A new payload key carries the three picks (0 = None, 1–9). Add it on both sides, with `keys_match_firmware_parser` passing.
- The board keeps the picks in NVS.

**Quiet hours** still silence every sound. Night mode stays silent, as today.

### 13. Start-up and connecting: no Clawdmeter screens left (`2026-12-15-mini-display/startup/index.html`, owner approved)

Today the board shows the old Clawdmeter screens until the app's first data arrives: the boot splash, "choose Clawdmeter on your computer", "Waiting for usage", "Updating firmware". They all go. The board only ever looks like Mini Display; Clawd stays on the home screen.

- **S1 · Boot (about 1.8 s, once at power-on).** The logo draws itself:
  1. A line starts where the dot sits (on the right edge, just under the dot's gap) and runs **down, along the bottom, up the left side and across the top**, back to the dot. It eases in and out over 0.9 s.
  2. The line's ends are cut by the dot's knock-out circle, so the last frame is exactly logo A2.
  3. The **dot fills in** as the line arrives (scales from 0 with a small overshoot, 0.38 s).
  4. "Mini Display" rises in underneath (Styrene 28–30, 0.45 s).

  Then the board goes to S2, S3, S4 or home, whichever fits. Light and Dark follow the board's Appearance setting.
- **S2 · Ready to pair** (no bond yet, or after "Forget this board"):
  - the mark;
  - "Ready to pair";
  - "Open Mini Display on your Mac and choose this board";
  - the faint line "Board name: Mini Display".
- **S3 · Connecting to your Mac** (paired, waiting for the Mac): the mark with the dot breathing, plus a faint line saying which link it's trying ("Over Wi-Fi · Home Network"). After 120 s it becomes the offline clock (N1).
- **S4 · Reading your usage** (connected, no numbers yet): the normal header, with "Reading your usage…" on the right and the four tiles as placeholders showing "–". Never a 0.
- **S5 · Install the update?** The mark, the version, "Tap the screen to install" and "or wait 30 s to skip". It replaces the OTA confirm screen; the OtaGate rules are unchanged.
- **S6 · Updating:** the mark, "Updating", a big %, a progress bar and "Keep the board plugged in". It restarts into S1.
- **The old v1 screens must not show** on boards running Board v2 (`ui.cpp`'s pairing hint, status line, "Waiting"/"Connected"/"No data" and the Clawdmeter splash). Board v2 owns every screen from boot.

### 14. Menu bar items (`2026-12-15-mini-display/settings-menubar.html`, owner approved)

- **Each item:** the provider's mark (the real Claude or Codex logo as a one-colour template image), an optional short label, then the number. Accounts at their limit show "back 3d".
- **Default: one item for the account in use** (it follows Orca), with no label.
- **Settings → Menu bar:**
  - **"The account in use"** switch (on).
  - **"Also show":** each account with a tick box, its mark, its name, an editable label (defaulting to its initials, Codex "X") and a drag handle for order.
  - **"Number":** % left (the default, matching the board) or % used.
  - **A live preview.**
- **Labels show only when needed:** when two or more visible items share a provider. The in-use item isn't shown twice when its account is also ticked.
- **Clicking any item** opens the same menu panel (MB2) with every account.

### 15. Bigger type on the board (`2026-12-15-mini-display/bigger-type.html`, the owner picked F2 and D1)

**Tiles (F2, with the % a touch smaller):**
- name **24**;
- % left **52** (no "left" word on the tile);
- bar **7 px** with the pace tick;
- **both status lines at 20**. Normal tiles: "Resets …" in Dim, then "Out in …" in Amber or "Won't run out" in Faint. At the limit: "Back in …" in Text, then "Limit reached" in Red.
- **12 px tile padding.**
- **No Fable line under the bar.** Fable appears only on the detail screen.

This replaces the §3 sizes (20 / 48 / 16). The new sizes need new Styrene font sizes on the board: 52 for digits and "%", and the existing 24 and 20.

**Account detail (D1), also used for "Home, one account":**
- the header;
- the name at 28;
- the % at **96** with "left" at 26 in Dim;
- the reset ("Resets Mon 8:13 PM") at **26** and the run-out line at 24 in Dim;
- labelled bars at **22**: "Weekly" with "6% used" right-aligned and an 8 px bar with the pace tick. "Fable" gets its own row with a bar when there's a reading.
- "Last 7 days" at 20 in Dim over a 62 px line chart, with the last point dotted.

### 16. One start-up sequence (`2026-12-15-mini-display/startup-one/index.html`, owner approved; replaces §13's separate S1–S4 screens)

**The boot, pairing, connecting and reading-usage screens become one continuous screen:**

1. **Draw (0–1.5 s):** the §13 logo animation. The line runs clockwise from just under the dot, the dot fills in, then "Mini Display" rises.
2. **Hold and connect (from 1.5 s):**
   - Nothing jumps. The logo and name stay where they are, and the dot breathes (scale to about 0.72 and 50% opacity, a 1.8 s cycle).
   - A status line at 22 in Dim fades in under the name: "Connecting to your Mac", then "Reading your usage" once connected.
   - The footer at 15 in Faint says how ("Over Wi-Fi · Home Network" / "Over Bluetooth").
   - **First time or unpaired:** the status reads "Ready to pair", with "Open Mini Display on your Mac" under it and the footer "Board name: Mini Display".
3. **Arrive:** when the first real numbers are in, the dot gives one pulse (to about 1.25, 0.35 s). The logo and text fade (0.5 s), and the home screen fades in (0.6 s).
   - **Minimum time on screen:** 2.5 s from power-on, so it never flashes by.
   - **No Mac for 120 s:** it fades into the offline clock (N1) instead.

S5 and S6 (the update screens) stay as they are. The placeholder-tile S4 screen is no longer used at start-up.

### 17. Automatic brightness (owner: "build the rest")

The board has no light sensor, so brightness follows the Mac and the clock. On the Board page, Screen gets **"Brightness: Follow my Mac / Sunrise and sunset / Manual"** (default **Follow my Mac**).

- **Follow my Mac:** while the Mac is awake and its display is on, the app maps the Mac's built-in display brightness (0–100%) onto the board's 10 steps. It sends a step only when it changes, and at most once every 10 s. When the Mac sleeps or the lid is closed, it falls back to Sunrise and sunset.
- **Sunrise and sunset:** use the Day brightness from sunrise to sunset and the Night brightness otherwise. Work out the times from the Mac's time zone, with no location access. With Wi-Fi and SNTP the board can do this itself while the Mac is away.
- **Manual:** today's behaviour (Day and Night brightness as set; the buttons and T1 change it).
- **A button press or T1 change** while on an automatic mode overrides it until the next mode change: the next sunrise or sunset, or the Mac display changing by more than 2 steps.
- **The night clock** keeps its own dim levels, as today.

### 18. Mac app polish (`2026-12-15-mini-display/polish/index.html`, a clickable prototype the owner approved; supersedes the earlier Mac page layouts where they differ)

**One system across every page:**
- every control is 28 high;
- segmented controls have equal segments (at least 72 each);
- menus are 168 wide;
- rows are at least 52 high, with the label at 13.5 weight 550 and help at 12.5 in Dim under it, and controls right-aligned;
- section headings are sentence case at 13 weight 650 in Dim (no small capitals);
- groups have radius 12 and a 1 px line;
- page titles are 22 weight 680.

**"In use" is per kind of account.** There's one Claude account in use (set by Orca, or "Most recent") and Codex in use at the same time. Both are marked on the board and both lead the Usage page.

**Menu bar:**
- **Default:** one item per kind in use, each the provider's mark plus % left, all in the menu bar's own colour (no amber or red: §23). Extra items come from Settings.
- **The panel is one unified list** (owner, final): every account in the same fixed order every time, each row with its mark, name, "in use", % left, bar with the pace tick, the reset line and out in / limit reached / on pace.
  - **Clicking an item highlights that account's row in place:** a card-coloured fill, a 1 px line around it and a slightly larger %. Nothing moves to the top.
  - **Clicking the plain Mini Display mark** highlights nothing.
- **Panel order:** the header (mark, "Mini Display", the link dot plus "Board on Wi-Fi"), the first waiting chat with "+N" (only when there are chats), the list, then desk status with refresh, settings and quit, then "Open Mini Display" and "Today $ · 30 days $".
- **Menu bar marks are template images** (white on a dark menu bar, black on a light one; they were coming out black), about 12 pt (owner, Dec 15: "a little bit smaller than it is now", no taller than the menu bar clock's digits and no smaller than CodexBar's marks), centred on the numbers, with monospaced numbers.
- **Bug to fix:** the item showed Codex at 9% (used) instead of the in-use account at % left.

**Usage:**
1. "Waiting for you" (only when there are chats).
2. "In use": the Claude and Codex accounts in use, side by side. Each card has the mark, the name, provider and plan, a big % left with a 7-bar mini history, the bar with the pace tick, the reset line, the pace line in amber or green, and a Fable row (Claude) or 5-hour row (Codex).
3. "Other accounts": a list (mark and name, bar, % left, event and reset on the right, chevron).
4. "Spend": one group with an "All accounts" line, a 30-day chart split by provider with axis dates and a legend, then Claude and Codex side by side (Today / This window / Last 30 days with tokens).

**Every account opens Account detail:**
- **Header:** back to Accounts, the mark tile, name, provider, plan, "In use", and Rename.
- **Two cards:** the big % left with the exact reset day and time and the forecast sentence; and "Use, last 7 days" as bars.
- **Limits:** Weekly (with the pace tick), Fable, and 5-hour where present.
- **On the board and menu bar:** the name on the board (up to 12 letters), in the menu bar (on/off), the menu bar label, and warnings on/off.
- **Live updates** (Claude only): a status chip (On / Needs setup / Off) with a plain sentence explaining it, plus Review change / Set up / Turn off. This replaces the confusing "Instant updates" toggles, which also showed out of date after the app moved.
- **Details:** the folder (Show in Finder), and Remove….

**Accounts:**
- A list (the mark tile, the name with an "In use" chip, provider, plan and % left, a live-updates status chip, and a chevron), plus "Add account".
- No switches, paths, drag handles or "…" on the list.
- "Which accounts are in use": Claude: Same as Orca / Most recent. Codex: always.
- The Orca switches move to Settings.

**Board:**
- **Header:** the mark tile, then "Board", then the link status, the model and the firmware.
- **Groups:**
  - Connection: Wi-Fi with a status chip and "Change network…" (which includes Forget); Bluetooth with a "Backup" chip.
  - Display: Appearance, Big number, Clock.
  - Brightness: Adjust Follow my Mac / Sunrise and sunset / Manual, then Day and Night as 10-step sliders with the value.
  - When your Mac is away: Night clock, Off or asleep.
  - Clawd.
  - Buttons and knocks: three menus of the same width, plus Knock.
  - Sounds: three menus with ▶, plus quiet hours.
  - Board software: the version ("matches this app"), Reinstall…, Forget this board….

**Settings:**
- **General:** Appearance; Open at login; "Sounds on this Mac".
- **Menu bar:** a live preview strip, "The accounts in use" (on), one row per account (label field plus on/off), Number % left / % used.
- **Notifications:** Running out (80%, 95%, on pace), An account is back, Chats waiting (a banner).
- **Orca:** Show waiting chats; Send desk status to your PM chat.
- **About:** "Mini Display 2.9.0" plus Check for updates (the version must be right, not 0.1.0); Set up again; Activity log; Quit.

### 19. Reset to factory settings, and three bugs from hands-on testing (owner, Dec 15)

**Reset to factory settings** (owner: "there should be an option to reset the device back to factory settings"):
- **Where:** Board → Board software, as the last row, after Reinstall… and Forget this board…. Label "Reset to factory settings"; help "Erases Wi-Fi, pairing and every setting on the board. The installed software stays."; button "Reset…" in red text.
- **Confirm sheet:** title "Reset the board to factory settings?"; body "This erases its Wi-Fi network, pairing, brightness, sounds, buttons and display settings. The board restarts and waits to pair again. Your accounts and usage history on this Mac stay." Buttons Cancel (default, Esc) and "Reset board" (red).
- **How it reaches the board:**
  - over USB when it's plugged in: a serial `factory-reset-id <board id>` checked against the board's own id, like `unpair-id`, so no tap is needed;
  - otherwise over Bluetooth or Wi-Fi as an owner-only command. The board then asks on its screen: "Reset to factory settings?" with "Tap to confirm", for 30 s (the same gate as an install), and an untapped ask does nothing.
- **On the board without the app:** hold Left and Right together for 10 s to get the same confirm screen. Tap to confirm; PWR or 30 s cancels.
- **What the board does:** erases every saved setting (pairing bonds, Wi-Fi, preferences, brightness, sounds, buttons, the account names, and anything else in NVS), keeps the firmware, then restarts into the start-up sequence and "Ready to pair".
- **What the app does:**
  - the sheet shows "Resetting…" and then "Board reset. It's ready to pair again." with a "Pair again" button;
  - the app forgets its own record of the board (device key, Wi-Fi network and key, firmware record), and the Board page shows the first-run pairing guide;
  - if macOS keeps the Bluetooth bond, the guide says to remove "Mini Display" in System Settings → Bluetooth.
- **No reset over the menu bar or Settings:** Board is the only place.

**Bug: the app says "Wi-Fi" when the board isn't listening on Wi-Fi.**
- **Seen:** the board joined Wi-Fi and answers on port 4280. The app's status says connected, `using_lan:true`, "Wi-Fi · <network>". The board's `wifi_online()` is false, so it shows "Reading your usage / Over Bluetooth" forever, and no data arrives by either path.
- **Cause:** `daemon.rs` sets `using_lan = lan.network().is_some()`, so a saved network counts as a working link.
- **Fix:**
  - The link is Wi-Fi only after the board has accepted the encrypted session and acknowledged a payload. Until then, and whenever acks stop for 20 s, keep Bluetooth as the live path and send everything over it.
  - The Board page, menu panel and status file show the real path.
  - Log the Wi-Fi handshake and auth outcome on both sides (app log, board serial: "Wi-Fi: owner connected", "Wi-Fi: auth failed (<why>)").
  - Find why this board, which joined and is listening, never authenticates the app.

**Bug: the flasher hangs at "Restarting the board into its bootloader…" at 0%.**
- **Seen:** another process held the board's serial port and took its replies. espflash failed ("Shouldn't get anything but Ok!") and the board was left in ROM download mode, with a frozen screen, while the page waited for ever.
- **Fix:**
  - Check the port isn't busy before starting ("Another app is using the board's USB port. Close it and try again.").
  - Time out each step (bootloader 20 s) with a plain error and "Try again".
  - On any failure after entering the bootloader, hard-reset the board back into its app, so it is never left frozen.
  - Never fall back to the ROM probe on a timer.

**Bug: Bluetooth reconnects keep failing** with "timed out during service discovery" and "Device disconnected" every 15 s while Wi-Fi is set up. Check whether the board holds Wi-Fi and BLE in a way that starves BLE. Coexistence is fine on the S3 at these rates.

### 20. Connection status (`2026-12-15-mini-display/status/index.html`, owner approved; the menu panel keeps §18's one-line header and gets no link list)

- **Board → Connection has three rows:** USB cable, Wi-Fi, Bluetooth. Each row has an icon tile, the name, and a detail line:
  - USB cable: "Plugged into this Mac · charging" or "Not plugged into this Mac";
  - Wi-Fi: the network name and signal, or the problem in one sentence;
  - Bluetooth: "Paired with this Mac" or "Paired · not in range".
- **Each row's live state is on the right:**
  - Connected: a green dot;
  - Connecting…: a spinner;
  - Can't reach: an amber dot, Wi-Fi only;
  - Not connected / Not set up: a hollow dot.
- **"Connected" means the board answered on that link in the last 20 s,** not just that the link is set up. Wi-Fi counts only after the board accepts the encrypted session.
- **The link carrying usage has an "In use" chip.** It goes to **Wi-Fi when it's set up and healthy, otherwise the cable (when plugged into this Mac), otherwise Bluetooth** (owner, Dec 15: Wi-Fi first). A link is promoted back to "In use" only after it has stayed healthy, never on the first answer. When the link in use drops, the next one takes over within a few seconds and the chip moves.
- **The row buttons:** Wi-Fi has "Change network…", "Set up Wi-Fi…" or "Try again". The others have none.
- **A summary card above the group:** a dot, a bold sentence ("Sending usage over Wi-Fi", "Connecting to the board…", "Not connected to the board") and a detail line ("Last update 3 s ago · Bluetooth is ready if Wi-Fi drops"). The header sub-line says "Connected over <link>".
- **The USB cable carries usage (new).** When the board is plugged into this Mac, the app sends the same JSON payloads over serial, and the firmware takes a line starting with `{` as a payload, with a buffer of at least 512 B. It's the second choice, after a healthy Wi-Fi link. A plain charger shows as "Not plugged into this Mac".
- **Red only when all three are down** while the Mac is awake. Problems are amber, with one sentence and one button.
- **The board's `info` reports the real link** (usb / wifi / ble / none). It was hard-coded to "ble".

### 21. Nothing old on screen, and no Clawd during start-up (owner, Dec 15)

**No tap animation until home is up:**
- A touch during the start-up sequence (draw, hold and connect, "Ready to pair", "Connecting to your Mac", "Reading your usage"), during the fade to home, and during any setup or confirm screen (pairing, Wi-Fi, install, factory reset) does nothing to Clawd. No face, no tap reaction, no knock count.
- Taps and knocks reach Clawd only once the home tiles are drawn and the arrival fade has finished.
- On a confirm screen, a tap means only "confirm".

**Remove every old screen and the dead code behind it** (owner: "nothing old… refactor the whole thing if you have to"):
- **Seen:** when a notification came in, the old design flashed up briefly before the new one.
- **The AMOLED 2.16 build has only the Mini Display screens:**
  - the start-up sequence (§16);
  - the home tiles (§15, F2);
  - tile detail (D1);
  - the pop-ups (§5);
  - the back alert (§10);
  - the night clock and no-Mac time (§6);
  - the confirm screens (install, factory reset).
- **Every other path is deleted, not hidden:** the old meters, the old alert and chat overlays, the old pairing and OTA screens, the screensaver variants we don't use, the old `ui.cpp` drawing, and anything only they used.
  - No old frame may draw even for one refresh.
  - Audit every event that can change the screen (hook events, alerts, chats, account switch, link loss, OTA, pairing, sleep and wake) and check that each one lands on a new screen.
- **Ruling: Mini Display supports the Waveshare ESP32-S3-Touch-AMOLED-2.16 only.**
  - The other boards and the old UI stay in upstream Clawdmeter, which is the owner's fallback (the official app and firmware).
  - Remove the other board envs, board folders, the minimal UI and their manifest entries from the Mini Display build. Keep the simulator and native tests, and point them at the Mini Display UI.
- **The Mac app gets the same treatment:**
  - remove pages, settings keys, IPC commands, examples and assets that the §18–§20 design no longer uses (old Flash page flows, "Instant updates" toggles, the shortcut editor, the old tray menu, the GitHub release code, old demo states);
  - a config file from an older version still loads, and unknown keys are ignored.
- **Done means:**
  - every test passes;
  - a grep for the old screen names finds nothing;
  - binary size goes down;
  - a hands-on pass on the real board shows only new screens: tap during start-up, send a chat, trigger an alert, unplug the Mac, and sleep and wake.

### 22. The Mac app: remove everything old (owner: "Remove everything")

The Mac app keeps only what §8 and §11–§21 draw and use; everything else goes.
- **Mac only.** Delete the Windows and Linux code paths: `cfg(windows)` and `cfg(target_os = "linux")` blocks, systemd, the registry, the Linux tray, X11 capture and their tests. Keep launchd for "Open at login".
- **One board.** Delete the board catalogue, board art and per-board code for everything but the AMOLED 2.16 (`boards.rs`, `board_icon.rs`, `art.rs`, manifest entries), along with board v2 code paths the Mini Display firmware no longer speaks. Delete the flasher's board picker; it only reinstalls the bundled 2.16 image.
- **No old pages or flows:**
  - the old onboarding;
  - the old Setup and Update pages;
  - the old Flash wizard steps beyond Reinstall;
  - the shortcut editor;
  - "Instant updates";
  - the old tray menu;
  - liveliness, attention animation, the pace marker and screensaver settings that the design no longer shows;
  - the `demo.rs` and `tray_header.rs` example states;
  - unused widgets, icons and theme tokens.
- **No old wire keys.** Drop payload keys and IPC commands that the Mini Display firmware no longer reads, on both sides together. `keys_match_firmware_parser` stays green.
- **Names:** the binary, processes, logs, the config folder (already `mini-display`) and user-visible strings say Mini Display. Rename the crates to `mini-display-*`. No "Clawdmeter" anywhere a user can see it; Clawd the mascot stays.
- **Older configs still load:** unknown keys are ignored, and nothing the user set is lost.
- **Done means:**
  - tests pass, along with clippy and fmt;
  - the line count goes down, and both line counts are reported;
  - a grep shows no Windows or Linux cfgs and no old page names;
  - Codex clicks through every page on the installed app.

### 23. Menu bar items: no colour at all, follow the menu bar (owner, Dec 15)

- **Owner:** "There should be no colors up there… only white and dark… just follow what the menu bar is."
- **Every Mini Display menu bar item** (the mark, the numbers, the label, the plain Mini Display mark) draws in the menu bar's own colour, exactly like the system items and CodexBar beside it: white on a dark or tinted menu bar, black on a light one, switching live with the wallpaper, appearance and display.
- **No amber, red or any tint, ever.** Remove `mac_menu::tint` (`setContentTintColor` with `systemOrangeColor` / `systemRedColor`). Running out and limit reached show only in the panel and notifications.
- **Seen on the owner's Mac (macOS 27, light mode, grey menu bar):** Mini Display's "✳ 3%" and "⊛ 87%" render black while CodexBar and every system item beside them are white (`/tmp/mini-display-proof/menubar/black-vs-codexbar.png`). The marks are already template images, and the numbers are black too, so the status buttons are resolving to a light appearance instead of the menu bar's.
  - Not the cause: `app_appearance` is `system` (→ `None`).
  - Suspects: the tray process's event loop not delivering AppKit appearance updates to the status items; tray-icon's layer-backed `TrayTarget` overlay; and the extra items, created without an icon, getting their image set straight on the button. Find the real cause; don't paint white.
- **Verify on this Mac:**
  - capture the menu bar with `screencapture` and check the pixel colour of our glyphs and numbers against CodexBar's, with a dark and a light wallpaper and with light and dark mode;
  - attach the captures.

### 25. Reconnecting: try every link at once, fastest wins (owner, Dec 15)

- **Owner:** "When booting up, it should start with the fastest options… whatever it was connected to last… we need a better process for connecting again."
- **Rule: never one link after another. Every known link starts at once; the first that carries a payload wins, and a better one takes over when it's ready** (order of preference: Wi-Fi when set up and healthy, then the USB cable to this Mac, then Bluetooth, §20).

**The board, at power-on:**
- It starts joining the saved Wi-Fi at once, using the channel, BSSID and IP saved from the last join (with DHCP as the fallback).
- It starts advertising Bluetooth at the same moment.
- It listens on USB serial.
- It remembers which link carried the last payload. The start-up status line names that link first ("Connecting over Wi-Fi…"), then shows whichever answers.

**The app, at launch, at Mac wake and after any drop:**
- It tries all of these in parallel: USB (if the board's port is present), Wi-Fi at the last known IP and port 4280 straight away (with Bonjour running alongside for when the IP has changed), and Bluetooth with the cached identifier.
- No link waits for another to time out.

**Targets** (measured and reported):
- with Wi-Fi saved: usage on the board within 4 s of the start-up sequence ending, and the first payload within 3 s of the board joining;
- after a Mac wake: within 5 s;
- if the link in use drops: another link takes over within 5 s (Wi-Fi silence is caught within 20 s, §19).

**Never a blank wait.** The start-up sequence's minimum of 2.5 s still holds. If no link answers in 20 s, the board shows the time (§6) and keeps trying all three in the background.

**The log on both sides** shows the race: each link's start, first byte, auth and first payload, in ms since boot or launch. Codex's proof includes three cold boots and three Mac wakes with these timings.

### 26. Nothing opens another app; each setting lives in one place (owner, Dec 15)

**"Review change" opened Xcode.**
- **Cause:** `profiles.rs` calls `open_with_system` on the account's `settings.json`, so it opens in whatever owns `.json` on the Mac (Xcode here).
- **Fix:** Review change opens a sheet inside Mini Display:
  - title "Live updates for <account>";
  - one plain sentence: "Mini Display adds a small hook to this account's Claude settings so the board hears about prompts and replies the moment they happen.";
  - the exact lines added, in a read-only monospaced box with the added lines marked;
  - the file path with "Show in Finder";
  - buttons Turn off, and Done.
- **The same rule everywhere:** no button opens another app, except "Show in Finder" and real web links. The Activity log opens in an in-app sheet (last 500 lines, a Copy button, Show in Finder), not the system's `.log` handler. Grep for `open_with_system` and replace every use.

**Menu bar settings were in two places** (Settings → Menu bar, and each account's detail page).
- They live only in Settings → Menu bar.
- Account detail drops "In the menu bar" and "Menu bar label". It keeps "Name on board" and "Warnings", plus one quiet link "Menu bar settings…" that opens Settings → Menu bar.
- **Rule:** each setting has exactly one home. While stripping (§22), list every setting and where it appears. Any that shows in two places keeps the more specific home and becomes a link everywhere else.

### 27. Weather (`2026-12-15-mini-display/weather/index.html`, owner approved W1–W8 with two changes)

- **Header (W1):** the icon and temperature at 24 in grey beside the clock. Tapping it opens the forecast (W2): now at 96, the condition, high and low, "Home · updated N min ago", 12 hours as a 6×2 strip (icon, temperature, a rain bar), and sunrise, the rain window and sunset. Tap or 15 s to close.
- **Night clock (W3) and Mac away (W4):** one line under the date: icon, now, "· tonight", the low. **W4 has no Clawd** (owner).
- **No blue in night mode** (owner): on the night clock, and during night or quiet hours on any weather screen or pop-up, weather is white and grey only. Blue (rain bars, freezing) appears only in the daytime.
- **Heads-ups (W5, W6):**
  - "Rain in 20 min": rain is ≥ 70% likely within 30 min and it's dry now; at most once per rain spell.
  - "Freezing tonight": around 6 PM when the low is ≤ 32°F / 0°C.
  - Both are **full-screen notices like the chat screen**: the header stays ("WEATHER" where the status pill is), a big icon, the title at 48 and one line under it. They show for 8 s or until a tap, with the sound off by default. No other weather notices.
- **Stale (W7):** the reading dims after 45 min without an update, the forecast says how old it is, and after 3 h the header drops it. Never a guessed value.
- **Source:**
  - The board fetches Open-Meteo itself over Wi-Fi (no key, no account) every 15 min, with backoff.
  - Location comes from the Mac (CoreLocation with the user's permission, or a typed city resolved by Open-Meteo's geocoding). It is rounded to 2 decimals (about 1 km) and stored on the board.
  - Nothing else is sent anywhere.
- **Mac app (W8), Board → Weather, under Display:** Show weather, Location (This Mac / A city), City, Units °F/°C, Heads-ups, Sound with heads-ups.
- **Brightness:** "Sunrise and sunset" (§17) uses these real times when weather has a location.

### 28. Smooth transitions between screens (owner, Dec 15; the motion mockup was not adopted)

- **Owner:** keep the current animations and the current notification screens; "it's just the animation between screens that needs polishing". The start-up → home fade is "super choppy". The `motion/` mockup styles are not adopted.
- **Requirement:** the same transitions as today, as smooth as the panel allows. The target is ≥ 30 fps with no frame over 50 ms, measured with `perf` on the board.
  - Covered: start-up → home (the overlay fade), the start-up breathing and status line, home ↔ tile detail, home ↔ night clock / Mac away, pop-up in and out, and brightness changes.
  - Every transition starts from a fully drawn frame (§21: no old frame).
- **Why it's choppy now:**
  - `mini_start_tick` sets the full-screen panel's opacity every tick, so LVGL re-renders the tiles and the vector start-up drawing at alpha for all 480×480 pixels per frame.
  - It does this through 40-line partial buffers, a software `rotate_strip`, and a blocking `draw16bitRGBBitmap` (no DMA, no double buffering).
- **Approaches, in order:**
  1. Fade cached pixels, not live drawing: snapshot the start-up panel once (`lv_snapshot` into PSRAM), and fade that image over the already-drawn home. Do the same for the other full-screen swaps.
  2. Make the flush pipeline faster: two DMA buffers in internal RAM (render the next strip while the last one transfers), bigger strips, and the rotation folded into the copy.
  3. Only if 1 and 2 can't reach the target: dip through black with the AMOLED's own brightness register (zero CPU) for full-screen swaps. That changes the look, so show the owner first.
- **Proof:** a `perf` frame-time log and a slow-motion phone video (or rapid `screenshot`s) of each transition, before and after, plus three cold boots.

### 29. Motion: "Depth" (owner picked it from `2026-12-15-mini-display/motion/ideas.html`, idea 5)

- **The idea:** screens are layers.
  - A new screen rises over the last one as a sheet, with rounded top corners that flatten as it fills its area.
  - The screen behind sinks back, to 94% size and about 30% brightness.
  - Leaving reverses it, about a third faster.
  - Notification screens keep today's full-screen design, copy and sounds (§5, §10). Only how they arrive and leave changes.
  - Supersedes §28's "keep the current animations". §28's smoothness requirement (≥ 30 fps, no frame over 50 ms) still applies to every moment below.
- **Curves and times:**
  - Arrive: the drawer curve `cubic-bezier(.32,.72,0,1)`, 460–560 ms.
  - Leave: `cubic-bezier(.55,0,1,.45)`, 300–340 ms.
  - The layer behind: `cubic-bezier(.23,1,.32,1)`, 360–460 ms.
  - Nothing scales up from zero.
  - A new event retargets a running transition from where it is.
- **Each moment:**
  1. **Start-up → home:** the logo screen sinks (90%, 25%) while home rises from the bottom edge over it, top corners radius 40 → 0, in 560 ms.
  2. **A chat takes over:**
     - The header stays.
     - "HERE" fades, Clawd slides 62 px left, and "1 CHAT WAITING" fades in, as today.
     - The tiles sink (94%, 30%), and the chat body rises from the bottom as a sheet (top corners 36 → 0, 500 ms).
     - On dismiss, the sheet drops away (320 ms) and the tiles come forward.
  3. **Several chats:** the same, with the list as the sheet.
  4. **Swipe down to dismiss (new gesture):**
     - The sheet follows the finger down.
     - It dismisses past 25% of its height, or on a flick faster than 0.11 px/ms.
     - Otherwise it springs back.
     - Dragging upward past the top gets damping, not a hard stop.
     - A tap still works as today.
  5. **Tile detail:**
     - The detail rises as a sheet from the bottom while the tiles sink (the same values).
     - Close by tap, swipe down, or 15 s.
  6. **"Back":**
     - The header pill slides down from above the top edge (360 ms, drawer curve). Home doesn't sink, because it's a small notice.
     - The tile flashes and counts up, as today.
     - The pill leaves upward in 240 ms.
  7. **Weather notices and the forecast (§27):** the same as a chat or tile detail.
  8. **Home ↔ night clock / Mac away:**
     - Home sinks and fades out (94%, 0) while the clock screen rises a short way (40 px, 0 → 100%).
     - Coming back, home rises over the clock.
  9. **Setting changes (the brightness card, the settings pill):** unchanged.
- **On the board:** this is only moves, a slight scale and dimming of already-drawn layers, plus two rounded-corner masks on the sheet's top edge. Use the §28 snapshot approach: draw each layer once and move the cached pixels.
- **Proof:** a slow-motion video or rapid captures of every moment above, frame times from `perf`, and a swipe-down test (slow drag back, flick away, drag past the threshold).

### 30. Desk status, easier to see (`2026-12-15-mini-display/desk-pill.html`, owner picked P1)

- **Owner:** "impossibly hard to see". The grey outline pill (17 px, #BDBBB5 on #4a4a48) goes.
- **Header, right side:** a solid 14 px dot in the state's colour, then the word in full white (#EEECE7) at 24, sentence case, with no outline or pill. The dot is 10 px from the word, and the right edge is 32 px from the screen edge, vertically centred on the clock (38 px tall area at y 22).
  - Here: green #9FBF7A.
  - Phone: amber #E0A458.
  - Away: grey #8F8D88.
- **The same treatment everywhere desk status shows:** the night clock and Mac-away line ("● Here", the word at 20 there), the Desk Status picker's options, and the "Desk status: Phone" settings pill keep their own layouts but use these dot colours.
- **Clawd** keeps clear of the word: at least 16 px gap. Move Clawd left if "Phone" needs it.
- **No change to the Mac app.**

### 31. Menu bar items styled like CodexBar's (owner, Dec 15; replaces the 12 pt marks)

- **Owner:** make the text a little smaller, and make the Claude icon look very similar to CodexBar's, "if not the same", icon and text together.
- **Match CodexBar's items, which sit right beside ours** (`/tmp/mini-display-proof/menubar/ours-vs-codexbar-1800.png`):
  - **Text:** the same size and weight as CodexBar's "W 98%", which is smaller than ours today (ours uses the full menu bar font). Keep monospaced digits.
  - **Marks:** the same visible height and stroke weight as CodexBar's provider marks (about 12 px of ink on this display; ours is now 10 px and thinner).
  - **The Claude mark:** the Claude starburst drawn as CodexBar draws it (heavier rays, the same proportions). Codex's mark: match CodexBar's Codex mark the same way.
  - **Gap** between mark and number, and between items: the same as CodexBar's.
- **Artwork:** if CodexBar's licence allows reuse, reuse its marks with the licence notice; otherwise redraw them from the official logos to match. Template images, no colour (§23).
- **Verify:** a screencapture of our items next to CodexBar's, light and dark menu bar. The mark height, stroke weight, text cap height and spacing must match to within 1 px.

### 32. Wi-Fi setup over the USB cable (from Claude's pass 2)

- **Problem:** "Change network…" is unavailable whenever Bluetooth is down, even with the board cabled to the Mac, because the firmware rejects Wi-Fi setup over USB.
- **Decision:**
  - A cable to the owner's Mac is physical access, which is already trusted for `unpair-id` and `factory-reset-id`.
  - So the board accepts the `wifi` JSON (setup, scan, forget) over serial when it carries the board's own id. That's the same check as `unpair-id`.
  - The app uses the cable whenever it's connected and falls back to Bluetooth.
- **UI:** Change network… is available whenever Bluetooth or the cable is. When neither is, the row says "Connect the board with its USB cable, or allow Bluetooth, to change its network", with a button that opens Privacy & Security → Bluetooth when permission is the cause.

### 33. Menu panel clean-up (owner, Dec 15, from a screenshot of bb89e3e)

- **Opaque:** the panel is a solid surface like the system menus, never see-through (owner: "impossible to see through this clear design"). Dark #1E1E21, light #FAFAFB, with the system menu's border and shadow.
- **Every row looks the same:**
  - Rows that aren't in use, or that are at their limit, are no longer dimmed or greyed. The names are white, and the lines use the same greys.
  - Only the selected row (the item you clicked, §18) gets the highlight card. "In use" stays a small grey label.
- **Colours match the board exactly**, the same values as the board's palette:
  - **The % number:** white normally; amber when it runs out before its reset; red at 0% left.
  - **The bar fill:** the board's orange.
  - **The pace tick:** white.
  - **The lines:** "Out in…" in amber, "Limit reached" in red, resets in grey.
- **A used-up account shows a full bar,** like the board's "spent" bar: the whole track filled in the board's dark limit red, never an empty track (owner: "the bar should be filled in… since they were already completely depleted").
- **The same rules on the Usage page and Account detail,** so the panel, the window and the board read as one system.

### 34. Menu panel order, brightness, and Desk Status at night (owner, Dec 15)

- **The clicked account goes to the top** (owner, reversing §18's "highlight in place"; mockup `2026-12-15-mini-display/menu-panel-v3.html`):
  - Clicking a provider item puts that account first in the panel, in the highlight card with a slightly larger number. The rest follow in the fixed order.
  - Clicking the plain Mini Display mark highlights nothing and keeps the fixed order.
  - Everything in §33 still applies: solid, uniform rows, board colours, a full red bar when used up.
  - The numbers follow the owner's menu bar choice (% used, `menu_used`).
- **Brightness keeps the screen visible** (owner: "I want to be able to see everything as I change the brightness"):
  - No scrim behind the T1 brightness card. The home screen stays fully visible, so you see the brightness change on real content.
  - The card itself stays opaque black with its 1 px #333 border, so it's legible, and nothing shows through the card.
  - This reverses 90d1542 for T1 only. The setting-changed pill (T2) keeps its band.
- **Desk Status works during the night clock:**
  - The Desk Status button and tap-to-open picker work while the night clock or the Mac-away screen is on.
  - The picker opens over the night screen and then returns to it. The new state shows on the night line ("● Phone").
  - Today `ui_v2_home_ready()` refuses every tap at night. Let the Desk Status action through, while other taps stay ignored at night.

### 35. On/off setting pill without a check mark (`2026-12-15-mini-display/toggle-pill.html`, owner approved)

- **Owner:** the green check on "Night clock on/off" "makes it seem like something's getting done".
- **Every on/off setting change** (night clock, sounds, knocks, and any other toggle):
  - The T2 pill shows the setting's own icon, its name at 24, then "On" in white or "Off" in grey at 20, then a small switch: 46 × 26.
    - On: a white track with a black knob on the right.
    - Off: a dark #2A2A28 track with a #4a4a48 border and a grey knob on the left.
  - Black band behind it as T2 today.
  - It slides down from above the top edge (360 ms, §29) and leaves upward after 1.5 s.
- **No check mark anywhere** on the board for setting changes. Value settings keep their own looks: Desk Status's coloured dot (§30), the brightness card (§34).

### 36. Settings reorganized (`2026-12-15-mini-display/settings-ia/index.html`; the owner delegated this: "reorganize it, clean it up… take it on your own")

**Principle:** one sidebar with three groups. Every setting has exactly one home, and the other places link to it. No page runs past about two screens.

**Sidebar:** Usage · Accounts · **Board** (Board, Display, Clawd & buttons) · **Alerts** (Notifications) · **Mac** (Menu bar, Desk & Orca, General). The Board group header shows the live link ("● On Wi-Fi").

| Page | Holds | Moved from |
|---|---|---|
| Usage | Information only, plus the live Desk Status switch (a control, not a setting) | — |
| Accounts | List, Add account, "Which Claude account is in use". **Detail:** name, name on board, live updates (Review…), folder, Remove…, and links to Warnings and Menu bar | "in use" choice from Settings; per-account warnings and menu bar rows become links |
| Board | **New** live board preview and status card (model, software, battery); Connection (§20 rows, Change network…); Board software (Reinstall…, Forget…, Reset to factory settings…) | top and bottom of the old long Board page |
| Display | Look (Appearance, Big number, Clock), Brightness (§17), Weather (§27), Night and when your Mac is away | the middle of the old Board page |
| Clawd & buttons | Clawd (Energy, Face on tap), Buttons (three menus), Knocks (on/off plus **new** Sensitivity: Gentle/Normal/Firm) | the old Board page |
| Notifications (title "Notifications & sounds") | **One event table:** each event (Running out, Limit reached, An account is back, A chat is waiting, An agent asks a question, Weather heads-up) has On this Mac / On the board switches and a Sound menu with ▶; Which accounts warn; Sounds: play on (Board / This Mac / Both), Quiet hours (covers both), Send a test | Settings → Notifications, the old "Alert types" block, Board → Sounds, "Sounds on this Mac", and per-account warnings |
| Menu bar | Preview, items (in use automatic, extras with labels), Number (% used/left) | unchanged; the only home now |
| Desk & Orca | Desk status (now, Tell my PM chat, service address), Orca (show waiting chats, project icons) | Settings → Orca and the Desk bits scattered across Usage and the panel |
| General | Window appearance, Open at login, **new** global shortcut to open the menu panel (default ⌥⌘M), About, Activity log, **new** Reset Mac settings…, Quit | "Sounds on this Mac" leaves; board software lives only on Board |

**Sound defaults** keep §12: chat → Strike, back → Rise, running out → Fall. New events: limit reached → Knock (each alert has its own sound), question → Double tap, weather → None.

**Config keys don't change names.** Only where each one appears changes, and the owner's existing values carry over untouched (§ persistence rule: `menu_used`/`percent_used` stay on).

### 37. Menu panel polish, round 2 (`2026-12-15-mini-display/menu-panel-v4.html`; owner screenshot `/tmp/mini-display-proof/claude-pass/owner-panel-2035.png`)

- **Every bar the same weight:**
  - 6 px tall, radius 3, with the track always visible.
  - The same left and right edges on every row. The highlight card's padding must not shorten or shift its bar: the card extends past the content edge instead.
  - Pace tick: 2 × 10 px.
  - Used-up fill: #7A3428 dark, #E4A193 light (§34).
- **No lines:**
  - The highlight is a soft fill only (dark #2A2A2E, light #EFEFF2), radius 10, with no border or outline.
  - No rule above the footer; 10 px of space instead.
  - The panel keeps only the system menu's own edge and shadow.
- **The highlighted row's number stays the same size as the others.** The card alone marks it; this supersedes §18's "slightly larger %".
- **Rhythm:** each row's name, bar and line sit on the same baselines; a 2 px gap between rows; the header and footer align to the rows' left edge.
- **Verify:** renders in dark and light, from each entry point, and a live capture compared with the owner's screenshot. Show me before installing.

### 38. Mac app polish rules (owner delegated; the full review is in `/tmp/mini-display-proof/claude-pass/polish-review.md`, 43 issues with screenshots)

Apply these app-wide while rebuilding the pages for §36. The per-page fixes in the review are the checklist.

1. **One bar everywhere** (the app, the panel, Account detail): 6 px, radius 3, the track always visible, a 2×10 pace tick, the same left and right edges in every row, and a full limit-red bar when used up (§34/§37 colours).
2. **One number language:** every percentage and the copy around it follows the owner's choice in Menu bar → Number (`menu_used`; the owner's is % used), on Usage, Account detail and the panel alike. The board keeps its own `percent_used`. Units sit on the number's baseline.
3. **Colour means state:** amber only when an account runs out before its reset, red only at the limit, green only for "connected". Light-mode amber is #B76E00.
4. **Neutral chips:** fill --ctl, text --dim. A status is a dot plus a word.
5. **No outlines for emphasis:** highlights are soft fills. Focus rings show only for keyboard focus; clear the stray ring left on sidebar items after a click.
6. **One control height: 28** for buttons, menus, segments, fields and sheet buttons. Icon buttons are 28×28 with a --ctl fill.
7. **One destructive style:** a --ctl button with --bad text for Remove, Forget, Reset and Forget Wi-Fi. A red fill only on the final confirm in a sheet.
8. **Explanations live inside rows** (the row's grey help line). No free captions under groups, and no tiny captions under controls.
9. **A five-step type scale:** 22 page title, 17 sheet title, 13 section heading, 13.5 row title, 12.5–13 body. Code and file contents in SF Mono 12, including the Review sheet.
10. **Short pages, one home:** no page longer than about two screens (§36). Every setting appears once.

**Also from the review:** starting a Wi-Fi scan briefly flips the app to "Sending usage over Bluetooth". The scan must not knock the Wi-Fi link off. Keep Wi-Fi as the live path while the board scans, or say "Scanning…" without changing the link.

### 39. Board header: one row, every item the same size (`2026-12-15-mini-display/header/index.html`, option H3b; the owner asked me to choose)

- **Why:** the weather was unreadable after the clock in small grey type. H3b gives the weather, the status and the time one shared size, so the weather is the easiest of all the options to read, and the header is the most uniform.
- **Layout:**
  - **One row,** 26 px from each edge, vertically centred in the 72 px header, every item on one baseline at **30**. From left to right:
    1. The time ("1:48", with "PM" at 17 in dim), then the link icon (19 px, 70% opacity) 8 px after it.
    2. **Clawd,** centred in the space between the time and the weather.
    3. **The weather:** a 26 px line icon and the temperature, full white.
    4. 26 px of space.
    5. **The status:** a 13 px dot in the state's colour (§30) and the word.
  - **A waiting chat** replaces the status in the same slot ("● 1 chat" with an orange dot). Nothing shifts position between states.
  - **Weather off, or no reading:** the weather slot collapses and Clawd re-centres. A stale reading dims, as in §27.
- **Tiles keep their positions** (top at 76; the header still fits in 72).
- **The big clock stays** on the night clock and the Mac-away screen (§27 W3/W4), which are unchanged.
- **Replaces** §27 W1's "beside the clock" header reading, and §30's separate status layout. §30's colours still apply.

### 40. Menu panel: one clean surface (owner: "it looks exactly the same… the weird stuff on the header and the footer"; screenshot `/tmp/mini-display-proof/claude-pass/owner-panel-2125.png`)

- **Cause of the "weird stuff":** the panel is a custom view inside an NSMenu, so the menu's own top and bottom padding shows as bands in the system menu material, a slightly different shade from our opaque view. The result reads as a box inside a box.
- **The fix is to make the panel one surface edge to edge.**
  - Preferred: host it in a borderless, non-activating NSPanel anchored under the status item, instead of an NSMenu. Opaque (#1E1E21 dark, #FAFAFB light), radius 12, the system menu's shadow, 0.5 px outer edge only.
  - It closes on a click outside, Esc, or a second click on the item. Keyboard: arrows move between rows, and Return opens Account detail.
  - If NSMenu must stay, remove its content insets or match the padding area to our fill exactly. No visible band is allowed either way.
- **Header:**
  - The mark at 18 px with no dark tile behind it, "Mini Display" at 14 semibold, and the link status on the right ("● Board on Wi-Fi", dim).
  - 14 px padding all round, aligned to the rows' left edge.
- **Footer:**
  - The Here / Phone / Away segment and three icon buttons (refresh, settings, quit), each 28 × 28, all in the same --dim colour.
  - Refresh is never shown greyed out. While refreshing it spins, and otherwise it looks the same as the others.
  - Then a full-width "Open Mini Display" row that highlights on hover like a menu item, with the spend ("Today $766 · 30 days $27,048") in dim on the right of that row.
  - The same 14 px padding at the bottom as at the top.
- **Make the polish visible:** rows 8 px apart, the highlight card at radius 10, and the header and footer clearly part of the same surface.
- **Verify on the real Mac:** open the panel with a real click on each menu bar item, capture it in dark and light, and zoom on the top and bottom edges. No band, and no edge colour other than the panel fill. Show me before installing.

### 41. Board memory clean-up and budget (owner: "find a way to make this work smoother and refactor… clean up the memory on the device… a lot of junk")

- **Goal:** the board runs everything at once with room to spare: Wi-Fi with the owner session, BLE, USB, a TLS weather fetch, the Depth transitions and sounds.
- **Targets, measured on the real board** while all of that is active:
  - ≥ 64 KB internal RAM free at the lowest point, with the largest free internal block ≥ 32 KB;
  - PSRAM ≥ 1 MB free;
  - no allocation failure in a 2-hour run;
  - flash image size reported before and after.
- **Measure first:**
  - Add a `mem` serial command and a heartbeat field, both reporting internal free, internal largest block, minimum ever free, PSRAM free, and each task's stack high-water mark.
  - Produce a table of who uses what (LVGL buffers, fonts, Clawd frames, BLE, Wi-Fi, HTTP server and WebSocket, TLS, sounds, snapshots), before and after.
- **Remove the junk** (the rest of §21):
  - Delete the old UI and every board, font, image, animation and setting only it used. Keep the official Clawd frames the new UI actually plays; drop the rest from the image.
  - Remove dead features: old OTA screens, minimal mode, old screensaver variants, leftover debug paths not behind a flag.
  - Trim fonts to the sizes and glyphs the new screens use.
- **Move to PSRAM:**
  - Everything large that isn't DMA-critical: LVGL draw buffers where the panel allows it, the transition snapshots, the forecast data, JSON documents, sound buffers, and TLS (`CONFIG_MBEDTLS_EXTERNAL_MEM_ALLOC`).
  - Keep only DMA and ISR-critical buffers internal.
- **Right-size:**
  - Task stacks from the measured high-water marks plus 25%.
  - The NimBLE and Wi-Fi buffer counts to what the board needs.
  - The HTTP server and WebSocket to a single owner session.
  - One TLS session at a time, freed straight after each fetch.
- **No regressions:** every native and simulator test passes, the start-up and transition frame-time targets from §28 still hold, and there are no new resets.
- **Report:** the before and after memory table, the image size, the 2-hour run log with minimum free memory, and the reset reasons.

## Design file

The mockups are also in OpenPencil, following the owner's design lane's way of working:
- **One local file**, `docs/design/Mini_Display.fig`, committed to git, which is the undo. Cloud copies are only for testing.
- **Pages:** 00 Read me, 01 Board screens, 02 Logo, 03 App first pass, 04 App streamlined, 05 App usage with CodexBar.
- **The standard:** the owner's design-file standard.
  - Primitives, plus Board and App theme collections, each with Light and Dark.
  - Text styles by role.
  - Components, with screens built only from instances.
  - One frame per screen and state at real size, named `Screen name · Light`, with Dark by the mode switch.
  - Everything marked Draft.
  - A zero-check script.
- **How it's rebuilt:** `docs/design/build/` rebuilds the file (brief: `docs/design/build-brief.md`).

## Order of work

1. Blank-after-restart fix (§1).
2. The board: Light and Dark palettes with the setting, H3 tiles, Clawd's bounds, N1, pop-ups and the picker, and bigger chat text (§2–5, §9). Check in the simulator, then on the board.
3. The app: the appearance setting (both token sets), the rebrand, the four streamlined pages and the new words (§7, §8).
4. CodexBar port: the scanner, pricing and pace in `clawdmeter-core`, then the Usage page, the menu panel and the warnings (§11).
5. New board features: the "back" alert, tile detail, the board warning (§10), the alert sounds (§12) and the start-up screens (§13).
5b. Menu bar items (§14).
6. Wi-Fi: the firmware link, then the app link, then setup and the status UI (§6).
7. Docs: `docs/protocol.md` (the wifi message, LAN framing, new keys), `docs/user-guide.md`, README, and `NOTICE` (CodexBar MIT).

## Verification

- **Firmware:**
  - `pio test -d firmware -e native` passes, with layout tests for the H3
    tiles: four tiles fit inside the rounded corners, every text box fits
    its tile, and the pill stays clear of Clawd's widest pose.
  - Simulator scenarios for H3 (4 accounts, 2 at their limit), N1, T1, T2,
    T3 and W1.
  - On the 2.16 board: a screenshot of each, using
    `capturing-device-screenshots`.
- **Desktop:**
  - `cargo fmt --all`, `cargo clippy --workspace --all-targets --locked -- -D warnings`
    and `cargo test --workspace --locked` all pass.
  - Unit tests for offline backoff, the wifi message builder, and the LAN
    frame seal/open (including tamper rejection).
- **Wi-Fi, end to end:**
  1. Set up over Bluetooth.
  2. Unplug from the Mac and power from a wall charger in another room.
     Usage still updates.
  3. Turn Bluetooth off on the Mac: still updates over Wi-Fi.
  4. Quit the app: N1 appears within about 2 minutes.
- **Fallback:** the official Clawdmeter app still finds and drives the board
  over Bluetooth.
- **Restart test:** reboot the Mac. Usage appears within 1 minute of the
  network coming up.

## Left to the builder

- Where the Wi-Fi code lives on the desktop: a new crate, or a module in
  the link crate.
- How the long `wifi` setup message crosses the 500-byte cap: one larger
  write, or two parts.
- The WebSocket library on the ESP32 (e.g. `esp_http_server` with
  WebSocket support, already in ESP-IDF) and on desktop
  (`tokio-tungstenite`), and the Bonjour crate (`mdns-sd`).
- How to regroup the existing settings on the Board page, within the
  tokens above.

### 42. Menu panel: "Updated" replaces the spend (owner, Dec 16; mockup `2026-12-15-mini-display/updated.html`, option B)

- **The bottom row** reads "Open Mini Display" on the left and the usage age on the right, in --dim at 12.5. The whole row still highlights on hover and opens the app.
- **The spend leaves the panel** (owner: "remove the cost in the bar"). Today's and the 30-day spend stay on the Usage page. Nothing else about spend changes.
- **The text:**
  - It is the time since the newest successful reading across the shown accounts: "Updated just now" under 60 s, then "Updated 1 min ago" up to "Updated 59 min ago", then whole hours floored ("Updated 1 h ago" … "Updated 47 h ago"), then days ("Updated 2 d ago"). The footer and the rows use one formatter, and the text is never condensed to fit.
  - It ticks live while the panel is open.
  - While a refresh runs (manual or scheduled), it reads "Updating…" and the refresh icon spins.
  - Offline, or when every poll is failing: "Offline · updated 55 min ago", in --dim and never red.
  - Before the first reading: "Updating…".
- **Per-account ages stay as they are:** a stale row still swaps its forecast for "Updated N min ago" (the recovery fix, 32af7c8). The footer is the panel-wide summary.
- **The refresh cadence is unchanged** (owner kept 3 min): the shown account every 3 min while working, about 10 s after a stop and then every 5 min, every 15 min when quiet, and other accounts every 10 min. There is a 2 min floor per account. An immediate poll happens on a manual refresh, on network return, on wake and on unlock.
- **Verify:** a test for the age wording; and live captures in dark and light of the normal, refreshing and offline states, from a real click.

### 43. Pace and metrics, CodexBar-style (owner, Dec 16; mockup `2026-12-15-mini-display/metrics/index.html`)

The owner chose **M1, P3 and the Usage page headline numbers only.** Everything comes from data the app already computes: used %, expected %, reset time, the forecast, plan, the Fable sub-limit and the saved reading history. No new provider calls.

- **Menu bar (M1):** unchanged. Just the %.
- **Menu panel (P3):**
  - **Pace wording on every row**, on the right of the reset line:
    - "On pace" when |used − expected| ≤ 1.
    - Otherwise "N% over pace" or "N% under pace", in --dim.
    - Amber with " · out in 3d 16h" only when the forecast runs out before the reset (§38 rule 3).
    - "Limit reached" in red at the limit.
    - The bar's pace tick stays where it is.
  - **Plan chip** after the name ("Max 20x", "Pro"): a neutral chip (§38 rule 4), 10.5 semibold. It is absent when the plan is unknown.
  - **Fable inside the main bar** (owner chose F2, mockup `metrics/fable.html`; supersedes the sub-bar):
    - On each Claude account with a known Fable limit, part of the weekly fill is drawn in the Fable colour (`fc`, #9775C7) from the left edge. That part is Fable's share of the week: `wf` × `FABLE_WEEKLY_SHARE_PCT` (50) % of the bar, clamped to the weekly fill and snapped to its end with `usage::fable_reaches_week`. These are the same rules as the board's overlay.
    - A 1 px --faint line at the bar's halfway point marks Fable's ceiling.
    - No overlay and no line when Fable is unknown (never a 0), when the account is at its weekly limit (the full limit-red bar wins), or on Codex.
    - **Text only when Fable runs out first:** when the weekly isn't used up and Fable's forecast runs out before its reset, the right side of the reset line reads "Fable out in 6h" in amber instead of the pace. When Fable is at 100 %, it reads "Fable used up" in red, and the weekly number keeps its own colour.
    - No extra line and no chip.
  - **The clicked account (the highlight card) also shows:**
    - A 46 px burn-down for its current window, built from the saved readings: used so far as a solid orange line, even pace as a dotted --faint diagonal, and where it's heading as a dashed orange line, ending at the run-out or the reset.
    - Then three small stat cells: **Pace** (+7%), **Runs out** (amber time, "After reset", or "Too early"), and **Burn rate** (% of the limit per hour, averaged over the window so far).
    - "Too early" (and "—" for the rate) whenever the app's forecast doesn't yet produce a number.
    - Clicking the plain mark highlights nothing and shows no detail.
  - Everything else in §33–§42 stands: solid surface, uniform bars, board colours, "Updated" footer.
- **Usage page:**
  - Only the **four headline tiles** for the chosen account, above the existing content: **Used this week** (with the reset line), **Pace**, **Runs out**, **Burn rate**.
  - They follow the same wording and colour rules as the panel and the owner's number language (% used).
  - The mockup's chart, past weeks, today and all-accounts sections are **not** built.
- **One source of truth:** the pace, forecast and rate come from the same core functions for the panel, the Usage page and the board's payload, so all three always agree. Minutes are floored (B85).
- **Verify:**
  - Tests for the pace wording thresholds, "Too early", an absent Fable, the overlay width and snap, and the "Fable out in" and "Fable used up" swaps.
  - Live real-click captures in dark and light: Claude clicked, Codex clicked, the mark clicked. Plus the Usage page with each account selected.
  - Show me before installing.

### 44. Interaction states and look polish, Mac app and menu panel (owner approved Dec 16; prototype `2026-12-15-mini-display/interactions/index.html`; today's captures in `/tmp/mini-display-proof/claude-pass/look/`)

**One state system for every control.** Tokens:

| Token | Light | Dark |
|---|---|---|
| Hover fill | rgba(0,0,0,.045) | rgba(255,255,255,.055) |
| Pressed fill | rgba(0,0,0,.085) | rgba(255,255,255,.10) |
| Selected fill | rgba(0,0,0,.075) | rgba(255,255,255,.09) |

- **Timing:**
  - Hover fades in over 70 ms and out over 160 ms.
  - Press is instant, with no transition.
  - Toggle knobs and segment thumbs slide in 180–200 ms, cubic-bezier(.2,.8,.2,1).
- **Scale:** nothing scales except icon buttons, which squeeze to 0.92 while pressed.
- **Cursor:** the arrow everywhere, and the I-beam only in text fields. Never the pointing hand.
- **Focus:** a 2 px orange (#D97757, 75%) ring with a 2 px gap, only for keyboard focus, never after a click. Tab reaches every control in reading order.
- **Disabled:** 40% opacity, and no hover or press.
- **Tooltips:** every icon-only button has one after 650 ms, with its shortcut ("Refresh ⌘R", "Settings ⌘,", "Quit ⌘Q").

**Controls:**
- **Sidebar items:**
  - Hover is the hover fill.
  - Selected is the selected fill, semibold, with the icon in #D97757.
  - Hover never looks like selected, so only one item ever looks selected.
- **Rows that open something** (accounts, Activity log, other accounts):
  - The whole row highlights edge to edge, with the hover then the pressed fill, and the hairlines under the highlight hide.
  - The chevron goes from --faint to --dim and moves 2 px right on hover.
- **Cards that open something** (the In use cards on Usage):
  - Hover mixes 2.5% --fg into the surface, and press mixes in 5%.
  - The chevron sits in the card header.
  - No lift, no shadow change, no outline.
- **Buttons:** 28 px tall. Hover is brightness .96 (light) or 1.18 (dark), and press is .90 or 1.35. Destructive buttons keep --ctl with red text (§38 rule 7).
- **Icon buttons:** 28 × 28, transparent at rest. On hover they get the hover fill and the icon turns --fg. On press they get the pressed fill and the 0.92 squeeze. Refresh spins once per click and keeps spinning while a refresh runs (§42).
- **Toggles:**
  - **On is #D97757, not green.** Green is only for "connected" (§38 rule 3).
  - The knob stretches 4 px while pressed and slides 180 ms.
  - Only the switch toggles, not the row label.
- **Segments:** the selected thumb slides between options in 200 ms. Unselected options brighten to --fg with the hover fill.
- **Menu panel:**
  - The mouse and the arrow keys drive one shared highlight, like an NSMenu, so there is never a hover row plus a keyboard row.
  - The clicked account's card stays, and hovering it deepens it slightly.
  - Return opens Account detail.
  - "Open Mini Display" highlights like a menu item.
  - The menu bar item stays highlighted while its panel is open.

**Look changes:**
1. **Window:**
   - Full-height sidebar with the traffic lights inside it; the separate title bar and its "Mini Display" title are removed.
   - The sidebar is 212 px with the brand mark at the top.
   - Group labels are 11 semibold --faint.
   - "Offline" sits on the Board group label with a dot.
2. **Page header:** every page has the same 22 px title with a dim subtitle line, and an optional control on the right. The Board page loses its icon tile.
3. **Groups and rows:** one style everywhere.
   - The surface is white (light) or #212125 (dark), radius 10, with a 0.5 px edge.
   - Rows are at least 52 px, with hairlines inset 14 px.
   - Help text sits inside the row (§38 rule 8).
4. **Usage page:**
   - The In use cards drop the unlabelled grey mini histograms. They show Pace, Runs out and Burn rate cells instead; this is §43's headline numbers, placed in each card.
   - Fable is drawn inside the weekly bar (§43 F2); the separate Fable bar is removed.
   - Other accounts sit on one line: name, bar, %, status, chevron.
   - The spend chart gets a date axis and a per-day value on hover, with the totals in the section header.
5. **Accounts:** the "Live updates on" chip is shown only when live updates are off.
6. **Board page:**
   - Offline shows a dashed board outline and one plain sentence ("Board is off or out of reach. It reconnects by itself…"), not a black placeholder with the logo.
   - "Change network…" becomes a real button.
   - Never show the Wi-Fi network name in captures sent outside the Mac.

**Verify:**
- Live real-mouse captures of every page in dark and light, in each state, plus the panel's state set.
- A keyboard-only pass: Tab order, the focus ring, arrow keys in the panel.
- A check that only one sidebar item is ever highlighted.
- Settings hash unchanged.
- Show me before installing.

#### 44a. Restraint amendment (owner, Dec 16: "don't overdo the touch and animation, like a back button; use standards")

Follow the native macOS conventions (Apple HIG, System Settings, Finder) over the prototype's extras. This supersedes the parts of §44 listed here.

- **Remove:**
  - the hover fill on sidebar items, settings rows and the In use cards (macOS has none there);
  - the chevron nudge;
  - the icon-button 0.92 squeeze;
  - the toggle knob stretch.
- **Keep hover only where macOS has it:**
  - menu panel rows, which behave like NSMenu items;
  - "Open Mini Display";
  - borderless toolbar and icon buttons (refresh, settings, quit, back), with the subtle macOS 26 hover background.
- **Press feedback** is the native one: an instant darker fill on clickable rows, cards and buttons while the mouse is down. No scaling anywhere.
- **Back button:**
  - A standard borderless toolbar "‹" at the top left of the content (Account detail, sub-pages), the same as System Settings.
  - ⌘[ goes back.
  - No slide or animation. The page swaps instantly, as every page switch does.
- **Motion kept, at system values only:**
  - the toggle knob slide and the segment thumb slide (as AppKit's controls do);
  - the refresh spinner while refreshing;
  - nothing else animates.
  - Respect Reduce Motion: no slides at all, and the spinner becomes a static "Updating…".
- **Focus ring:** the system keyboard focus ring in the user's accent colour, only on keyboard focus. Not our orange.
- **Tooltips:** the system delay.
- The look changes in §44 (sidebar, groups, cards, toggles in orange, Board page and so on) stand.

### 46. Waiting chats: own page, project-first notifications, pending count (owner, Dec 16; mockup `2026-12-15-mini-display/waiting/index.html`: W1, N1, P1)

- **W1 · Its own sidebar item.**
  - "Waiting" is the first sidebar item, with an orange count badge while chats wait and no badge when there are none.
  - Its page lists every waiting chat, one row each, with the same row style as §44:
    - the project icon, or the project's initials;
    - "project / branch · what happened" in --dim, then the chat title;
    - "Open in Orca" and "Hide".
  - With no chats waiting, the page reads "Nothing waiting."
  - The "Waiting for you" section is removed from the Usage page, which goes back to being only usage.
- **N1 · Project-first Mac notification.**
  - Title: the project and branch ("Mini Display / main").
  - Subtitle: the chat title.
  - Body: what happened and how long it has waited ("Claude asked a question · waiting 1 min").
  - When the project has an Orca icon, attach it to the notification.
  - Set `threadIdentifier` to the project, so several chats from one project stack together.
  - Clicking the notification opens Orca.
  - **Pending only:** the delivered notification is removed (`removeDeliveredNotifications`) the moment the chat stops waiting or is hidden. Notification Center therefore only ever shows chats that are still pending.
  - The other Mac notifications (runs out, limit reached, back) also get thread ids per account, with the same title, subtitle and body pattern ("Personal" / "Runs out in about 3 hours" / "At this pace, before its weekly limit resets in 2d 4h.").
- **P1 · Count on the menu bar mark.**
  - While chats wait, the Mini Display mark shows a small monochrome count badge: a template image in the menu bar's own colour, never orange (§23). It shows "9+" past nine.
  - It replaces today's dot.
  - The menu panel lists every waiting chat at the top under "WAITING FOR YOU" with its count, above the accounts. Today the panel shows only one chat plus "+N".
- **Verify:**
  - live captures of the Waiting page and the panel, in dark and light, with two waiting chats from a fixture;
  - a delivered notification, and its removal after the chat clears;
  - the menu bar mark with the counts 0, 2 and 10.

### 46a. Amendment: a dot, never a new menu bar item (owner, Dec 16)

The owner rejected the third status item that P1 added while a chat waits. This replaces P1.

- A waiting chat never adds a menu bar item.
- A filled dot about 4 pt across goes in the existing item's template image, at the top-right of the provider mark. The item's width and gaps stay the same.
- It goes on the item whose account owns the chat, otherwise on the leftmost item. There is one dot, however many chats wait.
- With no provider items shown, the plain Mini Display mark carries the dot.
- Accessibility label: "<item>, chat waiting".
