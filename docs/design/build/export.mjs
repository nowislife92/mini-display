// Exports every screen frame in Light and in Dark (Dark on a throwaway copy with the mode set).
//   node docs/design/build/export.mjs [outDir] [nameFilter]   (default outDir: docs/design/exports, which is git-ignored)
import path from 'node:path';
import fs from 'node:fs';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { openSession, openpencil } from './session.mjs';
const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIG = process.env.MD_FIG || path.resolve(HERE, '..', 'Mini_Display.fig');
const OUTDIR = process.argv[2] || process.env.MD_EXPORTS || path.resolve(HERE, '..', 'exports');
const FILTER = process.argv[3] || '';
fs.mkdirSync(OUTDIR, { recursive: true });
const s = await openSession(FIG);
const frames = await s.eval(`
  const out = [];
  for (const p of figma.root.children) for (const f of p.findAll((n) => n.type === 'FRAME' && / · Light$/.test(n.name) && n.parent && n.parent.type === 'SECTION'))
    out.push({ id: f.id, name: f.name, page: p.name });
  return out;`);
const list = frames.filter((f) => f.name.includes(FILTER));
const slug = (f) => (f.page.slice(0, 2) + '-' + f.name.replace(/ · Light$/, '')).replace(/[^A-Za-z0-9]+/g, '_');
const exp = (file, f, mode) => execFileSync(...openpencil('export', file, '--node', f.id, '-f', 'png', '-o', path.join(OUTDIR, `${slug(f)}-${mode}.png`)), { stdio: 'ignore' });
fs.mkdirSync('/tmp/md-build', { recursive: true });
const LIGHT = '/tmp/md-build/light-copy.fig', DARK = '/tmp/md-build/dark-copy.fig';
await s.write(LIGHT);
for (const f of list) exp(LIGHT, f, 'Light');
for (const f of list) await s.tool('set_variable_mode', { ids: [f.id], collection: f.page.startsWith('10') ? 'Board' : 'App', mode: 'Dark' });
await s.write(DARK);
for (const f of list) exp(DARK, f, 'Dark');
console.log(list.length + ' frames -> ' + OUTDIR);
process.exit(0);
