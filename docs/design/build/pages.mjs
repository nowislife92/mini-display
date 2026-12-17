// 00 Cover, 01 Foundations, 30 Logo
import { F, I, T } from './jsx.mjs';
import { BOARD, APP, SPACE, RADIUS, ROLES } from './tokens.mjs';
import { section, layout } from './screens-common.mjs';

const panel = (name, o, ...k) => F(name, { flex: 'col', bg: 'C.Panel', rounded: 'R12', stroke: 'C.Line', strokeWidth: 1, ...o }, ...k);
const h = (txt) => T('Canvas/Group', 'C.Text', txt, { name: txt });
const p = (txt, o = {}) => T('Canvas/Body', 'C.Text dim', txt, { name: txt.slice(0, 24), w: 'fill', ...o });
const lab = (txt, o = {}) => T('Canvas/Label', 'C.Text', txt, { name: txt.slice(0, 24), ...o });

function swatchTable(coll, list) {
  const sw = (role, hex, mode) => F(mode, { w: 72, h: 32, rounded: 'R6', bg: `${coll === 'Board' ? 'B' : 'A'}.${role}`, stroke: 'C.Line', strokeWidth: 1, mode: `=designMode('${coll}','${mode}')` });
  return panel(coll + ' colours', { w: 760, p: 'S24', gap: 'S12' },
    F('Header', { flex: 'row', gap: 'S16', items: 'center' }, lab('Role', { w: 200 }), lab('Light', { w: 150 }), lab('Dark', { w: 150 })),
    ...list.map(([role, dark, light]) => F(role, { flex: 'row', gap: 'S16', items: 'center' },
      T('Canvas/Body', 'C.Text', role, { name: 'Role', w: 200 }),
      F('Light', { w: 150, flex: 'row', gap: 'S8', items: 'center' }, sw(role, light, 'Light'), T('Canvas/Label', 'C.Text dim', light, { name: 'Light hex' })),
      F('Dark', { w: 150, flex: 'row', gap: 'S8', items: 'center' }, sw(role, dark, 'Dark'), T('Canvas/Label', 'C.Text dim', dark.length > 7 ? dark + ' (62%)' : dark, { name: 'Dark hex' })))));
}

export async function frontPages(ctx) {
  // ---- 00 Cover ----
  await ctx.on('00 Cover', panel('Cover', { x: 0, y: 0, w: 1100, p: 'S64', gap: 'S24' },
    T('Canvas/Display', 'C.Text', 'Mini Display', { name: 'Title' }),
    p('The design file for the Mini Display board and its Mac app. 15 Dec 2026. Everything here is a draft.'),
    h('What the file holds'),
    p("10 Board: the board's screens at 480 × 480, no bezel. They start at power-on as one start-up sequence (the logo draws, then connects in place), then the home screen and its states, Wi-Fi setup, pop-ups (a setting changed, a button confirmation, an account back, an account at its limit), the desk-status picker, waiting chats and questions, the screen shown when the Mac is offline, and the night clock (plain, and with the weather and signals)."),
    p("20 Mac app: the app's screens in a 1020 × 720 window, each also drawn whole at full length beside it: Waiting (with chats, and with none), Usage, Usage offline, Board, the Wi-Fi sheet, Accounts and Settings. Then the menu bar items (with the waiting-chat dot), the menu bar panel and the notifications (project-first)."),
    p('30 Logo: the app icon at 512, 128 and 32, and the menu bar mark on a dark and a light bar.'),
    p('02 Components: every part the screens are built from. 01 Foundations: the colour roles in both modes, the type roles and the spacing scale.'),
    h('How to read it'),
    p('Each screen sits in its own section, named for it, and sections run left to right in the order a person meets them. Every screen is drawn once, in Light. Accounts, chats and figures are made-up samples.'),
    p('The board ships Dark by default. To see any screen in Dark, select its section or frame, open Appearance, and choose the Dark mode of Board (board screens) or App (Mac screens). Choose Light to go back.'),
    p('Every section and part carries a status. All are Draft until the owner approves them.')));
  // ---- 01 Foundations ----
  const L = [];
  const add = async (name, jsx) => { L.push(name); await section(ctx, '01 Foundations', name, jsx); };
  await add('Board colour roles', swatchTable('Board', BOARD));
  await add('App colour roles', swatchTable('App', APP));
  const typeRows = Object.entries(ROLES).filter(([n]) => !n.startsWith('Canvas/')).map(([n, r]) => F(n + ' sample', { flex: 'row', gap: 'S24', items: 'center' },
    F('Meta', { w: 300, flex: 'col', gap: 'S4' }, lab(n, { name: 'Role' }), T('Canvas/Label', 'C.Text dim', `${r.f} ${r.w} ${r.s}${r.ls ? ' · tracking ' + r.ls + '%' : ''}${r.up ? ' · caps' : ''}`, { name: 'Spec' })),
    T(n, 'C.Text', r.s > 60 ? '10:15' : r.up ? 'Desk status' : 'Work 7% left', { name: 'Sample' })));
  await add('Type roles', panel('Type roles', { w: 1000, p: 'S24', gap: 'S16' }, ...typeRows));
  await add('Spacing and radius', panel('Spacing and radius', { w: 760, p: 'S24', gap: 'S16' }, h('Spacing'),
    ...SPACE.map((n) => F('Space ' + n, { flex: 'row', gap: 'S16', items: 'center' }, T('Canvas/Label', 'C.Text', 'Space/' + n, { name: 'Name', w: 100 }), F('Bar', { w: n, h: 16, rounded: 'R2', bg: 'C.Text dim' }))),
    h('Radius'), F('Radii', { flex: 'row', gap: 'S16', wrap: true, items: 'end' }, ...RADIUS.map((n) => F('Radius ' + n, { flex: 'col', gap: 'S8', items: 'center' }, F('Box', { w: 48, h: 48, rounded: 'R' + n, stroke: 'C.Text', strokeWidth: 1 }), T('Canvas/Label', 'C.Text dim', String(n), { name: 'Value' }))))));
  await ctx.post();
  await layout(ctx, '01 Foundations', L);
  // ---- 30 Logo ----
  const M = [];
  const addL = async (name, jsx) => { M.push(name); await section(ctx, '30 Logo', name, jsx); };
  await addL('App icon', panel('App icon · Light', { flex: 'row', gap: 'S48', p: 'S48', items: 'end' },
    I('Logo/App icon', { Size: '512' }, { name: 'App icon 512' }), I('Logo/App icon', { Size: '128' }, { name: 'App icon 128' }), I('Logo/App icon', { Size: '32' }, { name: 'App icon 32' })));
  const strip = (mode) => F('Menu bar ' + mode, { w: 220, h: 26, flex: 'row', items: 'center', justify: 'end', gap: 'S8', px: 'S12', rounded: 'R6', bg: 'A.Surface/Sidebar', mode: `=designMode('App','${mode}')` },
    I('Logo/Menu bar', {}, { name: 'Mark' }), T('App/Help', 'A.Text/Dim', 'Tue 10:15', { name: 'Time' }));
  await addL('Menu bar mark', panel('Menu bar mark · Light', { p: 'S32', gap: 'S16' }, strip('Dark'), strip('Light'), p('The mark alone is what the menu bar shows when no accounts are in it.', { w: 220 })));
  await ctx.post();
  await layout(ctx, '30 Logo', M);
}
