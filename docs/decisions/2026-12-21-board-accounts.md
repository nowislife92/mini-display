# Choose which accounts the board shows

The owner wants to decide in the app which accounts are on the board: a box per account, or follow the Mac menu bar. They approved offering both, starting on Choose with every current account ticked.

## Approaches
- **Both modes in one setting (picked).** Covers both ideas; Mac app only.
- Boxes only: no way to follow the menu bar.
- Follow only: ties two choices together that may need to stay apart.

## Settings page
Board > Display, a new first group, "Accounts", above "Look":
- Row "Show on the board", segmented: "Same as menu bar" | "Choose". Default Choose.
- **Choose:** one row per folder account in `accounts_in_order()`: provider mark, Mac name, toggle. The last one on can't be turned off. With four on, the others are disabled and the group says "The board fits four accounts". Copilot isn't listed.
- **Same as menu bar:** no toggles. The row's sub text says "Changes when your menu bar does", with a "Menu bar settings…" button like the one on Account detail.
- One dim line in both modes: "Accounts that aren't on the board warn you on this Mac only."
- The small board preview must show the same accounts, in the same order and layout, as the board. Today it takes the first four of the snapshot.

## Behaviour
1. **Config.** Two new keys: `board_accounts = menu` (absent = choose), and `board_hidden`, a folder list (absent = none). Defaults stay out of the file. Storing the hidden ones means a new account appears by itself while there is room. Removing an account removes it from `board_hidden`. Switching modes keeps the ticks.
2. **One selection function in core**, used by the usage list, the `md` rows, alerts, the preview and, for Same as menu bar, the menu bar itself. Move the selection out of `tray/menubar.rs`; don't write a second copy.
3. **Choose is exact.** Never swap a hidden account in because it is in use. With more than four accounts left visible, today's rule (keep the in-use ones) applies only among the visible ones, and the toggles show the four really on the board.
4. **Same as menu bar** is the automatic in-use accounts plus the "Always show" ones, without Copilot, at most four with the in-use ones kept. If that leaves none, show the Claude account in use, or else the first account. The menu bar's own contents must not change.
5. **Order** stays `account_order` in both modes, so tiles don't jump around.
6. **Layouts** are the board's existing ones: 1 = detail, 2 and 3 = full-width rows, 4 = grid. A change reaches the board within one or two ticks without a reconnect. Rows and list must agree before an alert goes out (the index and name check already exists).
7. **Usage frame and header.** The legacy usage frame, stale state and the Next account button must not bring a hidden account onto the screen. State in the report how each behaves with one, two and four shown.
8. `device_layout = one` keeps working as it does now.
9. **Hidden accounts** keep polling and stay in the app, menu panel, history, Mac banners and Mac sounds. They can't alert on the board, because the firmware rejects an alert for an account it isn't showing.

## Limits
No firmware change and no protocol change. If one looks necessary, stop and ask. Preserve every live setting. Work on `dev`, no branches or worktrees.

## Done when
- Tests cover: defaults identical to today's bytes on the wire; 1, 2, 3 and 4 shown; last-one-on; five accounts; hidden in-use account; removal; menu mode with in-use changes, pins, Copilot only and nothing; alerts for shown and hidden accounts.
- Simulator captures with 1, 2, 3 and 4 accounts, dark and light, and app captures of both modes, dark and light, wide and narrow. Use made-up account names.
- fmt, clippy and workspace tests pass. Commit, report, and wait for review. Don't install and don't touch the boards.
