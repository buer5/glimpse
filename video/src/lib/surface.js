// orb-surface floating UI (HOOK bubble, chat bubble, capsule, menus) rendered at ×4 of the app's
// 34px-high pills: height 136, radius 48, text 48px. Entry styles reproduce the app's motions.
import { el, css, seg, ease, lerp } from './core.js';
import { icon } from './icons.js';

export const SURFACE = {
  bg: 'rgba(28,28,31,0.94)',
  border: '1px solid rgba(255,255,255,0.1)',
  shadow: '0 16px 64px rgba(0,0,0,0.45)',
};
const orbPopCurve = ease.bezier(0.22, 1.2, 0.36, 1);

/**
 * createBubble(parent, {text, x, y, scale=4, chevron=true, anchor:'left-bottom'})
 * x, y = left/bottom edge in screen px. update(t, {inAt, outAt, style:'pop'|'grow'|'cut', text})
 */
export function createBubble(parent, { text = '', x = 0, y = 0, k = 4, chevron = true, mono = false } = {}) {
  const root = el('div', {
    style: {
      position: 'absolute', left: x, top: y - 34 * k, height: 34 * k, display: 'flex', alignItems: 'center', gap: 6 * k,
      padding: `0 ${8 * k}px 0 ${12 * k}px`, borderRadius: 12 * k, background: SURFACE.bg, border: SURFACE.border,
      boxShadow: SURFACE.shadow, color: '#F4F4F5', fontSize: 12 * k, fontWeight: 500, whiteSpace: 'nowrap',
      fontFamily: mono ? 'var(--ui-mono)' : 'var(--ui)', transformOrigin: '0% 100%',
    },
  }, parent);
  const label = el('span', { text }, root);
  const chev = chevron ? el('span', { html: icon('chevron-right', 14 * k, '#A1A1AA', 2) }, root) : null;
  if (!chevron) css(root, { paddingRight: 12 * k });

  function update(t, { inAt = 0, outAt = null, style = 'pop', text: tx } = {}) {
    if (tx != null && label.textContent !== tx) label.textContent = tx;
    const out = outAt == null ? 0 : ease.inQuad(seg(t, outAt, outAt + 0.14));
    let p;
    let tr;
    if (style === 'grow') {
      p = ease.ui(seg(t, inAt, inAt + 0.26));
      tr = `scale(${lerp(0.6, 1, p)})`;
    } else if (style === 'cut') {
      p = t >= inAt ? 1 : 0;
      tr = 'none';
    } else {
      // orb-pop: translateX(-6px) scale(0.92) → none, 200ms, cubic-bezier(0.22,1.2,0.36,1); ×4 distance
      const q = seg(t, inAt, inAt + 0.2);
      p = ease.outCubic(q);
      const e = orbPopCurve(q);
      tr = `translateX(${lerp(-24, 0, e)}px) scale(${lerp(0.92, 1, e)})`;
    }
    css(root, { opacity: p * (1 - out), transform: `${tr} translateY(${-6 * out}px)`, display: t < inAt ? 'none' : 'flex' });
  }
  update(-1);
  return { root, label, update };
}

/** A plain orb-surface card (screen space) for lists / conclusions. */
export function createCard(parent, { x, y, w, h, radius = 16, pad = 28 } = {}) {
  return el('div', {
    style: {
      position: 'absolute', left: x, top: y, width: w, height: h, borderRadius: radius, background: SURFACE.bg,
      border: SURFACE.border, boxShadow: SURFACE.shadow, padding: pad, color: '#F4F4F5',
    },
  }, parent);
}
