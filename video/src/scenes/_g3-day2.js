// Helpers for the corner close-up shots (S07 share, S23 reminder, the new-scene pointer).
import { el, css, lerp, seg, ease } from '../lib/core.js';
import { createDesk, createWindow } from '../lib/desk.js';

/** Hex colour mix a → b at p (0..1), returned as rgb(). */
export function mixHex(a, b, p) {
  const pa = [1, 3, 5].map((i) => parseInt(a.slice(i, i + 2), 16));
  const pb = [1, 3, 5].map((i) => parseInt(b.slice(i, i + 2), 16));
  const c = pa.map((v, i) => Math.round(lerp(v, pb[i], p)));
  return `rgb(${c[0]},${c[1]},${c[2]})`;
}

/** Corner close-up K: desktop pushed in on the orb (240px at 330,520), optional window frame W. */
export function kStage(root, { orbSize = 240, win = null } = {}) {
  css(root, { background: '#0D0D0F' });
  const desk = createDesk(root, { orbSize });
  const w = win ? createWindow(root, win) : null;
  return { desk, win: w };
}

/**
 * orb-chat-hop (520ms, cubic-bezier(0.22,1,0.36,1) per keyframe interval):
 * 40% translateY(-4px × 7.06) scale 1.06, then back. Returns {dy, s}.
 */
export function chatHop(t, at, lift = 28) {
  const p = (t - at) / 0.52;
  if (p <= 0 || p >= 1) return { dy: 0, s: 1 };
  if (p < 0.4) {
    const e = ease.ui(p / 0.4);
    return { dy: lerp(0, -lift, e), s: lerp(1, 1.06, e) };
  }
  const e = ease.ui((p - 0.4) / 0.6);
  return { dy: lerp(-lift, 0, e), s: lerp(1.06, 1, e) };
}

/** Plain white arrow pointer (hotspot at the tip, top-left of the box). */
export function arrowCursor(parent, h = 58) {
  const w = (h * 13) / 20;
  const node = el('div', { style: { position: 'absolute', left: 0, top: 0, width: w, height: h, transformOrigin: '0 0', pointerEvents: 'none' } }, parent);
  node.innerHTML = `<svg width="${w}" height="${h}" viewBox="0 0 13 20" style="overflow:visible;filter:drop-shadow(0 4px 8px rgba(0,0,0,0.45))"><path d="M1 1 L1 16.2 L4.6 12.9 L7.1 18.6 L9.5 17.6 L7.1 12 L12 12 Z" fill="#fff" stroke="#0D0D0F" stroke-width="1.1" stroke-linejoin="round"/></svg>`;
  return node;
}

/** Progress helper for a one-shot 0→1 transition with the product UI curve. */
export const ui = (t, a, dur) => ease.ui(seg(t, a, a + dur));
