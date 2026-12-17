# Brief: build the Mini Display design file in OpenPencil

## Goal

Build ONE clean, final OpenPencil design file for the Mini Display product at
`docs/design/Mini_Display.fig`.

- **Only the decided designs go in.** No options, no rejected variants and no explanation cards.
- **Every screen switches between Dark and Light** through variable modes. The owner selects a frame or section and changes its mode in the Appearance panel.
- **Follow the owner's design-file standard**, scaled down. That standard is
  the owner's design-system README (kept in a separate private repo). Read it, but never modify anything in that repo.

## Sources (read these first)

- **Written design:**
  `docs/superpowers/specs/2026-12-15-mini-display-design.md`.
  §3–6, §8–11 describe every screen.
- **Approved HTML mockups, each with a PNG render beside it:**
  `docs/superpowers/specs/2026-12-15-mini-display/`
  - `board.html`: H3, N1, T1–T3, W1, C1, C2.
  - `app2.html`: Board, Accounts and Settings pages, and the words table.
  - `app3.html`: the U2 Usage page and the MB2 menu panel.
  - `logo.html`: row A, column 2 is the chosen logo.

  Match them closely. Where the brief below differs, the brief wins.
- **Clawd image:** `docs/design/assets/clawd.png` (224 × 149 RGBA, the official still frame). Use it as an image fill at 56 × 37 on the board header, at 2×. Never redraw Clawd as shapes.
- **Fonts:**
  - **Board:** `Styrene B` Regular, installed locally. Check that `openpencil fonts` reports it available, not substituted.
  - **Mac app:** `Inter`. It's bundled and stands in for SF Pro, which OpenPencil can't load.

## Tools

- **The CLI:** OpenPencil 0.18.0, `/opt/homebrew/bin/openpencil`. Use `tool list`, `tool call <name> <file> --args-file x.json -w`, `eval <file> -w -c '<plugin API JS>'`, `export`, `pages`, `variables`, `fonts`, `lint`, `info`.
- **Learn the JSX first:** `openpencil tool call get_authoring_reference` (or read it through the CLI). It covers `render`'s JSX, `defineVars`/`defineMode`, `Component`/`ComponentSet`/`Instance`, `property()`, `Section` and `Icon` (Iconify names; use lucide icons: `lucide:wifi`, `lucide:bluetooth`, `lucide:wifi-off`, `lucide:sun`, `lucide:check`, `lucide:refresh-cw`, `lucide:settings`, `lucide:power`, `lucide:gauge`, `lucide:tablet`, `lucide:users`, `lucide:chevron-down`, `lucide:chevron-right`, `lucide:plus`, `lucide:ellipsis`).
- **Build approach:** write a reproducible Node build script at `docs/design/build/build.mjs` that builds the file from nothing. It may shell out to `openpencil` per step, or hold one headless session the way
  the owner's private opfile.mjs does (read it; it pins CLI 0.18.0 internals). Bootstrap an empty file by `openpencil import` of a blank HTML page.
- **The file is not open in the OpenPencil app.** Check with `openpencil documents list` before every write, and never write it while it's open there.
- **Commits:** don't make any. Don't touch anything outside `docs/design/`.

## Structure (from the project manager's recipe)

### Pages

`00 Cover`, `01 Foundations`, `02 Components`, `10 Board`, `20 Mac app`, `30 Logo`.

### Variable collections

1. **`Primitives`**, one mode.
   - Raw colours on ramps, e.g. `Neutral/0` … `Neutral/1000`, `Orange/500`, `Orange/600`, `Amber/400`, `Amber/700`, `Red/400`, `Red/700`, `Rust/100`, `Rust/900`, `Green/300`, `Green/700`.
   - Numbers: `Space/4,8,12,14,16,18,20,24,28,32,40,48,64`; `Radius/…`; type sizes `Type/…`.
2. **`Board`:** modes **Light** (first) and **Dark** (the board's shipped default). Roles alias Primitives.
3. **`App`:** modes **Light** (first) and **Dark**. Roles alias Primitives.
4. **`Canvas`:** one mode. The canvas's own colours: page background, device bezel, notes.

**No raw colour anywhere on a screen or component.** Every paint binds a Board, App or Canvas role. Bind gaps, padding and radii to `Primitives` numbers where practical.

#### Board roles (Dark → Light)

| Role | Dark | Light |
| --- | --- | --- |
| Surface/Screen | #000000 | #F5F4F1 |
| Text/Primary | #EEECE7 | #141413 |
| Text/Dim | #8F8D88 | #6B6964 |
| Text/Faint | #55544F | #A8A6A0 |
| Line/Hair | #1E1E1E | #E2E0DB |
| Bar/Track | #1C1C1B | #E4E2DD |
| Bar/Fill | #D97757 | #C8603F |
| Bar/Spent | #3A2420 | #EBD3CC |
| Bar/Pace | #EEECE7 | #141413 |
| Mark/In use | #D97757 | #C8603F |
| State/Warn | #E0A458 | #A86A12 |
| State/Bad | #E07060 | #B8432F |
| State/Ok | #9FBF7A | #4F7A2E |
| Surface/Toast | #000000 | #FFFFFF |
| Line/Toast | #333333 | #E2E0DB |
| Surface/Icon | #1E1E1E | #E4E2DD |
| Surface/Scrim | #000000 at 62% | #F5F4F1 at 62% |
| Pill/Away line | #5A3B33 | #E2B8AA |
| Pill/Away text | #D79A86 | #A2482C |

#### App roles (Dark → Light)

| Role | Dark | Light |
| --- | --- | --- |
| Surface/Sidebar | #0E0E0E | #F2F2F2 |
| Surface/Page | #141414 | #FAFAFA |
| Surface/Card | #191919 | #FFFFFF |
| Surface/Inset | #151515 | #F7F7F7 |
| Line/Card | #242424 | #E6E6E6 |
| Line/Row | #222222 | #EDEDED |
| Surface/Control | #1E1E1E | #EDEDED |
| Surface/Selected | #222222 | #E6E6E6 |
| Text/Primary | #FFFFFF | #111111 |
| Text/Body | #EEEEEE | #1A1A1A |
| Text/Dim | #8A8A8A | #5F5F5F |
| Text/Mute | #6B6B6B | #8A8A8A |
| Action/Primary | #F2F2F2 | #111111 |
| Action/On primary | #000000 | #FFFFFF |
| Action/Secondary | #262626 | #FFFFFF |
| Line/Control | #303030 | #DADADA |
| Meter/Track | #2A2A2A | #E6E6E6 |
| Meter/Fill | #EDEDED | #111111 |
| Meter/Pace | #777777 | #8A8A8A |
| Toggle/Off | #3A3A3A | #D6D6D6 |
| Toggle/Knob off | #BBBBBB | #FFFFFF |
| State/Ok | #9CC27A | #4F7A2E |
| State/Warn | #E3A857 | #A86A12 |
| State/Bad | #E57A6A | #B8432F |
| Mark/In use | #D97757 | #C8603F |
| Chart/Account 1–4 | #EDEDED, #9B9B9B, #5E5E5E, #D97757 | #111111, #6B6B6B, #B5B5B5, #C8603F |

### Text styles

Create text styles by role (plugin API `figma.createTextStyle`, after the render pass) and attach them to every text layer.

- **`Board/…`** (Styrene B), using only the sizes the board has: Time 44, Clock 132, Figure 48, Title 36, Chat 44, Name 20/28, Body 24, Meta 16/18, Caption 16 with letter-spacing.
- **`App/…`** (Inter): Title 22 semibold, Heading 15 semibold, Body 14, Row label 14, Help 12.5, Section label 12 with tracking, Figure 22 medium (tabular numbers), Small figure 16.

### Components (page 02)

Name them `Group/Name`, with variants as `Property=Value` and text as text properties. At least:

**Board:**
- `Board/Status pill` (Desk=Here|Phone|Away)
- `Board/Link mark` (Link=Wi-Fi|Bluetooth|None)
- `Board/Header` (time text property, link mark, Clawd, pill)
- `Board/Tile` (State=Normal|Warning|Limit; Name/Percent/Line 1/Line 2 text properties; In use boolean)
- `Board/Toast pill`
- `Board/Brightness card`
- `Board/Picker option` (State=Selected|Default)
- `Board/Chat row`

**App:**
- `App/Nav item` (State=Selected|Default, Badge boolean)
- `App/Sidebar`
- `App/Button` (Kind=Primary|Secondary|Quiet|Danger)
- `App/Toggle` (State=On|Off)
- `App/Segmented` (2- and 3-option variants)
- `App/Select`
- `App/Chip`
- `App/Settings row` (with Help boolean)
- `App/Section label`
- `App/Account row`
- `App/Chat row`
- `App/Meter`
- `App/Status line` (Tone=Ok|Warn|Bad)
- `App/Menu account row`

**Meter bars:** a bar's fill width varies per account. Draw the fill as a child frame whose width is overridden per instance, or keep meters as bound frames inside the row. Pick one, and say which in the README.

### Screens

Each screen sits in a **Section** named for the screen. Inside it is ONE frame named `<Screen name> · Light`, at real size, built from instances. Lay sections left to right in the order a person meets them, 40 apart, on a grid with group titles, as the owner's design-system README describes.

**Statuses:** set OpenPencil's Design review preset and mark every screen section **Draft**. The tool is `set_status`; check `tool list`.

#### 10 Board

Each screen is 480 × 480 with corner radius 40, with no bezel. Data: Personal 7% left, in use, "Resets 1d 0h", "Out in 10h 49m"; Side project and Client at their limits ("Back in 3d 18h" / "Back in 2d 17h", "Limit reached"); Codex 96% left, "Resets 6d 9h", "Won't run out".

1. **Home:** H3, four tiles.
2. **Home, warning:** Personal's tile uses State=Warning; its % and run-out line are amber.
3. **Account detail** (new; design it from doc §10). A tap on Personal fills the screen:
   - the header;
   - the name at 28;
   - the % left at 132 (digits subset) or 96;
   - "Resets Wed 11:00 AM" and "Out in 10h 49m";
   - the weekly bar and a thin Fable bar (24% left);
   - a 7-day usage line (7 points, the last one highlighted);
   - a faint "Tap to go back".
4. **Back alert** (new): the home screen with a T2-style pill over the header reading "Side project is back". That tile now shows 100% left, "Resets 6d 23h".
5. **Brightness:** T1.
6. **Setting changed:** T2, "Desk status: Phone".
7. **Desk status picker:** T3.
8. **One chat waiting:** C1, the bigger sizes.
9. **Several chats waiting:** C2, three rows and "+2 more on your Mac".
10. **Joining Wi-Fi:** W1.
11. **Mac offline:** N1.

#### 20 Mac app

Each window is 1020 wide, with a 210 sidebar and traffic lights. Use the A2 mark beside "Mini Display" in the sidebar.

1. **Usage:** app3.html U2, with these changes:
   - accounts above spend;
   - **no "renews Jan 13"**: show only "Max 20x" (the renewal date isn't available, so it's opt-in later);
   - the waiting-chat card on top.
2. **Board:** app2.html B1, plus an **"Appearance: Dark | Light"** segmented row first in Screen.
3. **Put the board on Wi-Fi:** the sheet over the Board window, as in app.html A2.
4. **Accounts:** app2.html AC1.
5. **Settings:** app2.html S1, plus **"Appearance: Follow Mac | Light | Dark"** first in General.
6. **Menu bar panel:** app3.html MB2.
7. **Notifications** (new, small): two macOS-style notification banners, each 360 wide with the app icon.
   - "Personal runs out in about 1 hour" / "At this pace, before it resets in 1d 0h".
   - "Side project is back" / "Its weekly limit reset. 100% left."

#### 30 Logo

A2 only: a black tile (#111111) with a white (#F4F4F2) mark.
- **Geometry, in a 100-unit box:**
  - frame: rect x 28, y 28, 44 × 44, rx 11, stroke 7;
  - dot: centre (69, 31), r 9.5;
  - a knock-out of r 14.5 cut from the frame around the dot.
- **Make it a component `Logo/App icon`** at 1024, and show instances at 512, 128 and 32.
- **Make `Logo/Menu bar`:** the mark alone, no tile, 18 × 18. Show it on a dark and a light menu bar strip.

These colours belong to the logo, so they're Primitives used directly by the logo component only; note that exception in the README.

#### 00 Cover and 01 Foundations

- **00 Cover:**
  - "Mini Display";
  - what the file holds;
  - the date (15 Dec 2026);
  - how to read it: sections, the Dark/Light switch (select a section or frame, then Appearance → Board or App mode), statuses.
- **01 Foundations:**
  - Board and App colour roles in both modes (swatches drawn twice, by mode);
  - the type roles;
  - the spacing scale.


## The owner's standard (from the project manager; this overrides anything above that disagrees)

1. **Only what will ship.** No option rows, no "first pass", no question or explanation text on the canvas, and no placeholder text. Words are final, in the plainest language; the words table at the bottom of app2.html is the standard.
2. **One job, one part.** Every repeated thing is a component, and a screen is built only from instances. A screen types no colour, size, spacing or font by hand.
3. **Light and Dark are one frame with the mode switched**, never two drawings. **The base mode is Light:** list Light first in both theme collections, and name every screen frame `Screen name · Light`. The Cover says the board ships Dark by default and how to switch.
4. **Numbers.**
   - **Spacing scale:** Space/4, 8, 12, 16, 20, 24, 32, plus 40, 48 and 64 only for page layout. Round the mockups' spacing to the scale (for example, the board's 34 px margin becomes 32 and the tile padding 12 or 16).
   - **Whole numbers only:** no 12.5 or 13.5. Use 12 or 13.
   - **Type:** about six roles per surface, each a text style.
5. **Show every screen whole.** A window that scrolls is drawn at its full length (the Usage and Board pages are tall). **Draw every state that exists:**
   - **Board:**
     - everything above;
     - "Couldn't join Wi-Fi" (wrong password, with "Check the password in the app");
     - one account only (one full-width tile).
   - **Mac app:**
     - Usage normal with one waiting chat;
     - Usage with no chats waiting (the chat card is gone);
     - Usage offline (amber status, "Offline · trying again in 10 s", the last numbers kept and marked "Last updated 9:58");
     - Usage with no accounts yet (empty state: "Add an account to see its usage", and the Add account button);
     - Board with Wi-Fi set up;
     - Board with Wi-Fi not set up ("Set up Wi-Fi" button, "Bluetooth only" note);
     - the Wi-Fi sheet;
     - the Wi-Fi sheet after a failure ("The board couldn't join Home Network. Check the password.");
     - Accounts;
     - Settings;
     - the menu panel;
     - the menu panel offline;
     - the two notifications;
     - the 3-step setup guide ("Connect your board", "Add your accounts", "All set"), one frame per step.
6. **Each page tells a story:** screens left to right in the order a person meets them, each in its own named Section. The first frame shows where the flow starts.
7. **Frames at real size only:** board screens exactly 480 × 480 (radius 40, no bezel frame), Mac windows 1020 wide at their full height, the menu panel 340 wide, notifications 360 wide.
8. **Statuses from the start:** everything Draft.

**Exceptions allowed (list them in the README):**
- the logo's own colours;
- the Clawd image fill;
- the meter fill widths.

## The zero-check script (must read zero before you report)

Write `docs/design/build/check.mjs`. It must report zero for each of these:
- unbound fills and strokes on screens and components, except the allowed exceptions;
- text not on a text style;
- spacing or padding off the scale;
- detached instances;
- fractional font sizes or dimensions;
- screen frames not at a real size;
- layers named "Frame", "Rectangle", "Group" or "Text".

**After any change to a part,** measure it in the part and in one screen that uses it: the child's x, y and width against its parent. **A bound size wins over a resize:** change the variable or the variant, never the instance.

**Then export every screen frame in Light AND in Dark** (Dark on a throwaway copy with the mode set) and look at each picture at full size. A clean lint is not a design pass.

## Checks before you finish

1. Export every page to PNG and look at each one:
   `openpencil export docs/design/Mini_Display.fig --page "10 Board" -f png -o /tmp/md-build/out-10.png`.
   Also export the Board and Mac app pages in Light: make a throwaway copy of the file, set the mode on the sections with `set_variable_mode` in the copy, and export. Nothing clips and nothing overlaps; text fits; contrast reads in both modes.
2. `openpencil fonts` on the file: Styrene B and Inter available, nothing substituted.
3. `openpencil lint` on the file: fix what's real.
4. A quick script: no text layer without a text style, no paint without a variable (except the logo), no layer named "Frame" or "Rectangle".
5. Write `docs/design/README.md` (short):
   - what's in the file;
   - how to rebuild it (`node docs/design/build/build.mjs`);
   - the Dark/Light switch;
   - the token tables;
   - the exceptions you made.

## Report back (under 200 words)

The file path, the pages and screen counts, the checks' results, the exceptions and anything you couldn't do. Leave the Light and Dark PNG exports in `/tmp/md-build/` and list their paths.
