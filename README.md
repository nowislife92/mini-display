# Mini Display

A small screen on your desk for your Claude and Codex limits. It also tells you when a chat is waiting on you.

<table>
  <tr>
    <td width="33%"><img src="docs/images/mini-display/board-home.png" alt="The board's home screen: four accounts in a grid, each with the percentage used, a bar and when it resets"></td>
    <td width="33%"><img src="docs/images/mini-display/board-chats.png" alt="The board showing five chats waiting, the three newest listed by project and title"></td>
    <td width="33%"><img src="docs/images/mini-display/board-night.png" alt="The board's night clock with the date, the weather, desk status and the number of waiting chats"></td>
  </tr>
</table>

Mini Display has two parts:

- **The board:** a 480 × 480 AMOLED screen that sits next to your Mac.
- **The Mac app:** reads your usage and sends it to the board over Wi-Fi, with Bluetooth as a backup.

## On the board

- **Every account at a glance.** You see the percentage used, when it resets, and when you will run out at your current pace. The board shows up to four Claude and Codex accounts.
- **Chats waiting on you.** When Claude or Codex asks a question or finishes, the board shows the project and the chat's title on the full screen.
- **Desk status.** Here, Phone or Away. Change it from the board, the Mac or the menu bar.
- **Night clock.** During your quiet hours the board becomes a dim clock with the weather. The limits come back when the quiet hours end.
- **Sound.** A short chime plays when a chat needs you. You can set the volume or turn it off.

## On the Mac

<table>
  <tr>
    <td width="70%"><img src="docs/images/mini-display/app-usage.png" alt="The Mac app's Usage page: four accounts with pace and reset times, and Claude and Codex spend"></td>
    <td width="30%"><img src="docs/images/mini-display/menu-bar.png" alt="The menu bar panel: the waiting chat, each account's usage and the desk status"></td>
  </tr>
</table>

- **Menu bar.** It shows the percentage of the account in use. A small dot tells you a chat is waiting, so you get no extra icon.
- **Usage.** Each account shows its pace, and Fable has its own weekly bar. Spend is estimated at API prices, from your local logs.
- **Waiting.** This page lists every chat waiting on you.
- **Board.** Wi-Fi, brightness, sounds, the night clock and firmware updates.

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
