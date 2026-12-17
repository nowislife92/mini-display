# Mini Display design file

`Mini_Display.fig` is the one design file for the Mini Display board and its Mac app. It is built by a script and every screen is a draft.

## What is in it

| Page | Holds |
| --- | --- |
| 00 Cover | What the file is, how to read it, how to switch Dark and Light. |
| 01 Foundations | Board and App colour roles in both modes, the type roles, the spacing and radius scales. |
| 02 Components | Every part the screens use, one section each, each marked Draft with a "when to use it" line. |
| 10 Board | Screens in six groups, each a Section holding its screens: Start-up (one sequence: drawing, drawn, connecting, reading your usage, first time; then install and updating), Home, Wi-Fi setup, Alerts and settings (Back alert, Limit reached, Brightness, Setting changed, Desk status picker), Chats, No link (Mac offline, Night clock, Night clock with signals). All 480 × 480, radius 40, no bezel. |
| 20 Mac app | Five groups: Waiting (with chats, and with none), Usage, Board, Accounts and settings, Menu bar and notifications. Every window is 1020 × 720 with the page clipped; beside Usage, Usage offline, Board, Accounts and Settings sits a "<Screen>, whole" frame at full length. The Wi-Fi sheet is over the 720 Board window. Menu bar items (600 wide), the menu panel (340) and the notifications (360) keep their own sizes. |
| 30 Logo | The app icon at 512, 128 and 32, and the menu bar mark on a dark and a light bar. |

Each screen sits in a section named for it, and holds one frame named `<Screen> · Light`. Sections run left to right in the order a person meets them, 40 apart.

## Dark and Light

Every screen is drawn once, in Light. To see it in Dark, select its section or frame, open Appearance, and set the **Board** mode (board screens) or the **App** mode (Mac screens) to Dark. The board ships Dark by default.

## Rebuild and check

```
node docs/design/build/build.mjs      # builds Mini_Display.fig from nothing (OpenPencil CLI 0.18.0)
node docs/design/build/check.mjs      # the zero check
node docs/design/build/export.mjs     # every screen in Light and Dark, to docs/design/exports (git-ignored)
# MD_FIG=/tmp/x.fig builds, checks and exports a copy elsewhere (MD_EXPORTS=<dir> for the PNGs)
node docs/design/build/readme.mjs     # rewrites this file
```

The file must not be open in the OpenPencil app while the build writes it.

## Variable collections

- **Primitives** (one mode): raw colours on ramps (`Neutral/…`, `Warm/…`, `Orange/…`, `Amber/…`, `Red/…`, `Rust/…`, `Green/…`; bigger is darker), `Space/…`, `Radius/…`, `Type/…`.
- **Board** and **App** (modes Light, then Dark): roles that alias Primitives.
- **Canvas** (one mode): the canvas's own colours, used on the Cover and Foundations.

Spacing scale: 4, 8, 12, 16, 20, 24, 32, 40, 48, 64 (40, 48, 64 for page layout only). Radius: 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 16, 22, 26, 40.

### Board roles
| Role | Dark | Light |
| --- | --- | --- |
| Surface/Screen | #000000 | #F5F4F1 |
| Text/Primary | #EEECE7 | #141413 |
| Text/Dim | #8F8D88 | #6B6964 |
| Text/Faint | #66655F | #85837D |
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
| Surface/Scrim | #000000FF | #F5F4F1FF |
| Pill/Away line | #5A3B33 | #E2B8AA |
| Pill/Away text | #D79A86 | #A2482C |

### App roles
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
| Mark/On in use | #000000 | #111111 |
| Chart/Account 1 | #EDEDED | #111111 |
| Chart/Account 2 | #9B9B9B | #6B6B6B |
| Chart/Account 3 | #5E5E5E | #B5B5B5 |
| Chart/Account 4 | #D97757 | #C8603F |

### Text styles
| Style | Font | Size | Notes |
| --- | --- | --- | --- |
| Board/Time | Styrene B Regular | 44 | line height 100% |
| Board/Clock | Styrene B Regular | 132 | line height 100% |
| Board/Figure | Styrene B Regular | 48 | line height 112% |
| Board/Tile figure | Styrene B Regular | 52 | line height 100%, tracking -2% |
| Board/Detail figure | Styrene B Regular | 96 | line height 100%, tracking -2% |
| Board/Detail line | Styrene B Regular | 26 | line height 120% |
| Board/Label | Styrene B Regular | 22 | line height 120% |
| Board/Footnote | Styrene B Regular | 15 | line height 120% |
| Board/Title | Styrene B Regular | 36 | line height 100% |
| Board/Chat | Styrene B Regular | 44 | line height 112% |
| Board/Name | Styrene B Regular | 20 | line height 120% |
| Board/Name large | Styrene B Regular | 28 | line height 120% |
| Board/Body | Styrene B Regular | 24 | line height 120% |
| Board/Meta | Styrene B Regular | 16 | line height 120% |
| Board/Meta large | Styrene B Regular | 18 | line height 120% |
| Board/Caption | Styrene B Regular | 16 | line height 120%, tracking 15%, caps |
| App/Title | Inter SemiBold | 22 | line height 130%, tracking -1% |
| App/Heading | Inter SemiBold | 15 | line height 130% |
| App/Body | Inter Regular | 14 | line height 130% |
| App/Row label | Inter Medium | 14 | line height 130% |
| App/Help | Inter Regular | 12 | line height 130% |
| App/Section label | Inter Medium | 12 | line height 130%, tracking 6%, caps |
| App/Figure | Inter Medium | 22 | line height 120%, tracking -2% |
| App/Small figure | Inter Medium | 16 | line height 130% |
| Canvas/Display | Inter SemiBold | 64 | line height 110%, tracking -2% |
| Canvas/Heading | Inter SemiBold | 28 | line height 120% |
| Canvas/Body | Inter Regular | 16 | line height 150% |
| Canvas/Label | Inter Medium | 14 | line height 150% |
| Canvas/Group | Inter SemiBold | 20 | line height 120% |

## Choices to know

- **Meters and steps.** A bar's fill is a child layer whose width is overridden on each instance (`Fill:width`), and the pace tick is moved by a spacer (`Lead:width`). Brightness steps are a lit layer whose width is overridden (`Lit:width`). Parts: `Board/Bar`, `App/Meter`, `Board/Steps`, `App/Steps`.
- **Containers are parts with slots.** `App/Window` (sidebar plus a Main slot), `App/Card`, `App/Group`, `App/Page bar`, `App/Menu panel`, `App/Also show` and `Board/Tile grid` hold their content in a slot. Frames in the screens are only the screen itself.
- **Variants** are `Property=Value` in Title Case, with kind apart from state. A value (a level, a count) is a text property or a width override, never a variant.
- **Words never sit on Faint.** Board `Text/Faint` (about 3.7:1 Dark, 3.5:1 Light) and App `Text/Mute` are for marks, rules, dots and icons only; every word uses `Text/Dim` or brighter.
- **Waiting chats (§46, §46a).** Waiting is the first sidebar page, with an orange count (`App/Sidebar` Chats=Waiting) or none (Chats=None). In the menu bar a waiting chat is a 4 pt dot with a 1.25 pt clear ring on an existing item's mark (`App/Menu bar item` Waiting); there is never a third item or a count.
- **Chat list.** One title size for all rows: the largest of 44, 36 and 28 that fits every title in Styrene B, which is 36.
- **Brightness scrim.** `Surface/Scrim` is fully opaque, so the tiles are hidden behind the card.
- **Sample data** is made up (Work, Side project, Client, Codex; round figures).
- **Provider marks** (`App/Provider mark`) are one-colour stand-ins: a six-ray starburst for Claude, a nested hexagon outline for Codex. The real logos replace them in the app.

## Exceptions

Each line below is read by `check.mjs`; an exception it finds that is not listed here fails the check.

- **logo-colours**: `Logo/Mark` (Tone=Logo) and `Logo/App icon` bind two Primitives (#111111 tile, #F4F4F2 mark) directly, because they are the logo's own colours.
- **clawd-image**: the Clawd image fill (`docs/design/assets/clawd.png`, 56 × 37) on the board headers; it is the official still, never redrawn.
- **meter-widths**: the fill, pace and lit widths of meters, bars and steps are set per use.
- **logo-geometry**: the mark is scaled from a 100-unit box and has fractional geometry; the check does not measure it.
- **touch-targets**: `openpencil lint` touch-target-size warnings on the 12 px window dots, chips and thin meters, which are pointer controls on the Mac.
