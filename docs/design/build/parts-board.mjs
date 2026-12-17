import { F, Comp, CSet, I, T, Ico, Dot } from './jsx.mjs';

const pv = (n, d) => `=property(${JSON.stringify(n)},${d})`;
// Each part: { name, desc, jsx } ; jsx is a full Component/ComponentSet element.
export const BOARD_PARTS = [];
const add = (name, desc, jsx, o = {}) => BOARD_PARTS.push({ name, desc, jsx, ...o });

add('Board/Hairline', 'A one-pixel line between tiles or rows. Horizontal or vertical.',
  CSet('Board/Hairline', {},
    Comp('Direction=Horizontal', { w: 416, h: 1, bg: 'B.Line/Hair' }),
    Comp('Direction=Vertical', { w: 1, h: 384, bg: 'B.Line/Hair' })));

add('Board/Link mark', 'How the board is linked to the Mac: Wi-Fi, Bluetooth, or none (crossed out, faint).',
  CSet('Board/Link mark', {},
    Comp('Link=Wi-Fi', { w: 18, h: 18 }, Ico('wifi', 18, 'B.Text/Dim')),
    Comp('Link=Bluetooth', { w: 18, h: 18 }, Ico('bluetooth', 18, 'B.Text/Dim')),
    Comp('Link=None', { w: 18, h: 18 }, Ico('wifi-off', 18, 'B.Text/Faint'))));

const pillVar = (d, line, text) => Comp(`Desk=${d}`, { flex: 'row', items: 'center', h: 32, px: 'S16', rounded: 'R16', stroke: line, strokeWidth: 1 },
  T('Board/Caption', text, 'Here', { prop: ['Label', 'Here'], name: 'Label' }));
add('Board/Status pill', 'The desk status in the header: Here, Phone or Away. Away is tinted.',
  CSet('Board/Status pill', {},
    pillVar('Here', 'B.Line/Toast', 'B.Text/Dim'),
    pillVar('Phone', 'B.Line/Toast', 'B.Text/Dim'),
    pillVar('Away', 'B.Pill/Away line', 'B.Pill/Away text')));

const clawd = (o) => F('Clawd', { w: 56, h: 37, ...o });
add('Board/Header', 'The top 72 px of the home, detail and alert screens: time, link mark, Clawd and the desk-status pill. Set the link and the desk status through the nested parts.',
  Comp('Board/Header', { w: 480, h: 72, flex: 'row', items: 'center', justify: 'between', px: 'S32' },
    F('Time group', { flex: 'row', items: 'baseline', gap: 'S8' },
      T('Board/Time', 'B.Text/Primary', '10:15', { prop: ['Time', '10:15'], name: 'Time' }),
      T('Board/Meta large', 'B.Text/Dim', 'AM', { prop: ['Meridiem', 'AM'], name: 'Meridiem' }),
      I('Board/Link mark', { Link: 'Wi-Fi' }, { name: 'Link mark', exposed: true })),
    clawd({ position: 'absolute', x: 262, y: 18 }),
    I('Board/Status pill', { Desk: 'Away', Label: 'Away' }, { name: 'Status pill', exposed: true })));

add('Board/Chat header', 'The header while chats wait: smaller time, Clawd, and the count in orange.',
  Comp('Board/Chat header', { w: 480, h: 72, flex: 'row', items: 'center', gap: 'S16', px: 'S32' },
    F('Time group', { flex: 'row', items: 'baseline', gap: 'S8' },
      T('Board/Title', 'B.Text/Primary', '10:15', { prop: ['Time', '10:15'], name: 'Time' }),
      T('Board/Meta large', 'B.Text/Dim', 'AM', { prop: ['Meridiem', 'AM'], name: 'Meridiem' })),
    clawd({}),
    T('Board/Caption', 'B.Mark/In use', '1 chat waiting', { prop: ['Count', '1 chat waiting'], name: 'Count' })));

const BARS = {
  'Tile': { w: 184, h: 7, fill: 'B.Bar/Fill', pace: true },
  'Spent': { w: 184, h: 7, fill: 'B.Bar/Spent' },
  'Detail': { w: 416, h: 8, fill: 'B.Bar/Fill', pace: true }, 'Plain': { w: 416, h: 8, fill: 'B.Bar/Fill' },
};
add('Board/Bar', 'The usage bar. The fill is the share left and empties as the account is used; the tick is the pace. Spent is a full dark-orange bar at the limit. Tile is 7 px, Detail and Plain are 8 px. Fill and tick are set per use.',
  CSet('Board/Bar', {}, ...Object.entries(BARS).map(([k, b]) =>
    Comp(`Kind=${k}`, { w: b.w, h: b.h, rounded: b.h === 6 ? 'R3' : 'R4', bg: 'B.Bar/Track' },
      F('Fill', { x: 0, y: 0, w: k.startsWith('Spent') ? b.w : Math.round(b.w / 2), h: b.h, rounded: 'R4', bg: b.fill }),
      b.pace ? F('Pace', { x: 0, y: 0, w: b.w, h: b.h, flex: 'row', items: 'center' },
        F('Lead', { w: Math.round(b.w / 4), h: b.h }), F('Tick', { w: 2, h: 14, bg: 'B.Bar/Pace' })) : ''))));

const tileVars = [];
const TV = [['Normal', 'Runs Out'], ['Normal', 'Lasts'], ['Warning', 'Runs Out'], ['Limit', 'Lasts']];
for (const [st, run] of TV) {
  const bar = st === 'Limit' ? 'Spent' : 'Tile';
  const pct = st === 'Warning' ? 'B.State/Warn' : 'B.Text/Primary';
  const l1 = st === 'Limit' ? 'B.Text/Primary' : 'B.Text/Dim';
  const l2 = st === 'Limit' ? 'B.State/Bad' : run === 'Lasts' ? 'B.Text/Dim' : 'B.State/Warn';
  tileVars.push(Comp(`State=${st}, Outlook=${run}`, { w: 208, h: 192, flex: 'col', gap: 'S8', p: 'S12' },
    F('Name row', { flex: 'row', items: 'center', gap: 'S8' },
      T('Board/Body', 'B.Text/Primary', 'Work', { prop: ['Name', 'Work'], name: 'Name' }),
      Dot('In use dot', 8, 'B.Mark/In use', { visible: pv('In use', true) })),
    T('Board/Tile figure', pct, '7%', { prop: ['Percent', '7%'], name: 'Percent' }),
    I('Board/Bar', { Kind: bar }, { name: 'Bar' }),
    F('Lines', { flex: 'col' },
      T('Board/Name', l1, 'Resets 1d 0h', { prop: ['Line 1', 'Resets 1d 0h'], name: 'Line 1' }),
      T('Board/Name', l2, 'Out in 10h 49m', { prop: ['Line 2', 'Out in 10h 49m'], name: 'Line 2' }))));
}
add('Board/Tile', 'One account on the home screen (name 24, % left 52, a 7 px bar, two lines at 20, 12 px padding; no Fable line). Warning turns the percentage amber; Limit shows the spent bar, "Back in" and "Limit reached".',
  CSet('Board/Tile', {}, ...tileVars));

add('Board/Tile grid', 'The four-tile grid of the home screen, 416 × 384, with its two hairlines. Drop the tiles into the Tiles slot.',
  Comp('Board/Tile grid', { w: 416, h: 384 },
    F('Tiles', { x: 0, y: 0, w: 416, h: 384, flex: 'row', wrap: true }),
    I('Board/Hairline', { Direction: 'Vertical' }, { name: 'Vertical line', position: 'absolute', x: 207, y: 0 }),
    I('Board/Hairline', { Direction: 'Horizontal' }, { name: 'Horizontal line', position: 'absolute', x: 0, y: 191 })),
  { slot: 'Tiles' });

const toast = (kind, mark, msg) => Comp(`Kind=${kind}`, { flex: 'row', items: 'center', gap: 'S12', h: 52, px: 'S24', rounded: 'R26', bg: 'B.Surface/Toast', stroke: 'B.Line/Toast', strokeWidth: 1 },
  mark, T('Board/Body', 'B.Text/Primary', msg, { prop: ['Message', 'Desk status: Phone'], name: 'Message' }));
add('Board/Toast pill', 'The pill over the header for 2 s. Done has a green check: a setting changed, or "<Account> is back". Limit has a small red dot in the same 20 px place: "<Account> limit reached".',
  CSet('Board/Toast pill', {},
    toast('Done', Ico('check', 20, 'B.State/Ok'), 'Desk status: Phone'),
    toast('Limit', F('Mark', { w: 20, h: 20, flex: 'row', items: 'center', justify: 'center' }, Dot('Dot', 12, 'B.State/Bad')), 'Client limit reached')));

add('Board/Toast band', 'The black band that covers the header while a toast shows, with the pill centred in it.',
  Comp('Board/Toast band', { w: 480, h: 72, flex: 'row', items: 'center', justify: 'center', bg: 'B.Surface/Screen' },
    I('Board/Toast pill', {}, { name: 'Toast pill', exposed: true })));

add('Board/Step', 'One of the ten brightness steps, lit or dark.',
  CSet('Board/Step', {},
    Comp('State=On', { w: 28, h: 10, rounded: 'R5', bg: 'B.Text/Primary' }),
    Comp('State=Off', { w: 28, h: 10, rounded: 'R5', bg: 'B.Bar/Track' })));

add('Board/Steps', 'Ten brightness steps. The lit ones are the level: set the width of Lit per use (32 per step, less 4).',
  Comp('Board/Steps', { w: 316, h: 10 },
    F('Track', { x: 0, y: 0, w: 316, h: 10, flex: 'row', gap: 'S4' }, ...Array.from({ length: 10 }, (_, i) => I('Board/Step', { State: 'Off' }, { name: 'Off ' + (i + 1) }))),
    F('Lit', { x: 0, y: 0, w: 220, h: 10, overflow: 'hidden' }, ...Array.from({ length: 10 }, (_, i) => I('Board/Step', { State: 'On' }, { name: 'On ' + (i + 1), x: i * 32, y: 0 })))));

add('Board/Brightness card', 'The card at the bottom of the screen while brightness changes: the value and ten steps. The level is the Value text and the width of Lit in Steps.',
  Comp('Board/Brightness card', { w: 356, flex: 'col', gap: 'S12', p: 'S20', rounded: 'R22', bg: 'B.Surface/Toast', stroke: 'B.Line/Toast', strokeWidth: 1 },
    F('Title row', { w: 'fill', flex: 'row', items: 'center', justify: 'between' },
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
  CSet('Board/Progress line', {}, prog('Picker', 360, 'B.Bar/Fill', 180), prog('Joining', 180, 'B.Text/Primary', 90), prog('Update', 240, 'B.Text/Primary', 120)));

const iconBox = (n, sz, r, role) => F('Icon', { w: sz, h: sz, rounded: r, bg: 'B.Surface/Icon', flex: 'row', items: 'center', justify: 'center' },
  T(role, 'B.Text/Primary', 'A', { prop: ['Initial', 'A'], name: 'Initial' }));
add('Board/Chat row', 'One waiting chat in the list: the project asking (24) and the chat title. All rows share one title size: the largest of 44, 36 and 28 that fits every title in Styrene B, which is 36 (the longest title is 347 wide in the 356 available).',
  Comp('Board/Chat row', { w: 416, h: 112, flex: 'row', items: 'center', gap: 'S16' },
    F('Divider', { position: 'absolute', x: 0, y: 0, w: 416, h: 1, bg: 'B.Line/Hair', visible: pv('Divider', true) }),
    iconBox('Icon', 44, 'R11', 'Board/Name'),
    F('Texts', { flex: 'col' },
      T('Board/Body', 'B.Text/Dim', 'Atlas / main', { prop: ['Who', 'Atlas / main'], name: 'Who' }),
      T('Board/Title', 'B.Text/Primary', 'Fix the login screen', { prop: ['Title text', 'Fix the login screen'], name: 'Title' }))));

add('Board/Chat card', 'The single waiting chat, centred: icon, the project asking, and the title over two lines.',
  Comp('Board/Chat card', { w: 416, flex: 'col', items: 'center', gap: 'S12' },
    iconBox('Icon', 72, 'R16', 'Board/Title'),
    T('Board/Name large', 'B.Text/Dim', 'Atlas / main', { prop: ['Who', 'Atlas / main'], name: 'Who' }),
    T('Board/Figure', 'B.Text/Primary', 'Fix the login screen', { prop: ['Title text', 'Fix the login screen'], name: 'Title', textAlign: 'center', w: 'fill' })));

const noticeText = (role, color, text, prop, y, name) => T(role, color, text, { prop: [prop, text], name, x: 0, y, w: 480, textAlign: 'center' });
const notice = (kind, icon, iconColor, withBar) => Comp(`Kind=${kind}`, { w: 480, h: 480 },
  Ico(icon, 64, iconColor, { x: 208, y: 128 }),
  noticeText('Board/Title', 'B.Text/Primary', 'Joining Wi-Fi', 'Title', 212, 'Title'),
  noticeText('Board/Body', 'B.Text/Dim', 'Home Network', 'Detail', 260, 'Detail'),
  withBar ? I('Board/Progress line', { Kind: 'Joining' }, { name: 'Progress', x: 150, y: 312, overrides: { 'Fill:width': 72 } }) : '',
  noticeText('Board/Meta', 'B.Text/Dim', 'Bluetooth stays on as a backup', 'Note', 425, 'Note'));
add('Board/Notice', 'A full-screen message: joining Wi-Fi, or Wi-Fi that failed. Icon, title and subtitle sit at the same heights in both; the footnote sits near the bottom.',
  CSet('Board/Notice', {}, notice('Joining', 'wifi', 'B.Text/Primary', true), notice('Failed', 'wifi-off', 'B.State/Bad', false)));

add('Board/Clock face', 'The screen when the Mac has not been heard from for two minutes: a big clock, the date, and a quiet note (words in Dim; Faint is for marks only).',
  Comp('Board/Clock face', { w: 480, h: 480, flex: 'col', items: 'center', justify: 'between', pb: 'S48' },
    F('Time and date', { grow: 1, flex: 'col', items: 'center', justify: 'center', gap: 'S8' },
      T('Board/Clock', 'B.Text/Primary', '10:15', { prop: ['Time', '10:15'], name: 'Time' }),
      T('Board/Body', 'B.Text/Dim', 'Tuesday, December 15', { prop: ['Date', 'Tuesday, December 15'], name: 'Date' })),
    F('Offline note', { flex: 'row', items: 'center', gap: 'S8' }, Ico('wifi-off', 16, 'B.Text/Faint'),
      T('Board/Meta', 'B.Text/Dim', 'Mac is offline', { prop: ['Note', 'Mac is offline'], name: 'Note' }))));

add('Board/Night clock', 'The board at night, while the Mac is locked: just the time and the date, both in Dim. It is always dark and ignores the Appearance setting.',
  Comp('Board/Night clock', { w: 480, h: 480, flex: 'col', items: 'center', justify: 'center', gap: 'S8', bg: 'B.Surface/Screen' },
    T('Board/Clock', 'B.Text/Dim', '10:15', { prop: ['Time', '10:15'], name: 'Time' }),
    T('Board/Body', 'B.Text/Dim', 'Tuesday, December 15', { prop: ['Date', 'Tuesday, December 15'], name: 'Date' })));

const sig = (name, colour, text) => F(name, { flex: 'row', items: 'center', gap: 'S8' }, Dot('Dot', 10, colour), T('Board/Name', 'B.Text/Dim', text, { prop: [name, text], name: name + ' text' }));
add('Board/Night clock, signals', 'The night clock with signals: one centred stack. The time (12-hour, PM after the minutes, on the same baseline, 6 px apart), the date in sentence case 12 px below, the weather 28 px below that, and the signals row 16 px below that: the desk status with its dot in the desk colour, 24 px, then the waiting chats with an orange dot. Always dark, like the night clock.',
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
      sig('Desk', 'B.State/Warn', 'Phone'), sig('Chats', 'B.Mark/In use', '3 chats waiting'))));

add('Board/Usage line', 'Seven daily points for the account on screen, 62 high; the last one (today) is dotted.',
  Comp('Board/Usage line', { w: 416, h: 62 },
    `<Vector name="Line" d="M6 40 L73 10 L140 10 L208 22 L276 34 L343 36 L410 50" w={416} h={62} stroke={B('Bar/Fill')} strokeWidth={4} strokeJoin="round" />`,
    Dot('Today', 12, 'B.Mark/In use', { x: 404, y: 44 })));

const barRow = (label, right, nm, kind, ov) => F(nm, { flex: 'col', gap: 'S4', w: 'fill' },
  F('Label row', { w: 'fill', flex: 'row', justify: 'between', items: 'center' }, T('Board/Label', 'B.Text/Primary', label, { name: 'Label' }), T('Board/Label', 'B.Text/Dim', right, { name: 'Value' })),
  I('Board/Bar', { Kind: kind }, { name: nm + ' bar', overrides: ov }));
add('Board/Detail', 'The account detail: name 28, % left 96 with "left" at 26, the reset at 26 and run-out at 24, labelled weekly and Fable bars at 22, "Last 7 days" at 20 over a 62 px line.',
  Comp('Board/Detail', { w: 480, flex: 'col', gap: 'S4', px: 'S32' },
    F('Name row', { flex: 'row', items: 'center', gap: 'S8' },
      T('Board/Name large', 'B.Text/Primary', 'Work', { prop: ['Name', 'Work'], name: 'Name' }),
      Dot('In use dot', 10, 'B.Mark/In use')),
    F('Figure row', { flex: 'row', items: 'baseline', gap: 'S8' },
      T('Board/Detail figure', 'B.Text/Primary', '7%', { prop: ['Percent', '7%'], name: 'Percent' }),
      T('Board/Detail line', 'B.Text/Dim', 'left', { name: 'Left' })),
    T('Board/Detail line', 'B.Text/Primary', 'Resets Wed 11:00 AM', { prop: ['Resets', 'Resets Wed 11:00 AM'], name: 'Resets' }),
    T('Board/Body', 'B.Text/Dim', 'Out in 10h 49m', { prop: ['Out in', 'Out in 10h 49m'], name: 'Out in' }),
    barRow('Weekly', '7% left', 'Weekly', 'Detail', { 'Fill:width': 29, 'Lead:width': 62 }),
    barRow('Fable', '24% left', 'Fable', 'Plain', { 'Fill:width': 100 }),
    T('Board/Name', 'B.Text/Dim', 'Last 7 days', { name: 'Last 7 days' }),
    I('Board/Usage line', {}, { name: 'Usage line' })));

// ---- Start-up (§13) ----
// ---- Start-up (§16): one continuous screen. The mark and the name sit at the same place in every frame. ----
const BOOT_LINE = 'M144 88 V122 A22 22 0 0 1 122 144 H78 A22 22 0 0 1 56 122 V100';
const mark = () => I('Logo/Mark', { Tone: 'Board' }, { name: 'Mark', x: 140, y: 84, w: 200, h: 200 });
const bootName = () => T('Board/Title', 'B.Text/Primary', 'Mini Display', { name: 'Name', x: 0, y: 314, w: 480, textAlign: 'center' });
const stat = () => T('Board/Label', 'B.Text/Dim', 'Connecting to your Mac', { prop: ['Status', 'Connecting to your Mac'], name: 'Status', x: 0, y: 368, w: 480, textAlign: 'center' });
const foot = () => T('Board/Footnote', 'B.Text/Dim', 'Over Wi-Fi · Home Network', { prop: ['Footer', 'Over Wi-Fi · Home Network'], name: 'Footer', x: 0, y: 428, w: 480, textAlign: 'center' });
add('Board/Start-up', 'One start-up screen. Drawing: the line runs clockwise from just under the dot. Drawn: the dot has filled and the name has risen. Connecting: the same, with a status at 22 and a footer at 15, both in Dim; the dot breathes (scale to about 0.72 and 50% opacity, a 1.8 s cycle). First Time adds the line "Open Mini Display on your Mac" and the footer "Board name: Mini Display". Use Status for "Reading your usage" once connected. The mark and name never move.',
  CSet('Board/Start-up', {},
    Comp('Stage=Drawing', { w: 480, h: 480 }, `<Vector name="Line" x={140} y={84} w={200} h={200} d=${JSON.stringify(BOOT_LINE)} stroke={B('Text/Primary')} strokeWidth={14} />`),
    Comp('Stage=Drawn', { w: 480, h: 480 }, mark(), bootName()),
    Comp('Stage=Connecting', { w: 480, h: 480 }, mark(), bootName(), stat(), foot()),
    Comp('Stage=First Time', { w: 480, h: 480 }, mark(), bootName(), stat(),
      T('Board/Meta large', 'B.Text/Dim', 'Open Mini Display on your Mac', { prop: ['Hint', 'Open Mini Display on your Mac'], name: 'Hint', x: 0, y: 400, w: 480, textAlign: 'center' }), foot())));

const su = (name, ...kids) => Comp(name, { w: 480, h: 480 }, ...kids);
const centred = (role, color, text, prop, y, name, extra = {}) => T(role, color, text, { prop: [prop, text], name, x: 0, y, w: 480, textAlign: 'center', ...extra });
add('Board/Install', 'Confirm a board update: tap the screen to install, or wait 30 s to skip.',
  su('Board/Install', I('Logo/Mark', { Tone: 'Board' }, { name: 'Mark', x: 186, y: 74, w: 108, h: 108 }),
    centred('Board/Title', 'B.Text/Primary', 'Install the update?', 'Title', 206, 'Title'),
    centred('Board/Body', 'B.Text/Dim', 'Version mini-2.9.0', 'Line 1', 259, 'Line 1'),
    centred('Board/Body', 'B.Text/Primary', 'Tap the screen to install', 'Line 2', 338, 'Line 2'),
    centred('Board/Meta large', 'B.Text/Dim', 'or wait 30 s to skip', 'Line 3', 372, 'Line 3')));
add('Board/Updating', 'The board is updating: the percentage and a progress line. It restarts into the boot when done.',
  su('Board/Updating', I('Logo/Mark', { Tone: 'Board' }, { name: 'Mark', x: 186, y: 84, w: 108, h: 108 }),
    centred('Board/Title', 'B.Text/Primary', 'Updating', 'Title', 216, 'Title'),
    centred('Board/Figure', 'B.Text/Primary', '42%', 'Percent', 262, 'Percent'),
    I('Board/Progress line', { Kind: 'Update' }, { name: 'Progress', x: 120, y: 348, overrides: { 'Fill:width': 101 } }),
    centred('Board/Meta', 'B.Text/Dim', 'Keep the board plugged in', 'Caption', 418, 'Caption')));

