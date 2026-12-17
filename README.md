# Mini Display

A small screen on your desk for your Claude and Codex limits. It also tells you when a chat is waiting on you.

<table>
  <tr><td width="33%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/home-dark.png"><img src="docs/images/mini-display/board/home-light.png" alt="The board home screen: four accounts in a grid with percentage used, reset time and pace"></picture></td><td width="33%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/several-chats-waiting-dark.png"><img src="docs/images/mini-display/board/several-chats-waiting-light.png" alt="The board listing three chats waiting, by project and title"></picture></td><td width="33%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/night-clock-dark.png"><img src="docs/images/mini-display/board/night-clock-light.png" alt="The night clock with the date, weather, desk status and waiting chats"></picture></td></tr>
</table>

Mini Display has two parts:

- **The board:** a 480 × 480 AMOLED screen that sits next to your Mac.
- **The Mac app:** reads your usage and sends it to the board over Wi-Fi, with Bluetooth as a backup.

## On the board

- **Every account at a glance.** You see the percentage used, when it resets, and whether you will run out before then. The board shows up to four Claude and Codex accounts.
- **The header.** It shows the time, the weather and your desk status.
- **Chats waiting on you.** When Claude or Codex asks a question or needs approval, the board shows the project and the chat's title on the full screen.
- **Desk status.** Here, Phone or Away. Change it from the board, the Mac or the menu bar.
- **Night clock.** During your quiet hours the board becomes a dim clock with the weather.
- **Sound.** A short chime plays when something needs you. You choose which events make a sound.

<table>
  <tr><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/home-dark.png"><img src="docs/images/mini-display/board/home-light.png" alt="Home screen with four accounts"></picture><br><sub>Home: four accounts</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/one-account-dark.png"><img src="docs/images/mini-display/board/one-account-light.png" alt="One account filling the screen"></picture><br><sub>One account</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/account-detail-dark.png"><img src="docs/images/mini-display/board/account-detail-light.png" alt="Account detail with weekly, 5-hour and Fable limits and a 7-day graph"></picture><br><sub>Account detail</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/warning-dark.png"><img src="docs/images/mini-display/board/warning-light.png" alt="An account running out early, shown in amber"></picture><br><sub>Running out</sub></td></tr>
  <tr><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/limit-reached-dark.png"><img src="docs/images/mini-display/board/limit-reached-light.png" alt="The limit reached pill in the header"></picture><br><sub>Limit reached</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/back-dark.png"><img src="docs/images/mini-display/board/back-light.png" alt="The account is back pill in the header"></picture><br><sub>Account is back</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/one-chat-waiting-dark.png"><img src="docs/images/mini-display/board/one-chat-waiting-light.png" alt="One chat waiting, full screen"></picture><br><sub>A chat needs you</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/several-chats-waiting-dark.png"><img src="docs/images/mini-display/board/several-chats-waiting-light.png" alt="Three chats waiting"></picture><br><sub>Several chats</sub></td></tr>
  <tr><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/night-clock-dark.png"><img src="docs/images/mini-display/board/night-clock-light.png" alt="Night clock with weather and signals"></picture><br><sub>Night clock</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/mac-offline-dark.png"><img src="docs/images/mini-display/board/mac-offline-light.png" alt="Clock shown while the Mac is offline"></picture><br><sub>Mac offline</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/desk-status-picker-dark.png"><img src="docs/images/mini-display/board/desk-status-picker-light.png" alt="Desk status picker: Here, Phone, Away"></picture><br><sub>Desk status</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/setting-changed-dark.png"><img src="docs/images/mini-display/board/setting-changed-light.png" alt="A setting confirmation pill"></picture><br><sub>Setting changed</sub></td></tr>
  <tr><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/brightness-dark.png"><img src="docs/images/mini-display/board/brightness-light.png" alt="The brightness card"></picture><br><sub>Brightness</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/first-time-dark.png"><img src="docs/images/mini-display/board/first-time-light.png" alt="First start: ready to pair"></picture><br><sub>First start</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/connecting-dark.png"><img src="docs/images/mini-display/board/connecting-light.png" alt="Start-up: connecting to the Mac"></picture><br><sub>Connecting</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/reading-usage-dark.png"><img src="docs/images/mini-display/board/reading-usage-light.png" alt="Start-up: reading your usage"></picture><br><sub>Reading usage</sub></td></tr>
  <tr><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/joining-wifi-dark.png"><img src="docs/images/mini-display/board/joining-wifi-light.png" alt="Joining Wi-Fi"></picture><br><sub>Joining Wi-Fi</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/wifi-failed-dark.png"><img src="docs/images/mini-display/board/wifi-failed-light.png" alt="Could not join Wi-Fi"></picture><br><sub>Wi-Fi failed</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/install-update-dark.png"><img src="docs/images/mini-display/board/install-update-light.png" alt="Asking to install an update"></picture><br><sub>Install update</sub></td><td width="25%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/board/updating-dark.png"><img src="docs/images/mini-display/board/updating-light.png" alt="Update in progress"></picture><br><sub>Updating</sub></td></tr>
</table>

## On the Mac

<table>
  <tr>
    <td width="72%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/usage-dark.png"><img src="docs/images/mini-display/mac/usage-light.png" alt="The Mac app Usage page"></picture></td>
    <td width="28%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/menu-panel-dark.png"><img src="docs/images/mini-display/mac/menu-panel-light.png" alt="The menu bar panel: waiting chats, each account and desk status"></picture></td>
  </tr>
</table>

- **Menu bar.** It shows the percentage for the Claude and Codex accounts in use. A small dot on the mark tells you a chat is waiting, so you get no extra icon.
- **Usage.** Each account shows its pace, when it will run out and its burn rate. Spend is estimated at API prices from your local logs.
- **Waiting.** Every chat that needs you, with a button to open it in Orca.
- **Board and settings.** Wi-Fi, display, buttons, sounds, the menu bar and desk status.

<table>
  <tr><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/usage-dark.png"><img src="docs/images/mini-display/mac/usage-light.png" alt="Usage page: in-use accounts with pace, run-out and burn rate, other accounts and spend"></picture><br><sub>Usage</sub></td><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/usage-offline-dark.png"><img src="docs/images/mini-display/mac/usage-offline-light.png" alt="Usage page while offline, retrying"></picture><br><sub>Usage, offline</sub></td></tr>
  <tr><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/waiting-dark.png"><img src="docs/images/mini-display/mac/waiting-light.png" alt="Waiting page: chats that need you, with Open in Orca"></picture><br><sub>Waiting</sub></td><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/waiting-empty-dark.png"><img src="docs/images/mini-display/mac/waiting-empty-light.png" alt="Waiting page with nothing waiting"></picture><br><sub>Waiting, empty</sub></td></tr>
  <tr><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/account-detail-dark.png"><img src="docs/images/mini-display/mac/account-detail-light.png" alt="Account page: usage, limits and preferences"></picture><br><sub>Account</sub></td><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/accounts-dark.png"><img src="docs/images/mini-display/mac/accounts-light.png" alt="Accounts page"></picture><br><sub>Accounts</sub></td></tr>
  <tr><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/board-dark.png"><img src="docs/images/mini-display/mac/board-light.png" alt="Board page: connection, board software and reinstall"></picture><br><sub>Board</sub></td><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/wifi-dark.png"><img src="docs/images/mini-display/mac/wifi-light.png" alt="Change network sheet"></picture><br><sub>Wi-Fi</sub></td></tr>
  <tr><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/display-dark.png"><img src="docs/images/mini-display/mac/display-light.png" alt="Display settings: look, brightness and weather"></picture><br><sub>Display</sub></td><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/controls-dark.png"><img src="docs/images/mini-display/mac/controls-light.png" alt="Clawd and buttons settings"></picture><br><sub>Clawd & buttons</sub></td></tr>
  <tr><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/notifications-dark.png"><img src="docs/images/mini-display/mac/notifications-light.png" alt="Notifications and sounds settings"></picture><br><sub>Notifications & sounds</sub></td><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/menu-bar-dark.png"><img src="docs/images/mini-display/mac/menu-bar-light.png" alt="Menu bar settings"></picture><br><sub>Menu bar</sub></td></tr>
  <tr><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/desk-dark.png"><img src="docs/images/mini-display/mac/desk-light.png" alt="Desk status and Orca settings"></picture><br><sub>Desk & Orca</sub></td><td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/settings-dark.png"><img src="docs/images/mini-display/mac/settings-light.png" alt="General settings"></picture><br><sub>General</sub></td></tr>
</table>

<table>
  <tr>
    <td width="34%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/menu-bar-items-dark.png"><img src="docs/images/mini-display/mac/menu-bar-items-light.png" alt="The menu bar items: Claude and Codex percentages"></picture><br><sub>Menu bar</sub><br><br><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/menu-bar-items-waiting-dark.png"><img src="docs/images/mini-display/mac/menu-bar-items-waiting-light.png" alt="The menu bar items with the waiting dot on the Claude mark"></picture><br><sub>Menu bar, a chat waiting</sub></td>
    <td width="46%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/notification-dark.png"><img src="docs/images/mini-display/mac/notification-light.png" alt="A notification: Atlas / main, Review the release notes, needs approval"></picture><br><sub>Notification</sub></td>
    <td width="20%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/mini-display/mac/app-icon-dark.png"><img src="docs/images/mini-display/mac/app-icon-light.png" alt="The Mini Display app icon"></picture><br><sub>App icon</sub></td>
  </tr>
</table>

<sub>The board screens are simulator captures. All names and numbers are sample data.</sub>

## Hardware

Mini Display runs on one board, the [Waveshare ESP32-S3-Touch-AMOLED-2.16](https://www.waveshare.com/esp32-s3-touch-amoled-2.16.htm). It has a 480 × 480 AMOLED, touch, three buttons, a speaker and a battery connector.

## Build it

You need a Mac, Rust 1.88 or later, and [PlatformIO](https://platformio.org).

```bash
# Firmware: connect the board with a USB data cable
pio run -d firmware -e waveshare_amoled_216 -t upload

# Mac app
(cd desktop && cargo run --release -p mini-display-app)

# Tests
pio test -d firmware -e native
(cd desktop && cargo test --workspace --locked)
```

To try the board screens without hardware, use the simulator: `pio run -d firmware -e sim` ([simulator guide](docs/simulator.md)).

## Docs

- [User guide](docs/user-guide.md): setup, Wi-Fi, accounts, desk status and waiting chats.
- [Development](docs/development.md): builds, the simulator and releases.
- [Protocol](docs/protocol.md): the payload the Mac sends to the board.

## Credits

Mini Display started as a fork of [Clawdmeter](https://github.com/HermannBjorgvin/Clawdmeter) by Hermann Björgvin. The pace, spend and plan logic is adapted from [CodexBar](https://github.com/steipete/CodexBar) by Peter Steinberger, under the MIT License. The full credits are in [NOTICE](NOTICE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Clawd, the Claude mark and the Codex mark belong to their owners. This project is not affiliated with Anthropic or OpenAI. Clawdmeter includes Anthropic's typefaces and the Clawd artwork without a license, and this fork inherits that situation. For that reason the repository has no open-source license. Keep this in mind before you copy or fork it.
