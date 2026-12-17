import { Sec, T, PRE } from './jsx.mjs';

// A tree node: { jsx, kids }. Kids are rendered into the node afterwards: into its slot if it is an instance with one, else into the node itself.
export const K = (jsx, ...kids) => ({ jsx, kids: kids.flat().filter((k) => k !== '' && k !== undefined && k !== null) });

// Render a node (a JSX string or a K node) under parentId; returns the new layer's id.
export async function put(ctx, parentId, node, extra = {}) {
  const n = typeof node === 'string' ? { jsx: node, kids: [] } : node;
  const r = await ctx.s.tool('render', { parent_id: parentId, jsx: PRE + (n.jsx.trim().startsWith('<') ? 'return ' : '') + n.jsx, ...extra }).catch((e) => { console.error('RENDER FAILED', n.jsx.slice(0, 400)); throw e; });
  if (n.kids.length) {
    const target = await ctx.s.eval(`const n = figma.getNodeById(${JSON.stringify(r.id)}); if (n.type !== 'INSTANCE') return n.id; const s = n.findOne((c) => c.type === 'SLOT'); if (!s) throw new Error('no slot in ' + n.name); return s.id;`);
    for (const k of n.kids) await put(ctx, target, k);
  }
  return r.id;
}

// One group of screens: a Section holding its title and the screen Sections.  screens: [{ name, frames: [node, ...] }]
export async function group(ctx, page, title, screens) {
  const g = await ctx.s.tool('render', { page_id: ctx.pageIds[page], jsx: PRE + 'return ' + Sec(title, { x: 0, y: 0, w: 600, h: 600 }) });
  await put(ctx, g.id, T('Canvas/Heading', 'C.Text', title, { name: title, x: 40, y: 40 }));
  const secs = [];
  for (const sc of screens) {
    const sec = await ctx.s.tool('render', { parent_id: g.id, jsx: PRE + 'return ' + Sec(sc.name, { x: 0, y: 0, w: 600, h: 600 }) });
    for (const f of sc.frames) await put(ctx, sec.id, f);
    if (sc.note) await put(ctx, sec.id, T('Canvas/Body', 'C.Text dim', sc.note, { name: 'Note', w: 480 }));
    secs.push(sec.id);
  }
  return { id: g.id, secs };
}

// Fit each screen section to its frames (laid left to right, 40 apart), the sections left to right under their title, the groups left to right.
export async function layoutGroups(ctx, groups) {
  await ctx.s.eval(`
    const fit = (n, w, h) => (n.resizeWithoutConstraints ? n.resizeWithoutConstraints(w, h) : n.resize(w, h));
    let gx = 0;
    for (const g of ${JSON.stringify(groups.map((g) => ({ id: g.id, secs: g.secs })))}) {
      const grp = figma.getNodeById(g.id);
      let x = 40, maxH = 0;
      for (const sid of g.secs) {
        const sec = figma.getNodeById(sid);
        let fx = 40, fh = 0;
        const notes = sec.children.filter((c) => c.type === 'TEXT');
        for (const f of sec.children.filter((c) => c.type !== 'TEXT')) { f.x = fx; f.y = 40; fx += Math.ceil(f.width) + 40; fh = Math.max(fh, Math.ceil(f.height)); }
        let nh = 0;
        for (const t of notes) { t.x = 40; t.y = 40 + fh + 16; nh = Math.ceil(t.height) + 16; }
        const w = fx, h = fh + nh + 80;
        fit(sec, w, h); sec.x = x; sec.y = 112; x += w + 40; maxH = Math.max(maxH, h);
      }
      fit(grp, x, 112 + maxH + 40); grp.x = gx; grp.y = 0; gx += x + 80;
    }
    return 1;`);
}

// Single-frame sections for the Foundations and Logo pages (no groups there).
export async function section(ctx, page, name, frameJsx) {
  await ctx.on(page, Sec(name, { x: 0, y: 0, w: 600, h: 600 }, frameJsx.replace('<Frame', '<Frame x={40} y={40}')));
}
export async function layout(ctx, page, names) {
  await ctx.s.eval(`
    const pg = figma.getNodeById(${JSON.stringify(ctx.pageIds[page])});
    const order = ${JSON.stringify(names)}; let x = 0;
    for (const n of order) {
      const sec = pg.children.find(c => c.type === 'SECTION' && c.name === n); if (!sec) throw new Error('no section ' + n);
      const f = sec.children[0]; f.x = 40; f.y = 40;
      const w = Math.ceil(f.width) + 80, h = Math.ceil(f.height) + 80;
      sec.resizeWithoutConstraints ? sec.resizeWithoutConstraints(w, h) : sec.resize(w, h);
      sec.x = x; sec.y = 0; x += w + 40;
    }
    return 1;`);
}
