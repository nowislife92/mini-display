# Four-account screen Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show every account (3 Claude + Codex) as four stacked cards on the 480×480 board, while staying compatible with the official app and firmware.

**Architecture:** The app sends a separate small list-only BLE write `{"ma":[…]}` (only to firmware that advertises `"ma":1` in INFO). The firmware intercepts it before the usage parser, keeps it for 5 min, and draws four compact cards in place of the two usage cards; with no live list it shows the stock screen.

**Tech Stack:** Rust workspace (`desktop/`, serde, btleplug), PlatformIO C++ + LVGL 9 + ArduinoJson 7 (`firmware/`), Unity host tests, SDL2 simulator.

**Spec:** `docs/superpowers/specs/2026-12-14-four-account-screen-design.md`

## Global Constraints

- Every BLE write ≤ 500 bytes (`MAX_WRITE`); firmware RX is one 512-byte slot, so never send two writes in the same 500 ms daemon tick.
- The list write is sent only when the connected firmware's INFO has `"ma":1`, `device_layout` is `all`, and there are ≥ 2 accounts. Stock firmware must never receive it (it would read it as `ok:false`).
- Firmware drops the list (back to stock screen) after `MA_TTL_MS = 300000` without a list, and on BLE disconnect.
- No data is never a zero: an unread account is sent without `w` and drawn as "—".
- The list never feeds Clawd, rate math, reset detection, signals or OTA confirmation.
- No `#ifdef BOARD_*` in shared code; positions only from `layout_compute()`.
- `PAYLOAD_KEYS` / `keys_match_firmware_parser` unchanged: firmware reads list keys from variables not named `doc`.
- App crate version stays `2.8.0` so the update check still offers official releases; `update_check` stays on.
- Commit on branch `four-account-screen`; run `cargo fmt`, clippy (`-D warnings`) and tests before each commit on the desktop side.

## Wire format (shared by Tasks 1 and 5)

```
{"ma":[{"n":"Personal","w":91,"wr":2580,"wf":74,"u":1},
       {"n":"Dev"},
       {"n":"Codex","w":0,"wr":10079,"cx":1}]}
```
Per entry: `n` label (ASCII, ≤ 12 bytes), `w` weekly % (absent = unknown), `wr` minutes to weekly reset (-1 unknown), `wf` Fable % (Claude only, absent = none), `s`/`sr` session % and minutes (only for accounts with a 5-hour window), `cx` 1 = Codex, `u` 1 = in use (the app's `active` account), `st` 1 = stale (last numbers, older than the stale threshold). At most 4 entries (`MA_MAX`); extra entries are ignored.

## Review Focus

1. Official app + fork firmware: no list ever arrives → stock screen, unchanged. Test in Task 1 (`ttl_expires_list`) and Task 3 (sim scenario without list).
2. An account unread since start (expired sign-in) → card shows "—", never 0 %. Tests in Task 1 (`missing_w_is_unknown`) and Task 5 (`unread_account_has_no_w`).
3. List arrives while an alert is up → alert still shows and dismisses; list doesn't clear `alert_msg`. Covered by the intercept never touching `usage` (Task 3 step, sim scenario line with alert then list).
4. Theme change / pace marker / reset-time setting while four cards show → cards repaint, old cards stay hidden. Task 3 guard + sim scenario `th` line.
5. Disconnect and reconnect → list cleared on disconnect, resent immediately on connect (`on_connected` resets `sent_list`). Tests in Task 5 (`reconnect_resends_list`) and Task 3 step.

---

### Task 1: Firmware list parser and lifetime (pure)

**Files:**
- Create: `firmware/src/multi_account.h`, `firmware/src/multi_account.cpp`
- Modify: `firmware/platformio.ini` (native `build_src_filter`: add `+<multi_account.cpp>`)
- Test: `firmware/test/test_multi_account/test_main.cpp`

**Interfaces:**
- Produces:
  ```cpp
  #define MA_MAX 4
  #define MA_LABEL_MAX 12
  #define MA_TTL_MS 300000UL
  struct AccountEntry { char label[MA_LABEL_MAX + 1]; int16_t weekly_pct, weekly_reset_mins, fable_pct,
                        session_pct, session_reset_mins; bool codex, in_use, stale; };   // -1 = unknown/absent
  struct AccountList { uint8_t n; AccountEntry e[MA_MAX]; };
  bool account_list_parse(const char* json, AccountList* out);     // true iff top-level "ma" is an array
  void account_list_set(const AccountList* l, uint32_t now_ms);     // store + stamp
  void account_list_clear(void);
  const AccountList* account_list_live(uint32_t now_ms);           // NULL when none or older than MA_TTL_MS
  ```

- [ ] **Step 1: Write failing tests** `parses_three_claude_and_codex` (n=4, labels, `weekly_pct` 91, `fable_pct` 74, `codex` on 4th, `in_use` on 1st), `non_list_json_is_not_a_list` (`{"ok":true,"w":5}` → false), `missing_w_is_unknown` (`weekly_pct == -1`), `label_truncated_ascii` (20-char label → 12 bytes, non-ASCII → `?`), `extra_entries_ignored` (6 entries → n=4), `ttl_expires_list` (set at 0 → live at 299999, NULL at 300001), `clear_drops_list`, `millis_wraparound` (set at 0xFFFFFF00 → live at 0x100).
- [ ] **Step 2:** `pio test -d firmware -e native -f test_multi_account` → FAIL (missing header).
- [ ] **Step 3: Implement** with a local `JsonDocument list_doc;` (not `doc`) and per-entry `JsonObject e` lookups; elapsed time via unsigned subtraction.
- [ ] **Step 4:** same command → PASS; full `pio test -d firmware -e native` → 209 + new pass.
- [ ] **Step 5: Commit** `feat(firmware): parse and expire the multi-account list`.

### Task 2: Layout for four cards

**Files:**
- Modify: `firmware/src/layout.h` (add to `Layout`), `firmware/src/layout.cpp` (add `fit_multi`, call after `fit_resets` at end of `layout_compute`)
- Test: `firmware/test/test_layout/test_main.cpp`

**Interfaces:**
- Produces in `Layout`: `bool multi_ok; LayoutRect multi[MA_MAX]; const lv_font_t* multi_label_font; const lv_font_t* multi_pct_font; const lv_font_t* multi_reset_font; int16_t multi_bar_h;` (include `multi_account.h` for `MA_MAX`).

- [ ] **Step 1: Failing test** in `test_large_480x480`: `multi_ok`, `multi[0] == {20,100,440,70}`, `multi[3].y + multi[3].h == 416`, gaps 12, fonts styrene 20 / 24 / 14, `multi_bar_h == 12`. Add to `check_panel` for every panel: when `multi_ok`, the four rects are on glass, don't overlap, and fit between `card[0].y` and `stack_bottom`.
- [ ] **Step 2:** `pio test -d firmware -e native -f test_layout` → FAIL.
- [ ] **Step 3: Implement `static void fit_multi(Layout& L)`**: split `card[0].y .. stack_bottom(L)` into 4 rects with gap 12 at `card[0].x/w`; pick the largest font set whose label line + bar + reset line fits the row height with `pad_y`; `multi_ok = false` if card height < 52 or side-by-side layout (`side_by_side(L)`).
- [ ] **Step 4:** test_layout and full native tests PASS.
- [ ] **Step 5: Commit** `feat(firmware): lay out four account cards`.

### Task 3: Draw the cards, intercept the write, advertise support

**Files:**
- Create: `firmware/src/ui_multi.h`, `firmware/src/ui_multi.cpp`
- Modify: `firmware/src/ui.cpp` (raise `themed[40]` → `themed[72]`; create the group in `init_usage_screen` inside `usage_group`; guard `ui_set_pace_marker`, `ui_set_reset_time`, `ui_apply_theme`, `ui_update` so the old panels stay hidden while multi is shown; export `format_reset_time`, `bar_color`, `place_fable`/`make_fable_overlay`, `themed_*` via a small internal header `ui_internal.h` instead of duplicating them)
- Modify: `firmware/src/main.cpp:654-655` (intercept), BLE disconnect handling (clear), `loop()` (expire)
- Modify: `firmware/src/ble.cpp:562` (INFO adds `,"ma":1`)
- Create: `firmware/sim/multi_account.jsonl`

**Interfaces:**
- Consumes: Task 1 API, Task 2 `Layout` fields.
- Produces: `void ui_multi_init(lv_obj_t* parent); void ui_multi_show(const AccountList* l /* NULL = stock screen */);`

- [ ] **Step 1: Implement `ui_multi_init` / `ui_multi_show`**: per card a panel (`TH_PANEL`), label (left, `TH_TEXT`, with " ●" in `TH_ACCENT` when `in_use`), pct (right, `bar_color` colour; "—" in `TH_DIM` when `weekly_pct < 0`), bar (`TH_BAR_BG` bg; Claude fill `bar_color`, Fable overlay from `fable_pct`; Codex fill `TH_TEXT`, no Fable), reset line via `format_reset_time` with the current reset-time mode; stale → whole card `lv_obj_set_style_opa(…, LV_OPA_60)`; `session_pct >= 0` → a 4 px session bar under the weekly bar (same colour rule). Unused cards hidden when `n < 4`. Showing hides `panel_session`/`panel_weekly`; NULL shows them and reruns `ui_update(&last_data)`.
- [ ] **Step 2: Intercept in `main.cpp`**: read `ble_get_data()` once into `json`; `if (layout().multi_ok && account_list_parse(json, &list)) { account_list_set(&list, millis()); ui_multi_show(account_list_live(millis())); ble_send_ack(); } else if (parse_json(json, &usage)) {…unchanged…}`. In `loop()`, once per second: if `ui` shows multi and `account_list_live(millis()) == NULL` → `ui_multi_show(NULL)`. On BLE state leaving CONNECTED → `account_list_clear(); ui_multi_show(NULL);`.
- [ ] **Step 3: INFO** adds `"ma":1`.
- [ ] **Step 4: Sim scenario** `firmware/sim/multi_account.jsonl`: a normal usage payload; the four-entry list (Personal 91/74 in use, Work 89/82, Dev unread, Codex 0); an alert payload (`"m":"Question for you","b":1`); a `th` (Solarized) payload; a list with Dev now 34 % and stale Work; then 6 min of no list (`hold_ms`) to show the fallback.
- [ ] **Step 5: Build + verify**: `pio run -d firmware -e sim`, then `SDL_VIDEODRIVER=dummy SIM_SCENARIO=sim/multi_account.jsonl SIM_SHOTS="…" .pio/build/sim/program` at one shot per line; read each image. Expected: four cards with "—" for unread Dev; alert overlays and clears; theme repaints cards; fallback to stock screen. Follow the `verifying-firmware-ui` skill.
- [ ] **Step 6:** `pio test -d firmware -e native` PASS; `pio run -d firmware -e waveshare_amoled_216` builds.
- [ ] **Step 7: Commit** `feat(firmware): four-account screen`. Show the owner the sim captures before Task 6.

### Task 3b: Quieter header and status line

**Files:**
- Modify: `firmware/src/ui.cpp` (`apply_battery_visibility` ~1299: always hide `battery_img`; `ui_tick_anim` ~1186-1296: while connected with fresh data and no alert, show an empty status line instead of whimsical verbs / spinner / account reminder; keep the connection-state, stale and alert texts and `ui_set_alert_text` unchanged)
- Modify: `firmware/sim/multi_account.jsonl` (no new lines needed; captures double as the check)

- [ ] **Step 1: Implement** both, behind one constant each in `ui.cpp` (`SHOW_BATTERY_ICON false`, `SHOW_IDLE_VERBS false`) so the change is a two-line revert when rebasing on upstream.
- [ ] **Step 2: Verify in sim**: captures from Task 3's scenario show no battery icon, a blank status line during normal data, "Question for you" during the alert, and the stale text after the data goes stale.
- [ ] **Step 3:** `pio test -d firmware -e native` PASS (director tests must not depend on the verbs being drawn).
- [ ] **Step 4: Commit** `feat(firmware): hide battery icon and idle status words`.

### Task 4: App config keys

**Files:**
- Modify: `desktop/crates/clawdmeter-core/src/config.rs` (`Settings`, `from_config` ~902, `apply_to` ~1024)

**Interfaces:**
- Produces: `Settings.account_labels: Vec<String>` (config `account_labels`, comma list; applied in `settings.accounts()` order; empty → none) and `Settings.device_layout: DeviceLayout` (`enum DeviceLayout { All, One }`, config `device_layout = all | one`, default `All`).

- [ ] **Step 1: Failing tests**: `account_labels_parse_and_round_trip` (`"Personal, Work ,Dev,Codex"` → 4 trimmed; `apply_to` writes it back unchanged; empty value → `vec![]`), `device_layout_defaults_to_all` (absent → `All`; `one` → `One`; junk → `All`).
- [ ] **Step 2:** `cargo test -p clawdmeter-core account_labels device_layout` → FAIL.
- [ ] **Step 3: Implement** following the `skipped_update` / `update_check` patterns.
- [ ] **Step 4:** PASS; `cargo clippy --workspace --all-targets --locked -- -D warnings`; `cargo fmt --all --check`.
- [ ] **Step 5: Commit** `feat(app): account_labels and device_layout settings`.

### Task 5: Build and schedule the list write

**Files:**
- Create: `desktop/crates/clawdmeter-core/src/account_list.rs` (+ `pub mod` in `lib.rs`)
- Modify: `desktop/crates/clawdmeter-core/src/engine.rs` (new fields, methods; `on_connected` resets `sent_list`)

**Interfaces:**
- Consumes: Task 4 settings; `UsageReading` (`week`, `fable()`, `session`, `provider`, `no_session_limit()`); `Engine.accounts`, `readable()`, `active`, `AccountState::is_stale`.
- Produces:
  ```rust
  // account_list.rs
  #[derive(Debug, Clone, PartialEq, Serialize)] pub struct Entry { n: String, w: Option<u32>, wr: Option<i64>, wf: Option<u32>, s: Option<u32>, sr: Option<i64>, cx: Option<u8>, u: Option<u8>, st: Option<u8> } // skip None
  #[derive(Debug, Clone, PartialEq, Serialize)] pub struct AccountList { pub ma: Vec<Entry> }
  pub const LABEL_MAX: usize = 12; pub const LIST_MAX: usize = 4;
  pub fn entry(label: &str, r: Option<&UsageReading>, in_use: bool, stale: bool, now: DateTime<Utc>) -> Entry;
  impl AccountList { pub fn encode(&self) -> Vec<u8> }
  // engine.rs
  pub fn set_device_multi(&mut self, supported: bool);
  pub fn next_list_write(&mut self, now: i64) -> Option<AccountList>;   // None unless gated in, and changed / on connect / ≥ 60 s since last
  pub fn mark_list_written(&mut self, now: i64, l: &AccountList);
  ```
  Spend-capped (`is_spend_only()`) accounts send spend % as `w` and no `wr`. Label: `account_labels[i]` or else `account_name(dir, home)` cut to `LABEL_MAX` (keep end, like `an`). Order: `settings.accounts()`.

- [ ] **Step 1: Failing tests** (engine.rs test module, `settings()` / `poll` / `codex_ok` helpers): `list_needs_device_support` (no `set_device_multi(true)` → None), `list_orders_and_labels` (3 Claude + Codex, labels from config, `u` on the active account, `cx` on Codex, `wf` only on Claude), `unread_account_has_no_w`, `stale_account_marked`, `list_resent_after_60s_and_on_change`, `reconnect_resends_list`, `device_layout_one_sends_no_list`, `single_account_sends_no_list`, `widest_list_fits` (4 entries, every field at max, labels 12 bytes → `encode().len() <= 500`).
- [ ] **Step 2:** `cargo test -p clawdmeter-core list` → FAIL.
- [ ] **Step 3: Implement**; `encode` via `serde_json::to_vec`, truncation of labels to ASCII `LABEL_MAX`.
- [ ] **Step 4:** PASS + clippy + fmt + `cargo test --workspace --locked`.
- [ ] **Step 5: Commit** `feat(app): build and schedule the multi-account list`.

### Task 6: Daemon wiring and INFO flag

**Files:**
- Modify: `desktop/crates/clawdmeter-ble/src/ota.rs:34` (`DeviceInfo` gets `#[serde(rename = "ma", default)] pub multi_accounts: u32`)
- Modify: `desktop/crates/clawdmeter-app/src/daemon.rs` (after INFO read ~469: `engine.set_device_multi(info.multi_accounts == 1)`, and `false` on disconnect; write block 800-831: if `next_write` returned None this tick, `next_list_write` → `l.write(&list.encode())` → `mark_list_written`, log `"Accounts: …"`; `--once` ~952 also prints the list)

- [ ] **Step 1: Failing test** in `ota.rs`: `device_info_reads_ma` (`{"env":"x","ver":"v2.8.0","ma":1}` → 1; without `ma` → 0).
- [ ] **Step 2:** FAIL → implement → PASS.
- [ ] **Step 3: Wire the daemon**; `cargo run -p clawdmeter-app -- --once` prints the list with the owner's four accounts and labels from config.
- [ ] **Step 4:** full desktop checks (fmt, clippy, `cargo test --workspace --locked`).
- [ ] **Step 5: Commit** `feat(app): send the account list to boards that support it`.

### Task 7: Docs

**Files:** `docs/protocol.md` (new "Account list" section: wire format above, gating via INFO `ma`, TTL), `firmware/CLAUDE.md` (Meters bullet: `ui_multi.cpp`, `multi_account.cpp`), `docs/user-guide.md` (Settings table rows `account_labels`, `device_layout`).

- [ ] **Step 1:** write; **Step 2: Commit** `docs: four-account screen`.

### Task 8: Install on the owner's Mac and board

- [ ] **Step 1: Config**: append to `~/.config/clawdmeter/config`: `account_labels = Personal, Work, Dev, Codex` and `device_layout = all` (back up first).
- [ ] **Step 2: Firmware**: `PLATFORMIO_BUILD_FLAGS='-DCLAWD_VERSION=\"v2.8.0\"' pio run -d firmware -e waveshare_amoled_216 -t upload --upload-port /dev/cu.usbmodem212101` (same version string so the app neither nags nor misses v2.8.1+). Confirm with `serial_cmd.py info`.
- [ ] **Step 3: App**: `cargo build --release -p clawdmeter-app --locked`; quit Clawdmeter; `ditto /Applications/Clawdmeter.app ~/Clawdmeter-official-2.8.0.app` (backup); copy `target/release/clawdmeter` over `/Applications/Clawdmeter.app/Contents/MacOS/clawdmeter`; `codesign --force --deep -s - /Applications/Clawdmeter.app`; relaunch; approve Bluetooth if macOS asks.
- [ ] **Step 4: Verify on hardware**: `daemon.log` shows `Accounts:` writes; board shows four cards with live numbers; using a different account moves the dot within a poll; the alert test (fake AskUserQuestion hook) still dings once and clears; quit the app for 6 min → board returns to the stock screen.
- [ ] **Step 5: Rollback note for the owner**: restore `~/Clawdmeter-official-2.8.0.app` and reflash official firmware from the app's Flash page.
