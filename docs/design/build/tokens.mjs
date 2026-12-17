// Every token in the file: Primitives (raw), Board, App, Canvas. Roles alias Primitives.
export const BOARD = [ // [role, Dark, Light]  (Light is the first mode)
  ['Surface/Screen', '#000000', '#F5F4F1'],
  ['Text/Primary', '#EEECE7', '#141413'],
  ['Text/Dim', '#8F8D88', '#6B6964'],
  ['Text/Faint', '#66655F', '#85837D'],
  ['Line/Hair', '#1E1E1E', '#E2E0DB'],
  ['Bar/Track', '#1C1C1B', '#E4E2DD'],
  ['Bar/Fill', '#D97757', '#C8603F'],
  ['Bar/Spent', '#3A2420', '#EBD3CC'],
  ['Bar/Pace', '#EEECE7', '#141413'],
  ['Mark/In use', '#D97757', '#C8603F'],
  ['State/Warn', '#E0A458', '#955800'],
  ['State/Bad', '#E07060', '#B8432F'],
  ['State/Ok', '#9FBF7A', '#4F7A2E'],
  ['Text/Night signal', '#B4B4B4', '#6B6964'],
  ['Surface/Toast', '#000000', '#FFFFFF'],
  ['Line/Toast', '#333333', '#E2E0DB'],
  ['Surface/Icon', '#1E1E1E', '#E4E2DD'],
  ['Surface/Scrim', '#000000FF', '#F5F4F1FF'],
  ['Pill/Away line', '#5A3B33', '#E2B8AA'],
  ['Pill/Away text', '#D79A86', '#A2482C'],
];
export const APP = [ // the Mac app's own theme (ui/theme.rs, Theme::dark and Theme::light), role by role
  ['Surface/Sidebar', '#1C1C1F', '#EDEDF0'],      // bg: sidebar, title bar, inset wells
  ['Surface/Page', '#17171A', '#F5F5F7'],         // surface
  ['Surface/Card', '#212125', '#FFFFFF'],         // panel
  ['Surface/Inset', '#1C1C1F', '#EDEDF0'],        // bg
  ['Line/Card', '#2C2C31', '#E6E6EA'],            // line
  ['Line/Row', '#2C2C31', '#E6E6EA'],             // line
  ['Surface/Control', '#2B2B2F', '#ECECEF'],      // selected: quiet button fill
  ['Surface/Selected', '#2B2B2F', '#ECECEF'],     // selected
  ['Text/Primary', '#F2F2F3', '#141416'],         // text
  ['Text/Body', '#F2F2F3', '#141416'],            // text
  ['Text/Dim', '#A8A8AE', '#58585E'],             // dim: every word that is not primary
  ['Text/Mute', '#6E6E75', '#A0A0A6'],            // mark: icons, dots and chevrons only, never words
  ['Action/Primary', '#F2F2F3', '#141416'],       // accent
  ['Action/On primary', '#111111', '#FFFFFF'],    // accent_ink
  ['Action/Secondary', '#2B2B2F', '#ECECEF'],     // selected
  ['Line/Control', '#3A3A3F', '#D9D9DE'],         // line2
  ['Meter/Track', '#38383D', '#E2E2E6'],          // meter_track
  ['Meter/Fill', '#D97757', '#C8603F'],           // brand: the usage bar
  ['Meter/Spent', '#7A3428', '#E4A193'],          // limit_track
  ['Meter/Fable', '#9775C7', '#644294'],         // the purple Fable stretch
  ['Meter/Pace', '#EEECE7', '#141413'],           // meter_ink: the pace tick
  ['Toggle/On', '#D97757', '#D97757'],
  ['Toggle/Off', '#3A3A3F', '#D9D9DE'],           // line2
  ['Toggle/Knob', '#FFFFFF', '#FFFFFF'],
  ['State/Ok', '#8FC26F', '#32641B'],
  ['State/Warn', '#E0A458', '#824C00'],
  ['State/Bad', '#F88978', '#9E3321'],
  ['Mark/In use', '#D97757', '#C8603F'],          // brand
  ['Mark/On in use', '#111111', '#111111'],       // count_ink
  ['Chart/Account 1', '#ECECEE', '#141416'],      // fill
  ['Chart/Account 2', '#A8A8AE', '#58585E'],
  ['Chart/Account 3', '#6E6E75', '#A0A0A6'],
  ['Chart/Account 4', '#D97757', '#C8603F'],
];
// The canvas's own colours (one mode).
export const CANVAS = [
  ['Page', '#E9E8E4'],
  ['Panel', '#FFFFFF'],
  ['Line', '#D3D1CB'],
  ['Text', '#1A1A18'],
  ['Text dim', '#6A6862'],
  ['Note', '#FFF3C4'],
  ['Note text', '#4A3F10'],
];
// Colours that belong to the logo alone.
export const LOGO = [['Logo/Tile', '#111111'], ['Logo/Mark', '#F4F4F2']];

export const SPACE = [4, 8, 12, 16, 20, 24, 32, 40, 48, 64];
export const RADIUS = [2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 16, 22, 26, 40];
export const TYPE = [12, 13, 14, 15, 16, 17, 18, 20, 22, 24, 26, 28, 30, 36, 44, 48, 52, 96, 132];

const hex2 = (h) => h.replace('#', '').toUpperCase();
function parse(h) { h = hex2(h); const n = (i) => parseInt(h.slice(i, i + 2), 16); return { r: n(0), g: n(2), b: n(4), a: h.length === 8 ? n(6) : 255 }; }
function hsl({ r, g, b }) {
  r /= 255; g /= 255; b /= 255;
  const mx = Math.max(r, g, b), mn = Math.min(r, g, b), l = (mx + mn) / 2, d = mx - mn;
  let h = 0, s = 0;
  if (d) {
    s = d / (1 - Math.abs(2 * l - 1));
    if (mx === r) h = ((g - b) / d) % 6; else if (mx === g) h = (b - r) / d + 2; else h = (r - g) / d + 4;
    h *= 60; if (h < 0) h += 360;
  }
  return { h, s, l };
}
function family(c) {
  const { h, l } = hsl(c);
  const chroma = (Math.max(c.r, c.g, c.b) - Math.min(c.r, c.g, c.b)) / 255;
  if (chroma < 0.012) return 'Neutral';
  if (chroma < 0.09 && h >= 20 && h <= 70) return 'Warm';
  if (h >= 80 && h <= 150) return 'Green';
  if (h >= 28 && h < 65) return 'Amber';
  if (h >= 12 && h < 28) return l < 0.28 || (l > 0.8 && chroma < 0.3) ? 'Rust' : 'Orange';
  if (h < 12 || h >= 340) return l < 0.28 || l > 0.8 ? 'Rust' : 'Red';
  return 'Neutral';
}
// Names a raw colour on its ramp: bigger is darker. Collisions bump by 5.
export function buildPrimitives(extraHex) {
  const all = new Set();
  for (const r of [...BOARD, ...APP]) { all.add(hex2(r[1])); all.add(hex2(r[2])); }
  for (const r of CANVAS) all.add(hex2(r[1]));
  for (const r of LOGO) all.add(hex2(r[1]));
  for (const h of extraHex || []) all.add(hex2(h));
  const names = new Map(); const taken = new Set();
  const list = [...all].sort();
  for (const h of list) {
    const c = parse(h);
    const base = h.length === 8 ? (c.r < 128 ? 'Scrim dark' : 'Scrim light') : family(c);
    let n = Math.round((1 - hsl(c).l) * 100) * 10;
    if (h.length === 8) n = Math.round((c.a / 255) * 100);
    while (taken.has(base + '/' + n)) n += 5;
    taken.add(base + '/' + n); names.set(h, base + '/' + n);
  }
  return names;
}
export const primName = (names, hex) => names.get(hex2(hex));

// Text roles. key = family|style|size|letterSpacing|lineHeight|case
export const BOARD_FONT = 'Styrene B', APP_FONT = 'Inter';
export const ROLES = {
  'Board/Time': { f: BOARD_FONT, w: 'Regular', s: 44, lh: 100 },
  'Board/Header': { f: BOARD_FONT, w: 'Regular', s: 30, lh: 100 },
  'Board/AM PM': { f: BOARD_FONT, w: 'Regular', s: 17, lh: 100 },
  'Board/Clock': { f: BOARD_FONT, w: 'Regular', s: 132, lh: 100 },
  'Board/Figure': { f: BOARD_FONT, w: 'Regular', s: 48, lh: 112 },
  'Board/Tile figure': { f: BOARD_FONT, w: 'Regular', s: 52, lh: 100, ls: -2 },
  'Board/Detail figure': { f: BOARD_FONT, w: 'Regular', s: 96, lh: 100, ls: -2 },
  'Board/Detail line': { f: BOARD_FONT, w: 'Regular', s: 26, lh: 120 },
  'Board/Label': { f: BOARD_FONT, w: 'Regular', s: 22, lh: 120 },
  'Board/Footnote': { f: BOARD_FONT, w: 'Regular', s: 15, lh: 120 },
  'Board/Title': { f: BOARD_FONT, w: 'Regular', s: 36, lh: 100 },
  'Board/Chat': { f: BOARD_FONT, w: 'Regular', s: 44, lh: 112 },
  'Board/Name': { f: BOARD_FONT, w: 'Regular', s: 20, lh: 120 },
  'Board/Name large': { f: BOARD_FONT, w: 'Regular', s: 28, lh: 120 },
  'Board/Body': { f: BOARD_FONT, w: 'Regular', s: 24, lh: 120 },
  'Board/Meta': { f: BOARD_FONT, w: 'Regular', s: 16, lh: 120 },
  'Board/Meta large': { f: BOARD_FONT, w: 'Regular', s: 18, lh: 120 },
  'Board/Caption': { f: BOARD_FONT, w: 'Regular', s: 16, lh: 120, ls: 15, up: true },
  'App/Title': { f: APP_FONT, w: 'SemiBold', s: 22, lh: 130, ls: -1 },
  'App/Heading': { f: APP_FONT, w: 'SemiBold', s: 15, lh: 130 },
  'App/Body': { f: APP_FONT, w: 'Regular', s: 14, lh: 130 },
  'App/Row label': { f: APP_FONT, w: 'Medium', s: 14, lh: 130 },
  'App/Help': { f: APP_FONT, w: 'Regular', s: 12, lh: 130 },
  'App/Section label': { f: APP_FONT, w: 'Medium', s: 12, lh: 130, ls: 6, up: true },
  'App/Big figure': { f: APP_FONT, w: 'SemiBold', s: 44, lh: 100, ls: -2 },
  'App/Figure': { f: APP_FONT, w: 'Medium', s: 22, lh: 120, ls: -2 },
  'App/Small figure': { f: APP_FONT, w: 'Medium', s: 16, lh: 130 },
  'Canvas/Display': { f: APP_FONT, w: 'SemiBold', s: 64, lh: 110, ls: -2 },
  'Canvas/Heading': { f: APP_FONT, w: 'SemiBold', s: 28, lh: 120 },
  'Canvas/Body': { f: APP_FONT, w: 'Regular', s: 16, lh: 150 },
  'Canvas/Label': { f: APP_FONT, w: 'Medium', s: 14, lh: 150 },
  'Canvas/Group': { f: APP_FONT, w: 'SemiBold', s: 20, lh: 120 },
};
export const roleKey = (r) => [r.f, r.w, r.s, r.ls || 0, r.lh, r.up ? 'U' : ''].join('|');
