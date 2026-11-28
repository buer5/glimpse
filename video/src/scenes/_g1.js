// Shared pieces for the cold open (S01–S03): the 03:00 error-log wall, the orb's resting pose at the
// S01→S02 cut, the rewind schedule, and the clock/ring geometry that hands over to the global HUD.
import { el, css, attr, seg, lerp, clamp, ease, FPS } from '../lib/core.js';

/** The orb in S01/S02: 320px, centred at (960,420). */
export const ORB = { x: 960, y: 420, d: 320 };
export const DARK = '#0E1A33';
export const BLUE = '#2563EB';
/** Eyes drop +10px (on a 320px orb) to read the caption: lookY is in units of 2px×(d/34). */
export const LOOK_DOWN = 10 / (2 * (ORB.d / 34));

const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
/** sRGB mix of two #rrggbb colours. */
export function mixHex(a, b, p) {
  const A = hex(a);
  const B = hex(b);
  return `rgb(${A.map((v, i) => Math.round(lerp(v, B[i], clamp(p)))).join(',')})`;
}

// ------------------------------------------------------------------ 03:00 log wall
// Seven 44px rows (band y 266–574 behind the orb), two entries per row spanning x 160–1760,
// rising at 90px/s; rows fade over one row height as they cross the band edges.
const LOG = { gap: 44, first: 288, last: 552, opacity: 0.18, rows: [-7, 17], speed: 90 };
const BASE_SEC = 2 * 3600 + 58 * 60 + 41; // [02:58:41]

function logLine(n) {
  const s = BASE_SEC + n;
  const ts = [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60].map((v) => String(v).padStart(2, '0')).join(':');
  const count = (((n % 12) + 12) % 12) + 1;
  return `[${ts}] sync · request timeout after 500ms (${count}/12)`;
}

export function createLog(parent) {
  const root = el('div', { style: { position: 'absolute', inset: 0, pointerEvents: 'none' } }, parent);
  const rows = [];
  for (let r = LOG.rows[0]; r <= LOG.rows[1]; r++) {
    const row = el('div', {
      cls: 'mono',
      style: { position: 'absolute', left: 0, top: 0, width: 1920, height: LOG.gap, lineHeight: `${LOG.gap}px`, fontSize: 24, fontWeight: 500, color: '#FF99A4', whiteSpace: 'pre', opacity: 0 },
    }, root);
    el('span', { text: logLine(2 * r), style: { position: 'absolute', left: 160 } }, row);
    el('span', { text: logLine(2 * r + 1), style: { position: 'absolute', right: 160 } }, row);
    rows.push({ r, row });
  }
  /** scroll: px the wall has risen; fade: global 0..1 multiplier. */
  function update(scroll, fade = 1) {
    for (const { r, row } of rows) {
      const y = LOG.first + r * LOG.gap - scroll;
      const edge = y < LOG.first ? 1 - (LOG.first - y) / LOG.gap : y > LOG.last ? 1 - (y - LOG.last) / LOG.gap : 1;
      const o = LOG.opacity * clamp(edge) * fade;
      css(row, { opacity: o > 0.002 ? o.toFixed(4) : 0, transform: `translateY(${(y - LOG.gap / 2).toFixed(2)}px)` });
    }
  }
  return { root, update };
}

/** S01 scroll: 90px/s, plus one 44px jump on the 2.000 hit (2 frames). */
export const logScroll = (g) => LOG.speed * g + LOG.gap * ease.outCubic(seg(g, 2.0, 2.0 + 2 / FPS));

// ------------------------------------------------------------------ rewind 03 → 08
// 19 hour flips, fast then slow: the hour count follows the storyboard's ease-out 1−(1−u)², so flip k
// lands where that curve crosses k/19. The reel starts at 3.250, once the orb has collapsed and 03:00
// has read clear for a few frames; the last flip lands on 4.250. Each flip rolls the changed digits
// over 4 frames.
export const REWIND_START = 3.25;
export const REWIND_END = 4.25;
export const REWIND = Array.from({ length: 19 }, (_, i) => {
  const u = 1 - Math.sqrt(1 - (i + 1) / 19);
  return Math.round((REWIND_START + (REWIND_END - REWIND_START) * u) * FPS) / FPS;
});
export const FLIP = 4 / FPS;
/** Hours shown after k flips (k = 0..19): 3, 2, 1, 0, 23, …, 8. */
export const hourAfter = (k) => (((3 - k) % 24) + 24) % 24;
/** Continuous flip position 0..19 (each flip eases over 4 frames, overlapping flips add up). */
export function rewindPos(g, times = REWIND) {
  let p = 0;
  for (const tk of times) p += ease.outCubic(seg(g, tk, tk + FLIP));
  return p;
}
export const flipsDone = (g) => REWIND.filter((tk) => tk <= g + 1e-9).length;

// ------------------------------------------------------------------ HUD geometry (mirrors src/lib/hud.js)
export const HUDG = {
  clock: { left: 64, top: 48, size: 40, slotW: 24, slotH: 48, opacity: 0.7, weight: 500 },
  ring: { cx: 1920 - 64 - 32, cy: 40 + 32, r: 28, width: 8 },
};
/** hud.js colon rule: full on even beats, 0.25 on odd beats. */
export const colonOn = (g) => (Math.floor(g * 2) % 2 === 0 ? 1 : 0.25);

/**
 * Clock built as the HUD's DOM at s× (s = 1 is pixel-identical to the HUD clock).
 * strips: optional {slot index → array of digit strings} for rolling reels; other slots show `text`.
 */
export function makeClock(parent, s, text = '08:00', strips = {}) {
  const C = HUDG.clock;
  const root = el('div', {
    cls: 'mono',
    style: { position: 'absolute', left: 0, top: 0, height: C.slotH * s, fontSize: C.size * s, fontWeight: C.weight, color: '#F4F4F5', display: 'flex', alignItems: 'center', transformOrigin: '0 0', whiteSpace: 'nowrap' },
  }, parent);
  const slots = [];
  for (let i = 0; i < 5; i++) {
    if (i === 2) {
      slots.push({ colon: el('span', { text: ':', style: { display: 'inline-block', width: C.slotW * s, textAlign: 'center' } }, root) });
      continue;
    }
    const box = el('span', { style: { position: 'relative', display: 'inline-block', width: C.slotW * s, height: C.slotH * s, overflow: 'hidden' } }, root);
    const cell = (parentEl, txt, top = 0) =>
      el('span', { text: txt, style: { position: 'absolute', left: 0, top, width: C.slotW * s, height: C.slotH * s, lineHeight: `${C.slotH * s}px`, textAlign: 'center' } }, parentEl);
    if (strips[i]) {
      const reel = el('span', { style: { position: 'absolute', left: 0, top: 0, width: C.slotW * s, height: C.slotH * s } }, box);
      strips[i].forEach((d, j) => cell(reel, d, -j * C.slotH * s));
      slots.push({ reel, h: C.slotH * s });
    } else slots.push({ cell: cell(box, text[i]) });
  }
  return { root, slots, width: 5 * C.slotW * s, height: C.slotH * s };
}

/** hud.js wrap fade for its first span: ease.ui over 4.8–5.1. */
const HUD_IN = 4.8;
export const hudFade = (g) => ease.ui(seg(g, HUD_IN, HUD_IN + 0.3));

/**
 * Stand-in for the HUD at 08:00 (clock + ring dot), drawn under the HUD while it fades in. Each layer's
 * opacity is (1−p)/(1−αp) of its own alpha α, so twin + HUD (at fade p) composite to exactly one HUD.
 */
export function createHudTwin(parent) {
  const root = el('div', { style: { position: 'absolute', inset: 0, pointerEvents: 'none', zIndex: 60 } }, parent);
  const clock = makeClock(root, 1, '08:00');
  css(clock.root, { left: HUDG.clock.left, top: HUDG.clock.top, opacity: HUDG.clock.opacity });
  const R = HUDG.ring;
  const svg = el('svg', { attrs: { width: 64, height: 64, viewBox: '0 0 64 64' }, style: { position: 'absolute', left: R.cx - 32, top: R.cy - 32 } }, root);
  const track = el('circle', { attrs: { cx: 32, cy: 32, r: R.r, fill: 'none', stroke: 'rgba(255,255,255,0.09)', 'stroke-width': R.width } }, svg);
  el('circle', {
    attrs: { cx: 32, cy: 32, r: R.r, fill: 'none', stroke: '#2563EB', 'stroke-width': R.width, 'stroke-linecap': 'round', transform: 'rotate(-90 32 32)', 'stroke-dasharray': `${(2 * Math.PI * R.r * 0.001).toFixed(2)} 999` },
  }, svg);
  const under = (alpha, p) => (p >= 1 ? 0 : (1 - p) / (1 - alpha * p));
  return {
    root,
    update(g, on) {
      css(root, { display: on ? 'block' : 'none' });
      if (!on) return;
      const p = hudFade(g);
      const colon = colonOn(g);
      css(clock.root, { opacity: (HUDG.clock.opacity * under(HUDG.clock.opacity, p)).toFixed(4) });
      css(clock.slots[2].colon, { opacity: ((colon * under(HUDG.clock.opacity * colon, p)) / under(HUDG.clock.opacity, p) || 0).toFixed(4) });
      css(track, { opacity: under(0.09, p).toFixed(4) });
    },
  };
}

/** Write a ring (track + progress arc) in screen space. */
export function setRing(ring, { cx, cy, r, width, frac, opacity = 1 }) {
  for (const c of [ring.track, ring.arc]) {
    attr(c, 'cx', cx.toFixed(2));
    attr(c, 'cy', cy.toFixed(2));
    attr(c, 'r', r.toFixed(2));
    attr(c, 'stroke-width', width.toFixed(2));
  }
  const len = 2 * Math.PI * r * Math.max(0.001, frac);
  attr(ring.arc, 'stroke-dasharray', `${len.toFixed(2)} 99999`);
  attr(ring.arc, 'transform', `rotate(-90 ${cx.toFixed(2)} ${cy.toFixed(2)})`);
  css(ring.svg, { opacity });
}
export function createRingSvg(parent) {
  const svg = el('svg', { attrs: { width: 1920, height: 1080, viewBox: '0 0 1920 1080' }, style: { position: 'absolute', left: 0, top: 0, overflow: 'visible', pointerEvents: 'none' } }, parent);
  const track = el('circle', { attrs: { fill: 'none', stroke: 'rgba(255,255,255,0.09)' } }, svg);
  const arc = el('circle', { attrs: { fill: 'none', stroke: '#2563EB', 'stroke-linecap': 'round' } }, svg);
  return { svg, track, arc };
}
