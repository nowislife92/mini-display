# Board v2: readable layout, Desk Status, waiting Orca chats — design

Date: 2026-12-14. Status: draft for approval. Builds on
`2026-12-14-four-account-screen-design.md` (shipped on branch
`four-account-screen`, flashed and running).

## Intent

The four-account screen works, but from the owner's seat (the board sits on a
speaker beside the monitor) the text is too small. The owner also wants the
board to say **where they are** (their Desk Status page) and **which Orca
chats are waiting on them**, by project and chat name, taking priority over
usage while any are waiting. The Mac app should mirror the board and let the
owner rename the accounts.

Mockups (Mac app: `macapp.html`, `menu-normal.html`, `menu-waiting.html`, `menubar.html` (chosen: Plain screen); board: `final.html`). Mockups the owner reviewed (HTML, real fonts, 480×480): `/tmp/cm-mock/`
(`variations.html` A1–A3, `questions.html`). Chosen: **A1** with the
**status pill**.

## Goals

1. **A1 layout** (board, account cards on):
   - Header 64 px: corner Clawd (still, with his existing idle acts),
     clock (Tiempos 34), Desk Status pill on the right.
   - Four rows, 94 px each, 8 px gaps: name (Styrene 28) with the in-use dot,
     reset line under it (Styrene 16, dim), percentage right (Styrene 48),
     bar 12 px with the Fable strip.
   - No status line at the bottom.
   - Every size is an existing firmware font: no new fonts.
2. **Desk Status pill** (top right):
   - The app reads `GET http://localhost:4777/state` (plain text `here`,
     `phone` or `away`) every 10 s.
   - Pill: `HERE` (#0055FF, white text), `PHONE` (#FFC400, #0F1115 text),
     `AWAY` (#CC0000, white text), DejaVu mono 18.
   - Server unreachable or an unknown word: no pill (never a stale one).
3. **Waiting chats** (board):
   - Every Orca chat that needs the owner, from `orca agent list --json
     --state waiting` and `--state blocked` (Claude and Codex chats), polled
     by the app every 3 s.
   - One card per chat, newest first: project icon (24×24), `Project ·
     workspace` (Styrene 16, dim), chat title (Styrene 34–44, one line,
     cut with `...`).
   - Header shows `QUESTION` / `N QUESTIONS` in accent, and the corner Clawd
     waves (official waving animation, in his corner).
   - With 1 waiting: the account rows stay, dimmed and compact. With 2:
     smaller still. With 3+: questions only. Four cards fit, then `+N more`.
   - A card goes away when Orca no longer lists the chat as waiting or
     blocked (answered, moved on, closed), or when the owner taps the board.
   - A tap hides the chats shown at that moment; a chat that later leaves
     and re-enters a waiting state shows again.
   - The board dings once per newly waiting chat (alert chime setting).
4. **Project icons** (board):
   - The app takes each project's Orca icon (`orca repo list --json`
     `repoIcon`: a favicon URL, or a `data:` image) and shrinks it to 24×24
     RGB565+alpha.
   - It sends the icon to the board once per project per connection, in
     chunks.
   - The board caches icons in RAM by project, up to 8.
   - No icon available: Orca's badge, the project's initials on
     `badgeColor`.
5. **Mac app Overview**: four equal rows, the same data as the board, when
   `device_layout = all` and there are 2+ accounts. Otherwise today's single
   meter.
7. **Mac app menu-bar icon**: a plain rounded-square "screen" template icon
   (18 pt, one colour, tinted by macOS) replaces Clawd. A small dot on its
   corner while chats are waiting; faded while the board is disconnected.
8. **Menu dropdown** (macOS tray panel), streamlined:
   - Status line: Connected, or N chats waiting.
   - Desk Status switcher (Here / Phone / Away).
   - Waiting chats with a × to dismiss.
   - The four account rows.
   - Then the existing items (Show on device, Keep awake) and the footer.
9. **Desk Status switching** from the dropdown and from the Overview header
   (a segmented switcher in place of the passive pill):
   - `POST http://localhost:4777/set` with form `state=here|phone|away`,
     exactly what the owner's page sends. The server then runs its usual
     steps (presence script, PM-chat mail).
   - The board follows on the next read.
   - When the server is unreachable, the switcher greys out with a hint.
10. **Drag to reorder accounts** on the Accounts page (a ⋮⋮ handle per row).
    - One order for all accounts, Claude and Codex mixed: a new
      `account_order` key, a list of folders. Missing folders go to the end,
      in today's order.
    - `Settings::accounts()` follows it, so the board, the Overview, the
      dropdown and the "Next account" button all follow it.
    - GPUI drag and drop is the builder's to confirm; the fallback is ↑/↓
      buttons per row.
11. **Night clock**:
    - When the Mac is locked or its display sleeps, the board fades to its
      lowest brightness and shows only the time and date, centred.
    - On unlock it fades back to the owner's brightness and the normal
      screen.
    - Styles: Serif (Tiempos), Sans (Styrene) and Warm (Serif in deep
      orange). Optional "quiet signals" line: Desk Status, plus a
      waiting-chat count when non-zero.
    - Burn-in care: the clock drifts a few px every few minutes.
    - Motion: the colon breathes, and the minute crossfades.
    - The app watches the macOS lock and display-sleep notifications
      (`com.apple.screenIsLocked` / `Unlocked`, `NSWorkspace` screens
      sleep/wake) and sends a small `{"nc":1|0}`-style write (the key name is
      the builder's).
    - The board keeps it until told otherwise. If the link drops while the
      night clock is up, it stays a clock, not the pairing hint, until
      morning.
    - The big digits need one new digits-only font, about 132 px.
    - Waiting chats while the clock is up: no takeover and no ding at
      night; the quiet signal shows the count when enabled.
    - Device page setting: on/off, style, quiet signals.
6. **Mac app renaming**: each account on the Accounts page gets a name field
   that saves `account_labels` (`Name: folder`). Empty means the folder name.
   The board updates within about a second.

## Non-goals

- Other boards. A1 and the chat cards target 480×480 square; other panels
  keep the v1 cards or the stock screen.
- Answering questions from the board.
- Changing Desk Status from the board.
- Upstreaming.

## Anti-goals

- A chat card stays after the chat stopped waiting. The owner's explicit
  requirement.
- A stale Desk Status pill.
- Showing data as 0 % when it was never read.
- Breaking the official app or firmware fallback (v1 rules stand).
- Writes over 500 bytes, or two writes in one tick.

## Constraints and findings

- Orca's CLI: `orca agent list --json` gives `title`, `repo` (project
  display name), `workspace`, `state`, `agent`, `orcaSessionId`,
  `updatedAt`.
  - Its help: "blocked and waiting both mean the agent needs a person".
  - `orca repo list --json` gives `displayName`, `badgeColor`, `repoIcon`.
  - The CLI path is `/Applications/Orca.app/Contents/Resources/bin/orca`, or
    `ORCA_CLI_COMMAND`. When it's missing, no chat cards appear.
- BLE: one 512-byte RX slot, the app writes ≤ 500 bytes, one write per 0.5 s
  tick.
  - Three new write kinds, each its own top-level key, intercepted like `ma`:
    - `{"dk":"phone"}`: Desk Status.
    - `{"qs":[{"id":"…","p":"Project_A","w":"dev","t":"Bugs &
      Testing","ic":"<project key>"}]}`: waiting chats, ≤ 4 entries, ASCII.
      Titles are cut to 40 bytes, projects to 32.
    - `{"ic":"<key>","n":<chunk>,"of":<total>,"d":"<base64>"}`: icon chunks.
  - Key names must not collide with `PAYLOAD_KEYS`. `qs` already is one (quiet
    start), so the builder picks free names; check `keys_match_firmware_parser`.
  - Gated on INFO advertising support (a new flag beside `ma`).
- Clearing:
  - The list is resent on every change and at least every 30 s.
  - The board drops chat cards with no list for 90 s, and on disconnect.
  - A list with no entries clears them at once.
- The existing Claude-hook alert (`m`) stays for sessions outside Orca. While
  the chat list is active and non-empty, the app doesn't also send `m` for a
  session that Orca lists, so no double alert. Mapping goes through the hook's
  `ORCA_AGENT_SESSION_ID`, or simply: no `m` while any Orca chat is waiting.
  The builder's call.
- Clawd art: only official animations (repo rule). Waving and the idle acts
  already exist in firmware. One Clawd on screen ever.
- Repo rules from v1 apply: tests first, the sim scenario plus screenshots,
  `verifying-firmware-ui`, docs updated.

## Approaches considered (for the chat list)

1. **Poll Orca's agent states (chosen).** Covers Claude and Codex, gives
   project and chat names, and clears itself when Orca's state changes. It
   needs Orca running, which is true for the owner.
2. Claude Code hooks only (today's alert), plus an Orca title lookup. Claude
   only, with no Codex. Clearing depends on the hook firing; closed chats
   linger until the 2-minute TTL.
3. Orca's own agent status hooks. Not documented for this use. Rejected.

## Decided with the owner

- Ding: **once per notification**, never repeated.
  - A chat newly waiting dings once, and nothing more while its card stays.
  - The same question seen through both the Claude hook alert and the Orca
    poll dings once (whichever lands first).
  - Several chats starting to wait within 5 s share one ding.
  - No ding while the night clock shows or in quiet hours.
  - A chat that leaves waiting (answered or hidden) and later waits again
    is a new notification.
- **Readability (measured).**
  - Waveshare's drawing gives a 38.99 × 38.99 mm active area (313 ppi). The
    board sits about 75 cm from the owner.
  - At that distance: the clock 48 is about 13′, % 44 about 12′, names 36
    about 9.5′, and the 20 px reset line about 3.7′ (unreadable).
  - Chosen: **B, glance only**:
    - Soft warm grey clock (#c9c4b8), Styrene 48, with 'PM' in 24.
    - Names in Styrene 36, % in Styrene 44, bars 14 px.
    - **No reset / 'out in' line on the board**; it stays in the Mac app and
      dropdown.
    - Waiting-chat titles in Styrene 44.
    - New fonts: Styrene 36 and 44 (ASCII) and the night clock's
      digits-only ~132.
- **Mac app cleanup** (mockup: `/tmp/cm-mock/mac-device-clean.html`).
  - Remove from the Device page: Pace marker (the tick is always on), Reset
    time, Colors (fixed design) and Display sleep (folded into the night
    clock; quiet hours move to Sound).
  - Clock is Auto / 12 h / 24 h (no Off). Screensaver defaults to Off. The
    "Most recent" account menu goes from the Overview (it stays in the tray
    as "Show on device").
  - Device page groups:
    - Screen: accounts on the board, clock, night clock (style, quiet
      signals), day and night brightness.
    - Orca & Desk Status: waiting chats, Desk Status (URL, note that it
      tells the PM chat).
    - Buttons: Left / PWR / Right.
    - Clawd: silliness, face on tap, screensaver.
    - Sound: ding, quiet hours, usage-reset ding.
  - No "NEW" badges (owner: "remove the new stuff", read as the badges).
- Header clock: **Sans**, larger (superseded by B above): Styrene 48 '8:24' with 'PM' in Styrene 24 (existing fonts).
- Percentages a notch smaller: **Styrene 40** (new, full ASCII). The waiting-chat titles use the same Styrene 40 in place of the planned 36, so there is one new text font plus the night clock's digits. The waiting header uses the same small corner Clawd as the normal header.
- Bars, board and Mac app: CodexBar style.
  - Fill #C87D62 on a dark track.
  - A red pace tick #F94B4A at the expected-by-now share of the window,
    3 px wide with dark gaps.
  - **No Fable bar or strip.**
  - Line under each account: `Resets 1d 14h / out in 12h`, `limit
    reached`, or `on pace`. The runs-out estimate comes from that account's
    weekly use so far: `rate = used / elapsed`, `out in = (100 - used) /
    rate`, and `on pace` when that lands after the reset.
- Corner Clawd in the 64 px header draws at the small cell size (about 2/3),
  so every corner act (jump 30 cells, wave 21 cells) fits without clipping.
- Buttons (2.16: Left, PWR, Right):
  - **Left**: a new action, *cycle Desk Status*. Here → Phone → Away; the
    board sends a TX request and the app POSTs /set (PM chat told).
  - **Right**: a new action, *hide or night clock*. With chats waiting, it
    hides them (like a tap). Otherwise it toggles the night clock manually.
  - **PWR**: brightness, per mode. The night clock and the normal screen
    each keep their own level in NVS. Pressing cycles the current mode's
    level. The night clock gets extra-dim levels below today's lowest (64)
    and defaults to the dimmest. Holding 3 s still clears pairing.

- Night clock: **Sans** style (Styrene digits, short date in capitals), **quiet signals on**.
- Desk Status switching from the app: **same as the page**, PM-chat message included, with a note in the app.
- Build: **all at once**; flash and install once at the end.
- Final mockups: `/tmp/cm-mock/everything.html` (board `final-board.html`, night `night.html` n2 + n4, Mac `mac-*.html`, menu `menu-*.html`).

- Layout A1 with the status pill. The chat name and project take priority
  over usage. Show every waiting chat. A card clears on tap or when the chat
  no longer waits.
- The project icon is wanted. Account names are not shown on chat cards.
- Four equal rows in the Mac app's Overview. Rename accounts in the Mac app.
- Desk Status from localhost:4777.

## Codex design review (2026-12-14), adopted

- No Styrene 34-44 or 32-with-letters on the board: chat titles use a new Styrene 36 (or Tiempos 34). Separators are ASCII (` / `, `...`).
- Small text goes to 20 px (resets, project lines). The Desk Status pill uses mono 24.
- One or two chats: compact account rows grow to 64 px (names 24, % 32) and 48 px (20, 28) and stay bright.
- Header reads `N CHATS WAITING`, since blocked isn't always a question. Mini Display shows MD initials (no second Clawd).
- Four chats show four cards. Five or more show three cards and `+N more on your Mac`; all are listed on the Mac. Ordered by when each started waiting.
- A tap hides the visible chats by id. A chat re-arms only after it leaves and re-enters waiting. One ding per waiting episode, respecting quiet hours.
- Orca: one unfiltered `orca agent list --json` snapshot, filtered locally, every 15 s, plus coalesced checks on hook events, off the BLE loop, refreshed on wake.
- Transport: compact chat ids, a revision number, byte-budgeted lists. Keys must not collide (`qs` is quiet start). Icons go last, after clears and changes, and the board shows initials until an icon lands.
- Desk Status switching: note that it also tells the PM chat. Disable the current or pending choice; no blind retries; verify with a GET; show unavailable on failure.
- Dropdown: at most two chats plus `View all`. The connection line stays visible. When disconnected, only the outline fades and the dot stays.
- Prototype the tray panel early (`mac_menu.rs` is a fixed two-meter AppKit view). The rename field is a focused GPUI editor (paste, Return, Escape, 12 printable ASCII characters, no `,` or `:`).
- Reorder (addendum): `account_order` is for presentation and cycling only, never selection. GPUI `on_drag`/`on_drop` works (see `examples/drag_drop.rs`). Drag only from the handle, with a pointer preview, a placeholder and keyboard move. `ui/settings.rs` must use `Settings::accounts()`. Mark the in-use account even beyond the first four.

## Builder's calls

- Orca polling (owner asked for a light process load; one `orca agent list`
  is about 0.1 s of CPU and briefly ~70 MB):
  - Check Orca immediately on Claude hook events (a question, a prompt, a
    stop).
  - Otherwise check every 15 s, under 1 % of a core on average.
  - Pause while the Mac sleeps or Orca isn't running.
  - Desk Status over in-process HTTP every 10 s.
- No "Open in Orca" button: Orca's CLI can't focus a chat.
- The ding per new chat.
- The `+N more` row.
- The badge fallback.
- The 90 s board TTL for chat cards.
- The icon size (24 px) and RAM cache (8).
- Where the rename field sits on the Accounts page.

## Done when

- The sim shows A1 normal, 1, 2 and 3+ waiting chats, a tap, and auto-clear.
- On the board: a real Orca chat waiting shows its icon, project and name,
  and disappears when answered. Desk Status changes within 10 s of a change
  on the page.
- The Mac Overview shows four rows, and renaming an account updates the
  board.
- All tests pass, with new tests for the parsers, the layout, the polling,
  the icon encoding and the renames.
