// g2-day (S05–S06): the K close-up stage shared by the "day" shots — desk at cam=1,
// a foreground window W, the code editor that types until 8.500 and the typing-signal dots.
import { el, css, seg, lerp, clamp, ease, FPS, W, H } from '../lib/core.js';
import { createDesk, createWindow, DESK } from '../lib/desk.js';

/** Orb in K: centre (240,1290), 280px. */
export const ORB = { x: DESK.orbK.x, y: DESK.orbK.y, r: 140, size: 280 };
/** Window W frame and its content area (screen px): full width, floating above the orb. */
export const WIN = { x: 60, y: 620, w: 960, h: 420, bar: 44 };
export const BODY = { x: WIN.x, y: WIN.y + WIN.bar, w: WIN.w, h: WIN.h - WIN.bar };

export const TEX = { fontSize: 26, color: '#8E8E98', opacity: 0.6 };
const BAR = '#26262A';
const BAR_DIM = '#1C1C20';

/** Texture text (Space Mono 26px #8E8E98 at 60%): carries mood, not information. */
export function texText(parent, text, style = {}) {
  return el('div', {
    cls: 'mono',
    text,
    style: { position: 'absolute', left: 0, top: 0, fontSize: TEX.fontSize, fontWeight: 400, color: TEX.color, whiteSpace: 'pre', opacity: 0, ...style },
  }, parent);
}

/** Desk at K + window W + a screen-space overlay layer above both (captions go on top of that). */
export function createStage(root, { title = '' } = {}) {
  const desk = createDesk(root, { orbSize: ORB.size });
  const win = createWindow(root, { x: WIN.x, y: WIN.y, w: WIN.w, h: WIN.h, title });
  const fx = el('div', { style: { position: 'absolute', inset: 0, pointerEvents: 'none' } }, root);
  // Hairline flash on the orb rim (the app's rim is 1px rgba(255,255,255,0.3) × scale).
  const rim = el('div', {
    style: {
      position: 'absolute', left: ORB.x - ORB.r, top: ORB.y - ORB.r, width: ORB.r * 2, height: ORB.r * 2, borderRadius: '50%',
      border: '6px solid rgba(255,255,255,0.55)', boxSizing: 'border-box', opacity: 0,
    },
  }, fx);
  return { desk, win, fx, rim };
}

// ------------------------------------------------------------------ code editor (state_machine.rs)

export const TYPE = { start: 6.5, enter: 7.5, end: 8.5, step: 4 / FPS, px: 14 };
const CODE = { left: BODY.x + 96, gutter: BODY.x + 30, top: BODY.y + 26, pitch: 38, h: 14, indent: 44, gap: 12 };
// [indent, token widths]; line 4 is the cursor line, NEW is inserted below it on Enter (7.500).
const LINES = [
  [0, [40, 176, 22]],
  [1, [52, 96, 150, 24]],
  [2, [72, 36, 124, 182]],
  [2, [46, 214, 98]],
  [2, [64, 106]],
  [1, [22]],
  [0, [22]],
  [0, [58, 132]],
];
const TYPED_A = [92, 40, 134, 60, 98, 44];
const TYPED_B = [60, 118, 46, 152, 70];
const NEW_INDENT = 2;

const stepsAt = (tg, a, b) => Math.max(0, Math.floor((Math.min(tg, b - 1e-6) - a) / TYPE.step + 1e-6) + 1);
/** Typed length (px budget incl. gaps) on the cursor line and on the new line at global time tg. */
export function typedState(tg) {
  const a = tg < TYPE.start ? 0 : stepsAt(Math.min(tg, TYPE.enter - 1e-6), TYPE.start, TYPE.enter) * TYPE.px;
  const b = tg < TYPE.enter ? 0 : stepsAt(tg, TYPE.enter, TYPE.end) * TYPE.px;
  return { a, b, entered: tg >= TYPE.enter };
}

/** Lay tokens out with a visible-length budget → [{x, w}], extent. */
function layTokens(tokens, budget, x0) {
  const out = [];
  let x = x0;
  let left = budget;
  for (const w of tokens) {
    const vis = clamp(left, 0, w);
    out.push({ x, w: vis });
    left -= w + CODE.gap;
    x += w + CODE.gap;
  }
  const used = Math.min(budget, tokens.reduce((s, w) => s + w + CODE.gap, 0));
  return { out, extent: x0 + used };
}

/** Geometry of every code line at time tg (screen px): [{y, gutterW, tokens:[{x,w}]}], caret {x, y}. */
export function codeGeometry(tg) {
  const st = typedState(tg);
  const lineX = (ind) => CODE.left + ind * CODE.indent;
  const rows = [];
  const yOf = (i) => CODE.top + i * CODE.pitch;
  let caret;
  LINES.forEach(([ind, toks], i) => {
    const row = i <= 4 ? i : i + (st.entered ? 1 : 0);
    if (i === 4) {
      const base = layTokens(toks, 1e9, lineX(ind));
      const typedX = base.extent;
      const typed = layTokens(TYPED_A, st.a, typedX);
      rows.push({ y: yOf(row), ind, tokens: [...base.out, ...typed.out], cursorRow: !st.entered });
      if (!st.entered) caret = { x: typed.extent, y: yOf(row) + CODE.h / 2 };
    } else rows.push({ y: yOf(row), ind, tokens: layTokens(toks, 1e9, lineX(ind)).out });
  });
  if (st.entered) {
    const typed = layTokens(TYPED_B, st.b, lineX(NEW_INDENT));
    rows.push({ y: yOf(5), ind: NEW_INDENT, tokens: typed.out, cursorRow: true });
    caret = { x: typed.extent, y: yOf(5) + CODE.h / 2 };
  }
  return { rows, caret };
}

/**
 * Builds the editor into window body; update(tg, {caretOn}) redraws bars from codeGeometry.
 * Bars are created once (max token count) and only resized.
 */
export function createCode(win) {
  const layer = el('div', { style: { position: 'absolute', left: -BODY.x, top: -BODY.y, width: W, height: H } }, win.body);
  const hl = el('div', { style: { position: 'absolute', left: BODY.x, width: BODY.w, height: CODE.pitch, background: 'rgba(255,255,255,0.025)' } }, layer);
  const rowEls = [];
  for (let r = 0; r < LINES.length + 1; r++) {
    const gutter = el('div', { style: { position: 'absolute', height: 10, borderRadius: 5, background: BAR_DIM, left: CODE.gutter } }, layer);
    const toks = [];
    for (let k = 0; k < 8; k++) toks.push(el('div', { style: { position: 'absolute', height: CODE.h, borderRadius: 7, background: BAR, width: 0 } }, layer));
    rowEls.push({ gutter, toks });
  }
  const caret = el('div', { style: { position: 'absolute', width: 3, height: 26, borderRadius: 1.5, background: '#E4E4E7' } }, layer);

  function update(tg, { caretOn = true } = {}) {
    const g = codeGeometry(tg);
    g.rows.forEach((row, r) => {
      const re = rowEls[r];
      css(re.gutter, { top: row.y + 2, width: 14 + ((r * 7) % 3) * 4, display: 'block' });
      re.toks.forEach((tk, k) => {
        const t = row.tokens[k];
        if (!t || t.w <= 0.5) return css(tk, { display: 'none' });
        css(tk, { display: 'block', left: t.x, top: row.y, width: t.w });
      });
      if (row.cursorRow) css(hl, { top: row.y + CODE.h / 2 - CODE.pitch / 2 });
    });
    for (let r = g.rows.length; r < rowEls.length; r++) {
      css(rowEls[r].gutter, { display: 'none' });
      rowEls[r].toks.forEach((tk) => css(tk, { display: 'none' }));
    }
    css(caret, { left: g.caret.x + 2, top: g.caret.y - 13, opacity: caretOn ? 1 : 0 });
    return g;
  }
  return { update, layer };
}

/** Paint the editor (frozen at tg) into a 2D context at window scale, origin = window top-left. */
export function paintCodeWindow(g, tg, { title = 'state_machine.rs', bg = '#18181B', bar = '#34343B', dim = '#232328', text = '#9A9AA4', hair = 'rgba(255,255,255,0.1)' } = {}) {
  const ox = -WIN.x;
  const oy = -WIN.y;
  g.fillStyle = bg;
  g.fillRect(0, 0, WIN.w, WIN.h);
  g.fillStyle = hair;
  g.fillRect(0, WIN.bar - 1, WIN.w, 1);
  g.font = '400 20px "Space Mono"';
  g.fillStyle = text;
  g.textBaseline = 'middle';
  g.fillText(title, 18, WIN.bar / 2 + 1);
  for (let i = 0; i < 3; i++) {
    g.fillStyle = 'rgba(255,255,255,0.3)';
    g.fillRect(WIN.w - 18 - 14 - i * 28, WIN.bar / 2 - 1, 14, 2);
  }
  const geo = codeGeometry(tg);
  const rr = (x, y, w, h, r, c) => {
    g.fillStyle = c;
    g.beginPath();
    g.roundRect(x, y, w, h, r);
    g.fill();
  };
  geo.rows.forEach((row, r) => {
    rr(CODE.gutter + ox, row.y + 2 + oy, 14 + ((r * 7) % 3) * 4, 10, 5, dim);
    for (const t of row.tokens) if (t.w > 0.5) rr(t.x + ox, row.y + oy, t.w, CODE.h, 7, bar);
  });
  rr(geo.caret.x + 2 + ox, geo.caret.y - 13 + oy, 3, 26, 1.5, '#E4E4E7');
}

// ------------------------------------------------------------------ typing-signal dots

/** One hollow dot every 6 frames from the caret, 0.6s flight along a soft arc onto the orb rim. */
export const DOTS = { every: 6 / FPS, life: 0.6, d: 10 };
const emitTimes = [];
for (let e = TYPE.start; e < TYPE.end - 1e-6; e += DOTS.every) emitTimes.push(Math.round(e * 1000) / 1000);
export { emitTimes as DOT_EMITS };

function dotPath(e) {
  const c = codeGeometry(e).caret;
  const p0 = { x: c.x + 6, y: c.y - 22 };
  const dx = ORB.x - p0.x;
  const dy = ORB.y - p0.y;
  const len = Math.hypot(dx, dy);
  const p2 = { x: ORB.x - (dx / len) * (ORB.r + 2), y: ORB.y - (dy / len) * (ORB.r + 2) };
  const p1 = { x: (p0.x + p2.x) / 2, y: (p0.y + p2.y) / 2 - 70 };
  return { p0, p1, p2 };
}
const bez = (a, b, c, p) => (1 - p) * (1 - p) * a + 2 * p * (1 - p) * b + p * p * c;
const dotPaths = emitTimes.map(dotPath);

/** Dot i at global time tg (position frozen at `freezeAt`): {x, y, o, s} or null. */
export function dotAt(i, tg, freezeAt = Infinity) {
  const e = emitTimes[i];
  const tt = Math.min(tg, freezeAt - 1e-6);
  const age = tt - e;
  if (age < 0 || age >= DOTS.life) return null;
  const p = age / DOTS.life;
  const q = ease.inOutQuad(p);
  const { p0, p1, p2 } = dotPaths[i];
  const o = Math.min(seg(p, 0, 0.12), 1 - 0.85 * ease.inQuad(seg(p, 0.45, 1)));
  return { x: bez(p0.x, p1.x, p2.x, q), y: bez(p0.y, p1.y, p2.y, q), o, s: lerp(1, 0.75, p) };
}

/** True on the single frame a dot lands on the rim. */
export function dotHit(tg) {
  for (const e of emitTimes) {
    const land = e + DOTS.life;
    if (land < TYPE.end && tg >= land - 1e-6 && tg < land + 1 / FPS - 1e-6) return true;
  }
  return false;
}

export function createDots(parent) {
  const nodes = emitTimes.map(() =>
    el('div', {
      style: {
        position: 'absolute', left: 0, top: 0, width: DOTS.d, height: DOTS.d, borderRadius: '50%',
        border: '1.5px solid rgba(255,255,255,0.5)', boxSizing: 'border-box', opacity: 0,
      },
    }, parent),
  );
  /** fade multiplies every dot (used for the freeze-then-fade at 8.500). */
  function update(tg, { freezeAt = Infinity, fade = 1 } = {}) {
    nodes.forEach((n, i) => {
      const d = dotAt(i, tg, freezeAt);
      if (!d || fade <= 0) return css(n, { opacity: 0 });
      css(n, { opacity: d.o * fade, transform: `translate(${(d.x - DOTS.d / 2).toFixed(2)}px, ${(d.y - DOTS.d / 2).toFixed(2)}px) scale(${d.s.toFixed(3)})` });
    });
  }
  return { update, nodes };
}

/** Standard caption timing used by all three shots: out 120ms before the cut. */
export const outBefore = (ctx) => ctx.dur - 0.12;

