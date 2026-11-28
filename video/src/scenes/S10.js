// S10 · 18:20 — drag sync.log onto the orb: dragOver (1.15 + dashed ring + capsule), release, gulp;
// the panel rises from the bottom-left with the file attached and the corner orb hides.
import { el, css, seg, ease, lerp, noise1 } from '../lib/core.js';
import { blinkPair } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';
import { createBubble } from '../lib/surface.js';
import { createPanel, PANEL_STAGE } from '../lib/panel.js';
import { icon } from '../lib/icons.js';
import { kStage, arrowCursor, ui } from './_g3-day2.js';

const ORB = { x: 330, y: 520 };
const FILE = { x: 1380, y: 300 }; // icon centre
const DROP = { x: 440, y: 410 }; // over the orb's upper right
const ARC = { x: 930, y: 30 }; // control point of the overhead arc
const GRIP = { x: 16, y: 22 }; // cursor tip relative to the icon centre
const T_GRAB = 0.5; // 20.500 pick up
const T_OVER = 1.0; // 21.000 dragOver
const T_DROP = 1.5; // 21.500 release
const T_PANEL = 1.75; // 21.750 panel rises, corner orb hides
const ORB_SIZE = 300; // dragOver 1.15 × 240 plus the gulp squash, never upscaled
const panelRise = ease.bezier(0.16, 1, 0.3, 1);
const PANEL_TOP = 452;

function fileGlyph(parent, size, label = true) {
  const node = el('div', { style: { position: 'absolute', left: 0, top: 0, width: 200, height: size + 70, transformOrigin: `100px ${size / 2}px` } }, parent);
  el('div', { html: icon('file-text', size, '#F4F4F5', 1.75), style: { position: 'absolute', left: 100 - size / 2, top: 0, width: size, height: size } }, node);
  if (label) el('div', { cls: 'mono', text: 'sync.log', style: { position: 'absolute', left: 0, right: 0, top: size + 22, textAlign: 'center', fontSize: 30, fontWeight: 500, color: '#C4C4CC' } }, node);
  return node;
}

export default {
  mount(root) {
    const { desk } = kStage(root, { orbSize: ORB_SIZE });
    const ring = desk.orb.root.querySelector('svg circle');
    ring.setAttribute('stroke-dasharray', '4 6'); // dragOver ring: short dashes

    // desktop file + selection highlight
    const sel = el('div', {
      style: { position: 'absolute', left: FILE.x - 100, top: FILE.y - 84, width: 200, height: 222, borderRadius: 16, background: 'rgba(255,255,255,0.06)', border: '1px solid rgba(255,255,255,0.12)', opacity: 0 },
    }, root);
    const src = fileGlyph(root, 140);
    css(src, { transform: `translate(${FILE.x - 100}px, ${FILE.y - 70}px)` });

    // panel stage, rising from the bottom-left
    const stage = el('div', { style: { position: 'absolute', left: PANEL_STAGE.x, top: PANEL_STAGE.y, width: 420, height: 620, transformOrigin: '0 0', zIndex: 40, display: 'none' } }, root);
    const panel = createPanel(stage, { agents: false, footer: false, placeholder: '问点什么… 输入 / 查看命令' });
    const chipRow = el('div', { style: { display: 'flex', justifyContent: 'flex-end', marginTop: 8 } }, panel.inner);
    const chip = el('div', {
      style: { height: 24, padding: '0 8px', borderRadius: 12, display: 'flex', alignItems: 'center', gap: 4, fontSize: 11, color: '#C4C4CC', background: 'rgba(255,255,255,0.08)' },
    }, chipRow);
    el('span', { html: icon('file-text', 12, '#C4C4CC', 1.75), style: { display: 'flex' } }, chip);
    el('span', { text: 'sync.log' }, chip);

    // drag image, capsule, pointer
    const top = el('div', { style: { position: 'absolute', inset: 0, zIndex: 45, pointerEvents: 'none' } }, root);
    const capsule = createBubble(top, { text: '松手投喂给 Glimpse', x: 530, y: 640, k: 3, chevron: false });
    const drag = fileGlyph(top, 140, false);
    const cursor = arrowCursor(top, 58);

    const cap = createCaption(root, { zh: '拖过来，喂给它', en: 'DROP A FILE. FEED IT.', layout: 'L', inAt: 0 });
    return { desk, sel, src, stage, panel, drag, cursor, capsule, cap };
  },

  update(t, ctx, s, gt) {
    // drag path: overhead arc, inOutCubic (sub-frame blurred by the renderer 20.5–21.0)
    const u = ease.inOutCubic(seg(t, T_GRAB, T_OVER));
    const bx = (1 - u) * (1 - u) * FILE.x + 2 * u * (1 - u) * ARC.x + u * u * DROP.x;
    const by = (1 - u) * (1 - u) * FILE.y + 2 * u * (1 - u) * ARC.y + u * u * DROP.y;
    // hover drift while it waits over the orb (frozen at the release point)
    const th = Math.min(t, T_DROP);
    const drift = seg(th, T_OVER, T_DROP);
    const hx = bx + noise1((ctx.start + th) * 1.3, 3) * 4 * drift;
    const hy = by + noise1((ctx.start + th) * 1.1, 9) * 4 * drift;
    let fx = hx;
    let fy = hy;
    let fs = lerp(1, 0.8, u);
    let fo = t < T_GRAB ? 0 : 0.88;
    // release: 150ms into the orb centre
    if (t >= T_DROP) {
      const e = ease.inOutQuad(seg(t, T_DROP, T_DROP + 0.15));
      fx = lerp(hx, ORB.x, e);
      fy = lerp(hy, ORB.y, e);
      fs = lerp(0.8, 0.06, e);
      fo = 0.88 * (1 - seg(t, T_DROP + 0.09, T_DROP + 0.15));
    }
    css(s.drag, { transform: `translate(${fx - 100}px, ${fy - 70}px) scale(${fs})`, opacity: fo, display: fo > 0 ? 'block' : 'none' });
    css(s.sel, { opacity: ui(t, 0.42, 0.08) });

    // pointer: in from the lower right, grabs, rides the file, lets go and eases off
    const reach = ease.inOutCubic(seg(t, 0.08, 0.45));
    let cx = lerp(1660, FILE.x + GRIP.x, reach);
    let cy = lerp(700, FILE.y + GRIP.y, reach);
    if (t >= T_GRAB) {
      const off = ease.inOutQuad(seg(t, T_DROP + 0.02, T_DROP + 0.4));
      cx = hx + GRIP.x + 420 * off;
      cy = hy + GRIP.y + 70 * off;
    }
    const press = t >= T_GRAB && t < T_GRAB + 0.1 ? 0.9 : 1;
    css(s.cursor, { transform: `translate(${cx}px, ${cy}px) scale(${press})` });

    // orb: dragOver scale + dashed ring, then the gulp squash
    const over = ui(t, T_OVER, 0.22);
    const relax = ui(t, T_DROP, 0.25);
    const base = t < T_DROP ? 1 + 0.15 * over : lerp(1.15, 1, relax);
    const q = t - T_DROP;
    let sx = 1;
    let sy = 1;
    if (q >= 0 && q <= 0.25) {
      const k1 = 0.1, k2 = 0.18;
      if (q < k1) {
        const e = ease.outQuad(q / k1);
        sx = lerp(1, 1.12, e); sy = lerp(1, 0.88, e);
      } else if (q < k2) {
        const e = ease.inOutQuad((q - k1) / (k2 - k1));
        sx = lerp(1.12, 0.94, e); sy = lerp(0.88, 1.06, e);
      } else {
        const e = ease.outQuad((q - k2) / (0.25 - k2));
        sx = lerp(0.94, 1, e); sy = lerp(1.06, 1, e);
      }
    }
    css(s.desk.overlay, { transformOrigin: `${ORB.x}px ${ORB.y}px`, transform: `scale(${sx}, ${sy})` });
    const ringOn = Math.min(ui(t, T_OVER, 0.12), 1 - seg(t, T_DROP, T_DROP + 0.1));
    // eyes follow the file until it is swallowed, then settle
    const settle = ease.inOutCubic(seg(t, T_DROP + 0.05, T_DROP + 0.3));
    const dx = fx - ORB.x;
    const dy = fy - ORB.y;
    const m = Math.min(1, Math.hypot(dx, dy) / 120) / Math.max(1, Math.hypot(dx, dy));
    const look = lerp(dx * m, 0, settle);
    const lookY = lerp(dy * m, 0, settle);
    s.desk.set({
      cam: 1,
      showOrb: t < T_PANEL,
      orb: { blink: blinkPair(gt), look, lookY, scale: base, ring: ringOn > 0 ? ((t - T_OVER) / 1.1) * 360 : null, ringOpacity: ringOn },
    });
    s.capsule.update(t, { inAt: T_OVER, outAt: T_DROP, style: 'pop' });

    // panel: 180ms rise from the bottom-left, the attached file chip under the header
    const r = panelRise(seg(t, T_PANEL, T_PANEL + 0.18));
    const y = lerp(1080, PANEL_TOP, r) - PANEL_STAGE.y;
    const x = lerp(-36, 0, r);
    css(s.stage, { display: t >= T_PANEL ? 'block' : 'none', opacity: seg(t, T_PANEL, T_PANEL + 0.05), transform: `translate(${x}px, ${y}px) scale(${PANEL_STAGE.scale})` });
    s.panel.update(t);
    s.cap.update(t);
  },
};
