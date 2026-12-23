# User guide

You need a supported board, a USB data cable, Bluetooth, and Claude Code
installed and signed in to an account that reports usage limits.
See the [supported boards](../README.md#supported-boards).

## Installation

Download the installer for your OS from the [latest release](https://github.com/HermannBjorgvin/Clawdmeter/releases/latest).
The macOS and Windows packages are not signed with a publisher certificate.

| OS | File | Install |
| --- | --- | --- |
| macOS | `clawdmeter-<version>-macos-universal.dmg` | Open it and drag **Mini Display** to **Applications**. The first launch is blocked: open **System Settings → Privacy & Security**, click **Open Anyway**, then allow Bluetooth access. |
| Windows | `clawdmeter-<version>-windows-x86_64.msi` | Run it. If SmartScreen stops it, click **More info → Run anyway**. Installs for your user only (no admin) with a Start Menu entry; newer versions upgrade in place. |
| Debian, Ubuntu | `clawdmeter_<version>_amd64.deb` | `sudo apt install ./clawdmeter_<version>_amd64.deb` |
| Other Linux | `clawdmeter-<version>-x86_64.AppImage` | `chmod +x clawdmeter-*.AppImage` and run it. Keep it in one place: Start at login opens the file. The Claude Code hooks run a copy of its binary in `~/.config/mini-display/appimage/`, renewed when the AppImage changes. |
| NixOS, Nix | — | `nix run github:HermannBjorgvin/Clawdmeter`, or see [Nix](#nix). |

Portable archives (`.tar.gz` for Linux and macOS, `.zip` for Windows) are on
the same release if you'd rather not install anything.

On Linux, Bluetooth needs BlueZ and a D-Bus session, and GPUI needs working
Vulkan drivers. The tray needs a StatusNotifierItem host; GNOME needs the
AppIndicator extension.

### Nix

The flake builds the app for `x86_64-linux` and `aarch64-linux`. To keep it
installed on NixOS or with home-manager, add the flake as an input and the
package to your packages:

```nix
# flake.nix
inputs.clawdmeter.url = "github:HermannBjorgvin/Clawdmeter";

# NixOS module
environment.systemPackages = [ inputs.clawdmeter.packages.${pkgs.stdenv.hostPlatform.system}.default ];
# or home-manager
home.packages = [ inputs.clawdmeter.packages.${pkgs.stdenv.hostPlatform.system}.default ];
```

Vulkan comes from the system (`hardware.graphics.enable = true`) and
Bluetooth from `hardware.bluetooth.enable = true`. The app writes its own
`/nix/store` path into the Claude Code hooks and the autostart entry, so
reinstall the hooks from the **Hooks** page and toggle **Start at login** after
an upgrade. `nix develop` gives a shell with Rust, PlatformIO and the Linux
libraries.

Launch Mini Display to open setup. It stays in the tray or macOS menu bar.
Its menu shows what the device shows: the link, the account, and each usage
meter with its reset countdown (one **Spend** meter on a spend-capped
account). On macOS the top of the menu draws them as on
the device, with Clawd and the bars (and the pace marker when it's on), and
**Show usage in the menu bar** in Settings puts the higher of the session
and weekly percentages beside the icon. The reload button in the corner of
the macOS menu checks usage now and keeps the menu open while it does; it's
dimmed while a check can't run yet (its tooltip says when it can). The
bottom row has **Open Mini Display** and, on the right, an update icon with an
orange dot while a newer release is out (it opens **Update** to install the
new app first, then **Flash** for the board's firmware; skip the app's
release and it stays hidden until the next one), a speaker
that turns the chime on this computer on or off (the bell switch at the
foot of the Overview), Settings, and a power icon that quits.
The board's own alert chime isn't in the tray menu: switch it with **Alert
chime** on the Device page. On Linux and Windows the menu lists **Refresh
usage** (greyed out, saying when it can check again, until a check can run),
**Chime on this computer** (checked while the Overview's switch is on;
clicking it flips that switch), **Open Mini Display**, **Settings…**,
**Update Mini Display to v…** or **Update firmware to v…** and **Quit
Mini Display** instead, with the same conditions. Every platform's menu also
has the **Keep awake with the lid closed** submenu
([below](#keep-awake-with-the-lid-closed)). With the pace marker on,
their usage rows end with the marker's verdict: *on pace*, *ahead of pace*
or *at the limit*.
Without a tray, it uses a window; closing that window quits the app.
You can skip setup and return through **Run setup again** in Settings.

## Install firmware

Connect the board over USB and follow setup, or open **Flash**. The app
identifies the chip, asks you to choose a board when needed, downloads the
matching firmware, and verifies its checksum before writing. Check the
board selection before starting. Keep the cable connected during the write.

A firmware update preserves Bluetooth pairing. If the board already runs
the latest release, you can continue without writing it again. On Linux,
the flasher reports serial-port permission problems and how to resolve them.

![Choose a board](../desktop/docs/screenshots/flash-identify.png)

For a browser-based flash, download the board's merged `<env>-<version>.bin`
from the release. In Chrome or Edge, open [Espressif's web flasher](https://espressif.github.io/esptool-js/),
connect the board, select the image at address `0x0`, and choose **Program**.
The web flasher does not check that the image matches the chip on your board.
Pick the image for your exact board. For example, the S3 and C6 ePaper-1.54
boards look alike but need different images.

### Update over Bluetooth

Once a board runs firmware that supports it, later updates need no cable.
With the board connected over Bluetooth, open **Flash** (or follow the
update notice in the tray or on the Overview): the page leads with **Update
over Bluetooth**, naming the board, the version it runs and the latest
release, with connecting a USB cable as the other way. Choose **Update to
…**, then **Install**. The board asks first ("Update firmware?"): tap its
screen, or press one of its buttons twice, within 30 seconds. If it goes
unanswered, wait half a minute before trying again. The app then sends
the firmware over the existing Bluetooth link, the board shows a progress
screen, checks the firmware, and restarts into it; the app then confirms the
new version once the board reconnects. Expect a minute or a few, depending
on the computer's Bluetooth. Pairing and settings are kept.

- The **Device** page shows **Updates over Bluetooth** next to the
  connection for a board that takes them; its **Update firmware** button
  opens Flash.
- The first firmware with Bluetooth updates has to be installed over USB.
  Until then the Flash page says so under the USB prompt.
- Boards with 4 MB of flash (the Sunton ESP32-2432S024C and ESP32-2432S028R,
  and the non-touch Waveshare ESP32-C6-LCD-1.47) have no room for a second
  copy of the firmware and update over USB only.
- The RGB-panel boards (Waveshare ESP32-S3-Touch-LCD-4, LCD-2.1 and LCD-2.8C,
  the 4848S040 and the SenseCap Indicator D1L) update over USB only for now:
  writing flash pauses their screen refresh, and a Bluetooth update hasn't
  been tested on one yet.
- Keep the board on and near the computer. If the transfer stops partway
  (the link drops, you choose **Cancel**, or the board loses power), the
  board keeps the firmware it had.
- The new firmware is kept once the board has reconnected to your computer
  and taken the app's first update (or a minute after reconnecting). If it
  can't get that far, turn the board off and on: it goes back to the
  previous firmware. A USB flash always works as a fallback.
- Only the computer the board is paired with can start an update, only with
  firmware built for that board, and only after someone allows it on the
  board itself. Nothing is installed without that tap or press.

## Pair over Bluetooth

Pair **Mini Display** in your computer's Bluetooth settings. It appears as a
keyboard during pairing.

- Linux: use the desktop Bluetooth settings, or run `bluetoothctl`, then
  `scan on`, `pair <MAC>`, and `trust <MAC>`.
- macOS: System Settings → Bluetooth → **Connect** next to Mini Display.
- Windows: Settings → Bluetooth & devices → Add device → Bluetooth → Mini Display.

For normal operation, the app looks for an OS-known Mini Display rather than
connecting to arbitrary nearby devices. On boards with a software-controlled
PWR button, hold it for about 3 seconds, then release to clear the device's
Bluetooth bonds. The LCD-4's PWR key resets the board; it does not clear pairing.

## Hooks and privacy

Open **Hooks**, select the accounts to update, and review the changes to
`settings.json` before saving. Changes Claude Code makes to the file while
the review is open are kept. The first time a file is changed, the original
is saved as `settings.json.bak`; later changes keep that backup. Other hooks
remain in place. On macOS, move Mini Display to Applications before setting up
hooks or Start at login; on Windows, extract it from the zip first.

Hooks let Clawd react to activity and show alerts. The local event log
contains timestamps, event types, and session IDs. Alerts also store the
notification message or the first question from `AskUserQuestion`, which
is sent to the device. Prompt text and full tool-call payloads are not
written to the event log.

Usage meters work without hooks. Use **Send a test alert** to check the
app-to-device alert path; it does not test whether Claude Code invoked a hook.

## Start at login

Enable **Settings → Start at login** to launch the tray app when you sign in.
The app uses XDG autostart on Linux, a LaunchAgent on macOS, and a user Run
entry on Windows.

## Keep awake with the lid closed

Pick how long under **Keep awake with the lid closed** in the tray menu
and the laptop stays awake when you close its lid, so Claude Code keeps
working and the device keeps getting its numbers. It also holds off the
sleep that follows a stretch with no input. The submenu's title shows the
choice, and what is left of it: *Keep awake with the lid closed: For 3
hours (2 h 41 min left)*.

| Choice | Stays awake |
| --- | --- |
| **Off** | Not at all. The default. |
| **For 1 hour**, **For 3 hours**, **For 7 hours** | Until that long after you picked it. |
| **Until Claude stops working** | Until Claude has shown no sign of working for 30 minutes. |
| **Forever** | Until you pick **Off**. |

When a timed choice or **Until Claude stops working** runs out, the choice
goes back to **Off**, so nothing keeps the laptop awake again until you
pick something. If the lid is shut at that moment, a Linux laptop or a Mac
goes to sleep at once; a Windows laptop sleeps at its own **Sleep after**
time.

The choice is kept across restarts (`keep_awake` in the config file, and a
timed choice's end in `keep_awake_until`): a restart before the end
carries on with what is left, and one after it finds the choice off. It
works in the tray app only, not with `--daemon`.

**Until Claude stops working** goes by what the app already knows; it asks
Anthropic for nothing extra. Signs of work, on any of your Claude accounts
(Codex accounts don't count):

- With the Claude Code hooks installed: a prompt you send or a tool Claude
  runs. A turn that is still running (a prompt Claude hasn't finished
  answering) counts as work for up to 10 minutes after its last event, so
  a long tool call isn't taken for idle. One tool call that runs for more
  than 40 minutes with nothing else happening does end the hold, and with
  several sessions at once, one of them finishing can hide another's
  running turn; pick a timer for those.
- With or without the hooks: your usage going up between two readings.
  This is the only sign without the hooks, and it is slow (the app reads
  usage every few minutes) and counts work on the account from anywhere,
  not just this computer. The app's own usage check sends a tiny message
  while your 5-hour window runs, so one point of a rise is put down to
  each such check: only usage that goes up by more than a point between
  two checks counts. Steady, light work, and most work on a large plan,
  doesn't show. Install the hooks, or pick a timer, if that is you.

The 30 minutes start when you pick the choice (picking it again starts
them over), or when the app starts with it already picked, so it always
gives Claude half an hour to begin. After the first idle minute the title
shows the count: *(Claude idle 12 min)*. A failed reading of your usage is
no sign either way.

A closed laptop that stays awake keeps drawing power and making heat, so
don't put it in a bag while a choice is on. To keep it from running flat,
whatever the choice:

- Plugged in, it stays awake for as long as the choice lasts.
- On battery, it stays awake down to a 20% charge. At 20% the app lets go
  and the laptop sleeps as usual; it holds again at 25%, or when you plug
  it in. The title then reads *(paused, battery at 18%)*. A timer keeps
  running while it is paused. On Windows a laptop whose lid is already
  shut sleeps at its own **Sleep after** time rather than at once.
- A charger too weak to keep up counts as on battery while the battery
  reports that it is draining (Linux and macOS; Windows doesn't say).
- On battery with a charge that can't be read, it doesn't hold: *(paused on
  battery)*.

Picking **Off**, a choice running out, quitting the app, logging out and
shutting down all put the computer back as it was. What that means differs by system:

| System | What the app does | If the app is killed or crashes |
| --- | --- | --- |
| Linux | Takes a systemd-logind lock on the lid switch, and asks GNOME, KDE or Xfce not to suspend when idle. No setting is changed. | The system drops both when the app's process ends. |
| Windows | Sets your power plan's **When I close the lid** to *Do nothing* (plugged in and on battery) and its on-battery **Sleep after** to *Never*, after saving the old values in `keep-awake-restore.json` in the state folder. No admin rights are needed. | A small guard process the app starts while it holds puts the saved values back within moments. A value you changed yourself in the meantime is left alone. |
| macOS | Sets a flag in the kernel that stops the lid from sleeping the Mac. No admin rights are needed and no setting is written to disk. | The same guard clears the flag. |

If the guard dies with the app (a power cut, or both ended at once), the
change stays until Mini Display next starts: on Windows the laptop then
doesn't sleep on battery, lid open or shut, and on macOS the lid doesn't
sleep the Mac until it restarts. Start Mini Display once to put it right.

Things to know:

- **KDE Plasma** decides about the lid itself and ignores every such lock.
  The title reads *(on Plasma, also set the lid to Do nothing)*: set
  **System Settings → Power Management → When laptop lid closed** to *Do
  nothing* yourself. The app still holds off idle sleep.
- **macOS** support is experimental, and the title says so. The flag is
  not a documented part of macOS: on some Macs it is reported to have no
  effect, and macOS may clear it when the power source changes, so a Mac
  can still go to sleep when you plug or unplug it with the lid shut.
  Another keep-awake app that uses the same flag and Mini Display will clear
  each other's.
- **Windows:** if your organisation's policy sets the lid action, the title
  reads *(unavailable)* and nothing is changed. If you switch power plans
  while a choice is on, the old plan is put back and the new one edited.
  If something else sets the lid action back while a choice is on (a
  vendor's power tool, a reset of the power plans, you in Control Panel),
  the app leaves that value alone, then and when the choice ends, and the
  title reads *(not holding: the lid setting was changed elsewhere)*, with
  *while plugged in* or *on battery* when only one of the two was changed.
  Some laptops with Modern Standby are reported to enter standby on a lid
  close whatever the lid action says; on those this may not be enough,
  above all on battery.
- *(can't confirm it is holding)* means the app couldn't check its hold
  for about a minute. It keeps the hold rather than risk putting a closed
  laptop to sleep, and the note goes when a check works again.
- *(unavailable)* means the system refused; `daemon.log` says why, and the
  app tries again by itself.
- With no tray (GNOME without the AppIndicator extension), set
  `keep_awake` in the config file: `1h`, `3h`, `7h`, `claude` or `on`
  (Forever). A timed value starts when the app reads it.

## On the device

| Meters | Show | Screensaver | Attention |
| --- | --- | --- | --- |
| ![Meters](../screenshots/director/01-home-meters.png) | ![Show](../screenshots/director/06-show-scene.png) | ![Screensaver](../screenshots/director/15-screensaver-face.png) | ![Attention](../screenshots/director/20-attention-waves.png) |
| Session and weekly usage | After sustained activity | After a quiet stretch | A session needs an answer |

**Animation silliness** on the Device page sets how lively Clawd is. **No-nonsense**
keeps him still in his corner: no shows, no screensaver, no idle acts or
reactions, and the status line changes its word once a minute with a still
spinner. Taps (unless **Face on tap** is off) and alerts still get their reaction. **Some-nonsense** (the
default) is the behaviour described here. **All-nonsense** earns shows
sooner, on lighter work, and has him act up far more often. A line under
the slider says what the chosen level does. **Attention animation** sets how
long he points and waves when Claude needs you (off, 10 or 30 seconds, or 2
minutes, the default); the alert itself stays up until you tap it either
way. The device remembers these settings across restarts.

**Pace marker** puts a thin line on the session and weekly bars at how far
into each window you are: 3 hours before the session resets, 40% of it has
gone, so the line sits at 40%. The bar is green while usage is at or behind
the line, amber when it's ahead, and red at the limit. Off (the default),
the bars go amber at 50% and red at 80%. A bar with no reset time yet keeps
those colours, and spend-capped accounts are unchanged.

**Reset time** sets how the meters say when usage resets: the countdown
("Resets in 4h 16m", the default), the time ("Resets at 4:40pm", or
"Resets Thu 9:00pm" a day or more out), or both ("Resets 4h 16m (4:40pm)").
It follows the **Clock**'s 12 or 24 hours, or this computer's while the
clock is off. On a board whose cards are too narrow for a line with both, it
shows the time alone, and the countdown where even the time doesn't fit.

**Appearance** on the Board page sets a light or dark display. Its default
is Dark. Use **Number on the board** to choose remaining or used capacity.
The Mac has its own Appearance control in Settings. Choose Follow Mac,
Light or Dark. Night mode keeps its dim clock in either palette.

Accounts with no 5-hour limit, such as Ultra (formerly Max 20x) once
Anthropic has verified the account, show only the **Weekly** meter on the
device, the Overview page and the tray. Mini Display goes by what the usage
server reports, not by the plan's name: an Ultra account that isn't verified
yet still has a temporary 5-hour limit and keeps the Session meter until the
limit goes. For these accounts the reset chime and Clawd's fresh-window jump
mark the weekly reset. Firmware older than this change keeps showing the
session as not started; update it from the Flash page.

Accounts with a Fable weekly limit get a purple strip at the left end of
the **Weekly** bar, on the device, the Overview page and the macOS tray
menu. Fable's limit is half the weekly limit, so the strip grows to the middle of the
bar as Fable is used: when it reaches the middle, Fable is used up for the
week, while the rest of the bar still shows the overall weekly usage. Its
right end is straight; it never runs past the weekly fill, and it fills
all of it when Fable is all you used (within a point and a half, since the
two numbers are rounded separately). On the device it waits until the fill
is wider than its rounded ends. While you work through a 5-hour window the
quick usage check rarely reports Fable, so the strip can trail the weekly
fill until the next full usage reading, near the end of that window at the
latest. With no Fable reading yet there's no strip. The e-paper board
doesn't draw it.

**Several accounts.** With more than one account on the Accounts page, the
device shows one at a time. By default it's the most recent account: the
one whose usage increased most recently (weekly usage, on an account with no
5-hour limit). To keep one account on the device, pick it in the drop-down
at the top right of the Overview, or under **Show on device** in the tray
menu (its title names the current choice); the device switches within a couple of seconds and stays on it. Pick
**Most recent** to go back. With a single account neither shows. A
board button set to **Next account** (see Buttons) steps through the same
choices as the drop-down: **Most recent**, then each account, round again
(an account that can't be read is passed over). When the account on the
device changes, the board names it on its status line for a few seconds, as
`Auto: ~/.claude` for the most recent account, and every now and then it
shows the name there instead of one of its words, so a glance tells you
whose numbers they are. Boards with the minimal display don't, and with a
single account nothing changes. While the
chosen account can't be read (not checked yet, its last three checks
failed, or a Codex account's sign-in has ended), the device shows the automatic choice
instead, and goes back to the chosen account once it reads. A switch
between Claude accounts doesn't read as a reset or as heavy use on the
board. Firmware older than this change can still take the drop for a reset
and play the reset chime, and so can a board told about two folders whose
names end in the same 22 characters.

**Codex accounts (a trial).** With the Codex CLI signed in to ChatGPT, its
folder (`~/.codex`, or `$CODEX_HOME`) is picked up as an account on its own;
the Accounts page's **Add account folder…** takes other Codex folders too (a
folder with an `auth.json` is Codex, anything else Claude Code). A Codex
account is shown once its own usage rises and stays until another account's
does; until then a Claude account comes first, whatever the percentages
(the Overview's drop-down picks one yourself). The
device then draws white bars with a **Codex** pill and, on a weekly-only plan
such as the $100 Pro plan, a **Resets expire** card: the count of reset
credits still held beside a ticket, and each one's expiry date, soonest
first and highlighted (up to six on the largest panels; past that, "+N
more"). The Overview shows the same card, the macOS menu-bar panel a row of
up to four dates under the meter, and the Linux and Windows tray menus one
line, such as "3 resets · next expires Nov 30". Clawd stays as he is: his
reactions follow Claude Code's hooks, and Codex numbers don't touch his mood
or the reset chime. With no Codex folder, nothing about Codex is polled or
shown beyond the trial note on the Accounts page.

The device boots to the meters. Clawd performs his shows right on them,
in front of the panels. Tap a show or the screensaver to send him back to
his seat.
Tap the meters to bring Clawd's face up to the glass; tap again to send him
back. **Face on tap** on the Device page turns that off, and **Screensaver**
sets how long the device sits quiet before his face comes up on its own
(Off, 2, 5, 10 or 30 minutes). A tap that wakes a sleeping panel only wakes it.

On battery the panel goes dark after 30 minutes with no sign of you; plugged
in it stays lit. **Display sleep** on the Device page can darken it plugged in
too:

- **Quiet hours**: dark between two times of day (23:00 to 07:00 unless you
  pick others), whatever the computer and its sessions are doing. Prompts and
  alerts don't light it, and the chimes stay silent. The device counts the
  hours down itself, so they hold while the computer is off; after a restart
  of the device they start once the app has connected, and after a clock
  change (daylight saving) they are an hour off until it does.
- **With computer**: dark once the Bluetooth link to the computer has been
  down for 2 minutes, lit again when it reconnects. The device doesn't detect
  the computer sleeping: it goes by the link, which drops when the computer
  sleeps, is switched off, turns Bluetooth off or goes out of range. A
  computer that stays awake and connected keeps the panel lit.

Either way a touch or a button lights the panel for 30 seconds. E-paper
boards keep their picture and ignore the setting.

The device names what the session is waiting for in one short line:
**Question for you**, **Permission needed!**, **Waiting for you!** (an idle
prompt) or **MCP request!**. The test alert says **Mini Display test alert**.

A tap or the device's two-minute timeout dismisses the alert on the device
and tells the app to clear it from the tray too. Answering also clears the
alert through hooks. Uncleared app alerts expire after 2 minutes too; test
alerts expire after 30 seconds. C6 boards show the message without the
full-size Clawd. Optional alert and reset chimes work on boards with an implemented audio output; boards with a speaker also ding once when they start. Boards with a plain on/off buzzer (LCD-4 V4.0, LCD-2.1, LCD-2.8C) can't play the ding: they beep three times instead, and once when they start.
Boards with the **minimal display** capability keep the meters and a still
Clawd, with no animated scenes. This is a board capability, not a user setting.
C6 boards have no room for the full-size Clawd: their shows are acts in his
corner seat.

The status line rotates through Claude Code's whimsical thinking verbs when
all is well. It shows **Waiting** without a connection, **No data** before a
reading, and **Stale** when the retained reading is old. The verbs are a
healthy-status indicator, not a report of an active model request. While
connected but waiting for fresh data, the status alternates with **Listening**. Minimal display uses fixed status text.

If updates stop, the meters dim (on the e-paper board they stay black and
the status line says **Stale**). The last reading is retained rather than
replaced with zero. See [Clawd's director](clawd-director.md) for timing
and character rules.

### Mini Display

The board can show four account tiles. Touch one for the reset time, the
limits available for that account and its last seven days of local activity.
Touch again to return or wait 15 seconds. With one configured account the
same detail stays under the clock. After two minutes without an update,
the offline clock replaces the account data.

- **Header**: the time, and a Desk Status pill (Here, Phone or Away) from
  your Desk Status page (`desk_url`, by default `http://localhost:4777`).
  A change you make shows faded until the page confirms it.
- **Account tiles** follow the order on the Accounts page. Drag a handle
  to reorder accounts. Click a name to rename it. A dot marks the account
  in use. Amber indicates a projected run-out, and red shows a limit.
  An unread account displays two dashes.
- **Waiting chats**: Orca chats waiting on you take the whole screen until
  they're answered or hidden: one chat big in the middle (its icon, who's
  asking, the chat's name), several as a list of up to three with "+N more"
  under them. Who's asking is the project and worktree (a folder context's
  own name). Names shrink to fit rather than being cut. A new
  one dings once (chats starting within 5 seconds of each other, or of a
  Claude Code alert, share the ding). Nothing dings in the quiet hours or
  while the night clock shows. **Hide** on the Overview, the menu bar or the
  board's hide button clears a chat until it waits again.
- **Night clock**: while this computer is locked (or its display sleeps),
  the board shows a large clock, dim, drifting a few pixels so it doesn't
  burn in. With **Quiet signals** on it adds Desk Status and the number of
  chats waiting underneath. The hide button with no chats showing turns it
  on or off by hand until the next lock or unlock.
- **Brightness**: the day and the night clock each keep their own level;
  PWR changes the one showing.
- **Tap the casing** (the 2.16, with its accelerometer) to pick Desk
  Status: the first tap shows the status as it is, each further tap moves it
  on (Here, Phone, Away), and a bar along the bottom counts down three
  seconds from the last tap. Then only a change goes out, once, as with the
  app's buttons (so your PM chat hears once); a lone tap or a full loop sends
  nothing. Taps are ignored while Desk Status isn't answering, right after a
  touch or button press, while the board's chime plays, and while a speaker
  under the board is playing. Over USB, `taps on` prints what it makes of
  each knock (to tune it to your desk), `imu` the accelerometer's reading, and
  `tap` taps once.
- **A Claude Code question** with no chat card for it (Orca off or down, or
  another session) shows as a banner over the header; tap it to dismiss.

On macOS the menu bar follows the account in use in Orca, even when you
pin a different one to the board. Choose **Settings → Menu bar** to add
accounts, drag them into order or switch between the percentage remaining
and the percentage used. A short label appears only when two visible
accounts share a provider. Clear a custom label to restore the initials
or X for Codex. An exhausted account shows when it comes back. A dash
means there is no current reading.

Click any item to open the same panel with Desk Status, waiting chats and
usage. When there are no items, the Mini Display icon keeps the menu
available. Linux and Windows have a **Desk Status** submenu.

### Connecting the 2.16 board

The logo draws once at power on. **Ready to pair** means the board has
no saved owner. A paired board shows the connection it is trying and,
after two minutes without the Mac, the offline clock if enabled.
**Reading your usage** shows placeholders until the first reading arrives.
The update confirmation shows the version currently installed. Tap to
install or let the countdown expire to skip.

### Buttons

Choose Brightness, Next account, Desk Status, Hide chats / night or Nothing.
Old key and media shortcuts become Nothing. The Desk Status button and a
knock on the casing open the same picker. Knock again to cycle Here, Phone
and Away. Wait three seconds to save. A single knock leaves the status alone.

### Sounds

Choose sound numbers in the config file. Run the app executable with
the arguments preview-sound and a number from 1 through 8 to hear a
sample on the Mac and the connected board. Night and quiet hours silence
previews too.

### Wi-Fi

Pair over Bluetooth first. With the tray app connected, run the bundled
executable with the arguments shown below. Supply the password through
standard input. The example uses a US Eastern time zone.

    "/Applications/Mini Display.app/Contents/MacOS/clawdmeter" wifi-setup "Network name" "EST5EDT,M3.2.0,M11.1.0"

Use the same executable with the single argument wifi-forget to remove
the network. Mini Display prefers Wi-Fi while authenticated. Bluetooth
stays available if Wi-Fi drops.

## Settings and files

On Linux and macOS, config and state live in `~/.config/mini-display/`.
On Windows, they live in `%LOCALAPPDATA%\Mini Display\`.
The config file is `~/.config/mini-display/config` on Linux and macOS, or
`%LOCALAPPDATA%\Mini Display\config` on Windows. It uses `key = value` lines. The app reloads it every few
seconds and preserves comments and unknown keys when saving.

| Key | Default | Effect |
| --- | --- | --- |
| `config_dirs` | `~/.claude` | Comma-separated Claude Code config folders. Unless `device_account` names one, the app selects the account whose usage increased most recently (session usage, or weekly usage on an account with no 5-hour limit); before any rise, the one with the highest percentage. `CLAUDE_CONFIG_DIR` supplies the default when this key is absent. |
| `reset_chime` | `off` | Play a chime or buzzer on devices with supported hardware, when the session usage resets. The older `chime` key still works. |
| `alert_chime` | `off` | Play a chime or buzzer on devices with supported hardware, when Claude needs you. The older `beep` key still works. |
| `desktop_chime` | `off` | Play the same chime on this computer when Claude needs you. Follows `alert_on`. |
| `keep_awake` | `off` | Keep this computer awake with the lid closed, down to a 20% charge on battery, and for how long: `off`, `1h`, `3h`, `7h`, `claude` (until Claude stops working) or `on` (Forever). The tray menu's **Keep awake with the lid closed** submenu; see [above](#keep-awake-with-the-lid-closed). The tray app only. |
| `keep_awake_until` | unset | When a `1h`, `3h` or `7h` choice ends, as unix seconds. The app writes it with the choice; a time already past switches `keep_awake` off, and one further off than the choice lasts starts the choice over from now. Under any other choice the app removes the key. |
| `clock` | `off` | `auto`, `12`, or `24` replaces the device's Usage title with a clock. |
| `liveliness` | `3` | How lively Clawd is, `1` (No-nonsense) to `5` (All-nonsense). Set with **Animation silliness** on the Device page. |
| `attention_anim` | `2m` | How long Clawd points and waves for an alert: `off`, `10s`, `30s` or `2m`. The alert itself is unchanged. Set with **Attention animation** on the Device page. |
| `pace_marker` | `off` | `on` marks the elapsed share of each usage window on the device's bars and colours them by pace. Not on the Device page any more; board v2 always draws its pace tick. |
| `reset_time` | `countdown` | How the device's reset lines read: `countdown`, `time` (the time of the reset) or `both`. Not on the Device page any more (board v2 has no reset lines). |
| `screensaver` | `10m` | How long the device sits quiet before Clawd's face covers the meters: `2m`, `5m`, `10m`, `30m`, or `off` for never. Set with **Screensaver** on the Device page. |
| `tap_face` | `on` | `off` stops a tap on the meters from bringing Clawd's face up. Set with **Face on tap** on the Device page. |
| `display_sleep` | `off` | When the device's panel goes dark on its own while plugged in: `quiet` through the quiet hours, `computer` while the Bluetooth link to the computer is down (it is asleep, off or out of range). Not on the Device page any more; set it here. |
| `quiet_from`, `quiet_to` | `23:00`, `07:00` | The quiet hours of `display_sleep = quiet`, 24-hour `HH:MM` in this computer's time; they run past midnight when `quiet_to` is the earlier, and the same time for both means never. Also the ding's quiet hours (`quiet_sound`), set with **Quiet hours** under Sound on the Device page. |
| menu_in_use | on | Include the active account once, even if it is also selected below. |
| menu_also | empty | Additional profile folders, separated by commas. |
| menu_order | account order | Folders in menu bar order. |
| menu_labels | initials | Short labels in the same format as account_labels. |
| menu_used | off | Show percent used in the menu bar. |
| theme | dark | Board appearance. Choose dark or light. |
| app_appearance | system | Follow the Mac, or choose light or dark. |
| percent_used | off | Display used capacity instead of remaining capacity. |
| offline_clock | on | Show the offline clock after two minutes. |
| sound_chat, sound_back, sound_warning | 1, 2, 3 | Use 0 for silence or 1–8 for Strike, Rise, Fall, Pluck, Glass, Double tap, Knock and Chord. |
| `codex_dirs` | `~/.codex` when signed in | Comma-separated Codex folders (a trial). Absent: the Codex CLI's folder (`$CODEX_HOME`, else `~/.codex`) when it has an `auth.json`; empty: none. |
| `device_account` | `auto` | The account the device shows: one of the `config_dirs` or `codex_dirs` folders, or `auto` (the same as no key) for the account whose usage increased most recently. A folder that isn't listed is ignored, and while the chosen account can't be read (not checked yet, its last three checks failed, or a Codex account's sign-in has ended) the device shows the automatic choice. Set with the drop-down at the top of the Overview or the tray's **Show on device** menu; removing the account from the Accounts page clears it. |
| `poll_interval` | automatic | Override working and no-hooks polling intervals, in seconds. The scheduler enforces at least 120 seconds per account. Quiet and other-account schedules still apply. |
| `heartbeat_interval` | `60` | Resend cached readings between usage checks. This does not fetch usage. Keep the default unless diagnosing the connection. |
| `claude_path` | found on `PATH` | Full path to the Claude Code executable, if detection fails. |
| `update_check` | `on` | Check for firmware and app releases every 6 hours (an hour after a check that couldn't reach GitHub). |
| `skipped_update` | unset | The app release you chose to skip, such as `v2.5.0`. The sidebar stops mentioning it; a later release is announced again. |
| `skipped_firmware` | unset | The firmware release you skipped on the Overview, such as `v2.5.0`. The Overview and the Flash item stop mentioning it; the Device page and the tray menu still offer it, and a later release is announced again. |
| `alert_on` | `permission, question, elicitation` | Which waits alert on the device and tray: `permission`, `question`, `idle`, `elicitation` (MCP input), or `none`. Set on the Hooks page. Other notification types follow `permission`. |
| `release_repo` | `HermannBjorgvin/Clawdmeter` | GitHub repository used for firmware releases. |
| `onboarding_done` | unset | `true` after setup is finished or skipped. |
| `account_labels` | unset | The account cards' names, comma-separated `Name: folder` pairs, e.g. `Personal: ~/.claude, Codex: ~/.codex`. Keyed by folder, so adding or removing an account never moves a name; an account without one shows its folder's name. At most 12 characters show. |
| `account_order` | unset | The accounts' order on the board and in the app, comma-separated folders. Folders not listed follow in their usual order. Only the order changes; which account the board follows doesn't. Set by dragging rows on the Accounts page. |
| `board_accounts` | unset | `menu` shows the menu bar's accounts on the board (never Copilot). Unset shows all but `board_hidden`, at most four. |
| `board_hidden` | empty | Folders kept off the board, separated by commas. Their warnings stay on the Mac. |
| `orca_chats` | `on` | Board v2: Orca chats waiting on you on the board, the Overview and the menu bar. Needs the Orca app's CLI. |
| `desk_status` | `on` | Board v2: the Desk Status pill and switcher. |
| `desk_url` | `http://localhost:4777` | Where the Desk Status page answers: `GET /state`, `POST /set` with `state=here|phone|away`. |
| `night_clock` | `on` | Board v2: the night clock while this computer is locked. |
| `night_style` | `sans` | The night clock's look: `sans`, `serif` or `warm`. |
| `night_signals` | `on` | Desk Status and the chats waiting under the night clock. |
| `brightness_day`, `brightness_night` | `2`, `0` | Board v2: the brightness level, 0 (dimmest) to 3, for the day screen and for the night clock. PWR on the board saves them here too. |
| `quiet_sound` | `on` with `display_sleep = quiet`, else `off` | No ding (chats, alerts, the reset chime) during the quiet hours. Set with **Quiet hours** under Sound on the Device page. |
| `device_layout` | `all` | `all`: on firmware that supports it, every account as a card at once, the one in use marked with a dot. `one`: one account at a time. |


The tray app writes `daemon.log` in the state folder and keeps the previous
run as `daemon.log.1`. **Settings** links to the log and config file.

### Refresh timing

Two sources are used per account:

- **While the account's 5-hour session is running**, Mini Display has Claude
  Code send one short Haiku message (no tools, hooks, MCP servers or saved
  session) and reads the usage from its rate-limit headers.
- **Otherwise**, it asks Claude's usage endpoint
  (`api.anthropic.com/api/oauth/usage`) with the sign-in Claude Code already
  stored (the macOS Keychain, or `.credentials.json` in the account folder).
  Mini Display only reads that token; it never refreshes it. When it has
  expired or is refused, Mini Display runs `claude -p /usage` instead, which
  renews it and sends no message. A rate-limited answer pauses that
  account's checks until exactly when the server says, across restarts and
  whatever asks (Refresh now included), because asking during the pause
  makes it longer; the app shows "Usage paused by Anthropic until HH:MM".
  Other misses retry after 10, 20, then 30 minutes. Without any readable
  sign-in it falls back to `claude -p /usage`.

Sending a message starts a session when none is running, so the message is
only sent while a session is known to be running: its last known reset is
more than 5 minutes away, or your own prompt or tool use in that account
started one (the hooks tell which account a session belongs to). When a
session ends with no activity since, the device shows it as not started
without asking at all.

With a session running, the shown account is checked after a prompt, every 3
minutes while working, and about 10 seconds after a turn stops. Checks fall
to every 5 minutes during the first 10 quiet minutes, then every 15 minutes.
Without hooks, checks run every 5 minutes. Other accounts are checked every
10 minutes. With no session known to be running, `/usage` checks each account
every 12 minutes.

Claude Code is found through `claude_path`, then `PATH` and the usual install
folders, then the copy the Claude desktop app downloads for itself (the newest
version under its `claude-code` folder: `~/.config/Claude/claude-code` on
Linux, verified; `~/Library/Application Support/Claude/claude-code` on macOS
and `%APPDATA%\Claude\claude-code` on Windows, from the desktop app's code).
Settings → Advanced and the Accounts page say which one is in use. Without
Claude Code, usage still updates every 12 minutes from the usage endpoint.

A Codex account is read from the endpoint the Codex CLI uses
(`chatgpt.com/backend-api/wham/usage`) with the sign-in in its `auth.json`,
which Mini Display only reads and never refreshes: an expired or refused one is
no data until Codex renews it (the account drops off the device meanwhile). The reset credits' expiry dates come
from one more read-only call the CLI makes, at most hourly. When the
endpoint doesn't answer (it is slow, so the wait is 30 seconds), the newest
usage record in the CLI's session logs stands in, but only one under an hour
old, newer than the endpoint's last answer, and whose window hasn't reset
since. The shown Codex account is checked every
5 minutes, others every 10; a rate-limited answer pauses it ("Usage paused by
OpenAI until HH:MM").

Every trigger, including manual refresh, respects a two-minute minimum gap
and any retry delay. Transient failures delay retries by 10, 20, then 30
minutes. A failed check never becomes a zero reading. Heartbeats stop once
the selected reading is stale, allowing the device to show the loss of fresh data.

### Command line

```text
clawdmeter                      Run the tray app
clawdmeter --daemon             Run without a tray or window
clawdmeter --once               Read usage once and print the payload; no Bluetooth
clawdmeter --window [PAGE]       Open overview, device, flash, accounts, hooks, settings, update, or setup
clawdmeter --ports              List attached Espressif USB ports
clawdmeter --info PORT          Read the board and firmware version over USB
clawdmeter hook MODE [event]    Handle a Claude Code hook: alert, clear, or event
```

`CLAWDMETER_LOG=debug` enables debug logs. `CLAWDMETER_NO_TRAY=1` uses a
window instead of a tray icon. `CLAWDMETER_BLE_ADDRESS` selects the paired
device address to try first.

## Connection help

- **Board is off or out of reach:** Mini Display keeps checking in the
  background. On the Mac, **Try again** next to a saved Wi-Fi network
  starts a check immediately. **Connecting…** appears for up to ten seconds
  after a manual retry, or while a responding board finishes connecting.
- **No tray icon on Linux:** check that your desktop has a StatusNotifierItem
  host. GNOME needs the AppIndicator extension. Set `CLAWDMETER_NO_TRAY=1`
  to use a window instead.
- **Cannot write firmware:** check the USB data cable and follow the Flash
  page's serial-port permission instructions.
- **A Bluetooth update stops or doesn't start:** keep the board close to the
  computer and check that Mini Display is running in the menu bar or tray (the
  update goes over its link), then retry. A USB flash always works.
- **Cannot reconnect:** check pairing in your OS's Bluetooth settings.
  On the LCD-4, hold the pairing hint on the touchscreen for five seconds
  to clear pairing; its PWR key is a hardware reset.
- **Usage stops updating:** check Accounts for a login problem or retry
  delay. Manual refresh respects the same delay; see [refresh timing](#refresh-timing).
  Settings links to the log file.

If you used a bash or Python daemon, follow the
[replacement steps](daemon-parity.md#replacing-a-legacy-daemon).
