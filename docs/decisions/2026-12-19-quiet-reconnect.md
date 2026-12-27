# Quiet reconnect while the board is away

The owner's words: the board is offline, but the app keeps changing screens, "looking, looking, reconnecting". It should check in the background.

## What was found (2026-12-19, installed 7d83979)
- With the board off, the log shows "Wi-Fi: starting saved address and Bonjour search together" every 4 s (948 times in the last 3,000 lines), "Bluetooth start" about every 35 s, and "error: Shouldn't get anything but Ok!" with most Bluetooth tries.
- Each try sets `wifi_pending` or `ble_pending`, so the Board page's connection rows switch to "Connecting…" with a spinner and back, over and over. The board name line and the menu panel may also flip, between "Looking for your board" or "Looking for device" and the offline text. Confirm everything that changes.

## Behaviour
1. **One steady offline state.** Once a reconnect attempt has failed, the board is away. The Board page says "Board is off or out of reach" and "It reconnects by itself when it's back", and every link row shows a steady "Not connected", or "Can't reach" for a saved network. No spinners, no "Connecting…", and nothing changes on screen until something real changes. The menu panel and menu bar stay steady in the same way.
2. **Background checks are invisible.** Keep retrying in the background. Show "Connecting…" only while the board has actually answered and the handshake is under way, or for 10 s after the owner presses a Reconnect or Retry button.
3. **Back off.** After a first minute of quick tries, check Wi-Fi about every 30 s and Bluetooth about every 60 s. Try at once on Mac wake, a network change, the USB cable being plugged in, a board Bonjour advert, or an owner's Retry. Usage must still reach the board within about 5 s of it coming back on the same network.
4. **Quiet logs.** Log the first failure, then one line about every 5 minutes ("still away, last tried …"), and one line when the board comes back. Find and fix the source of "Shouldn't get anything but Ok!", or log it once per outage if it's harmless.
5. **Nothing else changes:** link preference (spec 2026-12-17 part B), settings, the saved network and updates over Wi-Fi.

## Done when
- Tests cover the state model: away stays steady through background tries; "Connecting…" shows only for a real handshake or a manual retry; the back-off timing; an immediate retry on each trigger.
- Live, with the board switched off for 10 minutes and the app open on Board: dark and light captures at the start and the end are identical, with no flicker in between (a short screen recording or frame sampling), and at most about 5 log lines. Then switch the board on: usage arrives within about 5 s over Wi-Fi.
- Idle CPU while the board is away is no higher than while it is connected.
- No firmware change, no board writes. Do not install until the captures are reviewed.
