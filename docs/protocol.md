# BLE protocol

Usage readings and hook events reach the app independently. The app selects
an account, builds a JSON payload, and writes it to the device over Bluetooth
LE. The firmware updates the meters and passes activity to Clawd's director.
Button presses use the separate HID service: a keyboard (report ID 1, the
usual 8-byte boot-compatible report, key usages up to F24) and a consumer
control (report ID 2, one 16-bit usage, for media keys). Hosts that bonded
to firmware with an older report map get a Service Changed indication when
they next connect (`GATT_REVISION` in `firmware/src/ble.cpp`); a host that
keeps its cached map needs the board forgotten and paired again.

## Service and characteristics

The device advertises a custom GATT service next to the standard HID keyboard service:

|                                | UUID                                   |
| ------------------------------ | -------------------------------------- |
| **Data service**               | `4c41555a-4465-7669-6365-000000000001` |
| RX characteristic (write)      | `4c41555a-4465-7669-6365-000000000002` |
| TX characteristic (notify)     | `4c41555a-4465-7669-6365-000000000003` |
| REQ characteristic (notify)    | `4c41555a-4465-7669-6365-000000000004` |
| INFO characteristic (read)     | `4c41555a-4465-7669-6365-000000000005` |
| OTA characteristic (write)     | `4c41555a-4465-7669-6365-000000000006` |
| **HID service**                | `00001812-0000-1000-8000-00805f9b34fb` |

The host writes one complete JSON object to RX per write. The app limits
payloads to 500 bytes; the firmware has a 512-byte receive buffer, including
the terminating null byte. The device notifies `0x01` on REQ when it has no
data yet, asking for a poll.
It sends `{"dismiss":true}` on TX when a tap or the device's 2-minute timeout
ends an alert, so the app clears its corresponding alert too. The app expires
an alert nothing cleared after the same 2 minutes (a test alert after 30
seconds) and sends `x` if the device still shows it.
It sends `{"next":true}` on TX when a button set to Next account (`k1`–`k3`
value `7`) is pressed: the app saves the next choice, in the order its
drop-down lists them (the most recent account, then each account, round
again), passing over an account that can't be read and any choice the device
would show just as it does now (the same `an` and `al`; while the numbers
are stale, the same `an`, as a change of `al` alone waits for the next
poll), and sends its numbers at once. Both are sent only while a host is
connected; nothing is queued.

```json
{"s":45,"sr":120,"w":28,"wr":7200,"st":"allowed","acct":"pro","ok":true,"a":2,"e":"p","es":14,"n":1}
```

A Codex account (a $100 Pro plan: weekly window only, reset credits):

```json
{"s":0,"sr":-1,"w":34,"wr":7020,"st":"allowed","acct":"week","pv":"codex","rc":2,"rx":["Dec 1","Dec 13"],"ok":true}
```

| Field | Meaning |
| --- | --- |
| `s`, `w` | Session and weekly % used (`s` is the spend % for `ent`). |
| `sr`, `wr` | Minutes until each resets; `-1` = window not started / unknown. |
| `wf` | Fable's weekly usage as a percentage of its own limit. Omit it for an unknown reading. Mini Display shows a separate Fable row in account detail. The Mac draws its share inside the weekly fill. |
| `st` | `allowed`, `limited` or `overage` (stored, not shown). |
| `acct` | `pro`, `week` or `ent`. `week` is an account the usage endpoint reports with no 5-hour window (`"five_hour": null`), such as a verified Ultra account (formerly Max 20x): `s`/`sr` stay `0`/`-1`, so older firmware draws what it always did (the session not started), and newer firmware takes `w`/`wr` as its main meter, shown alone in the first card, with the reset chime and pace marker following the week. The usage-rate mood stays tuned for the 5-hour window (whole weekly points in a quarter hour barely move), so for these accounts Clawd's mood comes from hook activity (`a`). When the kind changes between `pro`, `week` and `ent`, the device starts its rate history over instead of reading the jump as a reset. `ent` is a spend-capped account: `s` is then the spend %, and `tp` (% of the billing period elapsed), `pd` (period length in days) and `rd` (reset date, e.g. `"Nov 1"`) fill the second card. |
| `pv` | Whose usage the numbers are: `codex` for an OpenAI Codex account (a trial); absent for Claude. The usage fields keep their meanings: a weekly-only Codex plan (the $100 Pro plan today) is `acct:"week"`, one with a 5-hour window the normal `pro` shape. The firmware then draws its Codex screen: the first card's pill reads `Codex` (the 5-hour window when there is one, else the week), the bars are white (`th`'s text colour) with the pace marker in the secondary text colour, and with `rc` on a weekly-only plan the second card is the Resets card. The Codex screen never draws the Fable strip: `wf` and `fc` aren't sent with `pv`, and the firmware hides the strip there even after a Claude payload drew one. Codex numbers never reach Clawd: the device treats them as a replay for the rate math, the reset chime and his reaction to a rising meter, and keeps its last Claude "window not started" state; hook fields in the same write still count. Older firmware ignores `pv` and draws the numbers as a Claude account's. |
| `an` | The shown account's name, sent with two or more accounts (absent with one): its folder as the app writes it (`~/.codex`), printable ASCII, at most 24 bytes (a longer one keeps its end after `..`). Sent on every data payload, never on `{"ok":false}`. When a payload names another account than the last one that named one, or the same one picked another way (`al`), the device shows the name on its status line for 3 seconds (not the first name after it starts); it also shows it in place of every third whimsical verb as a reminder. Neither happens over an alert, while waiting or stale, or on minimal-display boards, whose status line changes only with the state. When a real sample (`ok` and not `rp`, not Codex) comes from another account than the last real sample, the rate math starts over, as for a changed `acct` kind: a drop isn't a reset and a jump isn't a rise; a Codex account in between changes nothing. Here no name counts as a name, so adding a second account or going back to one (the name appears or goes) starts it over too; an older app never sends one, so nothing changes for it. For naming on the status line, absent is never a change. The device keeps up to 24 printable ASCII bytes and shows anything else as `?`, so two folders whose names end in the same 22 characters, or differ only in other characters, look like one account to it. Older firmware ignores it. |
| `al` | `1` = the `an` account is the most recent one (the app picks it, no account chosen, or the chosen one can't be read): the device shows `Auto: ~/.codex`. Absent = chosen. Only with `an`; older firmware ignores it. |
| `rc`, `rx` | A Codex account's reset credits: `rc` credits still held, `rx` each held credit's expiry date in the computer's local time, formatted like `rd` (`["Dec 1","Dec 13"]`), soonest first, at most 10 (at most six when a write would otherwise run over 500 bytes: the app drops the latest first, as the card never shows more). Both are absent when unknown, never `0` (or `[]`) for "unknown". The device's Resets card shows `rc` in a count pill and the `rx` dates as chips, soonest first, as many as the panel's grid holds (six at most; with more credits than cells, one fewer date and "+N more"), "No resets available" at `rc:0` and "Expiry dates unknown" when `rx` is absent. Without `rc` a weekly-only Codex plan's card sits alone, as `week` does; a plan with a 5-hour window keeps the week in the second card and shows no Resets card. |
| `t`, `tf` | Local wall-clock epoch and 12/24-hour format, when the clock is on. Sent with every data payload and right away when the clock setting changes (turning it off too). |
| `lt` | Local wall-clock epoch for the reset lines alone (`rt` `1` or `2`), sent instead of `t` while the clock is off, with `tf` this computer's hour format. The title stays "Usage". Older firmware ignores it. |
| `so`, `wo` | Minutes the computer's clock moves before the session and weekly resets, a daylight-saving change (`-60` back to winter time, `60` on to summer time), sent only then and only with `rt` `1` or `2`. The device adds it to the reset's wall-clock time, so a reset past the change reads right. Older firmware ignores them. |
| `c` | `1` = the reset chime may sound. |
| `ok` | `false` alone = no usable account data; do not treat this as a zero reading. |
| `b`, `m`, `x` | Attention chime, standalone hook message (ASCII), and clear. A pending `wc` goes first. The board gives a hook two seconds for an Orca card to arrive, then shows any unmatched question as a full-screen card. A tap sends `{"dismiss":true}`. The matching chat takes priority and has its own hide receipt. |
| `a`, `e`, `es`, `n` | Fast clock: activity 0–3, latest hook event (`p` prompt, `s` stop, `b` back after a gap) and its sequence number, active sessions. |
| `rp` | `1` = the usage numbers are a replay, not a fresh poll (heartbeats, and writes between polls for an event, `a`/`n` change, alert, setting or a switch to another account's numbers read earlier); the rate math and reset detection skip them. Fast-clock fields in the same write still count: a new `es` fires. |
| `lv` | How lively Clawd is, `1` (No-nonsense) to `5` (All-nonsense); `3` is the default. Sent with every data payload and right away when the setting changes. The device stores the last value in NVS, so it applies from boot before the app connects; absent = keep the stored value. |
| `aa` | How long Clawd points and waves for an alert, in seconds: `120` (the default, the whole alert), `30`, `10`, or `0` = no animation. Only the animation: the alert's message, tap, `x`, timeout and dismiss notify are unchanged. Sent like `lv` and stored the same way (clamped to 0–120); absent = keep the stored value. |
| `pm` | Stock pace marker (Mini Display uses the expected percentage in `ma`). `1` draws a line on the session and weekly bars at the elapsed share of each window (5 hours, 7 days) and colours the fill by pace (green at or behind it, amber ahead, red at 100%); `0` keeps the plain 50/80% colours. A bar with no reset time (`sr`/`wr` = -1) and spend-capped accounts keep the plain colours. Sent like `lv` and stored the same way; absent = keep the stored value. |
| `rt` | Stock screen only. How the session and weekly reset lines read: `0` = the countdown, "Resets in 4h 16m" (the default); `1` = the time, "Resets at 4:40pm", or with the weekday a day or more out, "Resets Thu 9:00pm"; `2` = both, "Resets 4h 16m (4:40pm)", "Resets 5d 8h (Thu 9:00pm)". The time follows `tf` (24-hour: "Resets at 16:40", "Resets Thu 21:00"). `1` and `2` need the time, `t` or `lt`; without it the device shows the countdown. Where a form's widest line (under a day, or with the weekday) is too wide for the cards, `2` shows the time alone, and `1` or `2` the countdown where the time alone is too wide as well. A value the firmware doesn't know reads as `0`. Sent and stored like `lv`; absent = keep the stored value (`0` until one arrives). |
| `ss` | Screensaver: minutes of quiet before Clawd's face covers the meters, 0–60 (larger values clamp); `0` = never, at any liveliness level, and a screensaver already showing goes back to the meters. Otherwise it comes up as the liveliness level allows. Sent and stored like `lv`; absent = keep the stored value (10 until one arrives). |
| `pk` | Face on tap: `1` = a tap on the meters brings Clawd's face up (the peek); `0` = the tap is absorbed, at any liveliness level, and a peek already showing goes back to the meters. Sent and stored like `lv`; absent = keep the stored value (on until one arrives). |
| `ds` | Display sleep, when the panel goes dark on its own beyond the idle timeout on battery: `0` = never, `1` = through the quiet hours (`qs`/`qe`), `2` = with the computer, once the BLE link has been down for 2 minutes and until it is back (the device goes by the link alone; it doesn't detect the computer sleeping). A value the firmware doesn't know reads as `0`. While `1` or `2` keeps the panel dark a touch or a button lights it for 30 seconds, prompts and alerts don't wake it, and in the quiet hours the chimes stay silent. Sent and stored like `lv`; absent = keep the stored value (`0` until one arrives). |
| `qs`, `qe` | The quiet hours of `ds:1`: minutes until they next begin and next end, each 1–1440. A moment that is now is 1440 away, so inside them `qe` < `qs`. These legacy relative values repeat every 24 hours. Mini Display 2.9.8 also keeps a daily schedule in `nc.hours` for use with local time after restart. Sent together with every `ds:1` and never stored; one missing or out of range drops both, and until a pair arrives nothing is quiet. |
| `k1`, `k2`, `k3` | What the primary, secondary and PWR buttons do (a PWR short press; its hold to pair is fixed). An integer: `0` nothing, `1` Space (held while the button is held: voice push to talk), `2` Shift+Tab, `3` Tab, `4` Enter, `5` Esc, `6` cycle brightness, `7` next account (the device sends `{"next":true}` on TX and the app switches; see above); `0x10000 \| hold << 12 \| mods << 8 \| usage` a keyboard shortcut, `usage` a HID keyboard usage `0x04`–`0x73` (A to F24), `mods` the HID modifier bits Ctrl `1`, Shift `2`, Alt `4`, GUI (Cmd/Win/Super) `8`, `hold` `1` = the keys stay down while the button is held, `0` = tapped; `0x20000 \| usage` a HID Consumer usage `1`–`0x3FF` (the app sends Play/Pause `0xCD`, Previous `0xB6`, Next `0xB5`, Volume down `0xEA`, Volume up `0xE9`, Mute `0xE2`; volume repeats while the button is held, the rest tap). Example: Ctrl+Shift+M tapped is `66320` (`0x10310`). Defaults `k1` = `1`, `k2` = `2`, `k3` = `6`; a value outside these fields, or not an integer, is ignored like an absent key (the device keeps its stored action; the app reads an unknown config value as the default). PWR always taps: its press registers on release. On touchless boards a primary press (or a PWR press, where PWR is the only button) first dismisses an alert whatever its action. Sent like `lv` and stored the same way; absent = keep the stored value. Boards ignore the value for a button they don't have; the T4-S3's long BOOT hold, which stands in for a PWR press there, stays brightness. |
| `th` | Palette: 66 hex digits, eleven `rrggbb` colours run together in this order: background, cards, text, secondary text, accent, green, amber, red, bar track, Clawd, face eyes (`firmware/src/theme_palette.h`). The board repaints live and keeps it in NVS; a string of any other length or with a non-hex digit is ignored. The Clawd colour paints the screensaver face and the sprite: at draw time the official art's body orange and the shaded side of his body become that colour and the same shade of it, while his eyes, props and scenery keep their own colours (`theme_clawd_art`; the frames are never changed). The app sends a preset theme's palette (for the System theme, Dark or Light by the computer's appearance) or the user's own colours; the board doesn't know which. Absent = keep the stored palette. Always eleven colours: older firmware drops any other length, so colours added later get keys of their own (`fc`). |
| `fc` | Legacy Fable colour, six hex digits. It is stored separately from the palette for compatibility. |

## Account list

The app sends an account list separately from usage when INFO includes
`"ma":1`. Mini Display uses this list even for a single account. The app
sends it on connect, when the list changes and at least every 60 seconds.
Omit `w` for an unknown week. Zero is a reading.

```json
{"ma":[{"n":"Personal","w":91,"wr":2580,"wf":74,"u":1},{"n":"Dev"},{"n":"Codex","w":0,"wr":10079,"cx":1}]}
```

| Key | Meaning |
| --- | --- |
| `n` | Label: the account's `account_labels` name (keyed by folder), else the folder's name; printable ASCII, at most 12 bytes. |
| `w` | Weekly % (spend-capped: spend %). Absent = never read: the card shows `--`, never 0 %. |
| `wr` | Minutes to the weekly reset, -1 unknown. |
| `wf` | Fable's weekly %, Claude accounts only. |
| `s`, `sr` | Session % and minutes to its reset, for an account with a 5-hour window. |
| `cx` | `1` = a Codex account (no Fable). |
| `u` | `1` = the account the usage payload shows (a dot on its card). |
| `st` | `1` = last numbers, stale (the card fades). |
| `e` | Board v2: the pace tick, the % of the week expected by now if use were even. Absent = no tick. |

At most four entries (`MA_MAX`). The firmware takes a write as a list when
its top-level `ma` is an array (any spacing), only while connected, and
never passes it to the usage parser: it isn't a sample, a "no data" or an
OTA confirmation. It keeps the list for 5 minutes (`MA_TTL_MS`) and drops it
on disconnect. An empty array clears it immediately.

## Board v2

This fork's own screen: the account rows, the Orca chats waiting on you,
Desk Status and a night clock. Nothing here goes to a board unless its INFO,
read fresh on this connection, has `"v2":1` (firmware reports it only on a
panel that can draw the v2 screen); stock firmware and the official app
never see it. The firmware routes a write by its parsed top-level key, never
a substring, and none of these keys is in the usage payload's key list.
Every write still obeys the one-write-per-tick, 500-byte rule; each one's
size is measured on the serialized bytes.

Mini Display draws its own screen from boot. A single account uses the
detail view. Two to four accounts use tiles. While waiting for the first
reading the board stays on its connection screen.

### App to board

**Waiting chats** (`wc`):

```json
{"wc":{"r":7,"n":5,"d":1,"c":[["a1b2c3d4","Project_A","dev","Bugs & Testing","3f9a1c","PA","0055ff"]]}}
```

| Key | Meaning |
| --- | --- |
| `r` | Revision. |
| `n` | Chats waiting in all (the board can show fewer). |
| `d` | `1` = ding now (a new chat started waiting; quiet hours and the night clock already applied). |
| `c` | Up to 4 tuples, newest waiting last: `[id, project, workspace, title, icon key, badge, badge colour]`. `[]` clears. |

`id` is the 8-hex episode id (the Orca session plus the time it started
waiting), never a row index; a tuple whose id isn't 8 hex is skipped.
Workspace is `""` when it equals the project, icon key `""` when there is
no icon. Caps: project 16, workspace 12, title 28 (ASCII), badge 2, colour
6 hex. The encoder trims titles (longest first), then workspaces, then
projects until the write is at most 480 bytes; ids, keys and the count are
never dropped (`docs/fixtures/wc-worst.json` is the worst case, 479 bytes).
The app re-sends `wc` only from a newer successful Orca snapshot, at most
every 30 s while chats exist. The board drops its chats 90 s after the last
`wc` (`CHAT_TTL_MS`), on its own timer.

**Desk Status** (`dk`): `{"dk":"phone","p":1}`. `here`, `phone`, `away`, or
`""` (unknown: no pill). `p:1` = asked for, not confirmed yet; `f:1` = the
last request failed ("Desk Status unavailable").

**Icons** (`ic`): `{"ic":"3f9a1c","n":0,"of":15,"d":"<base64>"}`. A 36×36
RGB565A8 image (the RGB565 plane, then the alpha plane: 3888 bytes) in
chunks of 270 bytes (360 base64 characters), `n` counting from 0 of `of`.
The key is the first 6 hex digits of the image's SHA-256. The board keeps
up to 8 (LRU, the icons on screen pinned).

**Night clock** (`nc`): `{"nc":{"on":1,"t":1765740000,"z":-300,"f":12,"s":0,"q":1}}`,
and the same fields with `"on":0` (so a clock turned on by hand on the board
has its time). `t` epoch seconds, `z` UTC offset in minutes, `f` 12
or 24, `s` style (0 Sans, 1 Serif, 2 Warm), `q` quiet signals (Desk Status
and a chat count under the clock). From mini-2.9.8, `hours` carries the
start and end in local minutes since midnight, each 0–1439. Equal endpoints
disable the schedule. The board ignores the legacy style and stores format, signals and this pair
together. It uses local time after Wi-Fi time sync or the Mac clock, with
`qs` and `qe` as a fallback. It carries everything the clock needs,
so it works before any usage payload. Sent on connect, on every lock or
unlock, and on the Mac's wake.

**Brightness** (`br`): `{"br":{"d":8,"n":1}}`, the step (0–9) for day
and for night. One scale of ten steps for both, 10, 16, 24, 36, 52, 72, 100, 140, 190, 255 (0-9 here). The
board keeps each in NVS.

### Board to app (TX)

| Write | Meaning |
| --- | --- |
| `{"desk":"phone"}` | The board's Desk Status picker (casing taps) or button (preset 8): this state, explicitly. The app takes it only from a v2 board on this connection, with Desk Status on, from a state the server confirmed, and only as a change from it; it reads the server first and drops a change already made elsewhere. |
| `{"desk":"cycle"}` | Older v2 firmware's button: the next state, under the same rules. |
| `{"hide":["a1b2c3d4"]}` | The hide button (preset 9) with chats showing: these episodes. |
| `{"night":1}` / `{"night":0}` | The same button with no chats: the night clock on or off by hand, until the next lock or unlock. |
| `{"br":{"r":12,"d":2,"n":-1}}` | Pending brightness edit on mini-2.9.8. `r` is a nonzero revision. Each step is 0–9 or -1 for unchanged. The Mac saves a day edit as Manual, preserves untouched settings and echoes the revision in `br.ack` after saving. |
| `{"br":{"m":"d","l":2}}` | PWR changed the brightness for `m` (`d` day, `n` night) to level `l`. |
| `{"need":"3f9a1c"}` | A chat on screen names an icon the board doesn't hold (at most once per key per 30 s). |

Button presets 8 (Desk Status) and 9 (hide chats, or the night clock) are
sent as `k1`–`k3` codes only to a v2 board; any other board gets 0
(nothing) for them. With board v2 the clock is always on (`clock = off`
sends the time as Auto would), since the header shows it.

The board answers the account list and every v2 write with `{"aux":true}`
(`{"err":true}` when it didn't parse), never `{"ack":true}`: the app reads an
ack as a usage payload taken, which is what keeps a freshly updated image.
Board v2's TX goes to the owner alone (the encrypted link whose identity is
the stored owner), not every subscriber.

An empty list, `{"ma":[]}`, drops the board's list at once: the app sends
one when the list stops being wanted (One at a time, or one account left).

## Firmware updates

Both wireless paths use the same inactive partition, SHA-256 and
ESP-IDF validation. The board rejects a start without external power if
the battery is below 30% or its level is unknown (error 14).

### Bluetooth

INFO and OTA let the app install firmware over the same link (`GATT_REVISION`
4 added them). The firmware's half is `firmware/src/ota.cpp` and
`ota_proto.h`, the app's `clawdmeter-ble`'s `ota.rs` and `Updater`.

INFO reads as one JSON object:

```json
{"env":"waveshare_amoled_216","ver":"v1.10.0","rev":"","ota":3342336,"otav":1}
```

`env` and `ver` are what the serial `info` command reports, `ota` is the
size in bytes of the app slot an update goes into (`0`: the board updates
over USB only, because it has a single app slot, as the 4 MB boards do, or
an RGB parallel panel, `BoardCaps::rgb_panel`, not yet tested with a
Bluetooth update), `otav`
the update protocol below (`OTA_PROTO_VERSION`). On every connect the app
records `env` and `ver` for its update nudge. Firmware without INFO predates
Bluetooth updates.

Only the owner, over an encrypted link, may write OTA: the characteristic
requires encryption, and the firmware drops writes from anyone else. They
never claim ownership the way a first RX write does. The owner is the
bonded identity address and pairing is Just Works, and images aren't
signed, so the board doesn't rely on either: every Bluetooth update also needs a tap
or button press on the board itself (step 1).
Frames are binary, integers little-endian, the first byte the op:

| Frame | Layout | Written |
| --- | --- | --- |
| BEGIN | `0x01`, u32 image size, 32-byte SHA-256 of the image, env (ASCII, 1 to 40 bytes) | with response |
| DATA | `0x02`, u32 offset, payload (up to ATT MTU − 3 − 5 bytes) | without response |
| END | `0x03` | with response |
| ABORT | `0x04` | with response |

The board replies on TX with notifications whose first byte is `0x80` or
above, so they never read as the JSON acks TX also carries:

| Reply | Layout | Meaning |
| --- | --- | --- |
| CONFIRM | `0x86`, u8 seconds | BEGIN is valid; the board asks on its screen and waits this long for a tap or button press |
| READY | `0x81`, u16 ATT MTU, u32 window | allowed on the board; at most `window` bytes may be unacknowledged |
| AT | `0x82`, u32 offset | bytes written to flash so far (every 2 KB and at the end; again, at most every 0.5 s, when chunks arrive that are already written, in case the last AT was lost) |
| RESEND | `0x83`, u32 offset | a chunk went missing or the buffer was full: send again from here (once per offset) |
| DONE | `0x84` | image checked, boot slot switched; restarting about a second later |
| ERROR | `0x85`, u8 code | stopped: 1 no update slot, 2 too large, 3 another board's image, 4 bad frame, 5 flash error, 6 checksum mismatch, 7 image rejected, 8 no update running, 9 incomplete, 10 out of memory, 11 no data for 30 s, 12 not allowed on the board in time, 13 busy (another connection's update or question, or within 30 s of an unanswered one) |

The exchange:

1. The app writes BEGIN with an application image (the merged release image
   from its first app partition on, `clawdmeter_flash::device::app_image`).
   The board refuses another env's image or one larger than its slot, then
   answers CONFIRM and shows "Update firmware?" with a 30-second countdown.
   Nothing is written until someone taps the screen or presses a button
   twice in quick succession; then the board starts a sequential write into
   the spare slot and answers READY. The question belongs to the connection
   that asked: another one gets ERROR 13, and a repeat BEGIN from the same
   one keeps the countdown. Taps and presses in its first second don't
   count; after that every button press goes to it and does nothing else
   (no keystroke reaches the computer). With no answer in time it answers
   ERROR 12, and for 30 s after an unanswered or cancelled question every
   BEGIN gets ERROR 13, so a question can't be kept up waiting for a press
   out of habit. The serial `ota_allow` command allows it too (USB access can
   flash the board anyway). This logic is `OtaGate` in `ota_proto.h`, covered
   by `test_ota`.
2. The app streams DATA frames while fewer than `window` bytes are
   unacknowledged (written without response; after a write that stalls with
   the link up, as macOS's queue sometimes does, the rest go with response,
   which the board takes the same way). The BLE callback only appends in-order chunks to a
   receive buffer (16 KB in PSRAM, else 8 KB); the loop task writes it to
   flash, erasing each sector as the data reaches it, and hashes it. A chunk
   past the expected offset means one was lost: the board drops it and asks
   for a RESEND, and the app goes back there. Chunks before the expected
   offset are duplicates and are dropped. With no reply for 1.5 s the app
   goes back to the last AT (the lost chunk may be the last one sent).
3. Once AT reaches the image size, the app writes END. The board compares
   the SHA-256 with BEGIN's, has ESP-IDF check the image as the bootloader
   will, switches the boot slot, answers DONE, stops advertising (so nothing
   reconnects to the old firmware in its last second), drops its links and
   restarts.
4. The app reads INFO on reconnect. It waits for the requested version
   and 20 seconds of stable connectivity after an acknowledged usage
   write. The link alone cannot confirm an update.

### Wi-Fi on mini-2.9.8 and later

The owner confirms the update in the Mac app. The encrypted owner
WebSocket carries the frames. No extra listener is needed, and usually no
tap. After the network or its key is set over Bluetooth, the next Wi-Fi
update asks on the board as a Bluetooth one does (CONFIRM, step 1), because
anyone in range could have paired and set them. An allowed update, or setup
over USB, ends that (mini-2.10.2 and later, NVS `mini`/`tap`).
The first update from mini-2.9.7 requires USB. Subsequent updates are
offered on Board only if the bundled version is newer.

- The authenticated heartbeat includes `env`, `slot` (inactive capacity),
  `running` (current slot address), `pending`, `battery`, and `vbus`.
  A missing capability disables Wi-Fi updates.
- Inside the existing GCM envelope, prefix each binary frame above with
  `0xF0`. Only DATA from the session that started the update can exceed
  500 bytes. Its payload is at most 4096 bytes, for at most 4102 bytes
  before the 16-byte authentication tag. The usual counters continue.
- Replies are encrypted JSON. The `ota` array holds the reply bytes.
  `heap` holds free internal bytes and the largest internal block.
  READY gives the DATA payload limit in the MTU field and the available
  receive window in bytes. AT counts bytes written to flash.
- During a transfer the socket worker suspends regular traffic. The
  board reserves the receive ring only for the update and pauses weather,
  scans and animation. A scan or fetch already in progress returns BUSY.
  On ABORT, session replacement, lost link, a bad image or a 30-second
  stall, the old slot stays selected. Retry begins at offset zero.
- The app holds the USB lease until Wi-Fi reports the boot result. It
  checks that the slot changed, the requested version started pending,
  the board acknowledged usage and a later heartbeat reports confirmed.
  Losing DONE triggers this same check. No automatic Bluetooth transfer.

### Trial boot

The new image defers Arduino acceptance with `verifyRollbackLater`.
Only a parsed owner usage payload on the installation transport can
confirm it. Heartbeats, USB and auxiliary writes do not count. A reset
before confirmation lets the bootloader roll back. After 90 seconds
without confirmation firmware requests rollback itself. A USB flash
leaves no pending image. The test flag `MINI_TEST_NO_CONFIRM` deliberately
withholds confirmation for a physical bootloader test.

## Mini Display

Read INFO on each connection. Send tile metadata only with `mini:1` and
Wi-Fi setup over Bluetooth only with `wifi:1` or over USB with `usb_wifi:1`. Both are auxiliary writes. Only
ordinary usage can confirm an OTA restart.

- The optional Mini setting `md.vol` is the board's chime volume from 0 to 100 in steps of ten. Zero mutes the speaker and 100 preserves the calibrated level. The board saves a changed level in NVS. A preview can include the new level in the same write, for example `{"md":{"preview":1,"vol":50}}`. Quiet hours and night mode still apply. Omission keeps the stored level.
- `{"md":{"vol":100,"used":false,"clock":true,"knock":true,"sens":1,"sounds":[1,2,3],"rows":[["Work",1797428900,[10,20,23,40,32,52,90]]]}}`
  carries percent direction, offline clock, chat/back/forecast picks and
  rows of board label, local-wall reset epoch and seven daily token heights
  scaled to the largest day. Unknown reset is 0. Missing or shared history
  is an empty array. Picks 0 through 9 select None, Strike, Rise, Fall,
  Pluck, Glass, Double tap, Knock, Chord or Bell. Bell needs mini-2.9.9;
  the app sends an older board 5 instead, as it rejects an unknown pick. The optional sens field sets
  the knock threshold (0 Gentle, 1 Normal, 2 Firm). Omission keeps the saved
  choice, initially Normal. Picks, knock settings, percentage mode and the
  offline clock preference persist in board NVS.
- `{"md":{"alert":[0,1,"Work"]}}` addresses a zero-based tile and checks
  its name. Events 1 (back) and 3 (limit reached) show a static header pill
  for four seconds. Event 2 is a forecast. `{"md":{"preview":2}}`
  plays a pick through the quiet and night gates.

The settings frame also accepts these optional fields under `md`.

- `mute` is the minutes left of a temporary mute, 1 to 1440 (mini-2.10.3).
  Every sound is off meanwhile and alerts still show. The board counts it
  down in memory and never saves it. A settings frame without it ends it.
  A mute without an end sends 1440 and all six picks as 0, which the board
  saves, so it stays silent without the Mac too. Unmuting sends the picks again.

- `{"md":{"usb":1}}` alone asks the board to let go of USB for half a second
  and attach again (mini-2.10.5), when the port is listed on the Mac but
  carries nothing. At most once a minute; an earlier repeat does nothing.

- `extra` is a three-element list of sound picks for limit reached, question
  and weather. The defaults are 3, 6 and 0. The board accepts the original
  three saved picks when upgrading and stores all six in NVS on change.
  A zero silences that event. Quiet hours and the night clock still apply.
- `wx` is `[latitude100,longitude100,celsius,board,mac]`. Latitude and
  longitude are signed integer hundredths of a degree. Each flag is 0 or 1.
  The last two flags request a board notice and an event to the Mac,
  respectively. An explicit `null` turns weather off and removes the saved
  point. Omitting the key preserves the board's setting. No city name or
  device identifier is needed for the board's [Open-Meteo forecast](https://open-meteo.com/en/docs).
  It fetches over HTTPS every 15 minutes while connected. The app supplies
  a location only after a choice by the user.

Two board events use the active transport. `{"battery":78,"vbus":true}`
reports charge and external power on connection and every 30 seconds.
A missing gauge reads as unavailable. `{"weather":"Rain in 20 min"}`
reports one qualifying weather notice. Neither event confirms usage
delivery. A network scan over USB or Bluetooth keeps an established
Wi-Fi usage session alive.

### Wi-Fi setup and transport

The Wi-Fi sheet asks the bonded board to scan asynchronously with
`{"wifi":{"scan":42}}`. The nonzero request number is echoed on each
`{"wifi":{"scan":42,"ap":["Studio",-55,true]}}` notification (SSID, RSSI in dBm,
password required), followed by `{"wifi":{"scan":42,"done":true,"ok":true}}`.
The Mac keeps the strongest reading per name and puts its current network
first only when the board sees it. `mini-display wifi-scan` reports just the
count. Scanning never replaces a saved network or the active transport.

With the tray app running use `mini-display wifi-setup SSID POSIX_TZ` with
a password line on stdin, or `mini-display wifi-forget`. A private request
file bridges to the daemon and is removed on receipt or timeout. The board accepts setup, scan and forget only from bonded encrypted Bluetooth
or a physically connected USB host. The app prefers a verified cable. A serial
info reply must advertise usb_wifi = 1 and the same board ID before any
credentials go over USB. The wifi object then carries an additional id field
matching the board’s own address, as for unpair-id. LAN setup is never allowed.
Serial polls return scan pages as wifi events with scan, aps (an array of the
same triples), done and ok. The final page can contain results. A setup
receipt returns on the request link even if usage is travelling over Wi-Fi.
`{"wifi":{"ssid":"Studio","pass":"…","tz":"EST5EDT,M3.2.0,M11.1.0","key":"…"}}`
uses 32 fresh random bytes encoded as 64 hex digits. With 32/64/80-byte
limits and no control characters, even entirely escaped input fits in
one 500-byte write. Check the encoded length before sending. TX returns
`{"wifi":{"ok":true,"ip":"…","id":"…"}}` or an error with `ok:false`
and `err` of auth, notfound, timeout, server, storage, link or setup.
Success requires an IP and a running WebSocket route on TCP 4280.
Setup fails immediately on a known error. Saved profiles retry listener
startup after 1, 2, 5, 10 and then 30 seconds. The board stores setup in
NVS and uses the supplied TZ with SNTP. The Mac saves its key, device ID,
SSID and IP in a private wifi.json. The write `{"wifi":{"forget":true}}`,
physical pairing reset and serial unpair clear the board's network.

Try the cached address first, then the matching TXT id on
`_minidisplay._tcp.local.` port 4280. Use binary WebSocket frames at /.
Send 16 random Mac bytes and receive 16 random board bytes. Derive
16 bytes using HKDF-SHA256 on the provisioning key with salt Mac then
board nonce and info `Mini Display v1` in ASCII. Further frames are
AES-128-GCM ciphertext of 1–500 JSON bytes followed by a 16-byte tag.
No AAD. IVs are four ASCII bytes MAC1 or BRD1 followed by a big-endian
u64 counter starting at zero independently in each direction. The Mac
sends `{"hello":1}` and verifies `{"ready":1}` before sending data. A
verified client replaces the previous one. A bad frame closes the socket.
The Mac sends one heartbeat after an idle second and waits for its reply.
Only the authenticated owner can switch to the update frames above.
Setup remains on Bluetooth or the ID-checked cable.

### Automatic brightness and case knocks

Mini Display extends the separate brightness write with nested fields, for example
`{"br":{"d":8,"n":1,"mode":0,"mac":6}}`. Levels run from 0 through 9.
Mode 0 follows an awake display that reports brightness, preferring the built-in
one. If unavailable, the last level is held across restarts without changing mode.
Mode 1 follows local daylight. Mode 2 or an absent mode selects manual levels.
Changes from the monitor apply immediately and persist after 60 stable seconds.
A day press chooses Manual. A night press changes only the night level. The board
persists each pending revision with both settings, retries it on reconnect and
protects edited fields until a matching receipt arrives. Unchanged fields can
still be updated. The read-only serial command `settings` reports three JSON
lines for the persistence audit, excluding account names, location and credentials.
The optional boolean `md.knock` (default true) enables casing knocks. A button can
still open the picker when knocks are off, and touching a word restarts the timer.

### Mini Display 2.9.2 link status

The Mac uses a single writer. An authenticated, acknowledged Wi-Fi session
takes priority, followed by an acknowledged USB cable, then Bluetooth. Links
are probed together. With a saved network the first confirmed backup
waits up to five seconds for Wi-Fi to authenticate after a restart. Without
a profile, or after verified loss of an active connection, a working backup
can carry usage immediately. A brief handover does not change the caption.
Only a completed network change replaces the saved network and key. Forget,
explicit unpair and factory reset remove them. A failed bond or re-pairing
with the same owner leaves them intact.
Wi-Fi must stay healthy for two seconds before reclaiming a working fallback.
Probing a standby link never displaces a working Wi-Fi session.
A saved address or network alone never establishes a connection.

On the AMOLED 2.16, serial info advertises usb = 1 and a board ID. The Mac
matches this ID before sending a poll-id request or a newline-terminated
JSON frame of at most 500 bytes. The board uses a 1024-byte driver queue,
rejects overlong lines and replies with usb, ok and an optional event.
Polls keep the link live without changing the selected transport. Wi-Fi
requires the encrypted hello/ready exchange followed by a main-loop
heartbeat. After one idle second another heartbeat lets a rebooted board reject the stale socket. Its optional rssi and ver fields describe this live session. The encrypted reply and serial info also report the board’s uptime in milliseconds (ms), ESP reset reason (reset), and current USB power presence (vbus) when supported. A link loss alone does not imply a reboot.
All links age out after 20 seconds without a response, or earlier when
the cable is unplugged or a write fails. The installer takes the USB
lease exclusively and verifies the identity before entering the bootloader.

The live gauge report may also include `"wx":[temperature,code]` for the Mac board preview. Temperature is in tenths of a degree Celsius. The second number is the WMO weather code. This pair is absent without a current forecast and never includes location.
