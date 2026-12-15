# Four-account screen (3 Claude + Codex) — design

Date: 2026-12-14. Status: draft for approval.

## Intent

The owner uses three Claude Code accounts on one Mac, each in its own config
folder (Orca profiles), all on Claude Max 20x (weekly limit only), plus one
Codex account:

| Label | Account | Folder |
| --- | --- | --- |
| Personal | personal@example.com (Claude) | `~/Library/Application Support/orca/claude-profiles/<profile-a>/home` |
| Work | work@example.com (Claude) | `…/claude-profiles/<profile-b>/home` |
| Dev | dev@example.com (Claude) | `…/claude-profiles/<profile-c>/home` |
| Codex | Codex CLI (weekly-only plan) | `~/.codex` |

All four are already read by the stock app (`config_dirs` set; `~/.codex`
picked up automatically), but the board shows only one at a time. The owner
wants **all four on the screen at once**, stacked, so a glance at the desk
shows every account's weekly usage and which one is in use. Today they watch
these in CodexBar's menu; the board should make that a glance.

## Goals

- One screen with four stacked cards, in this order: Personal, Work, Dev,
  Codex. Each shows its label, weekly usage bar, percentage and reset time.
- Claude cards keep the Fable strip. The Codex card is styled like today's
  Codex screen (white bar, no Fable strip).
- The account currently in use (the app's existing "most recent" pick,
  which can be Codex) is visibly marked.
- Clawd, the header (corner Clawd, title/clock, battery), status line,
  alerts (single ding, factory volume), shows and screensaver keep working.
- Works on the owner's board: Waveshare ESP32-S3-Touch-AMOLED-2.16, 480×480.

## Non-goals

- Other boards. Panels too small for four cards keep today's single-account
  screen (no board-specific branching; a layout shape rule decides).
- Codex reset credits (`rc`/`rx`) on the four-card screen; the single-account
  Codex screen keeps its Resets card.
- Marking which account an alert came from (discussed, not chosen).
- Repeated dings or a louder chime (tested on hardware: louder distorts, the
  owner chose the stock single ding at 0.7 / 77).
- Upstreaming. Personal fork; a PR upstream is possible later.
- Replacing CodexBar or reading data from it.

## Anti-goals

- Breaking the existing single-account screen or Clawd's behaviour.
- Payloads over the 500-byte write limit (`MAX_WRITE`, firmware RX 512).
- Changing how the "most recent" account is chosen, or Clawd's rate math
  (it keeps following the shown account only; Codex never feeds Clawd).
- Showing an unread account as 0 % ("no data is never a zero").

## Constraints

- **Payload size.** The main payload is already near 500 bytes in its widest
  form (`payload.rs` `widest_payload_fits`). The four-account summary goes in
  a **separate small write**, e.g.
  `{"al4":[{"n":"Personal","w":91,"wf":74,"wr":2580,"x":0},…,{"n":"Codex","w":0,"wr":10079,"pv":1}]}`
  (names are the builder's call; must not collide with `PAYLOAD_KEYS`). Today
  "every write is a full update" (root `CLAUDE.md`), so the firmware must
  recognise a list-only write and handle it before the usage parser: not a
  usage payload, not "no data", not a rate sample. A usage payload without
  the list keeps the last list. `keys_match_firmware_parser` must cover the
  new key.
- **Two codebases, one protocol.** Desktop app (Rust, `desktop/`) builds and
  sends; firmware (C++/LVGL, `firmware/`) parses (`payload.cpp`) and draws
  (`ui.cpp`, positions from `layout.cpp`). `docs/protocol.md` documents it.
- **Layout rules** (`firmware/CLAUDE.md`): positions come from
  `layout_compute()`; never branch on board or exact size; add a shape rule
  and a `test_layout` case. Today's layout has two stacked cards under the
  header; four compact cards replace them in the same area.
- **Toolchains not installed**: Rust (rustup; MSRV 1.90 for the app) and
  PlatformIO. SDL2 is present for the simulator.
- **Official updates must keep working (owner's requirement).** The owner
  wants the stock app and its updates as a fallback. So:
  - Leave `update_check` on; the owner decides per update.
  - Fork firmware + official app: the official app never sends the list, so
    the firmware must fall back to the stock single-account screen. The
    firmware drops the list and returns to the stock screen when no list has
    arrived for 5 minutes (the app resends it at least with every heartbeat,
    default 60 s), and on disconnect. Never show a stale list.
  - Official firmware + fork app: stock firmware ignores the unknown
    list-only write (verify: it must not be read as a usage payload or "no
    data" by stock v2.8.0 firmware; if it would be, the app sends the list
    only when the device's firmware reports the fork's version/env via INFO).
  - The fork lives on branch `four-account-screen`, kept as a small,
    rebase-friendly diff on top of upstream so new releases can be merged
    and rebuilt.
  - Fork builds keep the upstream version string (`v2.8.0`) so the app's
    update check neither nags about the fork nor misses the next official
    release; the fork is recognised by INFO's `"ma":1` instead.
- Account names on the device: ASCII, ≤ 24 bytes.

## Approaches considered

1. **Stacked cards, every account equal (chosen).** Best for "which account
   has room left?" Needs app and firmware changes.
2. Active account large, others in a thin strip. Less legible at a distance.
3. No code: "Next account" button flips between accounts. Available today.
4. Two cards, Claude (in-use account) + Codex. Loses the cross-account view.

Data source: Clawdmeter's own app (already polls all four). CodexBar dropped:
a second app and a bridge for data the app already has.

## Decided with the owner

- Remove the battery/power icon in the top-right corner (USB-powered desk
  board).
- Remove the whimsical status words at the bottom ("Pursuing…",
  "Actioning…", the rotating verbs and the periodic account-name reminder).
  The line stays for things that need the owner: alert messages and
  connection problems (disconnected, waiting, stale). (Proposed keep of
  alerts/problems is the builder's call; owner may correct.)

- Four stacked cards: three Claude accounts plus Codex.
- Data from Clawdmeter's app, not CodexBar.
- Alert sound stays the stock single ding at factory volume.

## Builder's calls (owner may correct)

- **Labels.** New config key, e.g. `account_labels`, mapping folder → label
  (Personal, Work, Dev, Codex); missing → today's folder name (`an` rules).
- **Mode switch.** Config key (e.g. `device_layout = all | one`), default
  `all` in the fork when 2+ accounts. `one` = today's screen. Config file
  only, no app UI in v1.
- **Card contents.** Label (left), percentage (right), bar, reset line using
  the existing `reset_time` setting. A Claude account with a 5-hour window
  (`acct:"pro"`) adds a thin session bar; spend-capped (`ent`) shows spend %.
- **In-use marker.** Dot or accent border on the most-recent account's card.
- **Stale / unreadable account.** Last numbers dimmed, or "—" if never read;
  never blocks the others; never shown as 0 %.
- **Order.** Fixed: Claude accounts in `config_dirs` order, then Codex.
- **Colours.** Existing bar colour rules (green/amber/red, pace marker when
  on) per Claude card; Codex card white as today.
- **Write cadence.** Send the list on connect, when any account's numbers
  change, and with the heartbeat; replay-safe, never feeds Clawd.
- **Simulator first.** Show the owner the screen in the SDL2 simulator (a
  `.jsonl` scenario) before flashing.
- **Install path.** Build the fork's app and replace `/Applications/
  Clawdmeter.app` (hooks point at that path); flash over USB
  (`pio run -e waveshare_amoled_216 -t upload`).

## Repo rules that apply

From the root `CLAUDE.md`: one Clawd on screen ever; no `#ifdef BOARD_*` in
shared code; no data is never a zero; check UI changes with the
`verifying-firmware-ui` skill (simulator captures don't count as hardware
testing); update `docs/protocol.md` and `firmware/CLAUDE.md` with the change.

## Done when

- Simulator shows four cards with realistic data; the owner approves.
- Board shows all four accounts' live numbers, the in-use one marked,
  updating as accounts are used; Clawd and alerts still work.
- Existing tests pass (`cargo test --workspace --locked`,
  `pio test -e native`), with new tests for the payload field, its size, and
  the four-card layout on 480×480.
