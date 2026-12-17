# Brief 2: finish the Mini Display design file

## Where things stand

- **The file:** `docs/design/Mini_Display.fig`, committed at b7d03a2.
- **The build scripts:** docs/design/build/: build.mjs, finish.mjs, tokens.mjs, parts-board.mjs, parts-app.mjs, screens-board.mjs, screens-mac.mjs, check.mjs, export.mjs and others. Read them first. They rebuild the file headlessly through OpenPencil CLI 0.18.0 internals.
- **The original brief:** docs/design/build-brief.md. Its "owner's standard" section still binds.
- **The last run's report:** /tmp/md-build/report.md.
- **Approved HTML mockups:** docs/superpowers/specs/2026-12-15-mini-display/, including startup/index.html and settings-menubar.html.
- **The written design:** docs/superpowers/specs/2026-12-15-mini-display-design.md (§7, §8, §9, §13, §14).

Rebuild through the scripts; don't hand-edit the file. The file must not be open in the OpenPencil app while you write it: check `openpencil documents list` before each write, and stop and report if it's open. Don't commit; the controller commits.

## A. The owner's decisions

1. **Mac window: 1020 × 720.**
2. **"Home, one account":** the Account-detail layout under the normal header. The big % left, reset and run-out beside it, the weekly and Fable bars, and the 7-day line. No "Tap to go back".
3. **Sample data: made-up names and round figures everywhere,** including the Cover and Foundations notes.
   - Accounts: Personal → "Work", the other two → "Side project" and "Client", Codex stays.
   - Chat projects: "Atlas / main", "Docs", "Orbit / app".
   - Chat titles: "Fix the login screen", "Release notes", "Sync bug".
   - Recompute C2's single shared title size: the largest of 44 / 36 / 28 that fits all three in Styrene B.
   - Spend: today $120, this week $3,400, 30 days $12,000. Per account: $60 today, $2,100 window, $6,000 30 days. Windows $2,100 / $2,300 / $2,000. Tokens 400M / 9B / 30B. Percentages and times stay.
4. **Logo dot is smaller:** dot r 8.5, knock-out r 13.5 in the 100-unit box (was 9.5 / 14.5).
   - The frame is rect 28, 28, 44 × 44, rx 11, stroke 7, cut by the knock-out circle centred at (69, 31).
   - Update Logo/App icon, Logo/Menu bar and every place the mark appears (the sidebar brand, the boot screens).
   - Build the mark from one part, Logo/Mark.
5. **NEW board screens (§13).** Put them on 10 Board as the FIRST group, named "Start-up". Mockup: startup/index.html.
   - S1 Boot: the final frame, the mark centred plus "Mini Display".
   - S1 Boot, in motion: four storyboard frames in one section.
     1. The line part-way: it starts just under the dot on the right edge and runs clockwise (down the right, along the bottom, up the left, across the top).
     2. The line complete, with no dot.
     3. The dot filled.
     4. The name in.
   - S2 Ready to pair.
   - S3 Connecting to your Mac.
   - S4 Reading your usage: placeholder tiles with "–".
   - S5 Install the update?
   - S6 Updating.
6. **NEW Mac Settings content (§14).** Mockup: settings-menubar.html.
   - **General:** Appearance (Follow Mac / Light / Dark), Open at login, and "Chime on this Mac" ("Plays the same sounds as the board"). The old "Menu bar: Icon only / % left" row goes.
   - **A MENU BAR group**, between General and Updates:
     - "The account in use" toggle (on);
     - "Also show": four account rows, each with a tick box, a provider mark, the name (Work shows an "In use" chip), an editable label field (W, SP, C, X) and a drag handle;
     - "Number": % left / % used;
     - "Preview": a small menu bar strip.
   - **A new frame on 20 Mac app, "Menu bar items":** strips MB-A (the in-use account only, no label), MB-B (Work + Codex, no labels) and MB-C (all four, with labels; Side project and Client show "back 3d" / "back 2d"). Each on a dark and a light menu bar, 28 high.
   - **New parts:** App/Provider mark (Provider=Claude|Codex) and App/Menu bar item (Provider=Claude|Codex, Label boolean, text properties for the label and the value). Draw the marks as simple one-colour stand-ins: a 6-ray rounded starburst for Claude and a nested hexagon outline for Codex. The README notes that the real logos replace them in the app.

## B. The project manager's review fixes

1. **Mac frames at real size.**
   - Every Mac window is exactly 1020 × 720, with content clipped (scrolled to the top).
   - Beside each tall one, add "<Screen name>, whole · Light" at full length: Usage, Usage offline, Board, Accounts, Settings.
   - The Wi-Fi sheet sits over the 1020 × 720 Board window.
   - The menu panel and notifications keep their own sizes.
   - check.mjs accepts 1020 × 720 and the named "whole" frames.
2. **App/Card and App/Window become parts:** the window holds the sidebar and a content slot. No local frames doing a part's job.
3. **"Home, one account"** as in A2.
4. **Group titles** are named by their words, not "Group title". Each group gets a parent Section holding its screen sections and its title.
5. **Variants:** every set uses Property=Value in Title Case, with kind separate from state. Board/Brightness card (10 variants), App/Steps (10) and App/Settings row (13) must not be one variant per value or per row. Make the value a property or a nested part, and keep variants for kind and state.
6. **Brightness screen:** a stronger scrim so the tiles are fully hidden, and the card centred low.
7. **Exceptions:** list them in docs/design/README.md with their reasons (the logo colours, the Clawd image fill, meter widths, the touch-target lint warnings on Mac pointer controls). check.mjs reads that list, so an exception is a named line.
8. **Exports:** write them to docs/design/exports/ (Light and Dark per frame) and add `docs/design/exports/` to the repo root .gitignore.

## C. Keep

Everything else in the original brief's standard:
- Primitives plus Board, App and Canvas collections, with Light first and Dark;
- text styles by role, with whole numbers only and the spacing scale;
- screens built only from instances, one section per screen, left to right;
- frames named "Screen name · Light";
- every section and part Draft.

## D. Finish

- check.mjs must read zero. Run `openpencil lint` and `openpencil fonts`: Styrene B and Inter, nothing substituted.
- Export every frame in both modes, and look at every new or changed frame at full size in both modes. Fix what you see: overlap, clipping, text that doesn't fit, uneven spacing, weak contrast.
- Write the report to /tmp/md-build/report2.md: what changed, the frame count per page, the check result, the exceptions and any concerns.
