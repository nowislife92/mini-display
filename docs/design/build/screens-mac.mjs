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

// meter fill and pace for a 326 px meter
const acct = (d) => I('App/Account row', { State: 'Closed', Tone: d.tone, Name: d.name, Plan: d.plan, Detail: d.detail, Note: d.note, Percent: d.pct, 'In use': !!d.use },
  { name: d.name, w: 'fill', overrides: { 'Fill:width': Math.round(326 * d.left / 100), ...(d.pace == null ? { 'Pace:visible': false } : { 'Lead:width': Math.round(326 * (100 - d.pace) / 100) }) } });
const ACC = [
  { name: 'Work', plan: 'Max 20x', detail: 'Resets in 1d 0h', note: '8% over pace · out in 10h 49m', pct: '7%', left: 7, pace: 85, tone: 'Warn', use: true },
  { name: 'Side project', plan: 'Max 20x', detail: 'Back in 3d 18h', note: 'Limit reached', pct: '0%', left: 0, tone: 'Bad' },
  { name: 'Client', plan: 'Max 20x', detail: 'Back in 2d 17h', note: 'Limit reached', pct: '0%', left: 0, tone: 'Bad' },
  { name: 'Codex', plan: 'Pro', detail: 'Resets in 6d 9h', note: 'On pace', pct: '96%', left: 96, pace: 8, tone: 'Ok' },
];
const fable = () => I('App/Fable row', {}, { name: 'Fable', w: 'fill' });
const pspend = (pr, t, w, m, r) => I('App/Provider spend', { Provider: pr, Today: { Value: t[0], Unit: t[1] }, 'This window': { Value: w[0], Unit: w[1] }, 'Last 30 days': { Value: m[0], Unit: m[1] },
  'Window 1': { Value: r[0] }, 'Window 2': { Value: r[1] }, 'Window 3': { Value: r[2] } }, { name: pr });
const usage = (offline, whole) => winB(offline ? 'Usage offline' : 'Usage', 'Usage', whole, !offline,
  bar(head('Status', 'Usage', offline ? { Tone: 'Warn', Text: 'Offline · trying again in 10 s' } : { Tone: 'Ok', Text: 'Board connected over Wi-Fi · updated just now' }),
    I('App/Desk status', { Selected: 'Away' }, { name: 'Desk status' })),
  grp('Accounts', card('Accounts', acct(ACC[0]), fable(), acct(ACC[1]), acct(ACC[2]), acct(ACC[3])), offline ? 'Last updated 9:58' : undefined),
  grp('Spend', K(I('App/Spend summary', {}, { name: 'Spend summary', w: 'fill' }),
    pspend('Claude', ['$100', '330M'], ['$1,900', '8B'], ['$6,300', '25B'], ['$1,900 · 8B', '$2,000 · 8B', '$1,800 · 8B']),
    pspend('Codex', ['$20', '70M'], ['$200', '1B'], ['$800', '3B'], ['$200 · 1B', '$260 · 1B', '$240 · 1B'])), 'Estimated at API prices'));

// The Waiting page (§46 W1): every waiting chat, one row each; "Nothing waiting." when there are none.
const waiting = (none) => winB(none ? 'Waiting, none' : 'Waiting', 'Waiting', false, !none,
  head('Text', 'Waiting for you', 'Chats in Orca that need you. They leave this list once you reply.'),
  none ? T('App/Body', 'A.Text/Dim', 'Nothing waiting.', { name: 'Empty' })
    : card('Chats', chatRow(1, 'Atlas / main · asked a question', 'Fix the login screen', 'A', '2 min'), chatRow(2, 'Docs / main · is done and waiting', 'Release notes', 'D', '5 min')));

const boardBody = () => [
  head('Text', 'Board', 'Waveshare AMOLED 2.16'),
  grp('Connection', card('Connection', srow('Button', 'Wi-Fi', 'Home Network · connected', { Label: 'Change network', Kind: 'Secondary' }, 'Wi-Fi'),
    srow('Chip', 'Bluetooth', 'Backup when Wi-Fi is down', { Label: 'Paired', Tone: 'Ok' }, 'Bluetooth'))),
  grp('Screen', card('Screen', srow('Segmented', 'Brightness', 'The board has no light sensor, so it follows your Mac\'s screen or the time of day', seg3('Follow my Mac', 'Sunrise and sunset', 'Manual')),
    srow('Steps', 'Day brightness', null, null, null, { 'Lit:width': 122 }),
    srow('Steps', 'Night brightness', null, null, null, { 'Lit:width': 50 }),
    srow('Segmented', 'Appearance', 'The board\'s look. It doesn\'t follow your Mac.', seg2('Dark', 'Light')),
    srow('Segmented', 'Big number', 'On each account\'s tile', seg2('% left', '% used')),
    srow('Segmented', 'Clock', null, seg3('Like this Mac', '12-hour', '24-hour')),
    srow('Toggle', 'Night clock', 'While your Mac is locked, the board shows just the time, dimmed', tog()),
    srow('Segmented', 'When your Mac is off or asleep', 'After 2 minutes without word from your Mac', seg2('Show the time', 'Keep last usage')))),
  grp('Clawd', card('Clawd card', srow('Segmented', 'Energy', 'How much he moves around', seg3('Calm', 'Normal', 'Lively', 2)),
    srow('Select', 'Big face when idle', 'His face fills the screen after a quiet stretch', { Value: 'After 15 min' }))),
  grp('Buttons and knocks', card('Buttons', srow('Select', 'Left button', null, { Value: 'Brightness' }), srow('Select', 'Middle button', null, { Value: 'Desk status' }), srow('Select', 'Right button', null, { Value: 'Next account' }),
    srow('Toggle', 'Knock on the case', 'One knock opens Desk status; each knock after moves to the next', tog()))),
  grp('Sound', card('Sound', srow('Sound', 'A chat is waiting', null, { Value: 'Strike' }), srow('Sound', 'An account is back', null, { Value: 'Rise' }),
    srow('Sound', 'Running out', null, { Value: 'Fall' }), srow('Quiet Hours', 'Quiet hours', 'No sounds, every day', null))),
  grp('Board software', card('Software', srow('Button', 'Version mini-2.9.0', 'Up to date', { Label: 'Check for update', Kind: 'Secondary' }),
    srow('Button', 'Reinstall over USB', 'If the board won\'t start or connect. Plug it into this Mac first.', { Label: 'Reinstall…', Kind: 'Secondary' }),
    srow('Button', 'Forget this board', 'Unpairs it and clears its Wi-Fi, so you can set it up again', { Label: 'Forget…', Kind: 'Danger' }))),
];
const boardWin = (whole) => win('Board', 'Board', whole, ...boardBody());
const accounts = (whole) => win('Accounts', 'Accounts', whole,
  bar(head('Text', 'Accounts', 'Every Claude and Codex account whose usage you follow'), I('App/Button', { Kind: 'Primary', Label: 'Add account' }, { name: 'Add account' })),
  card('Accounts', ...[['Work', 'W', 'Claude · Orca profile 1', true], ['Side project', 'S', 'Claude · Orca profile 2', false], ['Client', 'C', 'Claude · Orca profile 3', false]].map(([n, i, src, u]) =>
    I('App/Account list row', { Updates: 'On', Name: n, Initial: i, Source: src, 'In use': u }, { name: n, w: 'fill' })),
    I('App/Account list row', { Updates: 'Not Needed', Name: 'Codex', Initial: 'X', Source: 'Codex · ~/.codex', 'In use': false }, { name: 'Codex', w: 'fill' })),
  grp('In use', card('In use', srow('Segmented', 'The account in use', 'Marked with a dot on the board and first in the menu', seg2('Same as Orca', 'Most recent')))),
  grp('Orca', card('Orca', srow('Toggle', 'Show waiting chats', 'On the board and in the menu, by project and chat name', tog()), srow('Toggle', 'Send desk status to your PM chat', null, tog()))));

const pick = (pr, name, label, use) => I('App/Menu bar pick', { Provider: pr, Name: name, 'In use': use, 'Label field': { Value: label } }, { name, w: 'fill' });
const settings = (whole) => win('Settings', 'Settings', whole, head('Text', 'Settings', 'Mini Display 2.9.0'),
  grp('General', card('General', srow('Segmented', 'Appearance', 'The Mac app\'s look', seg3('Follow Mac', 'Light', 'Dark')), srow('Toggle', 'Open at login', null, tog()),
    srow('Toggle', 'Chime on this Mac', 'Plays the same sounds as the board', tog(false)))),
  grp('Menu bar', card('Menu bar',
    srow('Toggle', 'The account in use', 'One spot that always shows whichever account Orca is using', tog()),
    K(I('App/Also show', {}, { name: 'Also show', w: 'fill' }), pick('Claude', 'Work', 'W', true), div(), pick('Claude', 'Side project', 'SP', false), div(), pick('Claude', 'Client', 'C', false), div(), pick('Codex', 'Codex', 'X', false)),
    srow('Segmented', 'Number', 'Matches the board unless you change it', seg2('% left', '% used')),
    srow('Preview', 'Preview', null, null))),
  grp('Updates', card('Updates', srow('Button', 'Mini Display 2.9.0', 'Up to date', { Label: 'Check now', Kind: 'Secondary' }), srow('Toggle', 'Check automatically', null, tog()))),
  grp('Help', card('Help', srow('Button', 'Set up again', 'Connect a board, add accounts', { Label: 'Start', Kind: 'Secondary' }), srow('Button', 'Activity log', null, { Label: 'Open log', Kind: 'Secondary' }), srow('Button', 'Settings file', null, { Label: 'Show in Finder', Kind: 'Secondary' }))),
  I('App/Button', { Kind: 'Secondary', Label: 'Quit Mini Display' }, { name: 'Quit' }));

const dark = (jsxProps) => ({ ...jsxProps });
const mbGroup = (label, items) => [I('App/Section label', { Label: label }, { name: label + ' label', w: 'fill' }),
  I('App/Menu bar strip', { Items: items }, { name: label + ', dark', w: 'fill', mode: "=designMode('App','Dark')" }),
  I('App/Menu bar strip', { Items: items }, { name: label + ', light', w: 'fill', mode: "=designMode('App','Light')" })];
const menuBarItems = () => K(F('Menu bar items · Light', { w: 600, flex: 'col', gap: 'S12', p: 'S24', rounded: 'R12', bg: 'A.Surface/Page' }),
  ...mbGroup('The account in use', 'In Use'), ...mbGroup('Work and Codex', 'Work and Codex'), ...mbGroup('A chat waiting', 'Chat Waiting'), ...mbGroup('All four', 'All Four'));

const mrow = (d, last) => [I('App/Menu account row', { Tone: d.tone, Name: d.name, Percent: d.pct, Detail: d.mdetail, Note: d.mnote, 'In use': !!d.use }, { name: d.name, w: 'fill', overrides: { 'Fill:width': Math.round(308 * d.left / 100), ...(d.pace == null ? { 'Pace:visible': false } : { 'Lead:width': Math.round(308 * (100 - d.pace) / 100) }) } }), last ? '' : I('App/Divider', {}, { name: 'Divider', w: 'fill' })];
const MENU = [{ ...ACC[0], mdetail: 'Resets 1d 0h', mnote: 'Out in 10h 49m' }, { ...ACC[1], mdetail: 'Back in 3d 18h', mnote: 'Limit reached' }, { ...ACC[2], mdetail: 'Back in 2d 17h', mnote: 'Limit reached' }, { ...ACC[3], mdetail: 'Resets 6d 9h', mnote: 'On pace' }];
const menu = () => K(F('Menu bar panel · Light', { w: 340, flex: 'col', bg: 'A.Surface/Page' }), K(I('App/Menu panel', {}, { name: 'Menu panel', w: 'fill' }), ...MENU.flatMap((d, i) => mrow(d, i === 3))));
const notes = () => K(F('Notifications · Light', { w: 360, flex: 'col', gap: 'S16', bg: 'A.Surface/Page' }),
  I('App/Notification', { Title: 'Atlas / main', Subtitle: 'Fix the login screen', Body: 'Claude asked a question · waiting 1 min', 'Show project icon': true, 'Project initial': 'A' }, { name: 'Chat waiting', w: 'fill' }),
  I('App/Notification', { Title: 'Docs / main', Subtitle: 'Release notes', Body: 'Claude is done and waiting · 5 min', 'Show project icon': true, 'Project initial': 'D', Time: '4m' }, { name: 'Chat waiting, second', w: 'fill' }),
  I('App/Notification', { Title: 'Work', Subtitle: 'Runs out in 10h 49m', Body: 'At this pace, before it resets in 1d 0h.' }, { name: 'Runs out', w: 'fill' }),
  I('App/Notification', { Title: 'Side project', Subtitle: 'Is back', Body: 'Its weekly limit reset. 100% left.' }, { name: 'Back', w: 'fill' }));
const sheet = () => K(F('Wi-Fi sheet · Light', { w: 1020, h: 720, flex: 'col', bg: 'A.Surface/Page', overflow: 'hidden' }),
  K(I('App/Window', { Sidebar: { Page: 'Board' } }, { name: 'Window', w: 'fill' }), ...boardBody()),
  I('App/Scrim', {}, { name: 'Scrim', position: 'absolute', x: 0, y: 0 }),
  I('App/Wi-Fi sheet', {}, { name: 'Wi-Fi sheet', position: 'absolute', x: 290, y: 150 }));

export async function macScreens(ctx) {
  const G = [];
  const g = async (title, screens) => G.push(await group(ctx, '20 Mac app', title, screens.map(([name, ...frames]) => ({ name, frames }))));
  await g('Waiting', [['Waiting', waiting(false)], ['Waiting, none', waiting(true)]]);
  await g('Usage', [['Usage', usage(false, false), usage(false, true)], ['Usage offline', usage(true, false), usage(true, true)]]);
  await g('Board', [['Board', boardWin(false), boardWin(true)], ['Wi-Fi sheet', sheet()]]);
  await g('Accounts and settings', [['Accounts', accounts(false), accounts(true)], ['Settings', settings(false), settings(true)]]);
  await g('Menu bar and notifications', [['Menu bar items', menuBarItems()], ['Menu bar panel', menu()], ['Notifications', notes()]]);
  await ctx.post();
  await layoutGroups(ctx, G);
}
