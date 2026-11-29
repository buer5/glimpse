// Shared pieces for the after-the-fix shots (S20–S24): the panel stage clipped under the caption
// zone with a camera that frames one region of the panel, the slash-menu row, the pointer, and
// panel-local measuring.
import { el, css, lerp, W, H } from '../lib/core.js';
import { PANEL_STAGE, PANEL_COL } from '../lib/panel.js';
import { icon } from '../lib/icons.js';
import { createPanelStage } from './_g5-drop.js';
import { arrowCursor } from './_g3-day2.js';

export const CLIP_TOP = 590;
export { PANEL_COL as COL };

/** Panel stage inside a window that starts below the caption zone, so pushed-in shots never cover the captions. */
export function clippedPanel(root, extra = []) {
  const clip = el('div', { style: { position: 'absolute', left: 0, right: 0, top: CLIP_TOP, bottom: 0, overflow: 'hidden' } }, root);
  const inner = el('div', { style: { position: 'absolute', left: 0, top: -CLIP_TOP, width: W, height: H } }, clip);
  const ps = createPanelStage(inner, extra);
  return { clip, inner, ps };
}

/** Stage point of a panel-local point (logical 420×620 px). */
export const stagePoint = (px, py) => ({ x: PANEL_STAGE.x + px * PANEL_STAGE.scale, y: PANEL_STAGE.y + py * PANEL_STAGE.scale });

/** Camera that puts panel-local point f at screen point to, at zoom k. Returns {k, tx, ty}. */
export function frame(k, f, to) {
  const p = stagePoint(f.x, f.y);
  return { k, tx: to.x - k * p.x, ty: to.y - k * p.y };
}
export const mixFrame = (a, b, p) => ({ k: lerp(a.k, b.k, p), tx: lerp(a.tx, b.tx, p), ty: lerp(a.ty, b.ty, p) });
export function applyCam(ps, c) {
  css(ps.cam, { transform: `translate(${c.tx.toFixed(2)}px, ${c.ty.toFixed(2)}px) scale(${c.k.toFixed(4)})` });
}
/** Screen point of a panel-local point under camera c. */
export function screenPoint(c, px, py) {
  const p = stagePoint(px, py);
  return { x: c.k * p.x + c.tx, y: c.k * p.y + c.ty };
}

/** Panel-local box of a node (call once layout is final, before any camera or item transforms). */
export function localRect(ps, node) {
  const r = node.getBoundingClientRect();
  const o = ps.panel.root.getBoundingClientRect();
  const s = o.width / 420;
  return { x: (r.left - o.left) / s, y: (r.top - o.top) / s, w: r.width / s, h: r.height / s };
}

/** Slash menu filtered to one command (matchSlash while the draft is "/name"), above the composer. */
export function slashMenu(panelRoot, cmd, args, desc) {
  const menu = el('div', {
    style: {
      position: 'absolute', left: 12, right: 12, bottom: 34 + 84 + 6, padding: 4, borderRadius: 10, border: `1px solid ${PANEL_COL.hair}`,
      background: PANEL_COL.menuBg, boxShadow: '0 8px 24px rgba(0,0,0,0.18)', transformOrigin: '100% 100%', zIndex: 5, display: 'none',
    },
  }, panelRoot);
  el('div', { text: '命令 · ↑↓ 选择 · Enter 执行', style: { padding: '2px 8px 4px', fontSize: 10.5, color: PANEL_COL.muted } }, menu);
  const row = el('div', { style: { padding: '6px 8px', borderRadius: 6, display: 'flex', alignItems: 'baseline', gap: 8, background: PANEL_COL.menuSel, whiteSpace: 'nowrap', overflow: 'hidden' } }, menu);
  el('span', { text: cmd, style: { fontFamily: 'var(--ui-mono)', fontSize: 12, fontWeight: 700, color: PANEL_COL.text, flexShrink: 0 } }, row);
  el('span', { text: args, style: { fontFamily: 'var(--ui-mono)', fontSize: 10.5, color: PANEL_COL.muted, flexShrink: 0 } }, row);
  el('span', { text: desc, style: { fontSize: 11.5, color: PANEL_COL.text2, overflow: 'hidden', textOverflow: 'ellipsis', minWidth: 0 } }, row);
  return {
    menu,
    set(p) {
      css(menu, { display: p == null ? 'none' : 'block', opacity: p ?? 0, transform: `translateY(${4 * (1 - (p ?? 0))}px) scale(${0.96 + 0.04 * (p ?? 0)})` });
    },
  };
}

/** Screen-space pointer (white arrow, hotspot at the tip). */
export function pointer(parent) {
  const node = arrowCursor(parent, 64);
  css(node, { zIndex: 60 });
  return {
    node,
    set(x, y, o = 1, press = 0) {
      css(node, { opacity: o, transform: `translate(${x.toFixed(2)}px, ${y.toFixed(2)}px) scale(${(1 - 0.12 * press).toFixed(3)})` });
    },
  };
}

export { icon };
