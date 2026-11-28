// Shared hit effects: shock rings, white flash, camera shake, scan lines, slice glitch.
// All are pure functions of time so any frame renders the same in any worker.
import { el, css, seg, ease, lerp, noise1, hash, frameOf, FPS } from './core.js';

/** Shock ring: 2px #3B82F6 circle expanding from r0 to r1 (radius px) over dur, opacity 0.9 → 0. */
export function createRing(parent, { color = '#3B82F6', width = 2 } = {}) {
  const node = el('div', { style: { position: 'absolute', left: 0, top: 0, borderRadius: '50%', border: `${width}px solid ${color}`, pointerEvents: 'none', opacity: 0 } }, parent);
  return {
    node,
    update(t, { at, x, y, r0 = 100, r1 = 800, dur = 0.6, peak = 0.9 }) {
      const p = seg(t, at, at + dur);
      if (t < at || p >= 1) return css(node, { opacity: 0 });
      const r = lerp(r0, r1, ease.outCubic(p));
      css(node, { left: x - r, top: y - r, width: r * 2, height: r * 2, opacity: peak * (1 - p) });
    },
  };
}

/** Full-frame white flash: 2 frames at `level` (≤ 0.2 per the design budget). */
export function createFlash(parent) {
  const node = el('div', { style: { position: 'absolute', inset: 0, background: '#fff', opacity: 0, pointerEvents: 'none', zIndex: 90 } }, parent);
  return {
    node,
    update(t, at, level = 0.2) {
      css(node, { opacity: t >= at && t < at + 2 / FPS ? level : 0 });
    },
  };
}

/** Camera shake offset [dx, dy] for a hit at `at`, amplitude amp px decaying over dur. */
export function shake(t, at, amp = 6, dur = 0.2) {
  if (t < at || t > at + dur) return [0, 0];
  const k = 1 - (t - at) / dur;
  const f = frameOf(t);
  return [(hash(f, 11) * 2 - 1) * amp * k, (hash(f, 23) * 2 - 1) * amp * k];
}

/** Horizontal slice glitch: returns a CSS clip-path/translate pair list for n slices at frame f. */
export function sliceGlitch(t, at, dur = 2 / FPS, n = 6, amp = 12) {
  if (t < at || t >= at + dur) return null;
  const f = frameOf(t);
  const out = [];
  for (let i = 0; i < n; i++) out.push((hash(f * 7 + i, 5) * 2 - 1) * amp);
  return out;
}

/** Vertical/horizontal scan line element; update(t, {at, dur, from, to, axis:'x'|'y'}) */
export function createScan(parent, { color = '#3B82F6', width = 2, length = 400, axis = 'y' } = {}) {
  const node = el('div', {
    style: {
      position: 'absolute', left: 0, top: 0, background: color, opacity: 0, pointerEvents: 'none',
      ...(axis === 'y' ? { width: length, height: width } : { width, height: length }),
    },
  }, parent);
  return {
    node,
    update(t, { at, dur = 0.5, from, to, cross = 0, reps = 1 }) {
      const total = dur * reps;
      if (t < at || t > at + total) return css(node, { opacity: 0 });
      const p = ((t - at) % dur) / dur;
      const v = lerp(from, to, ease.inOutQuad(p));
      css(node, axis === 'y' ? { opacity: 1, left: cross, top: v } : { opacity: 1, left: v, top: cross });
    },
  };
}

export { noise1 };
