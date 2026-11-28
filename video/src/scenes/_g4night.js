// Night block (S11–S15) helpers: colour mixing, the extra Lucide glyphs these shots need,
// and the sync.log terminal on desktop stage D that S12 and S13 share as one continuous stage.
import { el, css, seg, ease, lerp, hash, frameOf } from '../lib/core.js';
import { createDesk, createWindow } from '../lib/desk.js';

/** Linear blend of two #rrggbb colours. */
export function mixHex(a, b, p) {
  const ca = [1, 3, 5].map((i) => parseInt(a.slice(i, i + 2), 16));
  const cb = [1, 3, 5].map((i) => parseInt(b.slice(i, i + 2), 16));
  return `rgb(${ca.map((v, i) => Math.round(lerp(v, cb[i], p))).join(',')})`;
}

// Lucide nodes (ISC) not in lib/icons.js, copied from node_modules/lucide-react.
const GLYPHS = {
  file: [['path', { d: 'M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z' }], ['path', { d: 'M14 2v5a1 1 0 0 0 1 1h5' }]],
  'triangle-alert': [['path', { d: 'm21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3' }], ['path', { d: 'M12 9v4' }], ['path', { d: 'M12 17h.01' }]],
  list: [['path', { d: 'M3 5h.01' }], ['path', { d: 'M3 12h.01' }], ['path', { d: 'M3 19h.01' }], ['path', { d: 'M8 5h13' }], ['path', { d: 'M8 12h13' }], ['path', { d: 'M8 19h13' }]],
  square: [['rect', { width: '18', height: '18', x: '3', y: '3', rx: '2' }]],
  minus: [['path', { d: 'M5 12h14' }]],
};
/** Same contract as lib/icons.js icon(); `fill` fills the shape (the app's StopIcon is a filled Square). */
export function glyph(name, size = 24, color = 'currentColor', sw = 1.75, fill = 'none') {
  const body = GLYPHS[name].map(([tag, at]) => `<${tag} ${Object.entries(at).map(([k, v]) => `${k}="${v}"`).join(' ')}/>`).join('');
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 24 24" fill="${fill}" stroke="${color}" stroke-width="${sw}" stroke-linecap="round" stroke-linejoin="round" style="display:block">${body}</svg>`;
}

// ------------------------------------------------------------------ sync.log terminal (S12 + S13)

/** Error line n (1..12) lands at LOG_T0 + (n-1)·LOG_STEP global seconds (every 15 frames). */
export const LOG_T0 = 26.0;
export const LOG_STEP = 0.25;
export const LOG_STOP = 28.75; // line 12/12: the wall freezes and dims
// Retry stamps never run ahead of the HUD clock at the moment each line lands (hud.js CLOCK).
const STAMPS = ['21:08:37', '21:09:41', '21:52:16', '22:07:05', '23:06:44', '23:41:07', '00:38:52', '01:10:26', '01:43:09', '02:14:58', '02:37:31', '02:55:14'];
const PRE = [
  'PS D:\\sync> Get-Content .\\sync.log -Wait',
  '[21:00:00] sync · service started · every 15m',
  '[21:00:01] sync · scanning D:\\sync\\data',
  '[21:00:02] sync · 1,284 files indexed',
  '[21:08:36] sync · upload queue · 37 items',
  '[21:08:36] sync · retry policy · max 12 attempts',
  '[21:08:36] sync · POST /api/batch',
  '[21:08:36] sync · waiting for response',
];
const LOG_ERR = '#FF99A4';
const LOG_INFO = '#8E8E98';
const LH = 44; // 30px JetBrains Mono rows
const SLOTS = 9; // visible rows; the last one holds the cursor
const TERM = { x: 360, y: 150, w: 1200, h: 490 };
// S13's push pivots left of the terminal centre so the corner orb stays in frame (terminal drifts ~22px right).
const PIVOT = { x: 600, y: TERM.y + TERM.h / 2 };
const push = ease.bezier(0.22, 1, 0.36, 1);

/** Desktop D with the corner orb and the tail -f terminal. update(T global, {cam scale}). */
export function createNightDesk(root) {
  // Camera wrapper for S13's push-in. The orb is built at its largest on-screen size (85 × 1.06).
  const cam = el('div', { style: { position: 'absolute', inset: 0, transformOrigin: `${PIVOT.x}px ${PIVOT.y}px` } }, root);
  const desk = createDesk(cam, { orbSize: 91 });
  const win = createWindow(desk.world, { ...TERM, title: 'sync.log' });
  // The buffer clips at its own edges, so scrolled-off rows vanish under the title bar.
  const stack = el('div', { style: { position: 'absolute', left: 36, right: 36, top: (TERM.h - 44 - SLOTS * LH) / 2, height: SLOTS * LH, overflow: 'hidden' } }, win.body);

  const mk = (text, color) =>
    el('div', {
      cls: 'mono',
      text,
      style: { position: 'absolute', left: 0, top: 0, height: LH, lineHeight: `${LH}px`, fontSize: 30, fontWeight: 500, color, whiteSpace: 'pre' },
    }, stack);
  const rows = [
    ...PRE.map((s) => ({ node: mk(s, LOG_INFO), at: -1 })),
    ...STAMPS.map((st, i) => ({ node: mk(`[${st}] sync · request timeout after 500ms (${i + 1}/12)`, LOG_ERR), at: LOG_T0 + i * LOG_STEP })),
  ];
  const cursor = el('div', { style: { position: 'absolute', left: 0, top: 0, width: 17, height: 32, background: '#C4C4CC' } }, stack);

  function update(T, { scale = 1 } = {}) {
    css(cam, { transform: `scale(${scale})` });
    desk.set({ cam: 0, orb: { look: 0.75, lookY: -0.55 } });

    // Each landed line scrolls the buffer up one row (terminal behaviour), 120ms on the UI curve.
    let scrolled = 0;
    let landed = 0;
    for (const r of rows) {
      if (r.at < 0) continue;
      scrolled += push(seg(T, r.at, r.at + 0.12));
      if (T >= r.at) landed++;
    }
    const frozen = T >= LOG_STOP;
    const dimP = ease.outCubic(seg(T, LOG_STOP, LOG_STOP + 0.1));
    const last = PRE.length + landed - 1;
    rows.forEach((r, i) => {
      const slot = i - scrolled;
      const shown = r.at < 0 || T >= r.at;
      const vis = shown && slot > -1 && slot < SLOTS;
      const fadeIn = r.at < 0 ? 1 : ease.outCubic(seg(T, r.at, r.at + 0.05));
      const dim = i === last ? 1 : lerp(1, 0.4, dimP);
      css(r.node, { display: vis ? 'block' : 'none', transform: `translateY(${(slot * LH).toFixed(2)}px)`, opacity: fadeIn * dim });
    });
    // Block cursor on the row after the newest line; blinks on the beat (1s steps at 120 BPM).
    const cSlot = PRE.length + landed - scrolled;
    const blinkOn = Math.floor(T * 2) % 2 === 0;
    css(cursor, { transform: `translateY(${(cSlot * LH + 6).toFixed(2)}px)`, opacity: (blinkOn ? 0.7 : 0) * lerp(1, 0.4, dimP) });

    // The whole wall twitches ±2px for 4 frames on every beat, until it freezes on 12/12.
    let dx = 0;
    let dy = 0;
    const beatT = T - Math.floor(T * 2) / 2;
    if (!frozen && beatT < 4 / 60) {
      const f = frameOf(T);
      dx = (hash(f, 31) * 2 - 1) * 2;
      dy = (hash(f, 47) * 2 - 1) * 2;
    }
    css(stack, { transform: `translate(${dx.toFixed(2)}px, ${dy.toFixed(2)}px)` });
  }
  return { cam, desk, win, update };
}
