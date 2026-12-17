# The owner's picks (15 Dec 2026): the checklist the design file is held to

Tick a line only after the picked drawing has been laid beside the file's frame and measured (the PM's rule). All ticked on 15 Dec 2026: check.mjs reads zero, the controller looked at every frame in both modes, and an independent review passed every line (its three partials and other findings were fixed in the next round).

## Board

- [x] **Dark** is the shipped default, and **Light** is a setting on the board (Board page → Screen → Appearance). Night mode is always dark.
- [x] **Type (§15, F2):** tile name 24, % 52, both status lines at 20, bar 7. **No Fable line on tiles.** Detail (D1): % 96, reset 26, labelled bars at 22, a 7-day line with an end dot.
- [x] **Home is H3:** four tiles showing **% left**. Each tile has the name and in-use dot, a big % at 48, and an emptying bar with a pace tick. Under it: "Resets …" and "Out in …" in amber, or "Won't run out". At the limit: "Back in …" and "Limit reached" in red, with a spent bar.
- [x] **Clawd** sits in the header and never crosses the status pill.
- [x] **"Home, one account"** uses the Account-detail layout under the header (shown to the owner before it's final).
- [x] **Home warning:** the tile's % and run-out line turn amber.
- [x] **Account detail** (a tap on a tile): the big %, the reset time, "Out in", the weekly and Fable bars, a 7-day line, and "Tap to go back".
- [x] **Back alert:** a pill over the header reading "<Account> is back", with that tile at 100%.
- [x] **N1, no link for 2 minutes:** the time, the date and "Mac is offline". Nothing else.
- [x] **T1 Brightness:** a black card low on the screen over a dimmed home, with a big number and 10 steps. No tile half-showing.
- [x] **T2 Setting changed:** a pill with a check over the header, never covering the tiles.
- [x] **T3 Desk status picker:** Here / Phone / Away at 44, with an orange dot on the current one and a progress line. "Knock to change · saves in N s".
- [x] **C1 One chat:** who's asking at 28, the title at 48 wrapping to two lines, and a 72 icon.
- [x] **C2 Several chats:** 3 rows and "+N more on your Mac". **One title size for every row**, the largest that fits all of them.
- [x] **W1 Joining Wi-Fi** and **Couldn't join Wi-Fi.**
- [x] **Start-up (§13):**
  - S1 Boot: the logo draws clockwise from just under the dot (down, along the bottom, up, across), the dot fills in, then the name rises. The last frame is exactly the logo.
  - S2 Ready to pair.
  - S3 Connecting to your Mac.
  - S4 Reading your usage ("–", never 0).
  - S5 Install the update?
  - S6 Updating.
  - No Clawdmeter screen anywhere.

## Logo

- [x] **A2:** a black tile with a white mark. The square is centred, and the dot sits on the corner cutting into the frame.
- [x] **Dot D2:** r 8.5, knock-out r 13.5 (gap 5). Frame rect 28,28 44 × 44, rx 11, stroke 7.
- [x] **Menu bar mark:** the mark alone as a template image.

## Mac app

- [x] **Appearance:** Follow Mac / Light / Dark, separate from the board's. Default Follow Mac.
- [x] **Window: 1020 × 720.** Content scrolls, and the whole-length version is drawn beside it.
- [x] **The streamlined four pages:** Usage, Board, Accounts, Settings. No theme picker, no shortcut editor, no Flash page.
- [x] **Usage** is the CodexBar-merged page:
  - no waiting chats any more: they moved to the Waiting page (§46);
  - the accounts, with pace lines ("8% over pace · out in …") and the Fable bar;
  - "Max 20x" with **no renewal date**;
  - spend for all accounts at API prices, with the chart split by account.
- [x] **Usage offline:** an amber status line, "Offline · trying again in 10 s", the last numbers kept, and "Last updated".
- [x] **Board page:**
  - Connection (Wi-Fi first, Bluetooth as backup).
  - Screen: Appearance Dark/Light, Big number % left/% used, Brightness day/night with 10 steps, Clock, Night clock, "When your Mac is off or asleep".
  - Clawd: Energy, "Big face when idle".
  - Buttons and knocks, as simple menus.
  - **Sound: three pickers with ▶.** "A chat is waiting" = Strike, "An account is back" = Rise, "Running out" = Fall. Plus quiet hours.
  - Board software: Update, Reinstall over USB, Forget this board.
- [x] **Wi-Fi sheet:** the network and password, "2.4 GHz only" and "Send to board".
- [x] **Accounts:** an "Instant updates" switch per account, "Same as Orca / Most recent", and the Orca switches.
- [x] **Settings:**
  - General: Appearance, Open at login, Chime on this Mac.
  - **Menu bar (§14):** "The account in use" (on); "Also show" with a tick box, mark, name, label and drag for each account; "Number" % left / % used; a preview.
  - Updates and Help.
- [x] **Menu bar items:** MB-A (in use only, no label), MB-B (one of each kind, no labels), MB-C (all four, labels shown).
- [x] **Menu panel (MB2):** all accounts stacked with no tabs, the chat card, spend totals, desk status.
- [x] **Notifications:** project first (§46 N1): title, subtitle, body. "Atlas / main" / "Fix the login screen" / "Claude asked a question · waiting 1 min"; "Work" / "Runs out in 10h 49m" (the same moment as the board); "Side project" / "Is back".
- [x] **Words:** plain everyday words (the app2.html words table). No "Clawdmeter" anywhere.
- [x] **Sample data:** made-up names (Work, Side project, Client, Codex; Atlas / main, Docs, Orbit / app) and round figures.

## Added after the first full check (15 Dec 2026)

- [x] **One start-up sequence (§16):** the logo draws, holds and connects in place (dot breathing, status line, footer), and fades into home. First time, it reads "Ready to pair" on the same screen. Minimum 2.5 s.
- [x] **Automatic brightness (§17):** "Brightness: Follow my Mac / Sunrise and sunset / Manual" on the Board page, default Follow my Mac.

## Added on 16 Dec 2026 (design review fixes, §46, §46a and the newer board finals)

- [x] **Several chats waiting:** the head counts every chat ("5 chats waiting" over three rows and "+2 more"), and "+2 more on your Mac" starts at the chat names' left edge.
- [x] **Usage offline:** no count in the sidebar.
- [x] **Spend sample adds up:** this window (Dec 9 to Dec 16) is $1,900 + $200 = $2,100, the same as "Last 7 days"; 30 days is $6,300 + $800 = $7,100 (Today $120).
- [x] **One moment, one time:** Work runs out in 10h 49m on the board, the Usage page, the menu panel and the notification.
- [x] **Words never on Faint:** board `Text/Faint` and app `Text/Mute` hold only marks, rules, dots and icons; their words moved to `Text/Dim`.
- [x] **Joining Wi-Fi:** the J is not clipped; its flat top is Styrene B's, and the line box clears it by 5.6 px.
- [x] **Waiting page (§46 W1):** first in the sidebar with an orange count while chats wait; a row per chat ("project / branch · what happened", the title, Open in Orca, Hide); "Nothing waiting." when empty. Usage no longer lists chats.
- [x] **Project-first notifications (§46 N1):** project and branch, then the chat title, then what happened and how long, with the project's icon at the right.
- [x] **Menu bar waiting dot (§46a):** a 4 pt filled dot with a 1.25 pt clear ring at the top-right of the Claude or Codex mark; no third item, no count.
- [x] **Limit reached pill:** the Back pill with a small `State/Bad` dot where the check sits: "Client limit reached".
- [x] **Night clock with signals:** one centred stack: "12:58" with "PM" on its baseline 6 px after; the date 12 px below; the weather ("41° · tonight 29°" with a cloud) 28 px below; the signals ("● Phone" in its desk colour, 24 px, "● 3 chats waiting" with an orange dot) 16 px below. The plain Night clock stays beside it.
