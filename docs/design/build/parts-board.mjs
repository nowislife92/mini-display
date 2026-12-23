import { F, Comp, CSet, I, T, Ico, Dot } from './jsx.mjs';

const pv = (n, d) => `=property(${JSON.stringify(n)},${d})`;
// Each part: { name, desc, jsx } ; jsx is a full Component/ComponentSet element.
export const BOARD_PARTS = [];
const add = (name, desc, jsx, o = {}) => BOARD_PARTS.push({ name, desc, jsx, ...o });

add('Board/Hairline', 'A one-pixel line between tiles or rows. Horizontal or vertical.',
  CSet('Board/Hairline', {},
    Comp('Direction=Horizontal', { w: 440, h: 1, bg: 'B.Line/Hair' }),
    Comp('Direction=Vertical', { w: 1, h: 388, bg: 'B.Line/Hair' })));

add('Board/Link mark', 'How the board is linked to the Mac: Wi-Fi, Bluetooth, or none (crossed out, faint).',
  CSet('Board/Link mark', {},
    Comp('Link=Wi-Fi', { w: 18, h: 18 }, Ico('wifi', 18, 'B.Text/Dim')),
    Comp('Link=Bluetooth', { w: 18, h: 18 }, Ico('bluetooth', 18, 'B.Text/Dim')),
    Comp('Link=None', { w: 18, h: 18 }, Ico('wifi-off', 18, 'B.Text/Faint'))));

const deskStat = (d, dot, label) => Comp(`Desk=${d}`, { flex: 'row', items: 'center', gap: 'S8' },
  Dot('Dot', 13, dot), T('Board/Header', 'B.Text/Primary', 'Here', { prop: ['Label', 'Here'], name: 'Label' }));
add('Board/Status pill', 'The status at the right of the header (the H3b header): a 13 px dot in the state\'s colour and the word at 30, with no outline. Here is green, Phone amber, Away grey. Chats puts an orange dot and "1 chat" (or "N chats") in the same slot while chats wait. A change the Mac has not confirmed yet shows the word in Dim.',
  CSet('Board/Status pill', {},
    deskStat('Here', 'B.State/Ok', 'Here'),
    deskStat('Phone', 'B.State/Warn', 'Phone'),
    deskStat('Away', 'B.Text/Dim', 'Away'),
    deskStat('Chats', 'B.Mark/In use', '1 chat')));

const clawd = (o) => F('Clawd', { w: 56, h: 37, ...o });
add('Board/Header', 'The top 72 px of the home, detail, alert and chat screens (the H3b header, §39): one row, every item on one baseline at 30. The time with AM/PM at 17 in Dim and the link mark, Clawd centred in the space between, the weather (icon and temperature, full white, hidden with Weather off), 24 px of space and the status. Set the link and the status through the nested parts. Nothing shifts between states.',
  Comp('Board/Header', { w: 480, h: 72, flex: 'row', items: 'center', px: 'S24' },
    F('Time group', { flex: 'row', items: 'baseline', gap: 'S4' },
      T('Board/Header', 'B.Text/Primary', '10:15', { prop: ['Time', '10:15'], name: 'Time' }),
      T('Board/AM PM', 'B.Text/Dim', 'AM', { prop: ['Meridiem', 'AM'], name: 'Meridiem' }),
      I('Board/Link mark', { Link: 'Wi-Fi' }, { name: 'Link mark', exposed: true })),
    F('Space before Clawd', { grow: 1, w: 1, h: 1 }),
    clawd({}),
    F('Space after Clawd', { grow: 1, w: 1, h: 1 }),
    F('Weather', { flex: 'row', items: 'center', gap: 'S8', visible: pv('Weather', true) },
      Ico('cloud', 26, 'B.Text/Primary'),
      T('Board/Header', 'B.Text/Primary', '41°', { prop: ['Temperature', '41°'], name: 'Temperature', w: 56 }),
      F('Gap', { w: 16, h: 1 })),
    I('Board/Status pill', { Desk: 'Away', Label: 'Away' }, { name: 'Status pill', exposed: true })));

const BARS = {
  'Tile': { w: 196, h: 7, fill: 'B.Bar/Fill', pace: true },
  'Spent': { w: 196, h: 7, fill: 'B.Bar/Spent' },
  'Wide': { w: 416, h: 7, fill: 'B.Bar/Fill', pace: true }, 'Spent wide': { w: 416, h: 7, fill: 'B.Bar/Spent' },
  'Detail': { w: 416, h: 8, fill: 'B.Bar/Fill', pace: true }, 'Plain': { w: 416, h: 8, fill: 'B.Bar/Fill' },
};
add('Board/Bar', 'The usage bar. The fill is the share left and empties as the account is used; the tick is the pace. Spent is a full dark-orange bar at the limit. Tile and Wide are 7 px, Detail and Plain are 8 px. Fill and tick are set per use.',
  CSet('Board/Bar', {}, ...Object.entries(BARS).map(([k, b]) =>
    Comp(`Kind=${k}`, { w: b.w, h: b.h, rounded: b.h === 6 ? 'R3' : 'R4', bg: 'B.Bar/Track' },
      F('Fill', { x: 0, y: 0, w: k.startsWith('Spent') ? b.w : Math.round(b.w / 2), h: b.h, rounded: 'R4', bg: b.fill }),
      b.pace ? F('Pace', { x: 0, y: 0, w: b.w, h: b.h, flex: 'row', items: 'center' },
        F('Lead', { w: Math.round(b.w / 4), h: b.h }), F('Tick', { w: 2, h: 14, bg: 'B.Bar/Pace' })) : ''))));

const tileVars = [];
const TV = [['Normal', 'Runs Out'], ['Normal', 'Lasts'], ['Limit', 'Lasts'], ['Stale', 'Lasts']];
for (const [st, run] of TV) {
  const bar = st === 'Limit' ? 'Spent' : 'Tile';
  const runs = st === 'Normal' && run === 'Runs Out';
  // usage_ink: red at the limit, amber while it runs out before the reset, Dim for a stale reading.
  const pct = st === 'Limit' ? 'B.State/Bad' : st === 'Stale' ? 'B.Text/Dim' : runs ? 'B.State/Warn' : 'B.Text/Primary';
  const l1 = st === 'Limit' ? 'B.Text/Primary' : 'B.Text/Dim';
  const l2 = st === 'Limit' ? 'B.State/Bad' : runs ? 'B.State/Warn' : 'B.Text/Dim';
  tileVars.push(Comp(`State=${st}, Outlook=${run}`, { w: 220, h: 194, flex: 'col', gap: 'S8', p: 'S12' },
    F('Name row', { flex: 'row', items: 'center', gap: 'S8' },
      T('Board/Body', 'B.Text/Primary', 'Work', { prop: ['Name', 'Work'], name: 'Name' }),
      Dot('In use dot', 8, 'B.Mark/In use', { visible: pv('In use', true) })),
    T('Board/Tile figure', pct, '7%', { prop: ['Percent', '7%'], name: 'Percent' }),
    I('Board/Bar', { Kind: bar }, { name: 'Bar' }),
    F('Lines', { flex: 'col' },
      T('Board/Name', l1, 'Resets 1d 0h', { prop: ['Line 1', 'Resets 1d 0h'], name: 'Line 1' }),
      T('Board/Name', l2, 'Out in 10h 49m', { prop: ['Line 2', 'Out in 10h 49m'], name: 'Line 2' }))));
}
add('Board/Tile', 'One account on the home screen, 220 × 194 (name 24, % left 52, a 7 px bar, two lines at 20, 12 px padding; no Fable line). Runs Out turns the percentage and the second line amber: any forecast that runs out before the reset. Limit shows a red 0%, the spent bar, "Back in" and "Limit reached". Stale keeps its last percentage and its bar, with the percentage and the lines in Dim and "Stale" where the run-out line goes: a stale forecast cannot describe the pace.',
  CSet('Board/Tile', {}, ...tileVars));

// Two or three accounts: full-width rows, the same parts. With three the two lines sit beside the figure.
const wideVars = [];
for (const n of ['2', '3']) for (const [st, run] of TV) {
  const runs = st === 'Normal' && run === 'Runs Out';
  const pct = st === 'Limit' ? 'B.State/Bad' : st === 'Stale' ? 'B.Text/Dim' : runs ? 'B.State/Warn' : 'B.Text/Primary';
  const l1 = st === 'Limit' ? 'B.Text/Primary' : 'B.Text/Dim';
  const l2 = st === 'Limit' ? 'B.State/Bad' : runs ? 'B.State/Warn' : 'B.Text/Dim';
  const nameRow = F('Name row', { flex: 'row', items: 'center', gap: 'S8' },
    T('Board/Body', 'B.Text/Primary', 'Work', { prop: ['Name', 'Work'], name: 'Name' }),
    Dot('In use dot', 8, 'B.Mark/In use', { visible: pv('In use', true) }));
  const figure = T('Board/Tile figure', pct, '7%', { prop: ['Percent', '7%'], name: 'Percent' });
  const bar = I('Board/Bar', { Kind: st === 'Limit' ? 'Spent wide' : 'Wide' }, { name: 'Bar' });
  const lines = F('Lines', { flex: 'col' },
    T('Board/Name', l1, 'Resets 1d 0h', { prop: ['Line 1', 'Resets 1d 0h'], name: 'Line 1' }),
    T('Board/Name', l2, 'Out in 10h 49m', { prop: ['Line 2', 'Out in 10h 49m'], name: 'Line 2' }));
  wideVars.push(n === '2'
    ? Comp(`Accounts=${n}, State=${st}, Outlook=${run}`, { w: 440, h: 194, flex: 'col', gap: 'S8', p: 'S12' }, nameRow, figure, bar, lines)
    : Comp(`Accounts=${n}, State=${st}, Outlook=${run}`, { w: 440, h: 129, flex: 'col', gap: 'S4', p: 'S12' },
      F('Top', { flex: 'row', items: 'center' }, F('Left', { w: 216, flex: 'col' }, nameRow, figure), lines), bar));
}
add('Board/Wide tile', 'One account on the home screen when two or three are shown: 440 × 194 or 440 × 129, with the same parts and states as Board/Tile. With three, the two lines sit to the right of the name and the figure.',
  CSet('Board/Wide tile', {}, ...wideVars));
for (const [name, ys] of [['Two', [194]], ['Three', [129, 258]]])
  add(`Board/${name} tiles`, `The home screen with ${name.toLowerCase()} accounts, 440 × 388, with a hairline between them. Drop Board/Wide tile rows into the Tiles slot.`,
    Comp(`Board/${name} tiles`, { w: 440, h: 388 },
      F('Tiles', { x: 0, y: 0, w: 440, h: 388, flex: 'col' }),
      ...ys.map((y, i) => I('Board/Hairline', { Direction: 'Horizontal' }, { name: 'Line ' + (i + 1), position: 'absolute', x: 0, y }))),
    { slot: 'Tiles' });

add('Board/Tile grid', 'The four-tile grid of the home screen, 440 × 388 from x 20 and y 76, with its two hairlines. Drop the tiles into the Tiles slot.',
  Comp('Board/Tile grid', { w: 440, h: 388 },
    F('Tiles', { x: 0, y: 0, w: 440, h: 388, flex: 'row', wrap: true }),
    I('Board/Hairline', { Direction: 'Vertical' }, { name: 'Vertical line', position: 'absolute', x: 220, y: 0 }),
    I('Board/Hairline', { Direction: 'Horizontal' }, { name: 'Horizontal line', position: 'absolute', x: 0, y: 194 })),
  { slot: 'Tiles' });

const toast = (kind, mark, msg) => Comp(`Kind=${kind}`, { flex: 'row', items: 'center', gap: 'S12', h: 52, px: 'S24', rounded: 'R26', bg: 'B.Surface/Toast', stroke: 'B.Line/Toast', strokeWidth: 1 },
  mark, T('Board/Body', 'B.Text/Primary', msg, { prop: ['Message', 'Desk status: Phone'], name: 'Message' }));
add('Board/Toast pill', 'A static pill in the header band, with no motion. "<Account> is back" (Done: a green check) and "<Account> limit reached" (Limit: a red dot in the same 20 px place; lowercase "limit") stay for 4 s. Desk is a setting that was saved ("Desk status: Phone", a dot in the desk colour, always black like the band), for 2 s. In Light, Done and Limit turn white with a light edge; Desk stays black.',
  CSet('Board/Toast pill', {},
    toast('Done', Ico('check', 20, 'B.State/Ok'), 'Desk status: Phone'),
    toast('Limit', F('Mark', { w: 20, h: 20, flex: 'row', items: 'center', justify: 'center' }, Dot('Dot', 14, 'B.State/Bad')), 'Client limit reached'),
    toast('Desk', F('Mark', { w: 20, h: 20, flex: 'row', items: 'center', justify: 'center' }, Dot('Dot', 14, 'B.State/Warn')), 'Desk status: Phone')));

add('Board/Toast band', 'The band that covers the header while a pill shows, with the pill centred in it. Back and limit pills use the screen colour for the band; a saved setting uses black.',
  Comp('Board/Toast band', { w: 480, h: 72, flex: 'row', items: 'center', justify: 'center', bg: 'B.Surface/Screen' },
    I('Board/Toast pill', {}, { name: 'Toast pill', exposed: true })));

add('Board/Switch pill', 'The confirmation of a button that turns something on or off (sounds, night clock, knocks, face): an icon, the name, On or Off in Dim, and a switch. It is a static pill for 1.5 s and always black.',
  Comp('Board/Switch pill', { flex: 'row', items: 'center', gap: 'S12', h: 52, px: 'S24', rounded: 'R26', bg: 'B.Surface/Toast', stroke: 'B.Line/Toast', strokeWidth: 1 },
    Ico('bell', 20, 'B.Text/Primary'),
    T('Board/Body', 'B.Text/Primary', 'Sounds', { prop: ['Name', 'Sounds'], name: 'Name' }),
    T('Board/Name', 'B.Text/Primary', 'On', { prop: ['State', 'On'], name: 'State' }),
    F('Switch', { w: 46, h: 26, rounded: 'R16', bg: 'B.Text/Primary', flex: 'row', items: 'center', justify: 'end', px: 'S4' }, Dot('Knob', 20, 'B.Surface/Toast'))));
add('Board/Switch band', 'The black band over the header with a switch pill centred in it.',
  Comp('Board/Switch band', { w: 480, h: 72, flex: 'row', items: 'center', justify: 'center', bg: 'B.Surface/Screen' },
    I('Board/Switch pill', {}, { name: 'Switch pill', exposed: true })));

add('Board/Step', 'One of the ten brightness steps, lit or dark.',
  CSet('Board/Step', {},
    Comp('State=On', { w: 26, h: 10, rounded: 'R5', bg: 'B.Text/Primary' }),
    Comp('State=Off', { w: 26, h: 10, rounded: 'R5', bg: 'B.Bar/Track' })));

add('Board/Steps', 'Ten brightness steps, 26 wide and 6 apart. The lit ones are the level: set the width of Lit per use (32 per step, less 6).',
  Comp('Board/Steps', { w: 314, h: 10 },
    F('Track', { x: 0, y: 0, w: 314, h: 10 }, ...Array.from({ length: 10 }, (_, i) => I('Board/Step', { State: 'Off' }, { name: 'Off ' + (i + 1), x: i * 32, y: 0 }))),
    F('Lit', { x: 0, y: 0, w: 220, h: 10, overflow: 'hidden' }, ...Array.from({ length: 10 }, (_, i) => I('Board/Step', { State: 'On' }, { name: 'On ' + (i + 1), x: i * 32, y: 0 })))));

add('Board/Brightness card', 'The card low on the screen (360 × 134 at y 306) while brightness changes, for 1.5 s: the value (1 to 10) and ten steps. The level is the Value text and the width of Lit in Steps. The card is always black with light ink, in Light too: set the Dark mode of Board on the instance.',
  Comp('Board/Brightness card', { w: 360, h: 134, flex: 'col', items: 'center', justify: 'center', gap: 'S24', px: 'S20', rounded: 'R22', bg: 'B.Surface/Toast', stroke: 'B.Line/Toast', strokeWidth: 1 },
    F('Title row', { w: 'fill', flex: 'row', items: 'center', justify: 'between', px: 'S8' },
      F('Label', { flex: 'row', items: 'center', gap: 'S8' }, Ico('sun', 22, 'B.Text/Dim'), T('Board/Name', 'B.Text/Dim', 'Brightness', { name: 'Brightness' })),
      T('Board/Time', 'B.Text/Primary', '7', { prop: ['Value', '7'], name: 'Value' })),
    I('Board/Steps', {}, { name: 'Steps' })));

add('Board/Scrim', 'Hides the screen behind a card, so the card reads alone.', Comp('Board/Scrim', { w: 480, h: 480, bg: 'B.Surface/Scrim' }));

const opt = (st) => Comp(`State=${st}`, { flex: 'row', items: 'center', h: 72 },
  F('Gutter', { w: 28, h: 12, flex: 'row', items: 'center' }, st === 'Selected' ? Dot('Dot', 12, 'B.Mark/In use') : ''),
  T('Board/Chat', st === 'Selected' ? 'B.Text/Primary' : 'B.Text/Dim', 'Here', { prop: ['Label', 'Here'], name: 'Label' }));
add('Board/Picker option', 'One choice in the desk-status picker. Every row keeps a gutter at the left, so the words share one edge; the chosen one is bright with an orange dot in the gutter.',
  CSet('Board/Picker option', {}, opt('Selected'), opt('Default')));

const prog = (k, w, fill, fw) => Comp(`Kind=${k}`, { w, h: 4, rounded: 'R2', bg: 'B.Line/Hair' }, F('Fill', { x: 0, y: 0, w: fw, h: 4, rounded: 'R2', bg: fill }));
add('Board/Progress line', 'A thin 4 px line: the picker countdown (orange), the Wi-Fi join or the update (light). Set the width of Fill per use.',
  CSet('Board/Progress line', {}, prog('Picker', 400, 'B.Bar/Fill', 180), prog('Joining', 180, 'B.Text/Primary', 90), prog('Update', 240, 'B.Text/Primary', 120)));

const iconBox = (n, sz, r, role) => F('Icon', { w: sz, h: sz, rounded: r, bg: 'B.Surface/Icon', flex: 'row', items: 'center', justify: 'center' },
  T(role, 'B.Text/Primary', 'AT', { prop: ['Initial', 'AT'], name: 'Initial' }));
add('Board/Chat row', 'One waiting chat in the list: the project asking (24) and the chat title. All rows share one title size: the largest of 44, 36 and 28 that fits every title in Styrene B, which is 28 for these titles.',
  Comp('Board/Chat row', { w: 416, h: 112, flex: 'row', items: 'center', gap: 'S16' },
    F('Divider', { position: 'absolute', x: 0, y: 0, w: 416, h: 1, bg: 'B.Line/Hair', visible: pv('Divider', true) }),
    iconBox('Icon', 44, 'R11', 'Board/Name'),
    F('Texts', { flex: 'col' },
      T('Board/Body', 'B.Text/Dim', 'Atlas / main', { prop: ['Who', 'Atlas / main'], name: 'Who' }),
      T('Board/Name large', 'B.Text/Primary', 'Fix the login screen', { prop: ['Title text', 'Fix the login screen'], name: 'Title' }))));

add('Board/Chat card', 'The single waiting chat, centred: icon, the project asking, and the title over two lines.',
  Comp('Board/Chat card', { w: 416, flex: 'col', items: 'center', gap: 'S16' },
    iconBox('Icon', 72, 'R16', 'Board/Title'),
    T('Board/Name large', 'B.Text/Dim', 'Atlas / main', { prop: ['Who', 'Atlas / main'], name: 'Who' }),
    T('Board/Figure', 'B.Text/Primary', 'Review the release notes', { prop: ['Title text', 'Review the release notes'], name: 'Title', textAlign: 'center', w: 'fill' })));

const burst = (n, cx, cy, r0, r1) => Array.from({ length: n }, (_, i) => { const a = (i * 360 / n) * Math.PI / 180; const f = (r) => `${+(cx + r * Math.sin(a)).toFixed(2)} ${+(cy - r * Math.cos(a)).toFixed(2)}`; return `M${f(r0)} L${f(r1)}`; }).join(' ');
add('Board/Claude mark', 'A one-colour stand-in for the Claude mark, 72 px in Mark/In use: what a standalone question shows where a chat shows its project icon. The real art (claude_mark.h) replaces it. It is never a letter in a tile.',
  Comp('Board/Claude mark', { w: 72, h: 72 }, `<Vector name="Starburst" d=${JSON.stringify(burst(8, 36, 36, 9, 32))} w={72} h={72} stroke={B('Mark/In use')} strokeWidth={7} strokeCap="round" />`));
add('Board/Question card', 'A question with no chat of its own (a hook, or a notice that has no project yet), centred under the header: the Claude mark, "Claude" at 28 in Dim and the message at 36, up to five lines, ending in an ellipsis past that. It takes the whole screen like a waiting chat and leaves after 2 minutes or a tap.',
  Comp('Board/Question card', { w: 416, flex: 'col', items: 'center', gap: 'S16' },
    I('Board/Claude mark', {}, { name: 'Claude mark' }),
    T('Board/Name large', 'B.Text/Dim', 'Claude', { name: 'Who' }),
    T('Board/Title', 'B.Text/Primary', 'Should I merge this into main or release?', { prop: ['Message', 'Should I merge this into main or release?'], name: 'Message', textAlign: 'center', w: 'fill' })));

const noticeText = (role, color, text, prop, y, name) => T(role, color, text, { prop: [prop, text], name, x: 0, y, w: 480, textAlign: 'center' });
const notice = (kind, icon, iconColor, withBar) => Comp(`Kind=${kind}`, { w: 480, h: 480 },
  Ico(icon, 64, iconColor, { x: 208, y: 128 }),
  noticeText('Board/Title', 'B.Text/Primary', 'Joining Wi-Fi', 'Title', 212, 'Title'),
  noticeText('Board/Body', 'B.Text/Dim', 'Home Network', 'Detail', 260, 'Detail'),
  withBar ? I('Board/Progress line', { Kind: 'Joining' }, { name: 'Progress', x: 150, y: 312, overrides: { 'Fill:width': 72 } }) : '',
  noticeText('Board/Meta', 'B.Text/Dim', 'Bluetooth stays on as a backup', 'Note', 425, 'Note'));
add('Board/Notice', 'A full-screen message: joining Wi-Fi, or Wi-Fi that failed. Icon, title and subtitle sit at the same heights in both; the footnote sits near the bottom.',
  CSet('Board/Notice', {}, notice('Joining', 'wifi', 'B.Text/Primary', true), notice('Failed', 'wifi-off', 'B.State/Bad', false)));

add('Board/Clock face', 'The screen when the Mac has not been heard from for two minutes: a big clock, the date, and a quiet note (words in Dim; Faint is for marks only). It is always black, whatever the Appearance: pin the Dark mode of Board on the frame.',
  Comp('Board/Clock face', { w: 480, h: 480, flex: 'col', items: 'center', justify: 'between', pb: 'S48' },
    F('Time and date', { grow: 1, flex: 'col', items: 'center', justify: 'center', gap: 'S8' },
      T('Board/Clock', 'B.Text/Primary', '10:15', { prop: ['Time', '10:15'], name: 'Time' }),
      T('Board/Body', 'B.Text/Dim', 'Tuesday, December 15', { prop: ['Date', 'Tuesday, December 15'], name: 'Date' })),
    F('Offline note', { flex: 'row', items: 'center', gap: 'S8' }, Ico('wifi-off', 16, 'B.Text/Faint'),
      T('Board/Meta', 'B.Text/Dim', 'Mac is offline', { prop: ['Note', 'Mac is offline'], name: 'Note' }))));

add('Board/Night clock', 'The board at night, while the Mac is locked: the time (PM after the minutes, baseline-aligned, 6 px apart) and the date in sentence case 12 px below, both in Dim, centred as one stack. It is always dark and ignores the Appearance setting.',
  Comp('Board/Night clock', { w: 480, h: 480, flex: 'col', items: 'center', justify: 'center', bg: 'B.Surface/Screen' },
    F('Time row', { flex: 'row', items: 'baseline' },
      T('Board/Clock', 'B.Text/Dim', '10:15', { prop: ['Time', '10:15'], name: 'Time' }),
      F('Gap 6', { w: 6, h: 1 }),
      T('Board/Body', 'B.Text/Dim', 'AM', { prop: ['Meridiem', 'AM'], name: 'Meridiem' })),
    F('Gap 12', { w: 1, h: 12 }),
    T('Board/Body', 'B.Text/Dim', 'Tuesday, December 15', { prop: ['Date', 'Tuesday, December 15'], name: 'Date' })));

const sig = (name, colour, d, text) => F(name, { flex: 'row', items: 'center', gap: 'S8' }, Dot('Dot', d, colour), T('Board/Name', 'B.Text/Night signal', text, { prop: [name, text], name: name + ' text' }));
add('Board/Night clock, signals', 'The night clock with signals: one centred stack. The time (12-hour, PM after the minutes, on the same baseline, 6 px apart), the date in sentence case 12 px below, the weather 28 px below that, and the signals row 16 px below that: the desk status with its dot in the desk colour, 24 px, then the waiting chats with an orange dot. The weather and the signal lines end in an ellipsis when they run past the width, never wrapping; the desk dot is 14 px, the chat dot 10. The signals are in a light grey, not Dim. Always dark, like the night clock.',
  Comp('Board/Night clock, signals', { w: 480, h: 480, flex: 'col', items: 'center', justify: 'center', bg: 'B.Surface/Screen' },
    F('Time row', { flex: 'row', items: 'baseline' },
      T('Board/Clock', 'B.Text/Dim', '12:58', { prop: ['Time', '12:58'], name: 'Time' }),
      F('Gap 6', { w: 6, h: 1 }),
      T('Board/Body', 'B.Text/Dim', 'PM', { prop: ['Meridiem', 'PM'], name: 'Meridiem' })),
    F('Gap 12', { w: 1, h: 12 }),
    T('Board/Body', 'B.Text/Dim', 'Wednesday, September 30', { prop: ['Date', 'Wednesday, September 30'], name: 'Date' }),
    F('Gap 28', { w: 1, h: 28 }),
    F('Weather', { flex: 'row', items: 'center', gap: 'S8' }, Ico('cloud', 22, 'B.Text/Primary'),
      T('Board/Label', 'B.Text/Primary', '41° · tonight 29°', { prop: ['Weather', '41° · tonight 29°'], name: 'Weather text' })),
    F('Gap 16', { w: 1, h: 16 }),
    F('Signals', { flex: 'row', items: 'center', gap: 'S24' },
      sig('Desk', 'B.State/Warn', 14, 'Phone'), sig('Chats', 'B.Mark/In use', 10, '3 chats waiting'))));

add('Board/Usage line', 'Seven daily points for the account on screen, 62 high; the last one (today) is dotted.',
  Comp('Board/Usage line', { w: 416, h: 62 },
    `<Vector name="Line" d="M6 40 L73 10 L140 10 L208 22 L276 34 L343 36 L410 50" w={416} h={62} stroke={B('Bar/Fill')} strokeWidth={4} strokeJoin="round" />`,
    Dot('Today', 12, 'B.Mark/In use', { x: 404, y: 44 })));

const barRow = (label, right, nm, kind, ov) => F(nm, { flex: 'col', gap: 'S4', w: 'fill' },
  F('Label row', { w: 'fill', flex: 'row', justify: 'between', items: 'center' }, T('Board/Label', 'B.Text/Primary', label, { name: 'Label' }), T('Board/Label', 'B.Text/Dim', right, { name: 'Value' })),
  I('Board/Bar', { Kind: kind }, { name: nm + ' bar', overrides: ov }));
add('Board/Detail', 'The account detail, % used (the percentage is amber while the account runs out before its reset, red at the limit): name 28, % used 96 with "used" at 26, the reset at 26 and the run-out line at 24, three labelled bars at 22 (Weekly with its pace tick, 5-hour and Fable, each as % left), "Last 7 days" at 20 over a 62 px line.',
  Comp('Board/Detail', { w: 480, flex: 'col', gap: 0, px: 'S32' },
    F('Name row', { flex: 'row', items: 'center', gap: 'S8' },
      T('Board/Name large', 'B.Text/Primary', 'Work', { prop: ['Name', 'Work'], name: 'Name' }),
      Dot('In use dot', 10, 'B.Mark/In use')),
    F('Figure row', { flex: 'row', items: 'baseline', gap: 'S8' },
      T('Board/Detail figure', 'B.Text/Primary', '62%', { prop: ['Percent', '62%'], name: 'Percent' }),
      T('Board/Detail line', 'B.Text/Dim', 'used', { name: 'Used' })),
    T('Board/Detail line', 'B.Text/Primary', 'Resets Fri 1:28 AM', { prop: ['Resets', 'Resets Fri 1:28 AM'], name: 'Resets' }),
    T('Board/Body', 'B.Text/Dim', "Won't run out", { prop: ['Out in', "Won't run out"], name: 'Out in' }),
    barRow('Weekly', '38% left', 'Weekly', 'Detail', { 'Fill:width': 158, 'Lead:width': 253 }),
    barRow('5-hour', '69% left', '5-hour', 'Plain', { 'Fill:width': 287 }),
    barRow('Fable', '64% left', 'Fable', 'Plain', { 'Fill:width': 266 }),
    T('Board/Name', 'B.Text/Dim', 'Last 7 days', { name: 'Last 7 days' }),
    I('Board/Usage line', {}, { name: 'Usage line' })));

// ---- Start-up (§13) ----
// ---- Start-up (§16): one continuous screen. The mark and the name sit at the same place in every frame. ----
// The mark is 170 in a 100-unit box (92 from the top); the line is the boot path scaled to it.
const K170 = 1.7;
const BOOT_LINE = [['M', 72, 44], ['V', 61], ['A', 11, 11, 0, 0, 1, 61, 72], ['H', 39], ['A', 11, 11, 0, 0, 1, 28, 61], ['V', 50]]
  .map(([c, ...a]) => c + a.map((v, i) => (c === 'A' && i >= 2 && i <= 4 ? v : +(v * K170).toFixed(1))).join(' ')).join(' ');
const mark = () => I('Logo/Mark', { Tone: 'Board' }, { name: 'Mark', x: 155, y: 92, w: 170, h: 170 });
const bootName = () => T('Board/Name large', 'B.Text/Primary', 'Mini Display', { name: 'Name', x: 0, y: 279, w: 480, textAlign: 'center' });
const stat = () => T('Board/Label', 'B.Text/Dim', 'Connecting to your Mac', { prop: ['Status', 'Connecting to your Mac'], name: 'Status', x: 0, y: 330, w: 480, textAlign: 'center' });
const foot = () => T('Board/Meta', 'B.Text/Dim', 'Over Wi-Fi  /  Home Network', { prop: ['Footer', 'Over Wi-Fi  /  Home Network'], name: 'Footer', x: 0, y: 426, w: 480, textAlign: 'center' });
add('Board/Start-up', 'One start-up screen. Drawing: the line runs clockwise from just under the dot. Drawn: the dot has filled and the name has risen. Connecting: the same, with a status at 22 and a footer at 16 ("Over Wi-Fi  /  <network>"), both in Dim, never fading in; the dot breathes (scale to about 0.72 and 50% opacity, a 1.8 s cycle). First Time adds the line "Open Mini Display on your Mac" and the footer "Board name: Mini Display". Use Status for "Reading your usage" once connected. The mark (170 px) and the name (28) never move. Every word on it is Dim or brighter.',
  CSet('Board/Start-up', {},
    Comp('Stage=Drawing', { w: 480, h: 480 }, `<Vector name="Line" x={155} y={92} w={170} h={170} d=${JSON.stringify(BOOT_LINE)} stroke={B('Text/Primary')} strokeWidth={14} />`),
    Comp('Stage=Drawn', { w: 480, h: 480 }, mark(), bootName()),
    Comp('Stage=Connecting', { w: 480, h: 480 }, mark(), bootName(), stat(), foot()),
    Comp('Stage=First Time', { w: 480, h: 480 }, mark(), bootName(), stat(),
      T('Board/Meta large', 'B.Text/Dim', 'Open Mini Display on your Mac', { prop: ['Hint', 'Open Mini Display on your Mac'], name: 'Hint', x: 0, y: 362, w: 480, textAlign: 'center' }), foot())));

const su = (name, ...kids) => Comp(name, { w: 480, h: 480 }, ...kids);
const centred = (role, color, text, prop, y, name, extra = {}) => T(role, color, text, { prop: [prop, text], name, x: 0, y, w: 480, textAlign: 'center', ...extra });
add('Board/Install', 'Confirm a board update: the installed version, then tap the screen to install, or wait 30 s to skip.',
  su('Board/Install', I('Logo/Mark', { Tone: 'Board' }, { name: 'Mark', x: 186, y: 74, w: 108, h: 108 }),
    centred('Board/Title', 'B.Text/Primary', 'Install the update?', 'Title', 208, 'Title'),
    centred('Board/Name', 'B.Text/Dim', 'Installed: mini-2.9.6', 'Line 1', 265, 'Line 1'),
    centred('Board/Body', 'B.Text/Primary', 'Tap the screen to install', 'Line 2', 342, 'Line 2'),
    centred('Board/Meta large', 'B.Text/Dim', 'or wait 30 s to skip', 'Line 3', 380, 'Line 3')));
add('Board/Updating', 'The board is updating: the percentage and a progress line. It restarts into the boot when done.',
  su('Board/Updating', I('Logo/Mark', { Tone: 'Board' }, { name: 'Mark', x: 186, y: 84, w: 108, h: 108 }),
    centred('Board/Title', 'B.Text/Primary', 'Updating', 'Title', 216, 'Title'),
    centred('Board/Figure', 'B.Text/Primary', '42%', 'Percent', 270, 'Percent'),
    I('Board/Progress line', { Kind: 'Update' }, { name: 'Progress', x: 120, y: 348, overrides: { 'Fill:width': 101 } }),
    centred('Board/Meta', 'B.Text/Dim', 'Keep the board plugged in', 'Caption', 416, 'Caption')));

