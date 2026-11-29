// S28 (60–63.5): the final hit. The app icon's blue ring fills in and becomes the orb, which drops
// to the lower half while the slogan hard-cuts in above it: 看得懂，/ 也干得了 · IT SEES. IT DOES.
import { el, css, attr, seg, ease, lerp, FPS } from '../lib/core.js';
import { createOrb, blinkPair } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';
import { createRing, createFlash, shake } from '../lib/fxkit.js';

const ICON = { x: 540, y: 960, size: 256 }; // icon.png geometry: ring r 57–87 of 128, corner r ≈ 51
const ORB_SIZE = 400;
const ORB_TO = { x: 540, y: 1250 };
const slide = ease.bezier(0.16, 1, 0.3, 1);
const FILL = 8 / FPS;

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const world = el('div', { style: { position: 'absolute', inset: 0, transformOrigin: `${ORB_TO.x}px ${ORB_TO.y}px` } }, root);
    const icon = el('svg', { attrs: { viewBox: '0 0 256 256', width: ICON.size, height: ICON.size }, style: { position: 'absolute', left: ICON.x - 128, top: ICON.y - 128 } }, world);
    const square = el('rect', { attrs: { x: 1, y: 1, width: 254, height: 254, rx: 51, fill: '#121318' } }, icon);
    const ring = el('circle', { attrs: { cx: 128, cy: 128, r: 72, fill: 'none', stroke: '#2563EB', 'stroke-width': 30 } }, icon);
    const rings = [0, 1, 2].map(() => createRing(world));
    const orb = createOrb(world, { size: ORB_SIZE });
    const flash = createFlash(root);

    const l1 = createCaption(root, { zh: '看得懂，', size: 168, baseline: 470, inAt: 0, hard: true });
    const l2 = createCaption(root, { zh: '也[干得了]', size: 168, baseline: 665, inAt: 0.25, hard: true });
    const en = el('div', { text: 'IT SEES. IT DOES.', style: { position: 'absolute', left: 90, top: 716, fontFamily: 'var(--display)', fontSize: 30, fontWeight: 500, letterSpacing: '0.2em', color: '#C4C4CC', opacity: 0 } }, root);
    return { world, icon, square, ring, rings, orb, flash, l1, l2, en };
  },
  update(t, ctx, s, gt) {
    // camera: hit shake, then a slow push in the last second
    const [dx, dy] = shake(t, 0, 8, 0.25);
    const push = lerp(1, 1.03, ease.inOutCubic(seg(t, 3, 4)));
    css(s.world, { transform: `translate(${dx}px, ${dy}px) scale(${push})` });

    // icon → filled disc (inner hole closes over 8 frames), square fades
    const f = ease.outCubic(seg(t, 0, FILL));
    const inner = lerp(57, 0, f);
    attr(s.ring, 'r', ((87 + inner) / 2).toFixed(2));
    attr(s.ring, 'stroke-width', (87 - inner).toFixed(2));
    css(s.square, { opacity: 1 - f });
    css(s.icon, { opacity: t < FILL ? 1 : 0 });

    // orb takes over at the filled disc's size and slides right
    const p = slide(seg(t, FILL, FILL + 0.5));
    const x = lerp(ICON.x, ORB_TO.x, p);
    const y = lerp(ICON.y, ORB_TO.y, p);
    const startScale = 174 / ORB_SIZE;
    const eyes = ease.outCubic(seg(t, FILL, FILL + 0.25));
    const lookL = seg(t, 2.0, 2.3) - seg(t, 2.7, 3.0);
    s.orb.set({
      x, y, scale: lerp(startScale, 1, p), opacity: t < FILL ? 0 : 1,
      blink: blinkPair(gt), look: -0.4 * lookL, lookY: -0.7 * p,
      ring: t >= 2 && t < 3.2 ? ((t - 2) * 360) / 1.1 : null, ringOpacity: 1 - seg(t, 2.9, 3.2),
    });
    // eyes fade in (opacity, not scaleY, so it never reads as a blink)
    s.orb.root.lastElementChild.style.opacity = String(eyes);

    // first ring leaves the icon on the hit, the next two follow the orb to its rest position
    s.rings.forEach((r, i) => r.update(t, { at: i * 0.25, x: i ? ORB_TO.x : ICON.x, y: i ? ORB_TO.y : ICON.y, r0: i ? 200 : 90, r1: 1000, dur: 0.75 }));
    s.flash.update(t, 0, 0.2);
    s.l1.update(t);
    s.l2.update(t);
    const e = ease.ui(seg(t, 0.75, 1.05));
    css(s.en, { opacity: e, transform: `translateY(${lerp(10, 0, e)}px)` });
  },
};
