import { F, I, T } from './jsx.mjs';
import { K, group, layoutGroups } from './screens-common.mjs';

const hdr = (desk = 'Away', link = 'Wi-Fi') => I('Board/Header', { 'Link mark': { Link: link }, 'Status pill': { Desk: desk, Label: desk } }, { name: 'Header' });
const frame = (name, o, ...kids) => K(F(name + ' · Light', { w: 480, h: 480, flex: 'col', rounded: 'R40', bg: 'B.Surface/Screen', overflow: 'hidden', ...o }), ...kids);
// tile fill (of 176) and the pace tick position
const tile = (d) => {
  const W = 184;
  const st = d.state || 'Normal';
  const p = { State: st, Outlook: d.run || (st === 'Limit' ? 'Lasts' : 'Runs Out'), Name: d.name, Percent: d.pct, 'Line 1': d.l1, 'Line 2': d.l2, 'In use': !!d.use };
  const ov = {};
  if (st !== 'Limit') { ov['Fill:width'] = Math.round(W * (d.left / 100)); ov['Lead:width'] = Math.round(W * (100 - d.pace) / 100); }
  return I('Board/Tile', p, { name: d.name, overrides: ov });
};
const WORK = { name: 'Work', pct: '7%', left: 7, pace: 85, l1: 'Resets 1d 0h', l2: 'Out in 10h 49m', use: true };
const SIDE = { name: 'Side project', pct: '0%', state: 'Limit', l1: 'Back in 3d 18h', l2: 'Limit reached', left: 0 };
const CLIENT = { name: 'Client', pct: '0%', state: 'Limit', l1: 'Back in 2d 17h', l2: 'Limit reached', left: 0 };
const CODEX = { name: 'Codex', pct: '96%', left: 96, pace: 8, run: 'Lasts', l1: 'Resets 6d 9h', l2: "Won't run out" };
const grid = (list) => K(I('Board/Tile grid', {}, { name: 'Tiles' }), ...list.map(tile));
const home = (name, list, desk) => frame(name, { items: 'center', gap: 'S8' }, hdr(desk), grid(list));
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
    ['Install the update?', startup('Install the update?', 'Board/Install', { Title: 'Install the update?', 'Line 1': 'Version mini-2.9.0', 'Line 2': 'Tap the screen to install', 'Line 3': 'or wait 30 s to skip' })],
    ['Updating', startup('Updating', 'Board/Updating', { Title: 'Updating', Percent: '42%', Caption: 'Keep the board plugged in' })],
  ]);
  await g('Home', [
    ['Home', home('Home', [WORK, SIDE, CLIENT, CODEX])],
    ['Home, one account', frame('Home, one account', { gap: 'S8' }, hdr('Away'), I('Board/Detail', {}, { name: 'Detail' }))],
    ['Home, warning', home('Home, warning', [{ ...WORK, state: 'Warning' }, SIDE, CLIENT, CODEX])],
    ['Account detail', frame('Account detail', { gap: 'S8' }, hdr('Away'), I('Board/Detail', {}, { name: 'Detail' }))],
  ]);
  await g('Wi-Fi setup', [
    ['Joining Wi-Fi', frame('Joining Wi-Fi', {}, I('Board/Notice', { Kind: 'Joining' }, { name: 'Notice' }))],
    ["Couldn't join Wi-Fi", frame("Couldn't join Wi-Fi", {}, I('Board/Notice', { Kind: 'Failed', Title: 'Couldn’t join Wi-Fi', Detail: 'Check the password in the app', Note: 'Bluetooth stays on as a backup' }, { name: 'Notice' }))],
  ]);
  await g('Alerts and settings', [
    ['Back alert', frame('Back alert', { items: 'center', gap: 'S8' }, I('Board/Toast band', { 'Toast pill': { Message: 'Side project is back' } }, { name: 'Toast band' }),
      grid([WORK, { name: 'Side project', pct: '100%', left: 100, pace: 0, run: 'Lasts', l1: 'Resets 6d 23h', l2: "Won't run out" }, CLIENT, CODEX]))],
    ['Limit reached', frame('Limit reached', { items: 'center', gap: 'S8' }, I('Board/Toast band', { 'Toast pill': { Kind: 'Limit', Message: 'Client limit reached' } }, { name: 'Toast band' }),
      grid([WORK, SIDE, CLIENT, CODEX])),
      'NOTE:The same pill as Back alert, with a small State/Bad dot where the check sits.'],
    ['Brightness', frame('Brightness', { items: 'center', gap: 'S8' }, hdr('Away'), grid([WORK, SIDE, CLIENT, CODEX]),
      I('Board/Scrim', {}, { name: 'Scrim', position: 'absolute', x: 0, y: 0 }),
      I('Board/Brightness card', { Value: '7' }, { name: 'Brightness card', position: 'absolute', x: 62, y: 342, overrides: { 'Lit:width': 220 } }))],
    ['Setting changed', frame('Setting changed', { items: 'center', gap: 'S8' }, I('Board/Toast band', { 'Toast pill': { Message: 'Desk status: Phone' } }, { name: 'Toast band' }), grid([WORK, SIDE, CLIENT, CODEX]))],
    ['Desk status picker', frame('Desk status picker', { flex: 'col', pl: 'S40', pt: 'S64', pb: 'S64', gap: 'S16' },
      T('Board/Caption', 'B.Text/Dim', 'Desk status', { name: 'Caption' }),
      F('Options', { flex: 'col' }, I('Board/Picker option', { State: 'Default', Label: 'Here' }, { name: 'Here' }), I('Board/Picker option', { State: 'Selected', Label: 'Phone' }, { name: 'Phone' }), I('Board/Picker option', { State: 'Default', Label: 'Away' }, { name: 'Away' })),
      F('Spacer', { grow: 1, w: 1, h: 1 }),
      I('Board/Progress line', { Kind: 'Picker' }, { name: 'Countdown', overrides: { 'Fill:width': 223 } }),
      T('Board/Meta large', 'B.Text/Dim', 'Knock to change · saves in 2 s', { name: 'Hint' }))],
  ]);
  await g('Chats', [
    ['One chat waiting', frame('One chat waiting', {}, I('Board/Chat header', { Count: '1 chat waiting' }, { name: 'Header' }),
      F('Chat', { grow: 1, w: 480, flex: 'col', items: 'center', justify: 'center', pb: 'S32' }, I('Board/Chat card', {}, { name: 'Chat card' })))],
    ['Several chats waiting', frame('Several chats waiting', { items: 'center' }, I('Board/Chat header', { Count: '5 chats waiting' }, { name: 'Header' }),
      chatRow(1, 'Atlas / main', 'Fix the login screen', 'A', false), chatRow(2, 'Docs', 'Release notes', 'D', true), chatRow(3, 'Orbit / app', 'Sync bug', 'O', true),
      F('More row', { w: 416, flex: 'row', pt: 'S12' }, F('Indent', { w: 60, h: 1 }), T('Board/Body', 'B.Text/Dim', '+2 more on your Mac', { name: 'More' })))],
  ]);
  await g('No link', [
    ['Mac offline', frame('Mac offline', {}, I('Board/Clock face', {}, { name: 'Clock face' }))],
    ['Night clock', K(F('Night clock · Light', { w: 480, h: 480, flex: 'col', rounded: 'R40', bg: 'B.Surface/Screen', overflow: 'hidden', mode: "=designMode('Board','Dark')" }), I('Board/Night clock', {}, { name: 'Night clock' })),
      'NOTE:Always dark, at the night brightness. It ignores the Appearance setting: the frame is pinned to the Dark mode of Board.'],
    ['Night clock, signals', K(F('Night clock, signals · Light', { w: 480, h: 480, flex: 'col', rounded: 'R40', bg: 'B.Surface/Screen', overflow: 'hidden', mode: "=designMode('Board','Dark')" }), I('Board/Night clock, signals', {}, { name: 'Night clock, signals' })),
      'NOTE:The night clock with the weather and the signals: the desk status in its colour and the chats waiting. One centred stack. Pinned to Dark, like the night clock.'],
  ]);
  await ctx.post();
  await layoutGroups(ctx, G);
}
