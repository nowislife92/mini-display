// Builds docs/design/Mini_Display.fig from nothing:  node docs/design/build/build.mjs
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { openSession, openpencil } from './session.mjs';
import { BOARD, APP, CANVAS, LOGO, SPACE, RADIUS, TYPE, ROLES, roleKey, buildPrimitives } from './tokens.mjs';
import { PRE, F, Sec, T } from './jsx.mjs';
import { BOARD_PARTS } from './parts-board.mjs';
import { appParts } from './parts-app.mjs';
import { boardScreens } from './screens-board.mjs';
import { macScreens } from './screens-mac.mjs';
import { frontPages } from './pages.mjs';
import { post } from './finish.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const OUT = process.env.MD_FIG || path.resolve(HERE, '..', 'Mini_Display.fig'); // MD_FIG=/tmp/x.fig builds elsewhere
const TMP = '/tmp/md-build';
const t0 = Date.now();
const log = (...a) => console.log(((Date.now() - t0) / 1000).toFixed(1) + 's', ...a);

fs.mkdirSync(TMP, { recursive: true });
fs.writeFileSync(`${TMP}/blank.html`, '<html><body><div style="width:10px;height:10px"></div></body></html>');
execFileSync(...openpencil('import', `${TMP}/blank.html`, '-o', `${TMP}/blank.fig`), { stdio: 'ignore' });
const s = await openSession(`${TMP}/blank.fig`);

// ---------- pages ----------
const PAGES = ['00 Cover', '01 Foundations', '02 Components', '10 Board', '20 Mac app', '30 Logo'];
const pageIds = await s.eval(`
  const pg = figma.root.children[0]; pg.name = ${JSON.stringify(PAGES[0])};
  for (const c of [...pg.children]) c.remove();
  const ids = {}; ids[pg.name] = pg.id;
  for (const n of ${JSON.stringify(PAGES.slice(1))}) { const p = figma.createPage(); p.name = n; ids[n] = p.id; }
  return ids;`);
const on = (page, jsx, extra = {}) => s.tool('render', { page_id: pageIds[page], jsx: PRE + (jsx.trim().startsWith('<') ? 'return ' : '') + jsx, ...extra }).catch((e) => { console.error('RENDER FAILED on', page, jsx.slice(0, 300)); throw e; });
log('pages', Object.keys(pageIds).length);

// ---------- variables ----------
const prim = buildPrimitives();
const P = (hex) => prim.get(hex.replace('#', '').toUpperCase());
const primByHex = Object.fromEntries([...prim.entries()].map(([h, n]) => ['#' + h, n]));
{
  const colours = {}; for (const [h, n] of prim) colours[n] = '#' + h;
  const nums = {};
  for (const n of SPACE) nums['Space/' + n] = n;
  for (const n of RADIUS) nums['Radius/' + n] = n;
  for (const n of TYPE) nums['Type/' + n] = n;
  const roleObj = (list, idx) => Object.fromEntries(list.map((r) => [r[0], `=prim[${JSON.stringify(P(r[idx]))}]`]));
  const toJs = (o) => '{' + Object.entries(o).map(([k, v]) => `${JSON.stringify(k)}: ${typeof v === 'string' && v.startsWith('=') ? v.slice(1) : JSON.stringify(v)}`).join(',') + '}';
  const canvas = Object.fromEntries(CANVAS.map((r) => [r[0], `=prim[${JSON.stringify(P(r[1]))}]`]));
  await s.tool('render', { page_id: pageIds['02 Components'], jsx: `
    const prim = defineVars('Primitives', ${toJs({ ...colours, ...nums })}, { mode: 'Value' });
    const board = defineVars('Board', ${toJs(roleObj(BOARD, 2))}, { mode: 'Light' });
    defineMode(board, 'Dark', ${toJs(roleObj(BOARD, 1))});
    const app = defineVars('App', ${toJs(roleObj(APP, 2))}, { mode: 'Light' });
    defineMode(app, 'Dark', ${toJs(roleObj(APP, 1))});
    const canvas = defineVars('Canvas', ${toJs(canvas)}, { mode: 'Value' });
    return <Frame name="tmp" w={10} h={10} bg={board['Surface/Screen']} stroke={app['Surface/Page']} strokeWidth={1}><Frame w={4} h={4} bg={canvas['Page']} /><Frame w={4} h={4} bg={prim['Neutral/0']} /></Frame>;` });
  await s.eval(`figma.getPageById ? 0 : 0; for (const p of figma.root.children) for (const c of [...p.children]) if (c.name==='tmp') c.remove(); return 1`);
}
log('variables');

// ---------- text styles ----------
const styleIds = await s.eval(`
  const out = {};
  const roles = ${JSON.stringify(ROLES)};
  for (const r of Object.values(roles)) await figma.loadFontAsync({ family: r.f, style: r.w });
  for (const [name, r] of Object.entries(roles)) {
    const st = figma.createTextStyle(); st.name = name;
    st.fontName = { family: r.f, style: r.w }; st.fontSize = r.s;
    st.lineHeight = { value: r.lh, unit: 'PERCENT' };
    st.letterSpacing = { value: r.ls || 0, unit: 'PERCENT' };
    if (r.up) st.textCase = 'UPPER';
    out[name] = st.id;
  }
  return out;`);
log('text styles', Object.keys(styleIds).length);

// ---------- components (page 02) ----------
const parts = [...appParts(primByHex), ...BOARD_PARTS];
// logo first, then app basics, then board (dependency order is the order they were written in)
const order = [...parts.filter((p) => p.name.startsWith('Logo/')), ...parts.filter((p) => p.name.startsWith('App/')), ...parts.filter((p) => p.name.startsWith('Board/'))];
for (const p of order) {
  try {
    await on('02 Components', Sec(p.name, { x: 0, y: 0, w: 400, h: 300 }, p.jsx));
    const r = await post({ s, styleIds });
    if (Object.keys(r.missed).length) console.warn('unstyled text after', p.name, JSON.stringify(r.missed));
    if (p.slot) {
      const ids = await s.eval(`const pg = figma.getNodeById(${JSON.stringify(pageIds['02 Components'])}); const c = pg.findAll((n) => n.type === 'COMPONENT' && n.name === ${JSON.stringify(p.name)}); return c.flatMap((k) => k.findAll((n) => n.type === 'FRAME' && n.name === ${JSON.stringify(p.slot)}).map((n) => n.id));`);
      if (ids.length !== 1) throw new Error('slot ' + p.slot + ' in ' + p.name + ': ' + ids.length);
      await s.tool('create_slot', { id: ids[0] });
    }
  } catch (e) { console.error('FAILED part', p.name, String(e.stack).slice(0, 900)); process.exit(1); }
}
log('components', order.length);

// ---------- front pages, screens ----------
const ctx = { s, on, pageIds, styleIds, P, primByHex };
ctx.post = () => post({ s, styleIds });
await frontPages(ctx);
log('front pages');
await boardScreens(ctx);
log('board screens');
await macScreens(ctx);
log('mac screens');

// ---------- finish ----------
const { finish } = await import('./finish.mjs');
await finish({ ...ctx, parts: order, PAGES });
await s.write(OUT);
log('written', OUT);
process.exit(0);
