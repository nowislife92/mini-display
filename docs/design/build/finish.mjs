// After the renders: fit sections, attach text styles, name instances, fill Clawd, cut the logo knock-out, statuses.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { ROLES, roleKey } from './tokens.mjs';
const HERE = path.dirname(fileURLToPath(import.meta.url));

const CLAWD = fs.readFileSync(path.resolve(HERE, '..', 'assets', 'clawd.png')).toString('base64');

// Idempotent clean-up run after every render: text styles, instance names, Clawd image, logo knock-out.
export async function post({ s, styleIds }) {
  const rings = await s.eval(`const out = []; for (const p of figma.root.children) { const f = (n) => { if (n.type === 'INSTANCE' || n.type === 'BOOLEAN_OPERATION') return; if (n.name === 'Ring' && n.type === 'VECTOR') { const k = n.parent.children.find(c => c.name === 'Knockout'); if (k) out.push([n.id, k.id]); } if (n.children) n.children.forEach(f); }; p.children.forEach(f); } return out;`);
  for (const [r, k] of rings) {
    const dot = await s.eval(`const r = figma.getNodeById(${JSON.stringify(r)}); const d = r.parent.children.find(c => c.name === 'Dot'); return d ? d.id : 'NONE ' + r.parent.name + ' ' + r.parent.children.map(c => c.name).join(',');`);
    if (String(dot).startsWith('NONE')) throw new Error(dot);
    const vid = (await s.tool('get_bindings', { id: dot })).bindings['fills/0/color'];
    const res = await s.tool('boolean', { op: 'subtract', ids: [r, k] });
    const nid = res.id || res.node?.id;
    await s.tool('set_fill', { id: nid, color: '#F4F4F2' });
    await s.tool('bind_variable', { node_id: nid, field: 'fills/0/color', variable_id: vid });
    await s.eval(`const n = figma.getNodeById(${JSON.stringify(nid)}); n.name = 'Mark frame'; n.constraints = { horizontal: 'SCALE', vertical: 'SCALE' }; return 1`);
  }
  const clawds = await s.eval(`const out = []; for (const p of figma.root.children) { const f = (n) => { if (n.type === 'INSTANCE') return; if (n.name === 'Clawd' && n.type === 'FRAME' && !(n.fills || []).some(x => x.type === 'IMAGE')) out.push(n.id); if (n.children) n.children.forEach(f); }; p.children.forEach(f); } return out;`);
  for (const id of clawds) await s.tool('set_image_fill', { id, image_data: CLAWD, scale_mode: 'FILL' });
  return await s.eval(`
    const ids = ${JSON.stringify(styleIds)}; const roles = ${JSON.stringify(ROLES)};
    const keyOf = r => [r.f, r.w, r.s, r.ls || 0, r.lh, r.up ? 'U' : ''].join('|');
    const byKey = {}; for (const [n, r] of Object.entries(roles)) byKey[keyOf(r)] = ids[n];
    let attached = 0; const missed = {}; let named = 0;
    async function walk(n) {
      if (n.type === 'TEXT') {
        if (n.textStyleId) return;
        const fn = n.fontName; const ls = n.letterSpacing || {}; const lh = n.lineHeight || {};
        const key = [fn.family, fn.style, n.fontSize, Math.round(ls.value || 0), Math.round(lh.value || 0), n.textCase === 'UPPER' ? 'U' : ''].join('|');
        if (byKey[key]) { await n.setTextStyleIdAsync(byKey[key]); attached++; } else missed[key] = (missed[key] || 0) + 1;
        return;
      }
      if (n.type === 'INSTANCE') {
        const mc = await n.getMainComponentAsync();
        if (mc && /^[A-Za-z0-9 ]+=/.test(n.name)) { n.name = (mc.parent && mc.parent.type === 'COMPONENT_SET') ? mc.parent.name : mc.name; named++; }
        return;
      }
      if (n.children) for (const c of n.children) await walk(c);
    }
    for (const p of figma.root.children) { await p.loadAsync?.(); for (const c of p.children) await walk(c); }
    return { attached, named, missed };`);
}

export async function finish({ s, pageIds, styleIds, parts, PAGES }) {
  // 1. fit the component sections and lay them out in rows
  await s.eval(`
    const pg = figma.getNodeById(${JSON.stringify(pageIds['02 Components'])});
    let x = 40, y = 40, rowH = 0; const MAX = 5600;
    for (const sec of pg.children.filter(n => n.type === 'SECTION')) {
      const c = sec.children[0]; if (!c) continue;
      c.x = 40; c.y = 80;
      const w = Math.ceil(c.width) + 80, h = Math.ceil(c.height) + 120;
      sec.resizeWithoutConstraints ? sec.resizeWithoutConstraints(w, h) : sec.resize(w, h);
      if (x + w > MAX) { x = 40; y += rowH + 40; rowH = 0; }
      sec.x = x; sec.y = y; x += w + 40; rowH = Math.max(rowH, h);
    }
    return 1;`);
  // 2. descriptions
  const desc = Object.fromEntries(parts.map((p) => [p.name, p.desc]));
  await s.eval(`
    const d = ${JSON.stringify(desc)};
    const pg = figma.getNodeById(${JSON.stringify(pageIds['02 Components'])});
    for (const sec of pg.children) for (const c of sec.children) if (d[c.name]) c.description = d[c.name];
    return 1;`);
  console.log('post', JSON.stringify(await post({ s, styleIds })));
  // 5. statuses
  await s.workflow('review');
  const secs = await s.eval(`const out = []; const walk = (n) => { if (n.type === 'SECTION') out.push(n.id); if (n.children && n.type !== 'INSTANCE' && n.type !== 'FRAME') n.children.forEach(walk); }; for (const p of figma.root.children) if (p.name !== '00 Cover' && p.name !== '01 Foundations') p.children.forEach(walk); return out;`);
  for (const id of secs) await s.tool('set_status', { node: id, status: 'Draft' });
  const comps = await s.eval(`const pg = figma.getNodeById(${JSON.stringify(pageIds['02 Components'])}); const out=[]; for (const sec of pg.children) for (const c of sec.children) out.push(c.id); return out;`);
  for (const id of comps) await s.tool('set_status', { node: id, status: 'Draft' });
}
