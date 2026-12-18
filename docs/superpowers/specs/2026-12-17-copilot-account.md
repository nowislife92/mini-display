# GitHub Copilot account (Mac app and menu only)

The owner asked for Copilot in the Mac app and the menu. It never goes to the board, which already has its four accounts.

## Data
- Run `gh api /copilot_internal/user` with the owner's existing gh sign-in. Find `gh` by absolute path (/opt/homebrew/bin, /usr/local/bin, then PATH), because the launch agent has a short PATH. Run it off the UI thread with a 10 s timeout.
- Never read, store, log or print the token or the raw response. The response includes account identity; parse only the fields below.
- The endpoint is undocumented. Every field is optional, and a missing or odd shape is "Can't read usage", never 0%.
- Fields, with made-up values: `copilot_plan` "individual"; `quota_reset_date_utc` "2027-01-01T00:00:00.000Z"; `quota_snapshots.premium_interactions` with `unlimited` false, `entitlement` 1000, `remaining` 780, `percent_remaining` 78.0, `credits_used` 220, `token_based_billing` true. `chat` and `completions` can be `unlimited` true.
- Used % = 100 - `percent_remaining`. Skip unlimited quotas. If every quota is unlimited, show "Unlimited", with no meter.
- Plan name: `copilot_plan` and `access_type_sku` can disagree, so show the plan only when it is certain, and otherwise leave the line out.
- Orca's own Copilot reading uses this same `gh api /copilot_internal/user` call, so the numbers should match Orca's. Check that in review.
- Poll every 5 minutes, and on manual refresh. Back off on errors and 429s. Keep the last reading, marked stale by the existing rules.

## Model
- Accounts are Claude or Codex today, through a `codex: bool`. Replace that with a provider enum (Claude, Codex, Copilot) wherever an account carries it. Do not add a second bool.
- Order: Copilot has its own Mac-only position, last by default. It is never written to `account_order`, and moving it changes neither the folder accounts' order nor the board.
- Copilot has no home folder, so give it a stable id that old configs and path lists cannot confuse with a folder. Config key: `copilot = on|off`, default off. Existing configs must load and save unchanged.
- Its one window is monthly: from one calendar month before the reset to the reset. Pace and run-out use that real length, never 7 days. It has no 5-hour or weekly limit.

## Never on the board
- Leave Copilot out of the `ma` payload, `device_account`, the board account pickers, board order, and every board notice and sound. With Copilot on, the board payload must be byte-identical to the payload with it off.

## Mac app
- **Accounts > Add account:** add "GitHub Copilot". If gh is missing: "Install the GitHub CLI to add Copilot." If signed out: "Sign in with gh auth login, then try again." The owner does any sign-in. It can be renamed, reordered and removed like the others; removing it never touches gh.
- **Usage:** the same account card as the others. Show "22% used", "Resets Jan 1", pace and run-out. Follow `menu_used`, like every Mac account (§38); `percent_used` is board-only.
- **Account detail:** one "Monthly credits" limit, "220 of 1,000 credits used" and the plan name. Hide the sections Copilot has no data for (5-hour, weekly, local-log spend). Do not show them empty or as $0.
- **Glyph:** the Copilot icon from GitHub Octicons (MIT), drawn like the other marks. Add it to THIRD_PARTY_NOTICES.md.
- Running-out, limit and back notifications on the Mac follow the existing preferences.

## Menu
- **Menu panel:** a Copilot row with the others, in the account order.
- **Menu bar:** no third item by default, because the owner wants the bar kept to two. Copilot is listed under "Always show", off until switched on. It respects `menu_used`.
- Waiting chats and the waiting dot are unchanged.

## Done when
- Fixture tests (made-up values, no identity) cover: normal, all unlimited, missing fields, gh missing, signed out, timeout, a 28-day and a 31-day month, old config round trip, and the byte-identical board payload.
- The full test suite passes, and idle CPU and memory stay at the e554c11 level.
- Send dark and light captures of Usage, Account detail, Accounts, Add account, menu panel, and the menu bar with Copilot on and off.
- Do not flash the board and do not change firmware. Do not install until the captures are reviewed. Do not reset `menu_used` or `percent_used`.
