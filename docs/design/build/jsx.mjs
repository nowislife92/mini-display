// Small helpers that write design JSX. Every colour is a variable, every gap/padding/radius a Primitives number.
import { ROLES } from './tokens.mjs';

export const PRE = `const B=(n)=>designVar('Board',n); const A=(n)=>designVar('App',n); const C=(n)=>designVar('Canvas',n); const S=(n)=>designVar('Primitives','Space/'+n); const R=(n)=>designVar('Primitives','Radius/'+n); const P=(n)=>designVar('Primitives',n);\n`;

// value shorthands: 'B.Text/Dim' colour variable, 'S16' space, 'R12' radius, '=expr' raw JS
function val(v) {
  if (typeof v === 'string') {
    let m;
    if ((m = v.match(/^([BACP])\.(.+)$/))) return `{${m[1]}('${m[2]}')}`;
    if ((m = v.match(/^S(\d+)$/))) return `{S(${m[1]})}`;
    if ((m = v.match(/^R(\d+)$/))) return `{R(${m[1]})}`;
    if (v.startsWith('=')) return `{${v.slice(1)}}`;
    return JSON.stringify(v);
  }
  if (typeof v === 'number' || typeof v === 'boolean') return `{${v}}`;
  return `{${JSON.stringify(v)}}`;
}
export function props(o = {}) {
  return Object.entries(o).filter(([, v]) => v !== undefined && v !== null)
    .map(([k, v]) => ` ${k}=${val(v)}`).join('');
}
export const F = (name, o = {}, ...kids) => `<Frame name=${JSON.stringify(name)}${props(o)}>${kids.flat().join('')}</Frame>`;
export const Comp = (name, o, ...kids) => `<Component name=${JSON.stringify(name)}${props(o)}>${kids.flat().join('')}</Component>`;
export const CSet = (name, o, ...kids) => {
  const flat = kids.flat();
  const many = flat.length > 6;
  const base = many ? { flex: 'row', wrap: true, gap: 'S24', p: 'S24', w: 1700 } : { flex: 'row', gap: 'S24', p: 'S24', items: 'start' };
  return `<ComponentSet name=${JSON.stringify(name)}${props({ ...base, ...o })}>${flat.join('')}</ComponentSet>`;
};
export const Sec = (name, o, ...kids) => `<Section name=${JSON.stringify(name)}${props(o)}>${kids.flat().join('')}</Section>`;
const ident = (k) => /^[A-Za-z_][A-Za-z0-9_]*$/.test(k);
// Instance: p = variant/text props; o = {exposed, overrides, ...layout props}
export function I(of, p = {}, o = {}) {
  const { exposed, overrides, ...rest } = o;
  const ps = Object.entries(p).filter(([k]) => ident(k)).map(([k, v]) => ` ${k}=${val(v)}`).join('');
  const odd = Object.fromEntries(Object.entries(p).filter(([k]) => !ident(k)));
  const objProps = Object.keys(odd).length ? ` properties={${JSON.stringify(odd)}}` : '';
  return `<Instance of=${JSON.stringify(of)}${ps}${objProps}${exposed ? ' exposed' : ''}${overrides ? ` overrides={${JSON.stringify(overrides)}}` : ''}${props(rest)} />`;
}
const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/\{/g, '&#123;');
// Text with a role (style attached after the render by its settings). o.prop = [name, default], o.vis = [name, default]
export function T(role, color, content, o = {}) {
  const r = ROLES[role];
  if (!r) throw new Error('no role ' + role);
  const { prop, vis, name, ...rest } = o;
  const p = {
    name: name || content.slice(0, 24),
    font: r.f, size: r.s, weight: r.w === 'Regular' ? 400 : r.w === 'Medium' ? 500 : 600,
    lineHeight: r.lh + '%', color,
  };
  if (r.ls) p.letterSpacing = r.ls + '%';
  if (r.up) p.textCase = 'upper';
  Object.assign(p, rest);
  let extra = '';
  if (prop) extra += ` text={property(${JSON.stringify(prop[0])},${JSON.stringify(prop[1])})}`;
  if (vis) extra += ` visible={property(${JSON.stringify(vis[0])},${vis[1]})}`;
  return `<Text${props(p)}${extra}>${esc(content)}</Text>`;
}
const col = (c) => c.replace(/^([BACP])\.(.+)$/, "$1('$2')");
export const Ico = (name, size, color, o = {}) => `<Icon name="lucide:${name}" size={${size}} color={${col(color)}}${props(o)} />`;
export const Dot = (name, d, color, o = {}) => `<Ellipse name=${JSON.stringify(name)} w={${d}} h={${d}} bg={${col(color)}}${props(o)} />`;
