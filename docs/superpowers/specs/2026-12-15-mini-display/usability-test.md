# Mini Display: full usability test

Run end to end on the real AMOLED 2.16 and the installed Mac app after every
build round that touches the UI. Nothing is "done" until each line has a
result: **Pass**, **Fail (what happened)** or **Blocked (why)**, with a
capture. The board is captured with `capturing-device-screenshots`, the Mac
window with Orca computer use, and the menu bar with `screencapture`.

The **Who** column says who does each step:
- **C**: Codex;
- **Cl**: Claude, independently, after Codex;
- **O**: the owner (needs hands on the board).

## 0. Clean start
| # | Step | Expect | Who |
|---|---|---|---|
| 0.1 | Factory reset the board from the app (USB) | Confirm sheet with the exact copy. Board restarts into "Ready to pair", and the app shows the pairing guide | C, Cl |
| 0.2 | Pair again from the app | Start-up sequence: draw, connect, read, fade to home. No old frame at any point | C, Cl |
| 0.3 | Tap the screen repeatedly during 0.2 | No Clawd reaction until home has faded in | O |

## 1. Links (§19, §20)
| # | Step | Expect | Who |
|---|---|---|---|
| 1.1 | Set up Wi-Fi: scan list, pick, password | Board joins; Board page Wi-Fi row "Connected", In use; board footer "Over Wi-Fi" | O types the password; Cl watches |
| 1.2 | Wrong password | Plain error in the sheet, nothing half-saved | C |
| 1.3 | USB cable into the Mac | USB shows Connected within 5 s. Wi-Fi remains In use while healthy. With Wi-Fi unavailable, USB takes over from Bluetooth | C, Cl |
| 1.4 | Unplug USB | Wi-Fi stays In use without a gap. Repeat with Wi-Fi unavailable to verify Bluetooth fallback | C, Cl |
| 1.5 | Turn Bluetooth off on the Mac | Still updating over Wi-Fi; Bluetooth row Not connected | C, Cl |
| 1.6 | Turn off Wi-Fi on the Mac (Bluetooth on) | In use moves to Bluetooth within 20 s; Wi-Fi row "Can't reach" (amber) | C, Cl |
| 1.7 | All three off | Summary "Not connected"; board shows the time only | C |
| 1.8 | Board on a wall charger in another room | Usage keeps updating over Wi-Fi | O |
| 1.9 | Mac sleeps, then wakes | Board shows the Mac away, then reconnects within 10 s of wake | C, Cl |
| 1.10 | Restart the Mac app | Same link comes back; no stale "connected" | C, Cl |
| 1.11 | Cold boot ×3 with Wi-Fi saved (§25) | Usage on the board within 4 s of start-up ending; every link starts at once; timings logged | C |
| 1.12 | Mac wake ×3 (§25) | Usage within 5 s; timings logged | C, Cl |

## 2. Board home and touch (§15, D1, §21)
| # | Step | Expect | Who |
|---|---|---|---|
| 2.1 | Tap each of the 4 tiles, in every rotation | The detail of *that* account; the trace line names it | O + C trace |
| 2.2 | Tap a gap between tiles or the header | Nothing opens | O |
| 2.3 | 3-account and 2-account layouts | Taps still hit the right account | C (sim + board) |
| 2.4 | Detail: tap to close; wait 15 s | Closes both ways | O |
| 2.5 | Knocks: 10 knocks at 1/s and at 2/s | Cycles reliably without slamming | O |
| 2.6 | Type: F2 sizes, no Fable line, no white line under the bars | Matches `bigger-type.html` | Cl |
| 2.7 | Capture start-up, home, detail, chat, night and overlays with perf | At least 30 fps. No frame exceeds 50 ms. Save timing logs and rapid captures | C |
| 2.8 | Swipe down on detail and waiting chats | A slow short pull springs back. A flick or a pull over 25% dismisses. Upward overscroll is damped | O, C (replay) |

## 3. Board events: only new screens (§5, §10, §21)
| # | Step | Expect | Who |
|---|---|---|---|
| 3.1 | A chat starts waiting | New pop-up; no old frame, even for one refresh (record video or rapid captures) | C, Cl |
| 3.2 | Alert (hook alert) | New alert, dismiss by tap, `{"dismiss":true}` reaches the app | C, O |
| 3.3 | An account comes back | "Back" alert | C |
| 3.4 | Account switch | Name and tiles update cleanly | C |
| 3.5 | Link lost, then back | Time-only screen, then home | C |
| 3.6 | Night clock and quiet hours | Night screen, brightness | C |
| 3.7 | Reinstall over USB from the app | Progress, done, board back on the same version; no freeze | C, Cl |
| 3.8 | Reinstall with the port held by another process | "USB port is busy" message; board never left frozen | C |
| 3.9 | Factory reset over Bluetooth | On-board "Tap to confirm"; an untapped ask does nothing after 30 s | C, O |
| 3.10 | Left+Right held 10 s | Factory reset confirm on the board | O |

## 4. Mac app, every page (§18, §22)
| # | Step | Expect | Who |
|---|---|---|---|
| 4.1 | Usage: waiting chats, In use (Claude + Codex), other accounts, spend | Matches `polish/index.html`; numbers agree with the board | Cl |
| 4.2 | Every account opens Account detail; back; Rename; live-updates chip and buttons | All work; no stale toggles | Cl |
| 4.3 | Accounts: list, Add account, "which accounts are in use" | Works; no switches or paths on the list | Cl |
| 4.4 | Board: every control changes the board within 2 s (appearance, big number, clock, brightness modes and sliders, night, Clawd, buttons, knocks, sounds with ▶) | Board reflects each one | Cl + board capture |
| 4.5 | Settings: every row (general, menu bar, notifications, Orca, about) | Saves; survives an app restart | Cl |
| 4.6 | Resize the window to its minimum and maximum | Nothing clips or overlaps | Cl |
| 4.7 | Light and dark mode on the Mac | Both correct | Cl |
| 4.8 | Keyboard: Tab through every page, Esc closes sheets | Works | Cl |
| 4.9 | Grep and binary check: no old pages, no "Clawdmeter" visible to the user | Clean | C |

## 5. Menu bar (§18, §23)
| # | Step | Expect | Who |
|---|---|---|---|
| 5.1 | Items on a dark and a light wallpaper, light and dark mode | Same colour as the system items and CodexBar (pixel check); no tint ever | C, Cl |
| 5.2 | % left matches the panel and the board | Same numbers | Cl |
| 5.3 | Click the Claude item, then the Codex item | That row is highlighted in place; nothing reorders | Cl |
| 5.4 | Click the plain mark | No highlight | Cl |
| 5.5 | Panel: refresh, settings, quit, Open Mini Display, Desk status | Each works | Cl |

## 6. Notifications and sounds (§11, §12)
| # | Step | Expect | Who |
|---|---|---|---|
| 6.1 | Running out (80%, 95%, on pace), An account is back, Chats waiting | One banner each, plain copy, no duplicates | C |
| 6.2 | Board sounds: each event plays its chosen sound; quiet hours mute | Correct | O listens |

## 7. Recovery and robustness
| # | Step | Expect | Who |
|---|---|---|---|
| 7.1 | Pull power mid-update | Board rolls back and boots | C |
| 7.2 | Router reboot | Wi-Fi rejoins by itself | C |
| 7.3 | Two hours of normal use | No crash, no leak, no stuck screen; serial log clean | C |

## Report
- One table per section with the results.
- The captures, in `/tmp/mini-display-proof/usability/`.
- Every Fail becomes a fix and a re-test before the round is called done.
- The owner gets a short list of the steps that need their hands (marked O).
