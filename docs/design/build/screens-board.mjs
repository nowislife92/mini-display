import { F, I, T } from './jsx.mjs';
import { K, group, layoutGroups } from './screens-common.mjs';

const hdr = (desk = 'Away', link = 'Wi-Fi') => I('Board/Header', { 'Link mark': { Link: link }, 'Status pill': { Desk: desk, Label: desk } }, { name: 'Header' });
const frame = (name, o, ...kids) => K(F(name + ' · Light', { w: 480, h: 480, flex: 'col', rounded: 'R40', bg: 'B.Surface/Screen', overflow: 'hidden', ...o }), ...kids);
// tile fill (of 176) and the pace tick position
const tile = (d) => {
  const W = 196;
  const st = d.state || 'Normal';
  const p = { State: st, Outlook: d.run || (st === 'Limit' ? 'Lasts' : 'Runs Out'), Name: d.name, Percent: d.pct, 'Line 1': d.l1, 'Line 2': d.l2, 'In use': !!d.use };
  const ov = {};
  if (st !== 'Limit') { ov['Fill:width'] = Math.round(W * (d.left / 100)); ov['Lead:width'] = Math.round(W * d.tick / 100); }
  return I('Board/Tile', p, { name: d.name, overrides: ov });
};
// The accounts as the build shows them: % used, the tick is the pace.
const WORK = { name: 'Work', pct: '62%', left: 62, tick: 65, run: 'Lasts', l1: 'Resets 2d 11h', l2: "Won't run out", use: true };
const SIDE = { name: 'Side project', pct: '34%', left: 34, tick: 39, run: 'Lasts', l1: 'Resets 4d 7h', l2: "Won't run out" };
const CLIENT = { name: 'Client', pct: '78%', left: 78, tick: 82, run: 'Lasts', l1: 'Resets 1d 6h', l2: "Won't run out" };
const CODEX = { name: 'Codex', pct: '42%', left: 42, tick: 44, run: 'Lasts', l1: 'Resets 3d 21h', l2: "Won't run out", use: true };
const WARN = { ...WORK, pct: '92%', left: 92, tick: 66, run: 'Runs Out', l2: 'Out in 6h 10m' };
const LIMIT = { name: 'Client', pct: '100%', state: 'Limit', l1: 'Back in 1d 6h', l2: 'Limit reached', left: 0 };
const BACK = { name: 'Side project', pct: '0%', left: 0, tick: 0, run: 'Lasts', l1: 'Resets 7d 0h', l2: 'Pace unknown' };
const STALE = { ...CODEX, state: 'Stale', l2: 'Stale' };
const grid = (list) => K(I('Board/Tile grid', {}, { name: 'Tiles' }), ...list.map(tile));
const home = (name, list, desk) => frame(name, { items: 'center', gap: 'S4' }, hdr(desk), grid(list));
// Two and three accounts: full-width rows.
const wide = (n) => (d) => {
  const W = 416;
  const st = d.state || 'Normal';
  return I('Board/Wide tile', { Accounts: String(n), State: st, Outlook: d.run || (st === 'Limit' ? 'Lasts' : 'Runs Out'), Name: d.name, Percent: d.pct, 'Line 1': d.l1, 'Line 2': d.l2, 'In use': !!d.use },
    { name: d.name, overrides: st === 'Limit' ? {} : { 'Fill:width': Math.round(W * (d.left / 100)), 'Lead:width': Math.round(W * d.tick / 100) } });
};
const homeWide = (name, list) => frame(name, { items: 'center', gap: 'S4' }, hdr(),
  K(I(list.length === 2 ? 'Board/Two tiles' : 'Board/Three tiles', {}, { name: 'Tiles' }), ...list.map(wide(list.length))));
const DARK = "=designMode('Board','Dark')";
const chatRow = (i, who, title, ini, div) => I('Board/Chat row', { Initial: ini, Who: who, 'Title text': title, Divider: div }, { name: 'Chat ' + i });
const stage = (name, st) => frame(name, {}, I('Board/Boot', { Stage: st }, { name: 'Boot' }));
const startup = (name, part, props) => frame(name, {}, I(part, props, { name }));

export async function boardScreens(ctx) {
  const G = [];
  const g = async (title, screens) => G.push(await group(ctx, '10 Board', title, screens.map(([name, ...frames]) => (frames.length && typeof frames[frames.length - 1] === 'string' && frames[frames.length - 1].startsWith('NOTE:') ? { name, frames: frames.slice(0, -1), note: frames[frames.length - 1].slice(5) } : { name, frames }))));

  const su = (name, props) => frame(name, {}, I('Board/Start-up', props, { name }));
  await g('Start-up', [
    ['Start-up · drawing', su('Start-up · drawing', { Stage: 'Drawing' })],
    ['Start-up · drawn', su('Start-up · drawn', { Stage: 'Drawn' })],
    ['Start-up · connecting', su('Start-up · connecting', { Stage: 'Connecting' }), 'NOTE:The dot breathes while the board connects: it scales to about 0.72 and fades to 50% over 1.8 s, then repeats.'],
    ['Start-up · reading your usage', su('Start-up · reading your usage', { Stage: 'Connecting', Status: 'Reading your usage' })],
    ['Start-up · first time', su('Start-up · first time', { Stage: 'First Time', Status: 'Ready to pair', Footer: 'Board name: Mini Display' })],
    ['Install the update?', startup('Install the update?', 'Board/Install', { Title: 'Install the update?', 'Line 1': 'Installed: mini-2.9.6', 'Line 2': 'Tap the screen to install', 'Line 3': 'or wait 30 s to skip' })],
    ['Updating', startup('Updating', 'Board/Updating', { Title: 'Updating', Percent: '42%', Caption: 'Keep the board plugged in' })],
  ]);
  await g('Home', [
    ['Home', home('Home', [WORK, SIDE, CLIENT, CODEX])],
    ['Home, one account', frame('Home, one account', {}, hdr('Away'), I('Board/Detail', {}, { name: 'Detail' }))],
    ['Home, two accounts', homeWide('Home, two accounts', [WORK, CODEX])],
    ['Home, three accounts', homeWide('Home, three accounts', [WARN, SIDE, CODEX])],
    ['Home, warning', home('Home, warning', [WARN, SIDE, CLIENT, CODEX])],
    ['Home, stale account', home('Home, stale account', [WORK, SIDE, CLIENT, STALE]), 'NOTE:A stale reading keeps its last percentage and bar. The percentage and the lines turn Dim and "Stale" takes the place of the run-out line; the tile no longer fades.'],
    ['Account detail', frame('Account detail', {}, hdr('Away'), I('Board/Detail', {}, { name: 'Detail' }))],
  ]);
  await g('Wi-Fi setup', [
    ['Joining Wi-Fi', frame('Joining Wi-Fi', {}, I('Board/Notice', { Kind: 'Joining' }, { name: 'Notice' }))],
    ["Couldn't join Wi-Fi", frame("Couldn't join Wi-Fi", {}, I('Board/Notice', { Kind: 'Failed', Title: 'Couldn’t join Wi-Fi', Detail: 'Check the password in the app', Note: 'Bluetooth stays on as a backup' }, { name: 'Notice' }))],
  ]);
  await g('Alerts and settings', [
    ['Back alert', frame('Back alert', { items: 'center', gap: 'S4' }, I('Board/Toast band', { 'Toast pill': { Message: 'Side project is back' } }, { name: 'Toast band' }),
      grid([WORK, BACK, CLIENT, CODEX]))],
    ['Limit reached', frame('Limit reached', { items: 'center', gap: 'S4' }, I('Board/Toast band', { 'Toast pill': { Kind: 'Limit', Message: 'Client limit reached' } }, { name: 'Toast band' }),
      grid([WORK, SIDE, LIMIT, CODEX])),
      'NOTE:A static header pill for 4 s, like Back alert: a State/Bad dot where the check sits, and "limit" in lowercase.'],
    ['Brightness', frame('Brightness', { items: 'center', gap: 'S4' }, hdr('Away'), grid([WORK, SIDE, CLIENT, CODEX]),
      I('Board/Brightness card', { Value: '7' }, { name: 'Brightness card', position: 'absolute', x: 60, y: 306, mode: DARK, overrides: { 'Lit:width': 218 } })),
      'NOTE:The card sits over the tiles with no scrim, is always black (in Light too) and stays for 1.5 s.'],
    ['Setting changed', frame('Setting changed', { items: 'center', gap: 'S4' }, I('Board/Toast band', { 'Toast pill': { Kind: 'Desk', Message: 'Desk status: Phone' } }, { name: 'Toast band', mode: DARK }), grid([WORK, SIDE, CLIENT, CODEX])),
      'NOTE:A static pill for 2 s. The dot is the desk status\'s colour (Here green, Phone amber, Away grey), not a check. The band and pill are always black.'],
    ['Button confirmation', frame('Button confirmation', { items: 'center', gap: 'S4' }, I('Board/Switch band', {}, { name: 'Switch band', mode: DARK }), grid([WORK, SIDE, CLIENT, CODEX])),
      'NOTE:What a button press shows when it turns something on or off: a static pill for 1.5 s with the icon, the name, On or Off and a switch. Always black.'],
    ['Desk status picker', frame('Desk status picker', { flex: 'col', pl: 'S40', pt: 'S64', pb: 'S64', gap: 'S16', mode: DARK },
      T('Board/Caption', 'B.Text/Night signal', 'Desk status', { name: 'Caption' }),
      F('Options', { flex: 'col' }, I('Board/Picker option', { State: 'Default', Label: 'Here' }, { name: 'Here' }), I('Board/Picker option', { State: 'Selected', Label: 'Phone' }, { name: 'Phone' }), I('Board/Picker option', { State: 'Default', Label: 'Away' }, { name: 'Away' })),
      F('Spacer', { grow: 1, w: 1, h: 1 }),
      I('Board/Progress line', { Kind: 'Picker' }, { name: 'Countdown', overrides: { 'Fill:width': 223 } }),
      T('Board/Meta large', 'B.Text/Night signal', 'Knock to change · saves in 2 s', { name: 'Hint' })),
      'NOTE:Always black, like the night clock, whatever the Appearance.'],
  ]);
  await g('Chats', [
    ['One chat waiting', frame('One chat waiting', {}, I('Board/Header', { 'Link mark': { Link: 'Wi-Fi' }, 'Status pill': { Desk: 'Chats', Label: '1 chat' } }, { name: 'Header' }),
      F('Chat', { grow: 1, w: 480, flex: 'col', items: 'center', justify: 'center', pb: 'S32' }, I('Board/Chat card', {}, { name: 'Chat card' })))],
    ['Several chats waiting', frame('Several chats waiting', { items: 'center' }, I('Board/Header', { 'Link mark': { Link: 'Wi-Fi' }, 'Status pill': { Desk: 'Chats', Label: '3 chats' } }, { name: 'Header' }),
      chatRow(1, 'Atlas / main', 'Review the release notes', 'AT', false), chatRow(2, 'Docs', 'Choose a guide title', 'DO', true), chatRow(3, 'Orbit / app', 'Review sign-in flow', 'OR', true))],
    ['Question waiting', frame('Question waiting', {}, hdr('Away'),
      F('Question', { grow: 1, w: 480, flex: 'col', items: 'center', justify: 'center', pb: 'S32' }, I('Board/Question card', {}, { name: 'Question card' }))),
      'NOTE:A question that has no chat of its own shows the Claude mark, never a letter in a tile ("?", "!" or "+"). It fills the screen like a waiting chat.'],
  ]);
  await g('No link', [
    ['Mac offline', frame('Mac offline', { mode: DARK }, I('Board/Clock face', {}, { name: 'Clock face' })),
      'NOTE:Always black, like the night clock, whatever the Appearance.'],
    ['Night clock', K(F('Night clock · Light', { w: 480, h: 480, flex: 'col', rounded: 'R40', bg: 'B.Surface/Screen', overflow: 'hidden', mode: "=designMode('Board','Dark')" }), I('Board/Night clock', {}, { name: 'Night clock' })),
      'NOTE:Always dark, at the night brightness. It ignores the Appearance setting: the frame is pinned to the Dark mode of Board. One centred stack: the time with PM after the minutes, the date 12 px below.'],
    ['Night clock, signals', K(F('Night clock, signals · Light', { w: 480, h: 480, flex: 'col', rounded: 'R40', bg: 'B.Surface/Screen', overflow: 'hidden', mode: "=designMode('Board','Dark')" }), I('Board/Night clock, signals', {}, { name: 'Night clock, signals' })),
      'NOTE:The night clock with the weather and the signals: the desk status in its colour and the chats waiting. One centred stack. Pinned to Dark, like the night clock.'],
  ]);
  await ctx.post();
  await layoutGroups(ctx, G);
}
