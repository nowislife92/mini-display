# User guide

You need the [supported board](../README.md#hardware), a USB data cable, a
Mac, and Claude Code or Codex signed in to an account that reports usage
limits.

## Install

There is no ready-made download yet: [build it](../README.md#build-it) from
source. When there is a [release](https://github.com/nowislife92/mini-display/releases),
download `mini-display-<version>-macos-arm64.dmg` (Apple silicon), open it and
drag **Mini Display** to **Applications**. It is not signed with a publisher
certificate, so macOS blocks the first launch: open **System Settings →
Privacy & Security**, click **Open Anyway**, then allow Bluetooth.

Mini Display lives in the menu bar. Click an item there for the panel, and
choose **Open Mini Display** for the window.

## Set up the board

1. **Pair.** Turn the board on and keep it near the Mac. It says **Ready to
   pair** while it has no owner. Choose **Pair your board** on the **Board**
   page, or connect **Mini Display** in System Settings → Bluetooth.
2. **Add Wi-Fi.** On the Board page choose **Set up Wi-Fi…**, pick your
   network and type its password. This works over Bluetooth or a USB cable.
   The board uses the 2.4 GHz band.
3. **Watch it connect.** The Board page shows each link and marks the one **In
   use**. Wi-Fi comes first. A USB cable takes over when Wi-Fi is away, and
   Bluetooth when both are.

A paired board that can't reach the Mac keeps trying. After 20 seconds without
word (two minutes when it has just started) it shows the time, or your last usage if you choose **Keep last usage** under
**Display**.

## Accounts

The **Accounts** page lists the accounts you follow. **Add account** takes:

- **Claude Code**: its settings folder, usually `~/.claude`.
- **Codex**: the folder with `auth.json`, usually `~/.codex`.
- **GitHub Copilot**: your GitHub CLI sign-in. Copilot shows on this Mac only.

Click an account to see its
details, give it a name on this Mac and a shorter one on the board (up to 12
letters), or remove it. Removing an account leaves its files alone.

**In use** is the account a dot marks on the board. For Claude, choose **Same
as Orca**, **Most recent** (the account whose usage rose last) or one account
to keep.

### Live updates

Live updates tell the board the moment a chat starts, finishes or needs you.
Turn them on for each Claude account from its page. Mini Display shows the
lines it adds to that account's `settings.json` before it writes them, and
keeps your original as `settings.json.bak`. Usage works without them.

The local event log holds times, event kinds and session numbers. An alert also
keeps its short message, or the first question Claude asked, because the board
shows it. Your prompts are never written to the log.

## On the board

| Home | Waiting chats | Account | Night clock |
| --- | --- | --- | --- |
| ![Home](images/mini-display/board/home-dark.png) | ![Waiting chats](images/mini-display/board/several-chats-waiting-dark.png) | ![Account](images/mini-display/board/account-detail-dark.png) | ![Night clock](images/mini-display/board/night-clock-dark.png) |

- **Home** shows up to four accounts, each with its percentage, its reset and
  its pace. The tick on a bar is where you would be at an even pace. Amber
  means you would run out before the reset, red means the limit is reached, and
  two dashes mean there is no current reading.
- **Tap an account** for its limits and the last seven days. Tap again, swipe
  down or wait 15 seconds to go back.
- **Waiting chats** fill the screen until you answer or hide them.
- **Notices** show in the header for four seconds when an account comes back or
  reaches its limit.
- **Night clock** shows a dim clock while your Mac is locked or its display
  sleeps, with your desk status, the weather and the chats waiting.
- **Clawd** sits in the corner and reacts to your work. Tap him for his big
  face.

### Buttons and knocks

Choose what the three buttons do under **Board → Clawd & buttons**:
Brightness, Next account, Desk status, Hide chats / night, or Nothing.

Knock on the case to open the desk status picker. Knock again, or touch a
choice, to move between Here, Phone and Away. It saves five seconds
after the last change.
One knock on its own changes nothing. Turn knocks off, or make them more
sensitive, on the same page.

Two holds always work:

- **Power button, about 3 seconds, then let go**: clears the pairing.
- **Left and right buttons together, 10 seconds**: asks to reset the board to
  factory settings.

## On the Mac

- **Menu bar.** One item for each kind in use, your Claude account and Codex.
  A dot on its mark means a chat is waiting. Under **Menu bar** you can keep
  more accounts there, change their short labels and choose used or left.
- **Panel.** Desk status, waiting chats, every account, and buttons to refresh,
  mute sounds, open settings and quit. The shortcut to open it from any app is
  under **General**.
- **Waiting.** Every Orca chat that needs you. Open it in Orca or hide it.
- **Usage.** Pace, run-out time and burn rate for each account. Spend is an
  estimate at API prices, counted from the logs on this Mac.
- **Board.** Connection, board software, and the settings below.
- **General.** Appearance, open at login, the panel shortcut, the activity log
  and **Reset Mac settings**.

### Display

Light or dark, used or left, 12 or 24 hours, brightness, weather, the night
clock and what the board shows when your Mac is away. Brightness follows your
Mac, the sun or the levels you set.

The board gets its forecast from Open-Meteo over Wi-Fi every 15 minutes. Use
this Mac's approximate location or choose a city.

### Notifications and sounds

Choose what tells you, on the Mac and as a sound: running out (at 80%, at 95%
and when you are on pace to run out), limit reached, an account that is back, a
chat waiting, an agent's question and the weather. Choose which accounts warn
you, pick a sound for each event and play it before you decide. Sounds can play
on the board, the Mac or both.

**Quiet hours** silence both every night. To silence them now, click the
speaker in the menu bar panel: for an hour, until 8 in the morning, or until
you turn sounds back on.

### Desk status and Orca

Desk status (Here, Phone or Away) comes from the Desk Status page, by default
at `http://localhost:4777`. Change it from the board, the panel or the window. A
change looks faded until the page confirms it. Waiting chats come from the Orca
app. Turn either off under **Desk & Orca**.

## Updates

The Mac app carries the matching board software. When the board is behind, the
Board page says **Update available**. Choose **Update over Wi-Fi** and keep the
board on and the Mac awake until it restarts. The board needs USB power or at
least 30% battery.

An update that stops partway leaves the old software in place. New software
that can't reach the Mac is undone by itself, and the old version comes back.

If the board won't start or connect, plug it into the Mac and choose
**Reinstall…**. Pairing, Wi-Fi and settings stay.

## If something is wrong

- **Board is off or out of reach.** Mini Display keeps trying by itself.
  **Try again** next to the network starts a check at once. Look at the board's
  power and that both are on the same network.
- **USB says "In use by another app".** Quit the other app that has the port
  open, such as a serial monitor or the original Clawdmeter app.
- **The board won't pair.** Remove **Mini Display** in System Settings →
  Bluetooth, hold the board's power button for about three seconds, let go, and
  pair again.
- **Usage is old.** The app keeps the last reading and says how old it is. Open
  **Accounts** for a sign-in problem. "Usage paused by Anthropic until …" means
  the server asked for a pause.
- **Chats don't show up.** Check that Orca is running and that **Show waiting
  chats** is on under Desk & Orca. Live updates only make them show sooner.
- **Anything else.** Open **General → Activity log**. Read it before you share
  it.

**Forget this board** clears its pairing and Wi-Fi. **Reset to factory
settings** also clears its own settings. The installed software stays in both.

## How usage is read

Mini Display reads the sign-in that Claude Code or Codex already keeps. It
never renews a sign-in and never starts a 5-hour session.

- **While a 5-hour session is running**, it has Claude Code send one very short
  message and reads the limits that come with the answer.
- **Otherwise** it asks the provider's usage page, which sends no message.
- **Codex** is read the same way the Codex app reads it. If that doesn't
  answer, the newest record in the Codex logs stands in, if it is under an hour
  old.

| Situation | How often |
| --- | --- |
| You send a prompt | at once, then every 3 minutes while it works |
| A turn ends | about 10 seconds later |
| Quiet for less than 10 minutes, or no live updates | every 5 minutes |
| Quiet for longer | every 15 minutes |
| Other accounts | every 10 minutes |
| No 5-hour session running | every 12 minutes |

An account is not checked twice within two minutes unless you press Refresh.
Failed checks are retried later and later, and a failed check never counts as
0%.

## Files and settings

Everything is in `~/.config/mini-display/`. The app saves your choices in
`config`, one `key = value` on each line. It keeps your comments and any key it
doesn't know, and it reads the file again every few seconds. Nearly all of it
can be set in the window. These can't:

| Key | Default | What it does |
| --- | --- | --- |
| `claude_path` | found by itself | Where Claude Code is, if it isn't found |
| `account_order` | as added | The accounts' order on the board and in the app: their folders, separated by commas |
| `menu_order` | same | The order in the menu bar |
| `poll_interval` | automatic | Seconds between checks while you work (at least 120) |
| `heartbeat_interval` | `60` | Seconds between repeats of the last reading to the board |
| `alert_on` | `permission, question, elicitation` | What alerts the board; add `idle` for a waiting prompt |
| `attention_anim` | `2m` | How long Clawd waves for an alert: `off`, `10s`, `30s` or `2m` |
| `display_sleep` | `off` | Turns the panel dark: `quiet` in quiet hours, `computer` when the Mac is gone |
| `night_signals` | `on` | Desk status and waiting chats under the night clock |
| `keep_awake` | `off` | Keeps the Mac awake with the lid closed: `1h`, `3h`, `7h`, `claude` (until Claude stops working) or `on` |

`keep_awake` lets go at 20% battery. A closed Mac that stays awake gets warm, so
don't put it in a bag.

## Command line

The program is inside the app:
`/Applications/Mini Display.app/Contents/MacOS/mini-display`.

| Command | What it does |
| --- | --- |
| (none) | Runs the menu bar app |
| `--window [page]` | Opens the window on `waiting`, `overview`, `device`, `accounts` or `settings` |
| `--once` | Reads usage once and prints what the board would get |
| `--daemon` | Runs without a menu bar item or window |
| `--ports`, `--info PORT` | Lists USB boards, or asks one for its version |
| `--board-software` | Shows the board software inside this app |
| `preview-sound N` | Plays sound 1 to 9 |
| `wifi-update IMAGE.bin mini-X.Y.Z` | Installs your own build over Wi-Fi |

`--help` lists the rest. `MINI_DISPLAY_LOG=debug` writes a more detailed log.
