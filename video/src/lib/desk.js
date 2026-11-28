// Desktop stage. D = full desktop at 2.5× (orb 85px bottom-left, 60px taskbar);
// K = camera pushed in on the orb (×2.82: orb 240px centred at (330,520), taskbar band y 725–894 at 60%).
// The orb is NOT inside the scaled world: it is a separate createOrb at its largest size, placed
// in screen space from the camera, so it never upscales.
import { el, css, lerp, clamp } from './core.js';
import { createOrb } from './orb.js';

let deskCount = 0;

export const DESK = {
  taskbarH: 60,
  orbD: 85, // orb diameter in D
  orbWorld: { x: 30 + 42.5, y: 1080 - 60 - 30 - 42.5 }, // orb centre in D
  orbK: { x: 330, y: 520 }, // orb centre on screen in K
  zoomK: 2.82,
};

/** Generic window frame (screen space). Returns {root, body, title}. */
export function createWindow(parent, { x = 700, y = 110, w = 1100, h = 360, title = '', bg = '#141416' } = {}) {
  const root = el('div', {
    style: { position: 'absolute', left: x, top: y, width: w, height: h, background: bg, borderRadius: 12, border: '1px solid rgba(255,255,255,0.09)', overflow: 'hidden', boxShadow: '0 24px 60px rgba(0,0,0,0.45)' },
  }, parent);
  const bar = el('div', { style: { position: 'absolute', left: 0, right: 0, top: 0, height: 44, borderBottom: '1px solid rgba(255,255,255,0.06)', display: 'flex', alignItems: 'center', padding: '0 18px', gap: 10 } }, root);
  const titleEl = el('div', { cls: 'mono', text: title, style: { fontSize: 20, color: '#8E8E98', flex: 1 } }, bar);
  for (let i = 0; i < 3; i++) el('div', { style: { width: 14, height: 2, background: 'rgba(255,255,255,0.25)', marginLeft: 14, borderRadius: 1 } }, bar);
  const body = el('div', { style: { position: 'absolute', left: 0, right: 0, top: 44, bottom: 0 } }, root);
  return { root, body, title: titleEl, bar };
}

/**
 * createDesk(parent, {orbSize}) → { root, world, orb, set(state) }
 * state: { cam 0 (D) .. 1 (K), brightness 0..1, taskbarOpacityK (0.6), showOrb, orb: {...orb params minus x,y,scale} }
 */
export function createDesk(parent, { orbSize = 260 } = {}) {
  const root = el('div', { style: { position: 'absolute', inset: 0, background: '#0D0D0F', overflow: 'hidden' } }, parent);
  const world = el('div', { style: { position: 'absolute', left: 0, top: 0, width: 1920, height: 1080, transformOrigin: '0 0' } }, root);
  // 80px hairline grid (solid lines, no gradients needed: an SVG pattern)
  const grid = el('svg', { attrs: { width: 1920, height: 1080 }, style: { position: 'absolute', inset: 0 } }, world);
  const defs = el('defs', {}, grid);
  const pat = el('pattern', { attrs: { id: `deskgrid${++deskCount}`, width: 80, height: 80, patternUnits: 'userSpaceOnUse' } }, defs);
  el('path', { attrs: { d: 'M80 0H0V80', fill: 'none', stroke: 'rgba(255,255,255,0.03)', 'stroke-width': 1 } }, pat);
  el('rect', { attrs: { width: 1920, height: 1080, fill: `url(#${pat.id})` } }, grid);
  const taskbar = el('div', {
    style: { position: 'absolute', left: 0, right: 0, bottom: 0, height: DESK.taskbarH, background: '#161618', borderTop: '1px solid rgba(255,255,255,0.09)', display: 'flex', alignItems: 'center', justifyContent: 'center', gap: 12 },
  }, world);
  for (let i = 0; i < 7; i++) el('div', { style: { width: 36, height: 36, borderRadius: 8, background: i === 3 ? '#2a2a30' : '#222226' } }, taskbar);
  el('div', { cls: 'mono', text: '', style: { position: 'absolute', right: 24, fontSize: 16, color: '#8E8E98' } }, taskbar);
  const dim = el('div', { style: { position: 'absolute', inset: 0, background: '#000', opacity: 0, pointerEvents: 'none', zIndex: 40 } }, root);
  const orbLayer = el('div', { style: { position: 'absolute', inset: 0, zIndex: 30, pointerEvents: 'none' } }, root);
  const orb = createOrb(orbLayer, { size: orbSize });

  /** Screen position + display diameter of the orb for camera c. */
  function orbScreen(c) {
    const z = lerp(1, DESK.zoomK, c);
    const ax = lerp(DESK.orbWorld.x, DESK.orbK.x, c);
    const ay = lerp(DESK.orbWorld.y, DESK.orbK.y, c);
    return { x: ax, y: ay, d: DESK.orbD * z, z };
  }

  function set(st = {}) {
    const { cam = 0, brightness = 1, taskbarK = 0.6, showOrb = true, orb: o = {}, orbOffset = [0, 0], orbScaleMul = 1 } = st;
    const c = clamp(cam);
    const z = lerp(1, DESK.zoomK, c);
    const s = orbScreen(c);
    // world transform keeps the orb's world point on its screen anchor
    css(world, { transform: `translate(${s.x - DESK.orbWorld.x * z}px, ${s.y - DESK.orbWorld.y * z}px) scale(${z})` });
    css(taskbar, { opacity: lerp(1, taskbarK, c) });
    css(dim, { opacity: 1 - brightness });
    orb.set({ ...o, x: s.x + orbOffset[0], y: s.y + orbOffset[1], scale: (s.d / orbSize) * orbScaleMul * (o.scale ?? 1), opacity: showOrb ? (o.opacity ?? 1) : 0 });
    return s;
  }
  set();
  return { root, world, taskbar, orb, set, orbScreen, overlay: orbLayer };
}
