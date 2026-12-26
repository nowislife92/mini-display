// A held headless OpenPencil session (CLI 0.19.0 internals, as the owner's opfile.mjs does).
import fs from 'node:fs';
import path from 'node:path';

const CLI = process.env.OPENPENCIL_CLI || '/opt/homebrew/lib/node_modules/@open-pencil/cli';
const PINNED = '0.19.0';
const have = JSON.parse(fs.readFileSync(path.join(CLI, 'package.json'), 'utf8')).version;
if (have !== PINNED) throw new Error(`openpencil ${have} installed; session.mjs is written for ${PINNED}`);
// The command of the same version, as execFile arguments: whatever is on PATH may be another one.
export const openpencil = (...args) => [process.execPath, [path.join(CLI, Object.values(JSON.parse(fs.readFileSync(path.join(CLI, 'package.json'), 'utf8')).bin)[0]), ...args]];
const chunks = fs.readdirSync(path.join(CLI, 'dist')).filter((f) => /^tool-data-.*\.mjs$/.test(f));
if (chunks.length !== 1) throw new Error('expected one tool-data chunk, found ' + chunks.length);
const { openHeadlessFigma, editDocument, writeFigDocument } = await import(path.join(CLI, 'dist', chunks[0]));
// Its own packages sit inside it, or beside it after a plain npm install.
const pkg = (name) => [path.join(CLI, 'node_modules/@open-pencil', name), path.join(CLI, '..', name)].find((d) => fs.existsSync(d));
const CORE = path.join(pkg('core'), 'dist');
const { ALL_TOOLS, compileScript } = await import(path.join(CORE, 'tools/index.js'));
const { flushPendingLayout } = await import(path.join(CORE, 'figma-api/index.js'));
const WF = await import(path.join(pkg('scene-graph'), 'dist/statuses/workflow.js'));

const plain = (v) => {
  if (v === undefined || v === null) return v ?? null;
  if (typeof v === 'object' && typeof v.toJSON === 'function') return v.toJSON();
  if (Array.isArray(v)) return v.map(plain);
  return v;
};

export async function openSession(file) {
  const { graph, figma } = await openHeadlessFigma(file, {});
  const loaded = new Set();
  const s = {
    graph, figma,
    async tool(name, args = {}) {
      const tool = ALL_TOOLS.find((t) => t.name === name);
      if (!tool) throw new Error('Unknown tool ' + name);
      args = { ...args };
      if (args.page_id) {
        const pg = figma.wrapNode(args.page_id);
        if (!pg) throw new Error('no page ' + args.page_id);
        if (!loaded.has(args.page_id)) { if (pg.loadAsync) await pg.loadAsync(); loaded.add(args.page_id); }
        figma.currentPage = pg; delete args.page_id;
      }
      await tool.loadFonts(figma, args);
      return plain(await editDocument(graph, () => tool.execute(figma, args)));
    },
    async eval(code) {
      return plain(await editDocument(graph, () => compileScript(code)(figma)));
    },
    async workflow(preset) {
      const next = WF.STATUS_WORKFLOW_PRESETS[preset];
      if (!next) throw new Error('no status preset ' + preset);
      await editDocument(graph, () => WF.writeStatusWorkflow(graph, next));
      return next.states.map((x) => x.name);
    },
    async write(out) {
      flushPendingLayout(graph);
      await writeFigDocument(graph, out);
    },
  };
  return s;
}
