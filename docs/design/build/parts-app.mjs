import { F, Comp, CSet, I, T, Ico, Dot } from './jsx.mjs';

const pv = (n, d) => `=property(${JSON.stringify(n)},${d})`;
export function appParts(prim) {
  const PARTS = [];
  const add = (name, desc, jsx, o = {}) => PARTS.push({ name, desc, jsx, ...o });
  const rnd = (() => { let s = 7; return () => { s = (s * 9301 + 49297) % 233280; return s / 233280; }; })();

  // ---- Logo ----
  const rr = (x, y, w, h, r) => `M${x + r} ${y}H${x + w - r}A${r} ${r} 0 0 1 ${x + w} ${y + r}V${y + h - r}A${r} ${r} 0 0 1 ${x + w - r} ${y + h}H${x + r}A${r} ${r} 0 0 1 ${x} ${y + h - r}V${y + r}A${r} ${r} 0 0 1 ${x + r} ${y}Z`;
  const k = (s, v) => +(v * s).toFixed(2);
  const SC = 'constraints={{horizontal:"scale",vertical:"scale"}}';
  // The mark in a 100-unit box: the frame (rect 28,28, 44 x 44, rx 11, stroke 7) cut by a knock-out circle of r 13.5 round a dot of r 8.5, both centred at (69, 31).
  const markParts = (colour, showDot = true) => {
    const ring = rr(24.5, 24.5, 51, 51, 14.5) + rr(31.5, 31.5, 37, 37, 7.5);
    return [
      `<Vector name="Ring" d=${JSON.stringify(ring)} fillRule="evenodd" bg={${colour}} ${SC} />`,
      `<Ellipse name="Knockout" x={55.5} y={17.5} w={27} h={27} bg={${colour}} ${SC} />`,
      `<Ellipse name="Dot" x={60.5} y={22.5} w={17} h={17} bg={${colour}} ${SC} visible={property('Show dot', true)} />`,
    ];
  };
  const tile = prim['#111111'], mark = prim['#F4F4F2'];
  add('Logo/Mark', 'The Mini Display mark, drawn once: a rounded frame cut round a dot at its top-right. Tone sets the colour: Logo is the logo\'s own white, App follows the Mac app\'s text, Board follows the board\'s text. Turn off Show dot for the boot line. Resize the instance; the mark scales.',
    CSet('Logo/Mark', {},
      Comp('Tone=Logo', { w: 100, h: 100 }, ...markParts(`P('${mark}')`)),
      Comp('Tone=App', { w: 100, h: 100 }, ...markParts("A('Text/Primary')")),
      Comp('Tone=Board', { w: 100, h: 100 }, ...markParts("B('Text/Primary')"))));
  add('Logo/App icon', 'The Mini Display icon: the mark on a black tile. Sizes 1024, 512, 128, 32 and 24.',
    CSet('Logo/App icon', {}, ...[1024, 512, 128, 32, 24].map((z) =>
      Comp(`Size=${z}`, { w: z, h: z, rounded: Math.round(z * 0.23), bg: 'P.' + tile }, I('Logo/Mark', { Tone: 'Logo' }, { name: 'Mark', x: 0, y: 0, w: z, h: z })))));
  add('Logo/Menu bar', 'The mark alone, 18 px, for the menu bar. It takes the menu bar\'s text colour.',
    Comp('Logo/Menu bar', { w: 18, h: 18 }, I('Logo/Mark', { Tone: 'App' }, { name: 'Mark', x: 0, y: 0, w: 18, h: 18 })));

  // ---- Basics ----
  add('App/Divider', 'A one-pixel line between rows in a card.', Comp('App/Divider', { w: 100, h: 1, bg: 'A.Line/Row' }));

  add('App/Toggle', 'An on/off switch.', CSet('App/Toggle', {},
    Comp('State=On', { w: 36, h: 21, rounded: 'R11', bg: 'A.Action/Primary' }, F('Knob', { x: 17, y: 2, w: 17, h: 17, rounded: 'R9', bg: 'A.Action/On primary' })),
    Comp('State=Off', { w: 36, h: 21, rounded: 'R11', bg: 'A.Toggle/Off' }, F('Knob', { x: 2, y: 2, w: 17, h: 17, rounded: 'R9', bg: 'A.Toggle/Knob off' }))));

  const btn = (kind, bg, stroke, text) => Comp(`Kind=${kind}`, { flex: 'row', items: 'center', justify: 'center', gap: 'S8', h: 30, px: 'S12', rounded: 'R8', bg, stroke, strokeWidth: stroke ? 1 : undefined },
    F('Icon', { w: 14, h: 14, visible: pv('Icon', false) }, Ico('refresh-cw', 14, text)),
    T('App/Row label', text, 'Button', { prop: ['Label', 'Button'], name: 'Label' }));
  add('App/Button', 'Primary is the one main action in a view; Secondary the others; Quiet for small ones; Danger for ones that remove things.',
    CSet('App/Button', {}, btn('Primary', 'A.Action/Primary', undefined, 'A.Action/On primary'), btn('Secondary', 'A.Action/Secondary', 'A.Line/Control', 'A.Text/Body'),
      btn('Quiet', undefined, undefined, 'A.Text/Dim'), btn('Danger', 'A.Action/Secondary', 'A.Line/Control', 'A.State/Bad')));

  add('App/Icon button', 'A small quiet icon button.', CSet('App/Icon button', {},
    ...[['Refresh', 'refresh-cw'], ['Settings', 'settings'], ['Power', 'power'], ['More', 'ellipsis'], ['Play', 'play']].map(([n, ic]) =>
      Comp(`Icon=${n}`, { w: 30, h: 30, flex: 'row', items: 'center', justify: 'center' }, Ico(ic, 16, 'A.Text/Dim')))));

  add('App/Select', 'A pop-up menu showing its current choice.', Comp('App/Select', { flex: 'row', items: 'center', gap: 'S8', h: 30, pl: 'S12', pr: 'S8', rounded: 'R8', bg: 'A.Surface/Selected', stroke: 'A.Line/Control', strokeWidth: 1 },
    T('App/Body', 'A.Text/Body', 'Brightness', { prop: ['Value', 'Brightness'], name: 'Value' }), Ico('chevron-down', 14, 'A.Text/Dim')));

  const seg = (n, sel) => Comp(`Options=${n}, Selected=${sel}`, { flex: 'row', p: 'S4', rounded: 'R9', bg: 'A.Surface/Control' },
    ...Array.from({ length: n }, (_, i) => {
      const on = i + 1 === sel;
      return F(`Option ${i + 1}`, { flex: 'row', items: 'center', px: 'S12', py: 'S4', rounded: 'R6', bg: on ? 'A.Action/Primary' : undefined },
        T(on ? 'App/Row label' : 'App/Body', on ? 'A.Action/On primary' : 'A.Text/Dim', ['% left', '% used', 'Third'][i], { prop: [`Option ${i + 1}`, ['% left', '% used', 'Third'][i]], name: `Label ${i + 1}` }));
    }));
  add('App/Segmented', 'A choice of two or three. The chosen option is white (or black in Light).',
    CSet('App/Segmented', {}, seg(2, 1), seg(2, 2), seg(3, 1), seg(3, 2), seg(3, 3)));

  add('App/Chip', 'A short label: "In use", or a state such as "Paired".', CSet('App/Chip', {},
    ...[['Neutral', 'A.Text/Body'], ['Ok', 'A.State/Ok']].map(([n, c]) => Comp(`Tone=${n}`, n === 'Ok' ? { flex: 'row', items: 'center', h: 20, px: 'S8', rounded: 'R10', stroke: 'A.Line/Control', strokeWidth: 1 } : { flex: 'row', items: 'center', h: 20, px: 'S8', rounded: 'R10', bg: 'A.Surface/Selected' },
      T('App/Help', c, 'In use', { prop: ['Label', 'In use'], name: 'Label' })))));

  add('App/Status line', 'A coloured dot and one line saying how the board and the usage reads are doing.', CSet('App/Status line', {},
    ...['Ok', 'Warn', 'Bad'].map((t) => Comp(`Tone=${t}`, { flex: 'row', items: 'center', gap: 'S8' }, Dot('Dot', 8, `A.State/${t}`),
      T('App/Body', 'A.Text/Dim', 'Board connected over Wi-Fi', { prop: ['Text', 'Board connected over Wi-Fi'], name: 'Message' })))));

  add('App/Section label', 'The small capitals above a card. An optional note sits at the right.', Comp('App/Section label', { w: 746, flex: 'row', items: 'center', justify: 'between', px: 'S4' },
    T('App/Section label', 'A.Text/Dim', 'Accounts', { prop: ['Label', 'Accounts'], name: 'Label' }),
    T('App/Help', 'A.Text/Dim', 'Estimated at API prices', { prop: ['Note', 'Estimated at API prices'], vis: ['Show note', false], name: 'Note' })));

  add('App/Nav icon', 'The icon of a sidebar page.', CSet('App/Nav icon', {},
    ...[['Waiting', 'message-circle'], ['Usage', 'gauge'], ['Board', 'tablet'], ['Accounts', 'users'], ['Settings', 'settings']].map(([n, ic]) => Comp(`Icon=${n}`, { w: 16, h: 16 }, Ico(ic, 16, 'A.Text/Body')))));
  const nav = (st) => Comp(`State=${st}`, { w: 186, flex: 'row', items: 'center', gap: 'S12', px: 'S12', py: 'S8', rounded: 'R8', bg: st === 'Selected' ? 'A.Surface/Selected' : undefined },
    I('App/Nav icon', { Icon: 'Usage' }, { name: 'Icon', exposed: true }),
    T('App/Body', st === 'Selected' ? 'A.Text/Primary' : 'A.Text/Dim', 'Usage', { prop: ['Label', 'Usage'], name: 'Label', grow: 1 }),
    F('Badge', { flex: 'row', items: 'center', px: 'S8', rounded: 'R9', bg: 'A.Mark/In use', visible: pv('Badge', false) },
      T('App/Help', 'A.Mark/On in use', '2', { prop: ['Count', '2'], name: 'Count' })));
  add('App/Nav item', 'One page in the sidebar. The page you are on is highlighted; an orange badge counts chats waiting (Waiting only). The icon is a nested part.',
    CSet('App/Nav item', {}, nav('Selected'), nav('Default')));

  const navI = (ic, pg, pageName, o = {}) => I('App/Nav item', { Icon: { Icon: ic }, State: pg === pageName ? 'Selected' : 'Default', Label: ic, ...o }, { name: ic });
  add('App/Sidebar', 'The Mac window\'s left column: logo, Waiting first, then Usage, Board, Accounts, and Settings at the bottom. Waiting carries an orange count while chats wait; Chats=None hides it when none do.',
    CSet('App/Sidebar', {}, ...['Waiting', 'Usage', 'Board', 'Accounts', 'Settings'].flatMap((pg) => ['Waiting', 'None'].map((ch) =>
      Comp(`Page=${pg}, Chats=${ch}`, { w: 210, h: 720, flex: 'col', p: 'S12', gap: 'S4', bg: 'A.Surface/Sidebar', stroke: 'A.Line/Row', strokeWidth: 1, strokeAlign: 'inside', strokeWeights: { right: 1, left: 0, top: 0, bottom: 0 } },
        F('Window controls', { flex: 'row', gap: 'S8', pb: 'S20', pl: 'S4', pt: 'S4' }, Dot('Close', 12, 'A.Toggle/Off'), Dot('Minimise', 12, 'A.Toggle/Off'), Dot('Zoom', 12, 'A.Toggle/Off')),
        F('Brand', { flex: 'row', items: 'center', gap: 'S12', pl: 'S8', pb: 'S16' }, I('Logo/App icon', { Size: '24' }, { name: 'Logo' }), T('App/Heading', 'A.Text/Primary', 'Mini Display', { name: 'Name' })),
        navI('Waiting', pg, 'Waiting', { Badge: ch === 'Waiting', Count: '2' }), navI('Usage', pg, 'Usage'), navI('Board', pg, 'Board'), navI('Accounts', pg, 'Accounts'),
        F('Spacer', { grow: 1, w: 1, h: 1 }),
        navI('Settings', pg, 'Settings'))))));

  // ---- Meters ----
  const MET = { Row: [326, 6], Thin: [326, 4], Menu: [308, 6] };
  add('App/Meter', 'The % left bar. The tick marks the pace. Fill and tick are set for each use.', CSet('App/Meter', {},
    ...Object.entries(MET).map(([kn, [w, h]]) => Comp(`Kind=${kn}`, { w, h, rounded: 'R3', bg: 'A.Meter/Track' },
      F('Fill', { x: 0, y: 0, w: Math.round(w / 2), h, rounded: 'R3', bg: 'A.Meter/Fill' }),
      kn === 'Thin' ? '' : F('Pace', { x: 0, y: 0, w, h, flex: 'row', items: 'center' }, F('Lead', { w: Math.round(w / 4), h }), F('Tick', { w: 2, h: h + 6, bg: 'A.Meter/Pace' }))))));

  const tones = ['Ok', 'Warn', 'Bad'];
  const acc = (open, tone) => Comp(`State=${open}, Tone=${tone}`, { w: 746, flex: 'row', items: 'start', gap: 'S20', px: 'S20', py: 'S16' },
    F('Info', { w: 240, flex: 'col', gap: 'S4' },
      F('Name row', { flex: 'row', items: 'center', gap: 'S8' }, Ico(open === 'Open' ? 'chevron-down' : 'chevron-right', 14, 'A.Text/Dim'),
        T('App/Row label', 'A.Text/Primary', 'Work', { prop: ['Name', 'Work'], name: 'Name' }),
        F('Chip slot', { flex: 'row', visible: pv('In use', true) }, I('App/Chip', { Tone: 'Neutral', Label: 'In use' }, { name: 'In use chip' }))),
      F('Plan', { pl: 'S24' }, T('App/Help', 'A.Text/Dim', 'Max 20x', { prop: ['Plan', 'Max 20x'], name: 'Plan' }))),
    F('Meter column', { w: 326, flex: 'col', gap: 'S8' },
      I('App/Meter', { Kind: 'Row' }, { name: 'Meter' }),
      F('Pace line', { flex: 'row', gap: 'S8' },
        T('App/Help', 'A.Text/Dim', 'Resets in 1d 0h', { prop: ['Detail', 'Resets in 1d 0h'], name: 'Detail' }),
        T('App/Help', `A.State/${tone}`, '8% over pace · out in 10h 49m', { prop: ['Note', '8% over pace · out in 10h 49m'], name: 'Note' }))),
    F('Percent', { w: 100, flex: 'row', items: 'baseline', justify: 'end', gap: 'S4' },
      T('App/Figure', 'A.Text/Primary', '7%', { prop: ['Percent', '7%'], name: 'Percent' }), T('App/Help', 'A.Text/Dim', 'left', { name: 'Left' })));
  add('App/Account row', 'One account on the Usage page: name, plan, % left with its meter and pace line. Open shows the chevron down.',
    CSet('App/Account row', {}, ...['Closed', 'Open'].flatMap((o) => tones.map((t) => acc(o, t)))));

  add('App/Fable row', 'Fable\'s own weekly limit, as a thin bar under the account it belongs to.',
    Comp('App/Fable row', { w: 746, flex: 'row', items: 'start', gap: 'S20', px: 'S20', pt: 'S8', pb: 'S16' },
      F('Info', { w: 240, pl: 'S24' }, T('App/Help', 'A.Text/Dim', 'Fable, its own weekly limit', { name: 'Label' })),
      F('Meter column', { w: 326, flex: 'col', gap: 'S8' }, I('App/Meter', { Kind: 'Thin' }, { name: 'Meter', overrides: { 'Fill:width': 78 } }),
        T('App/Help', 'A.State/Ok', '9% under pace · lasts until reset', { name: 'Note' })),
      F('Percent', { w: 100, flex: 'row', items: 'baseline', justify: 'end', gap: 'S4' }, T('App/Small figure', 'A.Text/Primary', '24%', { name: 'Percent' }), T('App/Help', 'A.Text/Dim', 'left', { name: 'Left' }))));

  add('App/Stat', 'A labelled figure, with an optional small unit.', Comp('App/Stat', { w: 160, flex: 'col', gap: 'S4' },
    T('App/Help', 'A.Text/Dim', 'Today', { prop: ['Label', 'Today'], name: 'Label' }),
    F('Value row', { flex: 'row', items: 'baseline', gap: 'S4' }, T('App/Small figure', 'A.Text/Primary', '$60', { prop: ['Value', '$60'], name: 'Value' }),
      T('App/Help', 'A.Text/Dim', '400M', { prop: ['Unit', '400M'], vis: ['Show unit', true], name: 'Unit' }))));

  const chartAll = () => {
    const cols = ['Chart/Account 1', 'Chart/Account 4'];
    return Array.from({ length: 30 }, (_, d) => {
      const ramp = d < 9 ? 0.25 : 1; const v = [rnd() * ramp * 0.9 + 0.6, rnd() * 0.25 + 0.05]; const tot = v.reduce((a, c) => a + c, 0);
      const H = Math.max(6, Math.min(90, Math.round(tot * 31))); const seg = v.map((x) => Math.round((x / tot) * H));
      return F('Day ' + (d + 1), { w: 19, h: H, flex: 'col', rounded: 'R2', overflow: 'hidden' }, ...[1, 0].map((i) => seg[i] > 0 ? F(cols[i].replace('Chart/', ''), { w: 19, h: seg[i], bg: 'A.' + cols[i] }) : ''));
    });
  };
  const chartOne = () => Array.from({ length: 30 }, (_, d) => { const h = Math.round(((d < 9 ? 0.15 : 0.5) + rnd() * 0.5) * 70); return F('Day ' + (d + 1), { w: 19, h, rounded: 'R2', bg: d === 29 ? 'A.Meter/Fill' : 'A.Meter/Pace' }); });
  add('App/Spend chart', 'Thirty days of spend at API prices: the own figures of one provider (single colour) or Claude and Codex stacked.', CSet('App/Spend chart', {},
    Comp('Kind=Account', { w: 706, h: 70, flex: 'row', items: 'end', gap: 'S4' }, ...chartOne()),
    Comp('Kind=All', { w: 706, h: 90, flex: 'row', items: 'end', gap: 'S4' }, ...chartAll())));

  add('App/Window row', 'One past 5-hour or weekly window with what it cost.', Comp('App/Window row', { w: 706, flex: 'row', items: 'center', justify: 'between', py: 'S8' },
    F('Label', { flex: 'row', gap: 'S8' }, T('App/Body', 'A.Text/Body', 'This window', { prop: ['Label', 'This window'], name: 'Label' }), T('App/Body', 'A.Text/Dim', 'Dec 9 – Dec 16', { prop: ['Range', 'Dec 9 – Dec 16'], name: 'Range' })),
    T('App/Row label', 'A.Text/Primary', '$2,100 · 9B', { prop: ['Value', '$2,100 · 9B'], name: 'Value' })));

  const stat = (l, v, u) => I('App/Stat', u ? { Label: l, Value: v, Unit: u } : { Label: l, Value: v, 'Show unit': false }, { name: l });
  add('App/Legend item', 'A colour swatch and a provider name under the spend chart.', CSet('App/Legend item', {},
    ...[['Claude', 1], ['Codex', 4]].map(([pv_, n]) => Comp(`Provider=${pv_}`, { flex: 'row', items: 'center', gap: 'S8' }, F('Swatch', { w: 10, h: 10, rounded: 'R2', bg: `A.Chart/Account ${n}` }),
      T('App/Help', 'A.Text/Dim', 'Claude', { prop: ['Name', 'Claude'], name: 'Name' })))));

  const wrow = (n, l, r, v) => I('App/Window row', { Label: l, Range: r, Value: v }, { name: n, w: 'fill' });
  add('App/Provider spend', 'One provider\'s spend: today, this window and the last 30 days with tokens, and its last three windows. Set the figures through the nested stats and windows.',
    Comp('App/Provider spend', { w: 340, flex: 'col', gap: 'S12' },
      T('App/Heading', 'A.Text/Primary', 'Claude', { prop: ['Provider', 'Claude'], name: 'Provider' }),
      F('Stats', { w: 'fill', flex: 'row', gap: 'S8' },
        I('App/Stat', { Label: 'Today', Value: '$100', Unit: '330M' }, { name: 'Today', exposed: true, w: 'fill' }),
        I('App/Stat', { Label: 'This window', Value: '$1,900', Unit: '8B' }, { name: 'This window', exposed: true, w: 'fill' }),
        I('App/Stat', { Label: 'Last 30 days', Value: '$6,300', Unit: '25B' }, { name: 'Last 30 days', exposed: true, w: 'fill' })),
      F('Windows', { w: 'fill', flex: 'col' },
        I('App/Window row', { Label: 'This window', Range: 'Dec 9 – Dec 16', Value: '$1,900 · 8B' }, { name: 'Window 1', exposed: true, w: 'fill' }), I('App/Divider', {}, { name: 'Divider', w: 'fill' }),
        I('App/Window row', { Label: 'Last window', Range: 'Dec 2 – Dec 9', Value: '$2,000 · 8B' }, { name: 'Window 2', exposed: true, w: 'fill' }), I('App/Divider', {}, { name: 'Divider', w: 'fill' }),
        I('App/Window row', { Label: '2 windows ago', Range: 'Nov 25 – Dec 2', Value: '$1,800 · 8B' }, { name: 'Window 3', exposed: true, w: 'fill' }))));

  add('App/Spend summary', 'The Spend card: Claude and Codex side by side (put the two App/Provider spend blocks in the Providers slot), then one chart of the last 30 days split by provider, its legend, and a header with the all-accounts totals. All Claude accounts share one log, so spend is per provider, never per account.',
    Comp('App/Spend summary', { w: 746, flex: 'col', gap: 'S16', p: 'S20', rounded: 'R12', bg: 'A.Surface/Card', stroke: 'A.Line/Card', strokeWidth: 1 },
      F('Providers', { w: 'fill', flex: 'row', justify: 'between' }),
      I('App/Divider', {}, { name: 'Divider', w: 'fill' }),
      T('App/Row label', 'A.Text/Primary', 'All accounts: Today $120 · Last 7 days $2,100 · Last 30 days $7,100', { prop: ['Header', 'All accounts: Today $120 · Last 7 days $2,100 · Last 30 days $7,100'], name: 'Header' }),
      I('App/Spend chart', { Kind: 'All' }, { name: 'Chart' }),
      F('Legend', { flex: 'row', gap: 'S16', items: 'center' },
        ...['Claude', 'Codex'].map((n) => I('App/Legend item', { Provider: n, Name: n }, { name: n })),
        F('Spacer', { grow: 1, w: 1, h: 1 }), T('App/Help', 'A.Text/Dim', 'Last 30 days', { name: 'Range' }))),
    { slot: 'Providers' });

  add('App/Chat row', 'A chat waiting for you, with who is asking, its age and Open in Orca.', Comp('App/Chat row', { w: 746, flex: 'row', items: 'center', gap: 'S16', px: 'S20', py: 'S16' },
    F('Icon', { w: 36, h: 36, rounded: 'R9', bg: 'A.Surface/Selected', flex: 'row', items: 'center', justify: 'center' }, T('App/Heading', 'A.Text/Body', 'A', { prop: ['Initial', 'A'], name: 'Initial' })),
    F('Texts', { grow: 1, flex: 'col', gap: 'S4' }, T('App/Help', 'A.Text/Dim', 'Atlas / main', { prop: ['Who', 'Atlas / main'], name: 'Who' }), T('App/Heading', 'A.Text/Primary', 'Fix the login screen', { prop: ['Title', 'Fix the login screen'], name: 'Title' })),
    T('App/Help', 'A.Text/Dim', '2 min', { prop: ['Age', '2 min'], name: 'Age' }),
    I('App/Button', { Kind: 'Secondary', Label: 'Open in Orca' }, { name: 'Open' }), I('App/Button', { Kind: 'Quiet', Label: 'Hide' }, { name: 'Hide' })));

  const desk = (n) => Comp(`Selected=${['Here', 'Phone', 'Away'][n - 1]}`, { flex: 'col', items: 'end', gap: 'S8' },
    I('App/Segmented', { Options: '3', Selected: String(n), 'Option 1': 'Here', 'Option 2': 'Phone', 'Option 3': 'Away' }, { name: 'Desk status' }),
    T('App/Help', 'A.Text/Dim', 'Desk status', { name: 'Caption' }));
  add('App/Desk status', 'Here, Phone or Away, with its caption. Shown on the board and sent to the PM chat.', CSet('App/Desk status', {}, desk(1), desk(2), desk(3)));

  add('App/Page header', 'A page title with its one line below: plain text, or a status line.', CSet('App/Page header', {},
    Comp('Kind=Text', { flex: 'col', gap: 'S4' }, T('App/Title', 'A.Text/Primary', 'Board', { prop: ['Title', 'Board'], name: 'Title' }), T('App/Body', 'A.Text/Dim', 'Waveshare AMOLED 2.16', { prop: ['Subtitle', 'Waveshare AMOLED 2.16'], name: 'Subtitle' })),
    Comp('Kind=Status', { flex: 'col', gap: 'S4' }, T('App/Title', 'A.Text/Primary', 'Board', { prop: ['Title', 'Board'], name: 'Title' }), I('App/Status line', { Tone: 'Ok' }, { name: 'Status', exposed: true }))));

  // ---- Containers: the window, the card, the group ----
  add('App/Card', 'A white card of rows with hairlines between them. Put the rows (and App/Divider between them) in the Rows slot.',
    Comp('App/Card', { w: 746, flex: 'col', rounded: 'R12', bg: 'A.Surface/Card', stroke: 'A.Line/Card', strokeWidth: 1, overflow: 'hidden' },
      F('Rows', { w: 'fill', flex: 'col' })),
    { slot: 'Rows' });
  add('App/Group', 'A section label above its card. Put the card (or any block) in the Body slot.',
    Comp('App/Group', { w: 746, flex: 'col', gap: 'S8' },
      I('App/Section label', {}, { name: 'Section label', exposed: true, w: 'fill' }),
      F('Body', { w: 'fill', flex: 'col' })),
    { slot: 'Body' });
  add('App/Window', 'The Mac window, 1020 wide: the sidebar and a content column. Put the page in the Main slot. It is 720 high and clips what is below; set the height to Hug to draw the page whole.',
    Comp('App/Window', { w: 1020, h: 720, flex: 'row', items: 'stretch', rounded: 'R12', bg: 'A.Surface/Page', stroke: 'A.Line/Card', strokeWidth: 1, overflow: 'hidden' },
      I('App/Sidebar', { Page: 'Usage' }, { name: 'Sidebar', exposed: true, h: 'fill' }),
      F('Main', { grow: 1, flex: 'col', gap: 'S24', p: 'S32' })),
    { slot: 'Main' });
  add('App/Page bar', 'The top of a page: its header on the left and one action on the right (the desk status, or Add account). Put both in the Bar slot.',
    Comp('App/Page bar', { w: 746, flex: 'col' }, F('Bar', { w: 'fill', flex: 'row', items: 'start', justify: 'between' })),
    { slot: 'Bar' });
  add('App/Scrim', 'Dims the window behind a sheet.', Comp('App/Scrim', { w: 1020, h: 720, bg: 'A.Surface/Page', opacity: 0.7 }));

  // ---- Menu bar items (§14) ----
  const rays = (cx, cy, r) => [0, 60, 120, 180, 240, 300].map((a) => `M${cx} ${cy} L${+(cx + r * Math.sin(a * Math.PI / 180)).toFixed(2)} ${+(cy - r * Math.cos(a * Math.PI / 180)).toFixed(2)}`).join(' ');
  const hex = (cx, cy, r) => [0, 60, 120, 180, 240, 300].map((a, i) => `${i ? 'L' : 'M'}${+(cx + r * Math.sin(a * Math.PI / 180)).toFixed(2)} ${+(cy - r * Math.cos(a * Math.PI / 180)).toFixed(2)}`).join(' ') + ' Z';
  const vec = (name, d, sw = 2) => `<Vector name=${JSON.stringify(name)} d=${JSON.stringify(d)} w={16} h={16} stroke={A('Text/Body')} strokeWidth={${sw}} strokeCap="round" strokeJoin="round" />`;
  add('App/Provider mark', 'A one-colour stand-in for a provider\'s logo: a rounded six-ray starburst for Claude, a nested hexagon outline for Codex. The real logos replace these in the app.',
    CSet('App/Provider mark', {},
      Comp('Provider=Claude', { w: 16, h: 16 }, vec('Starburst', rays(8, 8, 6))),
      Comp('Provider=Codex', { w: 16, h: 16 }, vec('Hexagons', hex(8, 8, 7) + ' ' + hex(8, 8, 3), 1.5))));
  const mbi = (pr, tone) => Comp(`Provider=${pr}, Tone=${tone}`, { flex: 'row', items: 'center', gap: 'S4' },
    F('Mark box', { w: 16, h: 16 }, I('App/Provider mark', { Provider: pr }, { name: 'Mark', x: 0, y: 0 }),
      `<Ellipse name="Waiting dot" x={12} y={0} w={4} h={4} bg={A('Text/Body')} stroke={A('Surface/Sidebar')} strokeWidth={1.25} strokeAlign="outside" visible={property('Waiting', false)} />`),
    T('App/Help', 'A.Text/Dim', 'W', { prop: ['Label', 'W'], vis: ['Show label', false], name: 'Label' }),
    T('App/Body', tone === 'Warn' ? 'A.State/Warn' : 'A.Text/Body', '7%', { prop: ['Value', '7%'], name: 'Value' }));
  add('App/Menu bar item', 'One account in the Mac menu bar: its provider mark, an optional short label (shown only when two of the same kind are showing) and the number, or "back 3d" at the limit. Tone=Warn turns the number amber for an account that is running out. Waiting puts a 4 pt dot, in the bar\'s own text colour with a 1.25 pt clear ring, at the top-right of the mark while a chat waits (§46a): on the item whose account owns the chat, else the leftmost. The item\'s width does not change, and there is never a third item or a count.',
    CSet('App/Menu bar item', {}, mbi('Claude', 'Normal'), mbi('Claude', 'Warn'), mbi('Codex', 'Normal')));
  const item = (pr, label, value, lab, tone = 'Normal', waiting = false) => I('App/Menu bar item', { Provider: pr, Tone: tone, Label: label, 'Show label': lab, Value: value, Waiting: waiting }, { name: label + ' item' });
  const strip = (name, ...items) => Comp(`Items=${name}`, { h: 28, flex: 'row', items: 'center', justify: 'end', gap: 'S16', px: 'S12', rounded: 'R6', bg: 'A.Surface/Sidebar' }, ...items,
    T('App/Body', 'A.Text/Dim', 'Tue 10:15', { name: 'Time' }));
  add('App/Menu bar strip', 'The right end of the Mac menu bar, 28 high: In Use is the default (just the account in use), Work and Codex is one of each kind, All Four shows labels because three Claude accounts are showing, Chat Waiting is Work and Codex with the waiting dot on Work\'s mark. Set the Dark or Light mode on the instance to show both bars.',
    CSet('App/Menu bar strip', {},
      strip('In Use', item('Claude', 'W', '7%', false, 'Warn')),
      strip('Work and Codex', item('Claude', 'W', '7%', false, 'Warn'), item('Codex', 'X', '96%', false)),
      strip('Chat Waiting', item('Claude', 'W', '7%', false, 'Warn', true), item('Codex', 'X', '96%', false)),
      strip('All Four', item('Claude', 'W', '7%', true, 'Warn'), item('Claude', 'SP', 'back 3d', true), item('Claude', 'C', 'back 2d', true), item('Codex', 'X', '96%', true))));

  // ---- Settings rows ----
  add('App/Steps', 'Ten brightness steps; the lit ones are the level. Set the width of Lit per use (18 per step, less 4).',
    Comp('App/Steps', { w: 176, h: 8 },
      F('Track', { x: 0, y: 0, w: 176, h: 8, flex: 'row', gap: 'S4' }, ...Array.from({ length: 10 }, (_, i) => F('Off ' + (i + 1), { w: 14, h: 8, rounded: 'R4', bg: 'A.Meter/Track' }))),
      F('Lit', { x: 0, y: 0, w: 122, h: 8, overflow: 'hidden' }, ...Array.from({ length: 10 }, (_, i) => F('On ' + (i + 1), { x: i * 18, y: 0, w: 14, h: 8, rounded: 'R4', bg: 'A.Meter/Fill' })))));
  add('App/Row icon', 'The Wi-Fi or Bluetooth icon at the left of a setting.', CSet('App/Row icon', {},
    Comp('Icon=Wi-Fi', { w: 20, h: 20 }, Ico('wifi', 20, 'A.Text/Dim')), Comp('Icon=Bluetooth', { w: 20, h: 20 }, Ico('bluetooth', 20, 'A.Text/Dim'))));
  const ctl = {
    Toggle: () => I('App/Toggle', { State: 'On' }, { name: 'Widget', exposed: true }),
    Segmented: () => I('App/Segmented', { Options: '2', Selected: '1' }, { name: 'Widget', exposed: true }),
    Select: () => I('App/Select', {}, { name: 'Widget', exposed: true }),
    Button: () => I('App/Button', { Kind: 'Secondary' }, { name: 'Widget', exposed: true }),
    Chip: () => I('App/Chip', { Tone: 'Ok' }, { name: 'Widget', exposed: true }),
    Steps: () => I('App/Steps', {}, { name: 'Widget' }),
    Sound: () => I('App/Select', { Value: 'Strike' }, { name: 'Widget', exposed: true }) + I('App/Icon button', { Icon: 'Play' }, { name: 'Preview' }),
    'Quiet Hours': () => F('Widget', { flex: 'row', items: 'center', gap: 'S8' }, I('App/Select', { Value: '10:00 PM' }, { name: 'From', exposed: true }), T('App/Help', 'A.Text/Dim', 'to', { name: 'To label' }), I('App/Select', { Value: '8:00 AM' }, { name: 'To', exposed: true })),
    Preview: () => I('App/Menu bar strip', { Items: 'In Use' }, { name: 'Widget' }),
  };
  const rowVars = Object.entries(ctl).map(([cn, mk]) =>
    Comp(`Control=${cn}`, { w: 746, flex: 'row', items: 'center', justify: 'between', gap: 'S16', px: 'S20', py: 'S12' },
      F('Left', { grow: 1, flex: 'row', items: 'center', gap: 'S16' },
        I('App/Row icon', { Icon: 'Wi-Fi' }, { name: 'Icon', exposed: true, visible: pv('Show icon', false) }),
        F('Texts', { grow: 1, flex: 'col', gap: 'S4' }, T('App/Row label', 'A.Text/Primary', 'Setting', { prop: ['Label', 'Setting'], name: 'Label' }),
          T('App/Help', 'A.Text/Dim', 'What it does', { prop: ['Help text', 'What it does'], vis: ['Help', true], name: 'Help', w: 'fill' }))),
      mk()));
  add('App/Settings row', 'A setting: label, an optional line of help, an optional Wi-Fi or Bluetooth icon, and the control on the right. Control says which kind of control it is; the control\'s own choices are set through its nested part.',
    CSet('App/Settings row', {}, ...rowVars));

  const accRow = (upd) => Comp(`Updates=${upd}`, { w: 746, flex: 'row', items: 'center', justify: 'between', gap: 'S24', px: 'S20', py: 'S12' },
    F('Left', { flex: 'row', items: 'center', gap: 'S16' },
      F('Icon', { w: 36, h: 36, rounded: 'R9', bg: 'A.Surface/Selected', flex: 'row', items: 'center', justify: 'center' }, T('App/Heading', 'A.Text/Body', 'W', { prop: ['Initial', 'W'], name: 'Initial' })),
      F('Texts', { flex: 'col', gap: 'S4' },
        F('Name row', { flex: 'row', items: 'center', gap: 'S8' }, T('App/Row label', 'A.Text/Primary', 'Work', { prop: ['Name', 'Work'], name: 'Name' }), F('Chip slot', { flex: 'row', visible: pv('In use', true) }, I('App/Chip', { Tone: 'Neutral', Label: 'In use' }, { name: 'In use chip' }))),
        T('App/Help', 'A.Text/Dim', 'Claude · Orca profile 1', { prop: ['Source', 'Claude · Orca profile 1'], name: 'Source' }))),
    F('Right', { flex: 'row', items: 'center', gap: 'S16' },
      T('App/Help', 'A.Text/Dim', upd === 'On' ? 'Instant updates' : 'Instant updates not needed', { name: 'Updates label' }),
      upd === 'On' ? I('App/Toggle', { State: 'On' }, { name: 'Instant updates' }) : '',
      I('App/Icon button', { Icon: 'More' }, { name: 'More' })));
  add('App/Account list row', 'An account on the Accounts page, with its Instant updates switch.', CSet('App/Account list row', {}, accRow('On'), accRow('Not Needed')));

  // ---- Menu bar panel ----
  add('App/Menu bar', 'The Mac menu bar\'s right end with the default item (the Claude stand-in mark and Work\'s % in amber), and the time.', Comp('App/Menu bar', { w: 340, h: 26, flex: 'row', items: 'center', justify: 'end', gap: 'S16', px: 'S12', rounded: 'R6', bg: 'A.Surface/Sidebar' },
    I('App/Menu bar item', { Provider: 'Claude', Tone: 'Warn', Label: 'W', 'Show label': false, Value: '7%' }, { name: 'Item' }),
    T('App/Help', 'A.Text/Dim', 'Tue 10:15', { name: 'Time' })));

  add('App/Menu chat', 'The chat waiting for you, at the top of the menu panel.', Comp('App/Menu chat', { w: 316, flex: 'row', items: 'center', gap: 'S12', p: 'S12', rounded: 'R9', bg: 'A.Surface/Selected' },
    F('Icon', { w: 28, h: 28, rounded: 'R8', bg: 'A.Surface/Control', flex: 'row', items: 'center', justify: 'center' }, T('App/Help', 'A.Text/Body', 'A', { name: 'Initial' })),
    F('Texts', { grow: 1, flex: 'col' }, T('App/Help', 'A.Text/Dim', 'Atlas / main · waiting', { prop: ['Who', 'Atlas / main · waiting'], name: 'Who' }), T('App/Body', 'A.Text/Primary', 'Fix the login screen', { prop: ['Title', 'Fix the login screen'], name: 'Title' })),
    T('App/Help', 'A.Text/Dim', '+1', { name: 'More' })));

  const mrow = (tone) => Comp(`Tone=${tone}`, { w: 316, flex: 'col', gap: 'S8', px: 'S4', py: 'S8' },
    F('Top', { w: 'fill', flex: 'row', items: 'center', justify: 'between' },
      F('Name row', { flex: 'row', items: 'center', gap: 'S8' }, T('App/Body', 'A.Text/Body', 'Work', { prop: ['Name', 'Work'], name: 'Name' }), Dot('In use dot', 6, 'A.Mark/In use', { visible: pv('In use', true) })),
      F('Percent', { flex: 'row', items: 'baseline', gap: 'S4' }, T('App/Heading', 'A.Text/Primary', '7%', { prop: ['Percent', '7%'], name: 'Percent' }), T('App/Help', 'A.Text/Dim', 'left', { name: 'Left' }))),
    I('App/Meter', { Kind: 'Menu' }, { name: 'Meter' }),
    F('Sub', { w: 'fill', flex: 'row', items: 'center', justify: 'between' }, T('App/Help', 'A.Text/Dim', 'Resets 1d 0h', { prop: ['Detail', 'Resets 1d 0h'], name: 'Detail' }),
      T('App/Help', `A.State/${tone}`, 'Out in 10h 49m', { prop: ['Note', 'Out in 10h 49m'], name: 'Note' })));
  add('App/Menu account row', 'One account in the menu panel: name, % left, meter, reset and run-out.', CSet('App/Menu account row', {}, ...tones.map(mrow)));

  add('App/Notification', 'A macOS-style banner, 360 wide, with the app icon. Project first (§46 N1): the title is the project and branch (or the account), the subtitle the chat title (or what happened), the body what happened and how long. Show project icon puts the project\'s Orca icon at the right when it has one.', Comp('App/Notification', { w: 360, flex: 'row', items: 'start', gap: 'S12', p: 'S16', rounded: 'R16', bg: 'A.Surface/Card', stroke: 'A.Line/Card', strokeWidth: 1 },
    I('Logo/App icon', { Size: '32' }, { name: 'App icon' }),
    F('Texts', { grow: 1, flex: 'col', gap: 'S4' }, T('App/Row label', 'A.Text/Primary', 'Atlas / main', { prop: ['Title', 'Atlas / main'], name: 'Title', w: 'fill' }),
      T('App/Row label', 'A.Text/Body', 'Fix the login screen', { prop: ['Subtitle', 'Fix the login screen'], name: 'Subtitle', w: 'fill' }),
      T('App/Body', 'A.Text/Dim', 'Claude asked a question · waiting 1 min', { prop: ['Body', 'Claude asked a question · waiting 1 min'], name: 'Body', w: 'fill' })),
    F('Project icon', { w: 24, h: 24, rounded: 'R5', bg: 'A.Surface/Control', flex: 'row', items: 'center', justify: 'center', visible: pv('Show project icon', false) },
      T('App/Help', 'A.Text/Dim', 'A', { prop: ['Project initial', 'A'], name: 'Initial' })),
    T('App/Help', 'A.Text/Dim', 'now', { prop: ['Time', 'now'], name: 'Time' })));

  const field = Comp('App/Field', { w: 392, flex: 'col', gap: 'S4' },
    T('App/Help', 'A.Text/Dim', 'Network', { prop: ['Label', 'Network'], name: 'Label' }),
    F('Input', { w: 392, h: 34, flex: 'row', items: 'center', justify: 'between', px: 'S12', rounded: 'R8', bg: 'A.Surface/Inset', stroke: 'A.Line/Control', strokeWidth: 1 },
      T('App/Body', 'A.Text/Body', 'Home Network', { prop: ['Value', 'Home Network'], name: 'Value' }), F('Chevron', { w: 14, h: 14, visible: pv('Chevron', true) }, Ico('chevron-down', 14, 'A.Text/Dim'))));
  add('App/Field', 'A labelled text field or pop-up in a sheet.', field);
  add('App/Wi-Fi sheet', 'Sent over Bluetooth once; after that the board joins on its own.', Comp('App/Wi-Fi sheet', { w: 440, flex: 'col', gap: 'S16', p: 'S24', rounded: 'R12', bg: 'A.Surface/Card', stroke: 'A.Line/Control', strokeWidth: 1 },
    T('App/Heading', 'A.Text/Primary', 'Put the board on Wi-Fi', { name: 'Title' }),
    T('App/Body', 'A.Text/Dim', 'Sent to the board over Bluetooth, once. After that it joins on its own and the Mac finds it on your network.', { name: 'Intro', w: 'fill' }),
    I('App/Field', { Label: 'Network', Value: 'Home Network', Chevron: true }, { name: 'Network' }),
    I('App/Field', { Label: 'Password', Value: '••••••••••••', Chevron: false }, { name: 'Password' }),
    T('App/Help', 'A.Text/Dim', '2.4 GHz networks only. The board can\'t join 5 GHz.', { name: 'Note', w: 'fill' }),
    F('Actions', { flex: 'row', justify: 'end', gap: 'S8', w: 'fill' }, I('App/Button', { Kind: 'Secondary', Label: 'Cancel' }, { name: 'Cancel' }), I('App/Button', { Kind: 'Primary', Label: 'Send to board' }, { name: 'Send' }))));

  // ---- Settings: the Menu bar group ----
  add('App/Checkbox', 'A tick box.', CSet('App/Checkbox', {},
    Comp('State=On', { w: 18, h: 18, flex: 'row', items: 'center', justify: 'center', rounded: 'R5', bg: 'A.Action/Primary' }, Ico('check', 14, 'A.Action/On primary')),
    Comp('State=Off', { w: 18, h: 18, rounded: 'R5', stroke: 'A.Line/Control', strokeWidth: 1 })));
  add('App/Text field', 'A short editable field, here the two-letter label of a menu bar account.',
    Comp('App/Text field', { w: 56, h: 28, flex: 'row', items: 'center', justify: 'center', rounded: 'R6', bg: 'A.Surface/Inset', stroke: 'A.Line/Control', strokeWidth: 1 },
      T('App/Body', 'A.Text/Body', 'W', { prop: ['Value', 'W'], name: 'Value' })));
  add('App/Menu bar pick', 'One account in "Also show": a tick box, its provider mark, its name (with an In use chip), an editable label and a drag handle.',
    CSet('App/Menu bar pick', {}, ...['Claude', 'Codex'].map((pr) => Comp(`Provider=${pr}`, { w: 706, flex: 'row', items: 'center', justify: 'between', py: 'S8' },
      F('Left', { flex: 'row', items: 'center', gap: 'S12' },
        I('App/Checkbox', { State: 'Off' }, { name: 'Checkbox', exposed: true }),
        I('App/Provider mark', { Provider: pr }, { name: 'Mark' }),
        T('App/Row label', 'A.Text/Primary', 'Work', { prop: ['Name', 'Work'], name: 'Name' }),
        F('Chip slot', { flex: 'row', visible: pv('In use', false) }, I('App/Chip', { Tone: 'Neutral', Label: 'In use' }, { name: 'In use chip' }))),
      F('Right', { flex: 'row', items: 'center', gap: 'S12' },
        I('App/Text field', {}, { name: 'Label field', exposed: true }),
        Ico('grip-vertical', 16, 'A.Text/Mute'))))));
  add('App/Also show', 'The "Also show" block of Settings: a title, one line of help, a Label column head and the four accounts. Put the App/Menu bar pick rows in the Accounts slot.',
    Comp('App/Also show', { w: 746, flex: 'col', gap: 'S8', px: 'S20', py: 'S16' },
      F('Head', { w: 'fill', flex: 'row', items: 'start', justify: 'between' },
        F('Texts', { flex: 'col', gap: 'S4' }, T('App/Row label', 'A.Text/Primary', 'Also show', { name: 'Title' }),
          T('App/Help', 'A.Text/Dim', 'Tick any accounts to keep in the menu bar all the time. Drag to change the order.', { name: 'Help' })),
        T('App/Help', 'A.Text/Dim', 'Label', { name: 'Label head' })),
      F('Accounts', { w: 'fill', flex: 'col' })),
    { slot: 'Accounts' });

  add('App/Menu panel', 'The menu bar panel, 340 wide: the menu bar on top, then the panel with the waiting chat, one row per account, the desk status and the footer. Put the account rows in the Accounts slot.',
    Comp('App/Menu panel', { w: 340, flex: 'col', gap: 'S8', bg: 'A.Surface/Page' },
      I('App/Menu bar', {}, { name: 'Menu bar' }),
      F('Panel', { w: 'fill', flex: 'col', gap: 'S8', p: 'S12', rounded: 'R12', bg: 'A.Surface/Card', stroke: 'A.Line/Control', strokeWidth: 1 },
        F('Header', { w: 'fill', flex: 'row', items: 'center', justify: 'between' }, F('Brand', { flex: 'row', items: 'center', gap: 'S8' }, I('Logo/App icon', { Size: '24' }, { name: 'Logo' }), T('App/Heading', 'A.Text/Primary', 'Mini Display', { name: 'Name' })),
          T('App/Help', 'A.Text/Dim', 'Today $120 · 30 days $7,100', { prop: ['Spend', 'Today $120 · 30 days $7,100'], name: 'Spend' })),
        F('Chat slot', { w: 'fill', flex: 'row', visible: pv('Show chat', true) }, I('App/Menu chat', {}, { name: 'Chat', w: 'fill' })),
        F('Accounts', { w: 'fill', flex: 'col' }),
        F('Desk', { w: 'fill', flex: 'row', justify: 'center' }, I('App/Segmented', { Options: '3', Selected: '3', 'Option 1': 'Here', 'Option 2': 'Phone', 'Option 3': 'Away' }, { name: 'Desk status' })),
        I('App/Divider', {}, { name: 'Divider', w: 'fill' }),
        F('Footer', { w: 'fill', flex: 'row', items: 'center', justify: 'between' }, I('App/Button', { Kind: 'Quiet', Label: 'Open Mini Display' }, { name: 'Open' }),
          F('Tools', { flex: 'row' }, I('App/Icon button', { Icon: 'Refresh' }, { name: 'Refresh' }), I('App/Icon button', { Icon: 'Settings' }, { name: 'Settings' }), I('App/Icon button', { Icon: 'Power' }, { name: 'Quit' }))))),
    { slot: 'Accounts' });

  return PARTS;
}
