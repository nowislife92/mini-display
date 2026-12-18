# Settings that survive a restart, and board updates over Wi-Fi

The owner's words: device settings like brightness must persist after a restart; allow pushing updates over Wi-Fi; settings like Wi-Fi keep changing and not persisting.

## What was found (2026-12-17, installed 2.9.7)
- Two unexpected board restarts were USB resets (reason 11) from another tool opening the port.
- The owner's brightness mode is 0, Match Mac. The Mac sent `"mac": null`, because `display_light::step()` reads only a built-in display and the owner uses an external monitor. The board then falls back to daylight: step 8 by day, 4 at night.
- In modes 0 and 1 a brightness press on the board is only `AutoBrightness::override_level`. It is never saved or sent to the Mac, it is lost on restart, and it is cleared when day turns to night.
- The saved network did not change: `wifi.json` dates from Dec 15 and the board rejoined with it both times. What changed was the link. After each restart the app went to USB, then to Wi-Fi about 4 s later, with Bluetooth reconnecting as well.

## A. Settings persist
1. A brightness press on the board is a setting. In mode 0 or 1 it switches the board to Manual at that level, saves both, and tells the Mac, which saves `brightness_mode = 2` and the level. It stays until the owner changes it.
2. At night the night step keeps its own saved value, as now.
3. Match Mac is offered only when the Mac can read its display. Otherwise show it disabled with "This monitor doesn't share its brightness." If the saved mode is 0 and there is no reading, keep the last level shown, do not jump to daylight, and do not rewrite the saved mode.
4. Last change wins. A setting changed on the board while the Mac is away must not be overwritten on reconnect. Save a "changed here, not yet acknowledged" mark with the value, send it before accepting the Mac's value for that setting, and clear it on acknowledgement. This covers every setting the board itself can change.
5. Audit every setting the board or the app can change: brightness, volume, sounds, look, clock format, weather options, display sleep, screensaver, buttons, knocks, quiet hours and night signals (night style has no effect today, so it is not saved), account order and the saved network. For each one, list where it is saved and prove that it survives a software restart, a USB reset and a full power-off, with the Mac app both running and quit. Fix any that fail. Write flash only when a value changes.
6. The manual night-clock toggle and the desk status are state, not settings. Leave them as they are.

## B. The connection stays put
1. When Wi-Fi is set up, it is the shown and preferred link. Use USB only if Wi-Fi has not authenticated within 5 s or is lost. A short USB or Bluetooth handover must not change the connection text or show a notice.
2. The saved network and key are replaced only by a completed "Change network", and removed only by "Forget", an explicit Unpair (the confirmation says so) or a factory reset. Losing a Bluetooth bond is not an unpair. Never by a restart, a failed join, an update or a reconnect. Add tests.
3. After a restart, rejoin with the saved network with no action from the owner.

## C. Updates over Wi-Fi
1. Carry the existing update protocol over the encrypted owner Wi-Fi session, with frames sized for Wi-Fi. Keep the checks already there: board type, size, SHA-256, the inactive slot, and rollback if the new version does not come back and take a payload from the owner's Mac.
2. Only the paired owner session may start one. No open port, no password, nothing accepted before authentication. The confirmation is in the Mac app. Skip the tap on the board for Wi-Fi only; Bluetooth keeps it.
3. Refuse to start below 30% battery without power, and say so.
4. Never automatic. The Board page shows "Update over Wi-Fi" when the bundled board version is newer, with progress, time left and a plain error. The board uses its existing full-screen update view. USB stays as the fallback.
5. If Wi-Fi drops, the running version keeps running. Allow a retry. Do not fall back to a slow Bluetooth transfer without asking.
6. An update keeps every setting in A, the network and the pairing.
7. Developer command: the app binary can push a given board image over the same session to the paired board, so later builds do not need the cable. Same checks, and it refuses a version that does not start with `mini-`.

## D. Done when
- Firmware and Mac tests cover all of the above, including a drop at 50%, a wrong hash, a wrong board type, a power cut during the transfer (simulated) and a rollback.
- Live on the Mini Display: the audit table in A5; ten restarts with the same network and brightness; two complete updates over Wi-Fi with the cable unplugged, one each way between two test builds; and one interrupted transfer that leaves the old version running.
- Captures: the Board page (available, updating, failed, done), the Display page with Match Mac unavailable, and the board's update screen. Hide Wi-Fi names.
