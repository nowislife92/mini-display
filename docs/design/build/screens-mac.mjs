import { F, I, T } from './jsx.mjs';
import { K, group, layoutGroups } from './screens-common.mjs';

const div = () => I('App/Divider', {}, { name: 'Divider', w: 'fill' });
const card = (name, ...rows) => K(I('App/Card', {}, { name, w: 'fill' }), ...rows.flatMap((r, i) => (i ? [div(), r] : [r])));
const chatRow = (i, who, title, ini, age) => I('App/Chat row', { Who: who, Title: title, Initial: ini, Age: age }, { name: 'Chat ' + i, w: 'fill' });
const grp = (label, body, note) => K(I('App/Group', { 'Section label': note ? { Label: label, Note: note, 'Show note': true } : { Label: label } }, { name: label + ' group', w: 'fill' }), body);
// A window 1020 wide: 720 high with the page clipped, or whole (Hug) at full length.
const win = (name, page, whole, ...kids) => winB(name, page, whole, true, ...kids);
// badge: whether the Waiting item shows its count
const winB = (name, page, whole, badge, ...kids) => K(F(name + (whole ? ', whole' : '') + ' · Light', { w: 1020, h: whole ? undefined : 720, flex: 'col', bg: 'A.Surface/Page', overflow: 'hidden' }),
  K(I('App/Window', { Sidebar: { Page: page, Chats: badge ? 'Waiting' : 'None' } }, { name: 'Window', w: 'fill', h: whole ? 'hug' : undefined }), ...kids));
const srow = (ctl, label, help, widget, icon, overrides) => I('App/Settings row', { Control: ctl, Label: label, 'Help text': help || 'Help', Help: !!help, ...(icon ? { 'Show icon': true, Icon: { Icon: icon } } : {}), ...(widget ? { Widget: widget } : {}) }, { name: label, w: 'fill', overrides });
const seg2 = (a, b, sel = 1) => ({ Options: '2', Selected: String(sel), 'Option 1': a, 'Option 2': b });
const seg3 = (a, b, c, sel = 1) => ({ Options: '3', Selected: String(sel), 'Option 1': a, 'Option 2': b, 'Option 3': c });
const tog = (on = true) => ({ State: on ? 'On' : 'Off' });
const head = (kind, title, sub) => I('App/Page header', kind === 'Text' ? { Kind: 'Text', Title: title, Subtitle: sub } : { Kind: 'Status', Title: title, Status: sub }, { name: 'Page header' });
const bar = (...kids) => K(I('App/Page bar', {}, { name: 'Page bar', w: 'fill' }), ...kids);


// Fixture: the accounts as the build shows them (% used; the tick is the pace).
const meterOv = (w, used, tick, fable) => ({ 'Fill:width': Math.round(w * used / 100), 'Lead:width': Math.round(w * tick / 100), ...(fable ? { 'Fable:width': Math.round(w * fable / 100) } : {}) });
const ucard = (d, off) => I('App/Usage card', { Mark: { Provider: d.pr }, Name: d.name, Plan: { Label: d.plan }, Percent: d.pct, Detail: d.detail, Note: off ? 'Updated 55 min ago' : d.note,
  'Pace value': off ? '—' : d.pace, 'Runs out value': off ? '—' : 'After reset', 'Burn rate value': off ? '—' : '0.6%/h', Meter: { Kind: 'Card', Fable: !!d.fable } },
  { name: d.name, w: 'fill', overrides: meterOv(325, d.used, d.tick, d.fable) });
const urow = (d, off) => I('App/Usage row', { Mark: { Provider: d.pr }, Name: d.name, Percent: d.pct, Note: off ? 'Updated 55 min ago' : d.note, Meter: { Kind: 'Compact', Fable: !!d.fable } },
  { name: d.name, w: 'fill', overrides: meterOv(206, d.used, d.tick, d.fable) });
const A = {
  work: { pr: 'Claude', name: 'Work', plan: 'Max 5×', pct: '62%', used: 62, tick: 65, fable: 20, detail: 'Resets in 2d 10h', note: '3% under pace', pace: '−3%' },
  codex: { pr: 'Codex', name: 'Codex', plan: 'ChatGPT Pro', pct: '42%', used: 42, tick: 44, detail: 'Resets in 3d 22h', note: '2% under pace', pace: '−2%' },
  side: { pr: 'Claude', name: 'Side project', pct: '34%', used: 34, tick: 39, note: '5% under pace' },
  client: { pr: 'Claude', name: 'Client', pct: '78%', used: 78, tick: 82, fable: 30, note: '4% under pace' },
};
const fixTop = (d) => (d.fable ? { ...d } : d);
const pspend = (pr, t, w, m, r) => I('App/Provider spend', { Provider: pr, Today: { Value: t[0], Unit: t[1] }, 'This window': { Value: w[0], Unit: w[1] }, 'Last 30 days': { Value: m[0], Unit: m[1] },
  'Window 1': { Value: r[0] }, 'Window 2': { Value: r[1] }, 'Window 3': { Value: r[2] } }, { name: pr });
const usage = (offline, whole) => winB(offline ? 'Usage offline' : 'Usage', 'Usage', whole, true,
  bar(head('Status', 'Usage', offline ? { Tone: 'Warn', Text: 'Offline · trying again in 44 s' } : { Tone: 'Ok', Text: 'Board connected over Wi-Fi · updated just now' }),
    I('App/Desk status', { Selected: 'Here' }, { name: 'Desk status' })),
  grp('In use', K(F('In use cards', { w: 'fill', flex: 'row', gap: 'S16' }, ), ucard(A.work, offline), ucard(A.codex, offline))),
  grp('Other accounts', card('Other accounts', urow(A.side, offline), urow(A.client, offline))),
  grp('Spend', K(I('App/Spend summary', {}, { name: 'Spend summary', w: 'fill' }),
    pspend('Claude', ['$20', '60M'], ['$170', '1B'], ['$610', '4B'], ['$170 · 1B', '$180 · 1B', '$160 · 1B']),
    pspend('Codex', ['$2', '10M'], ['$53', '300M'], ['$131', '900M'], ['$53 · 300M', '$48 · 270M', '$30 · 170M'])), 'Today $22 · 7 days $223 · 30 days $741 · estimated at API prices'));

const detail = (whole) => winB('Account detail', 'Usage', whole, true,
  I('App/Icon button', { Icon: 'Back' }, { name: 'Back' }),
  head('Text', 'Work', 'Claude · Max 5× · In use'),
  I('App/Account summary', {}, { name: 'Summary', w: 'fill' }),
  grp('Limits', card('Limits', I('App/Limit row', { Name: 'Weekly', Value: '62% used' }, { name: 'Weekly', w: 'fill', overrides: meterOv(326, 62, 65) }),
    I('App/Limit row', { Name: 'Fable', Value: '36% used' }, { name: 'Fable', w: 'fill', overrides: meterOv(326, 36, 65) }))),
  grp('Account preferences', card('Account preferences', srow('Select', 'Name', 'On this Mac', { Value: 'Work' }), srow('Select', 'Name on the board', 'Up to 12 letters', { Value: 'Work' }),
    srow('Button', 'Menu bar', 'Choose extra accounts and labels.', { Label: 'Menu bar settings…', Kind: 'Secondary' }))));

// The Waiting page (§46 W1): every waiting chat, one row each; "Nothing waiting." when there are none.
const waiting = (none) => winB(none ? 'Waiting, none' : 'Waiting', 'Waiting', false, !none,
  head('Text', 'Waiting for you', 'Chats in Orca that need you. They leave this list once you reply.'),
  none ? T('App/Body', 'A.Text/Dim', 'Nothing waiting.', { name: 'Empty' })
    : card('Chats', chatRow(1, 'Atlas / main · Needs approval', 'Review the release notes', 'AT', '12 min'), chatRow(2, 'Docs · Has a question', 'Choose a guide title', 'DO', '5 min'), chatRow(3, 'Orbit / app · Needs approval', 'Review sign-in flow', 'OR', '1 min')));

const accounts = (whole) => win('Accounts', 'Accounts', whole,
  bar(head('Text', 'Accounts', 'The Claude and Codex accounts whose usage you follow'), I('App/Button', { Kind: 'Secondary', Label: 'Add account' }, { name: 'Add account' })),
  card('Accounts', ...[['Work', 'Claude', 'Claude · Max 5× · 62% used', true], ['Side project', 'Claude', 'Claude · Max 5× · 34% used', false], ['Client', 'Claude', 'Claude · Max 5× · 78% used', false], ['Codex', 'Codex', 'ChatGPT Pro · 42% used', true]].map(([n, pr, src, u]) =>
    I('App/Account list row', { Name: n, Mark: { Provider: pr }, Source: src, 'In use': u }, { name: n, w: 'fill' }))),
  grp('Which accounts are in use', card('In use', srow('Segmented', 'Claude', 'Marked with a dot on the board.', seg2('Same as Orca', 'Most recent')),
    srow('Chip', 'Codex', 'Codex has one account, so it’s always the one in use', { Label: 'Always', Tone: 'Neutral' }))));

const boardBody = () => [
  head('Text', 'Board', 'AMOLED 2.16 · mini-2.9.6'),
  card('Status', srow('Chip', 'Sending usage over Wi-Fi', 'Last update 6 s ago · Bluetooth is ready if the link drops', { Label: 'Battery 84%', Tone: 'Ok' })),
  grp('Connection', card('Connection', srow('Chip', 'USB cable', 'Not plugged into this Mac', { Label: 'Not connected', Tone: 'Neutral' }, 'USB'),
    srow('Button', 'Wi-Fi', 'Home Network · Strong signal', { Label: 'Change network…', Kind: 'Secondary' }, 'Wi-Fi'),
    srow('Chip', 'Bluetooth', 'Paired with this Mac', { Label: 'Connected', Tone: 'Ok' }, 'Bluetooth'))),
  grp('Board software', card('Software', srow('Button', 'Board software', 'mini-2.9.6 · Up to date · matches this app', { Label: 'Check for update', Kind: 'Secondary' }),
    srow('Button', 'Reinstall over USB', 'If the board won\'t start or connect. Plug it into this Mac first.', { Label: 'Reinstall…', Kind: 'Secondary' }),
    srow('Button', 'Forget this board', 'Unpairs it and clears its Wi-Fi, so you can set it up again', { Label: 'Forget…', Kind: 'Danger' }))),
];
const boardWin = (whole) => win('Board', 'Board', whole, ...boardBody());

const onBoard = (pr, name, on = true) => I('App/Account toggle', { Provider: pr, Name: name, Show: { State: on ? 'On' : 'Off' } }, { name, w: 'fill' });
const boardAccounts = (menu) => K(I('App/Group', { 'Section label': { Label: 'Accounts' } }, { name: 'Accounts group', w: 'fill' }),
  card('Accounts', srow('Segmented', 'Show on the board', menu ? 'Changes when your menu bar does' : null, seg2('Same as menu bar', 'Choose', menu ? 1 : 2)),
    ...(menu ? [srow('Button', 'Menu bar', 'Choose which accounts it shows', { Label: 'Menu bar settings…', Kind: 'Secondary' })]
      : [onBoard('Claude', 'Work'), onBoard('Claude', 'Side project'), onBoard('Claude', 'Client', false), onBoard('Codex', 'Codex')])),
  F('Accounts note', { flex: 'col', py: 'S8' }, T('App/Help', 'A.Text/Dim', "Accounts that aren't on the board warn you on this Mac only.", { name: 'Note' })));
const display = (whole, menu) => win(menu ? 'Display, same as menu bar' : 'Display', 'Display', whole, head('Text', 'Display', 'How the screen on your board looks'),
  boardAccounts(menu),
  grp('Look', card('Look', srow('Segmented', 'Appearance', 'Separate from this Mac\'s', seg2('Dark', 'Light')), srow('Segmented', 'Big number', 'On each account\'s tile', seg2('% left', '% used', 2)),
    srow('Segmented', 'Clock', null, seg3('Auto', '12-hour', '24-hour', 2)))),
  grp('Brightness', card('Brightness', srow('Segmented', 'Adjust', 'Follows your Mac. Day and Night apply when its screen is unavailable.', seg3('Match Mac', 'Sunrise and sunset', 'Manual')),
    srow('Steps', 'Day', null, null, null, { 'Lit:width': 158 }), srow('Steps', 'Night', null, null, null, { 'Lit:width': 32 }))),
  grp('Weather', card('Weather', srow('Toggle', 'Show weather', 'The board checks Open-Meteo over Wi-Fi every 15 minutes.', tog()))));

const clawd = (whole) => win('Clawd & buttons', 'Clawd', whole, head('Text', 'Clawd & buttons', 'Clawd\'s energy and the board\'s buttons and knocks'),
  grp('Clawd', card('Clawd', srow('Segmented', 'Energy', 'How much he moves around', seg3('Calm', 'Normal', 'Lively', 2)),
    srow('Select', 'Big face when idle', 'His face fills the screen after a quiet stretch', { Value: 'After 10 min' }), srow('Toggle', 'Face on tap', 'A tap on Clawd shows his big face', tog()))),
  grp('Buttons', card('Buttons', srow('Select', 'Left button', null, { Value: 'Nothing' }), srow('Select', 'Power button', null, { Value: 'Brightness' }), srow('Select', 'Right button', null, { Value: 'Nothing' }))),
  grp('Knocks', card('Knocks', srow('Toggle', 'Knock on the case', 'Knock to open Desk status, then knock again or touch a choice', tog()), srow('Segmented', 'Sensitivity', null, seg3('Gentle', 'Normal', 'Firm', 2)))));

const ev = (e, mac, board, sound) => I('App/Event row', { Event: e, Mac: { State: mac ? 'On' : 'Off' }, Board: { State: board ? 'On' : 'Off' }, Sound: { Value: sound } }, { name: e, w: 'fill' });
const notifs = (whole) => win('Notifications & sounds', 'Notifications', whole, head('Text', 'Notifications & sounds', 'What tells you, where, and how it sounds'),
  grp('Events', card('Events', I('App/Event head', {}, { name: 'Heads', w: 'fill' }), ev('Running out', 1, 1, 'Fall'), ev('Limit reached', 1, 1, 'Fall'), ev('An account is back', 1, 1, 'Rise'),
    ev('A chat is waiting', 0, 1, 'Strike'), ev('An agent asks a question', 0, 1, 'Double tap'), ev('Weather heads-up', 0, 1, 'None'))),
  grp('Which accounts warn', card('Warn', srow('Toggle', 'Work', null, tog()), srow('Toggle', 'Side project', null, tog()), srow('Toggle', 'Client', null, tog()), srow('Toggle', 'Codex', null, tog()))));

const pick = (pr, name, label, use, on) => I('App/Menu bar pick', { Provider: pr, Name: name, 'In use': use, 'Label field': { Value: label }, Show: { State: on ? 'On' : 'Off' } }, { name, w: 'fill' });
const menubarPage = (whole) => win('Menu bar', 'Menu bar', whole, head('Text', 'Menu bar', 'The items at the top of your screen'),
  grp('Items', card('Items', srow('Preview', 'Preview', null, null), srow('Toggle', 'The accounts in use', 'One item for each kind in use: your Claude account and Codex', tog()))),
  grp('Always show', card('Always show', K(I('App/Also show', {}, { name: 'Also show', w: 'fill' }), pick('Claude', 'Work', 'W', true, true), div(), pick('Claude', 'Side project', 'SP', false, false), div(), pick('Claude', 'Client', 'C', false, false), div(), pick('Codex', 'Codex', 'X', true, true)),
    srow('Segmented', 'Number', null, seg2('% left', '% used', 2)))));

const deskPage = (whole) => win('Desk & Orca', 'Desk', whole, head('Text', 'Desk & Orca', 'Your desk status and chats from Orca'),
  grp('Desk status', card('Desk status', srow('Segmented', 'Right now', 'Shown on the board and in the menu panel', seg3('Here', 'Phone', 'Away')), srow('Toggle', 'Tell my PM chat', 'Changing status sends a note to your PM chat in Orca', tog()),
    srow('Select', 'Service address', null, { Value: 'http://localhost:4777' }))),
  grp('Orca', card('Orca', srow('Toggle', 'Show waiting chats', 'On the board, in the menu panel and on Usage', tog()), srow('Toggle', 'Project icons', 'Use the icons from Orca', tog()))));

const general = (whole) => win('General', 'General', whole, head('Text', 'General', 'Mini Display on this Mac'),
  grp('This Mac', card('This Mac', srow('Segmented', 'Appearance', 'How Mini Display looks on this Mac.', seg3('Follow Mac', 'Light', 'Dark', 3)), srow('Toggle', 'Open at login', null, tog()),
    srow('Select', 'Open the menu panel', 'Works from any app', { Value: '⌥⌘M' }))),
  grp('About', card('About', srow('Button', 'Mini Display 2.9.6', 'Board software is included with the app', { Label: 'Board software…', Kind: 'Secondary' }), srow('Button', 'Activity log', null, { Label: 'Open log', Kind: 'Secondary' }),
    srow('Button', 'Reset Mac settings', 'Keeps your accounts, board and history', { Label: 'Reset…', Kind: 'Secondary' }), srow('Button', 'Quit Mini Display', 'Stops updates. The board keeps its last reading.', { Label: 'Quit', Kind: 'Secondary' }))));

const mbGroup = (label, items) => [I('App/Section label', { Label: label }, { name: label + ' label', w: 'fill' }),
  I('App/Menu bar strip', { Items: items }, { name: label + ', dark', w: 'fill', mode: "=designMode('App','Dark')" }),
  I('App/Menu bar strip', { Items: items }, { name: label + ', light', w: 'fill', mode: "=designMode('App','Light')" })];
const menuBarItems = () => K(F('Menu bar items · Light', { w: 600, flex: 'col', gap: 'S12', p: 'S24', rounded: 'R12', bg: 'A.Surface/Page' }),
  ...mbGroup('The accounts in use', 'In Use'), ...mbGroup('One account', 'Work Only'), ...mbGroup('A chat waiting', 'Chat Waiting'), ...mbGroup('All four', 'All Four'));

const mrow = (d, last) => [I('App/Menu account row', { Tone: d.tone, Name: d.name, Percent: d.pct, Detail: d.mdetail, Note: d.mnote, 'In use': !!d.use }, { name: d.name, w: 'fill', overrides: meterOv(308, d.used, d.tick, d.fable) }), last ? '' : I('App/Divider', {}, { name: 'Divider', w: 'fill' })];
const MENU = [{ ...A.work, tone: 'Ok', use: true, mdetail: 'Resets in 2d 10h', mnote: '3% under pace' }, { ...A.side, tone: 'Ok', mdetail: 'Resets in 4d 6h', mnote: '5% under pace' },
  { ...A.client, tone: 'Ok', mdetail: 'Resets in 1d 6h', mnote: '4% under pace' }, { ...A.codex, tone: 'Ok', use: true, mdetail: 'Resets in 3d 22h', mnote: '2% under pace' }];
const menu = () => K(F('Menu bar panel · Light', { w: 340, flex: 'col', bg: 'A.Surface/Page' }), K(I('App/Menu panel', {}, { name: 'Menu panel', w: 'fill' }), ...MENU.flatMap((d, i) => mrow(d, i === 3))));
const notes = () => K(F('Notifications · Light', { w: 360, flex: 'col', gap: 'S16', bg: 'A.Surface/Page' }),
  I('App/Notification', { Title: 'Atlas / main', Subtitle: 'Review the release notes', Body: 'Needs approval · waiting 12 min' }, { name: 'Chat waiting', w: 'fill' }),
  I('App/Notification', { Title: 'Docs', Subtitle: 'Choose a guide title', Body: 'Has a question · waiting 5 min', Time: '5m' }, { name: 'Chat waiting, second', w: 'fill' }),
  I('App/Notification', { Title: 'Work', Subtitle: 'Runs out in 6h 10m', Body: 'At this pace, before it resets in 2d 10h.' }, { name: 'Runs out', w: 'fill' }),
  I('App/Notification', { Title: 'Side project', Subtitle: 'Is back', Body: 'Its weekly limit reset. 0% used.' }, { name: 'Back', w: 'fill' }));
const sheet = () => K(F('Change network sheet · Light', { w: 1020, h: 720, flex: 'col', bg: 'A.Surface/Page', overflow: 'hidden' }),
  K(I('App/Window', { Sidebar: { Page: 'Board' } }, { name: 'Window', w: 'fill' }), ...boardBody()),
  I('App/Scrim', {}, { name: 'Scrim', position: 'absolute', x: 0, y: 0 }),
  I('App/Wi-Fi sheet', {}, { name: 'Change network sheet', position: 'absolute', x: 290, y: 150 }));

export async function macScreens(ctx) {
  const G = [];
  const g = async (title, screens) => G.push(await group(ctx, '20 Mac app', title, screens.map(([name, ...frames]) => ({ name, frames }))));
  await g('Waiting', [['Waiting', waiting(false)], ['Waiting, none', waiting(true)]]);
  await g('Usage', [['Usage', usage(false, false), usage(false, true)], ['Usage offline', usage(true, false), usage(true, true)], ['Account detail', detail(false), detail(true)]]);
  await g('Accounts', [['Accounts', accounts(false)]]);
  await g('Board', [['Board', boardWin(false), boardWin(true)], ['Change network sheet', sheet()], ['Display', display(false), display(true)], ['Display, same as menu bar', display(false, true)], ['Clawd & buttons', clawd(false), clawd(true)]]);
  await g('Alerts and Mac', [['Notifications & sounds', notifs(false), notifs(true)], ['Menu bar', menubarPage(false)], ['Desk & Orca', deskPage(false)], ['General', general(false)]]);
  await g('Menu bar and notifications', [['Menu bar items', menuBarItems()], ['Menu bar panel', menu()], ['Notifications', notes()]]);
  await ctx.post();
  await layoutGroups(ctx, G);
}
