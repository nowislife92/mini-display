// The zero check:  node docs/design/build/check.mjs   (reads docs/design/Mini_Display.fig, never writes it)
import path from 'node:path';
import fs from 'node:fs';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { openSession, openpencil } from './session.mjs';
const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIG = process.env.MD_FIG || path.resolve(HERE, '..', 'Mini_Display.fig');
// Exceptions are named lines in README.md under "## Exceptions":  - **name**: reason
const readme = fs.readFileSync(path.resolve(HERE, '..', 'README.md'), 'utf8');
const EXC = new Set([...readme.slice(readme.indexOf('## Exceptions')).matchAll(/^- \*\*([a-z-]+)\*\*:/gm)].map((m) => m[1]));
const s = await openSession(FIG);
const res = await s.eval(`
  const SCALE = new Set([0, 4, 8, 12, 16, 20, 24, 32, 40, 48, 64]);
  const R = { unboundFill: [], unboundStroke: [], noTextStyle: [], offScale: [], detached: [], fractional: [], badSize: [], badName: [], images: [], variantFrames: 0 };
  const compNames = new Set();
  for (const p of figma.root.children) { const f = (n) => { if (n.type === 'COMPONENT' || n.type === 'COMPONENT_SET') compNames.add(n.name); if (n.children && n.type !== 'INSTANCE') n.children.forEach(f); }; p.children.forEach(f); }
  const BAD = /^(Frame|Rectangle|Group|Text)( \\d+)?$/;
  const put = (k, n, why) => R[k].push((n.name || '?') + (why ? ' (' + why + ')' : ''));
  const paints = (n, key, bucket) => {
    for (const p of (n[key] || [])) {
      if (p.visible === false) continue;
      if (p.type === 'IMAGE') { R.images.push(n.name); continue; }
      if (p.type === 'SOLID' && !(p.boundVariables && p.boundVariables.color)) put(bucket, n, key);
    }
  };
  const walk = async (n, page, inVec, inLogo) => {
    if ((n.type === 'COMPONENT' || n.type === 'COMPONENT_SET') && n.name.startsWith('Logo/')) inLogo = true;
    if (BAD.test(n.name)) put('badName', n, page);
    const isInst = n.type === 'INSTANCE';
    if (isInst) { const mc = await n.getMainComponentAsync(); if (!mc) put('detached', n, 'no main'); }
    if (n.type === 'FRAME' && compNames.has(n.name) && n.parent && n.parent.type !== 'SECTION') put('detached', n, 'frame named like a part');
    if (n.type !== 'SECTION' && n.type !== 'COMPONENT_SET') { paints(n, 'fills', 'unboundFill'); if (!(n.type === 'TEXT')) paints(n, 'strokes', 'unboundStroke'); else paints(n, 'strokes', 'unboundStroke'); }
    if (n.type === 'TEXT') {
      if (!n.textStyleId) put('noTextStyle', n, page);
      if (!Number.isInteger(n.fontSize)) put('fractional', n, 'font ' + n.fontSize);
    }
    const geom = !(inLogo || n.type === 'VECTOR' || n.type === 'BOOLEAN_OPERATION' || n.type === 'TEXT' || inVec || n.type === 'SECTION');
    if (geom && n.type !== 'COMPONENT_SET') {
      if (!Number.isInteger(n.width) || !Number.isInteger(n.height)) put('fractional', n, n.width + 'x' + n.height);
    }
    if (n.layoutMode && n.layoutMode !== 'NONE') {
      for (const k of ['itemSpacing', 'paddingLeft', 'paddingRight', 'paddingTop', 'paddingBottom'])
        if (n[k] !== undefined && !SCALE.has(n[k])) put('offScale', n, k + '=' + n[k]);
    }
    if (isInst) return;
    // icons (frames named like a lucide icon holding vectors) are artwork: do not measure their inner vector boxes
    const icon = n.type === 'FRAME' && n.children && n.children.length && n.children.every(c => c.type === 'VECTOR');
    if (n.children) for (const c of n.children) await walk(c, page, inVec || icon, inLogo);
  };
  const sizes = [];
  for (const p of figma.root.children) {
    await p.loadAsync?.();
    for (const c of p.children) {
      await walk(c, p.name, false, false);
      if (c.type === 'SECTION') for (const f of c.findAll((n) => n.type === 'FRAME' && n.parent && n.parent.type === 'SECTION' && / · Light$/.test(n.name))) {
        if (p.name === '10 Board') { if (f.width !== 480 || f.height !== 480 || f.cornerRadius !== 40) put('badSize', f, f.width + 'x' + f.height + ' r' + f.cornerRadius); sizes.push(['board', f.name]); }
        if (p.name === '20 Mac app') {
          const whole = / whole · Light$/.test(f.name);
          const special = { 'Menu bar panel · Light': 340, 'Notifications · Light': 360, 'Menu bar items · Light': 600 }[f.name];
          const ok = special ? f.width === special : whole ? f.width === 1020 : f.width === 1020 && f.height === 720;
          if (!ok) put('badSize', f, f.width + 'x' + f.height);
          sizes.push(['mac', f.name, f.width, f.height]);
        }
      }
    }
  }
  return { R, sizes, comps: compNames.size };`);
const keys = ['unboundFill', 'unboundStroke', 'noTextStyle', 'offScale', 'detached', 'fractional', 'badSize', 'badName'];
let bad = 0;
const label = { unboundFill: 'unbound fills', unboundStroke: 'unbound strokes', noTextStyle: 'text without a text style', offScale: 'spacing or padding off the scale', detached: 'detached instances', fractional: 'fractional font sizes or dimensions', badSize: 'screen frames not at a real size', badName: 'layers named Frame, Rectangle, Group or Text' };
for (const k of keys) {
  const a = res.R[k]; bad += a.length;
  console.log(String(a.length).padStart(4), label[k]);
  for (const x of a.slice(0, 6)) console.log('       ', x);
}
const imgs = [...new Set(res.R.images)];
const need = (name, why) => { if (!EXC.has(name)) { bad++; console.log(`   1 exception not listed in README: ${name} (${why})`); } };
if (imgs.length) { need('clawd-image', 'image fills'); if (imgs.some((n) => n !== 'Clawd')) { bad++; console.log('   1 image fill outside the Clawd layer: ' + imgs.join(', ')); } }
need('logo-colours', 'logo parts bind Primitives directly'); need('logo-geometry', 'scaled logo artwork is not measured'); need('meter-widths', 'bar and meter fills are sized per use');
// openpencil lint: errors and warnings must be zero, except rules named as exceptions
const lint = JSON.parse(execFileSync(...openpencil('lint', FIG, '--json'), { maxBuffer: 1 << 28 }).toString());
const LINT_EXC = { 'touch-target-size': 'touch-targets' };
const real = lint.messages.filter((m) => (m.severity === 'error' || m.severity === 'warning') && !(LINT_EXC[m.ruleId] && EXC.has(LINT_EXC[m.ruleId])));
bad += real.length;
console.log(String(real.length).padStart(4), `lint errors or warnings (${lint.errorCount} errors, ${lint.warningCount} warnings in all; touch-target-size is the listed exception)`);
for (const m of real.slice(0, 6)) console.log('       ', m.ruleId, m.nodeName, m.message);
console.log(`exceptions listed in README: ${[...EXC].join(', ')}`);
console.log(`${res.sizes.length} screen frames, ${res.comps} parts`);
console.log(bad === 0 ? 'ZERO' : 'NOT ZERO: ' + bad);
process.exit(bad === 0 ? 0 : 1);
