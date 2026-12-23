// Writes docs/design/README.md from the token tables:  node docs/design/build/readme.mjs
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { BOARD, APP, SPACE, RADIUS, ROLES } from './tokens.mjs';
const out = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'README.md');
const tbl = (rows) => '| Role | Dark | Light |\n| --- | --- | --- |\n' + rows.map(([r, d, l]) => `| ${r} | ${d} | ${l} |`).join('\n');
const type = '| Style | Font | Size | Notes |\n| --- | --- | --- | --- |\n' + Object.entries(ROLES).map(([n, r]) => `| ${n} | ${r.f} ${r.w} | ${r.s} | line height ${r.lh}%${r.ls ? `, tracking ${r.ls}%` : ''}${r.up ? ', caps' : ''} |`).join('\n');
fs.writeFileSync(out, `# Mini Display design file

\`Mini_Display.fig\` is the one design file for the Mini Display board and its Mac app. It is built by a script and every screen is a draft.

## What is in it

| Page | Holds |
| --- | --- |
| 00 Cover | What the file is, how to read it, how to switch Dark and Light. |
| 01 Foundations | Board and App colour roles in both modes, the type roles, the spacing and radius scales. |
| 02 Components | Every part the screens use, one section each, each marked Draft with a "when to use it" line. |
| 10 Board | Screens in six groups, each a Section holding its screens: Start-up (one sequence: drawing, drawn, connecting, reading your usage, first time; then install and updating), Home (with one to four accounts, a stale account and the account detail), Wi-Fi setup, Alerts and settings (Back alert, Limit reached, Brightness, Setting changed, Button confirmation, Desk status picker), Chats (one, several, and a question), No link (Mac offline, Night clock, Night clock with signals). All 480 × 480, radius 40, no bezel. |
| 20 Mac app | Five groups: Waiting (with chats, and with none), Usage, Board, Accounts and settings, Menu bar and notifications. Every window is 1020 × 720 with the page clipped; beside Usage, Usage offline, Board, Accounts and Settings sits a "<Screen>, whole" frame at full length. The Wi-Fi sheet is over the 720 Board window. Menu bar items (600 wide), the menu panel (340) and the notifications (360) keep their own sizes. |
| 30 Logo | The app icon at 512, 128 and 32, and the menu bar mark on a dark and a light bar. |

Each screen sits in a section named for it, and holds one frame named \`<Screen> · Light\`. Sections run left to right in the order a person meets them, 40 apart.

## Dark and Light

Every screen is drawn once, in Light. To see it in Dark, select its section or frame, open Appearance, and set the **Board** mode (board screens) or the **App** mode (Mac screens) to Dark. The board ships Dark by default.

## Rebuild and check

\`\`\`
node docs/design/build/build.mjs      # builds Mini_Display.fig from nothing (OpenPencil CLI 0.18.0)
node docs/design/build/check.mjs      # the zero check
node docs/design/build/export.mjs     # every screen in Light and Dark, to docs/design/exports (git-ignored)
# MD_FIG=/tmp/x.fig builds, checks and exports a copy elsewhere (MD_EXPORTS=<dir> for the PNGs)
node docs/design/build/readme.mjs     # rewrites this file
\`\`\`

The file must not be open in the OpenPencil app while the build writes it.

## Variable collections

- **Primitives** (one mode): raw colours on ramps (\`Neutral/…\`, \`Warm/…\`, \`Orange/…\`, \`Amber/…\`, \`Red/…\`, \`Rust/…\`, \`Green/…\`; bigger is darker), \`Space/…\`, \`Radius/…\`, \`Type/…\`.
- **Board** and **App** (modes Light, then Dark): roles that alias Primitives.
- **Canvas** (one mode): the canvas's own colours, used on the Cover and Foundations.

Spacing scale: ${SPACE.join(', ')} (40, 48, 64 for page layout only). Radius: ${RADIUS.join(', ')}.

### Board roles
${tbl(BOARD)}

### App roles
${tbl(APP)}

### Text styles
${type}

## Choices to know

- **Meters and steps.** A bar's fill is a child layer whose width is overridden on each instance (\`Fill:width\`), and the pace tick is moved by a spacer (\`Lead:width\`). Brightness steps are a lit layer whose width is overridden (\`Lit:width\`). Parts: \`Board/Bar\`, \`App/Meter\`, \`Board/Steps\`, \`App/Steps\`.
- **Containers are parts with slots.** \`App/Window\` (sidebar plus a Main slot), \`App/Card\`, \`App/Group\`, \`App/Page bar\`, \`App/Menu panel\`, \`App/Also show\` and \`Board/Tile grid\` hold their content in a slot. Frames in the screens are only the screen itself.
- **Variants** are \`Property=Value\` in Title Case, with kind apart from state. A value (a level, a count) is a text property or a width override, never a variant.
- **Words never sit on Faint.** Board \`Text/Faint\` (about 3.7:1 Dark, 3.5:1 Light) and App \`Text/Mute\` are for marks, rules, dots and icons only; every word uses \`Text/Dim\` or brighter.
- **Waiting chats (§46, §46a).** Waiting is the first sidebar page, with an orange count (\`App/Sidebar\` Chats=Waiting) or none (Chats=None). In the menu bar a waiting chat is a 4 pt dot with a 1.25 pt clear ring on an existing item's mark (\`App/Menu bar item\` Waiting); there is never a third item or a count.
- **Chat list.** One title size for all rows: the largest of 44, 36 and 28 that fits every title in Styrene B, which is 36.
- **Mac colours are the app's own.** The App roles are the values of \`Theme::dark\` and \`Theme::light\` in \`ui/theme.rs\` (the board's amber in Light is \`#955800\`, the Mac's \`#824C00\`). The usage bar is the brand orange with the board's ink for the pace tick; muted marks (\`Text/Mute\`) are only icons, dots and chevrons.
- **Pills are static.** Back, limit, setting and button pills do not slide or fade. Back and limit stay 4 s and follow the Appearance; a saved setting (2 s) and a button confirmation (1.5 s) are always black. The Brightness card, the picker, the night clock and the Mac-offline clock are always dark too, so their frames are pinned to the Dark mode of Board.
- **Brightness scrim.** \`Surface/Scrim\` is fully opaque, so the tiles are hidden behind the card.
- **Sample data** is made up (Work, Side project, Client, Codex; round figures).
- **Provider marks** (\`App/Provider mark\`) are one-colour stand-ins: a six-ray starburst for Claude, a nested hexagon outline for Codex. The real logos replace them in the app.

## Exceptions

Each line below is read by \`check.mjs\`; an exception it finds that is not listed here fails the check.

- **logo-colours**: \`Logo/Mark\` (Tone=Logo) and \`Logo/App icon\` bind two Primitives (#111111 tile, #F4F4F2 mark) directly, because they are the logo's own colours.
- **clawd-image**: the Clawd image fill (\`docs/design/assets/clawd.png\`, 56 × 37) on the board headers; it is the official still, never redrawn.
- **meter-widths**: the fill, pace and lit widths of meters, bars and steps are set per use.
- **logo-geometry**: the mark is scaled from a 100-unit box and has fractional geometry; the check does not measure it.
- **touch-targets**: \`openpencil lint\` touch-target-size warnings on the 12 px window dots, chips and thin meters, which are pointer controls on the Mac.
`);
console.log('wrote', out);
