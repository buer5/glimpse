// S01 · 0–3s cold open. 03:00, error logs rising; a dark orb powers on (0.500), blinks (1.250), looks
// down at the line, takes hit 1 (2.000: pop, shock ring, 2-frame flash, shake, log jump), then shows
// its >_ face for two frames under a slice glitch (2.500).
import { el, css, seg, lerp, kf, ease, frameOf, FPS, W, H } from '../lib/core.js';
import { createOrb, blinkPair } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';
import { createRing, createFlash, shake } from '../lib/fxkit.js';
import { createLog, logScroll, ORB, DARK, BLUE, LOOK_DOWN, mixHex } from './_g1.js';

const HIT = 2.0;
const GLITCH = 2.5;
const SIZE = Math.round(ORB.d * 1.1); // the hit peaks at 1.1×: build the raster there, only ever scale down
const BASE = ORB.d / SIZE;

// Slice glitch, hand-laid for its two frames: [top, bottom, dx]; everything outside the bands stays put.
const SLICES = [
  [[652, 720, 14], [720, 800, -8], [800, 868, 14], [930, 990, -14], [1170, 1262, -14], [1310, 1404, 10]],
  [[680, 770, -14], [770, 840, 8], [840, 905, -14], [905, 975, 14], [1190, 1280, 14], [1300, 1420, -10]],
];
const glitchOn = (t) => t >= GLITCH && t < GLITCH + 2 / FPS;

/** Heartbeat: lub-dub bumps on the sound cues 0.000, 1.000, 2.750. */
function heart(t) {
  let s = 0;
  for (const [at, a] of [[0, 0.018], [1.0, 0.014], [2.75, 0.012]]) {
    for (const [dt, k] of [[0, 1], [0.13, 0.55]]) {
      const p = seg(t, at + dt, at + dt + 0.11);
      if (p > 0 && p < 1) s += a * k * Math.sin(Math.PI * p);
    }
  }
  return s;
}

/** The whole picture minus flash: logs, shock ring, orb, caption. Built once for the frame and once per glitch slice. */
function buildShot(parent) {
  const log = createLog(parent);
  const ring = createRing(parent);
  const orb = createOrb(parent, { size: SIZE });
  const body = orb.root.children[2];
  const eyes = orb.root.children[4];
  // >_ on the round body, same geometry as the Agents prompt face
  const face = el('svg', { attrs: { viewBox: '0 0 34 34' }, style: { position: 'absolute', left: 0, top: 0, width: SIZE, height: SIZE, overflow: 'visible', opacity: 0 } }, orb.root);
  face.innerHTML = '<polyline points="11.5,13 16,17 11.5,21" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/><rect x="18" y="19.6" width="6.5" height="2.4" rx="1.2" fill="#fff"/>';
  const cap = createCaption(parent, { lines: ['凌晨 3 点，', '谁还[醒着]？'], en: "03:00 AM. WHO'S STILL UP?", layout: 'C', size: 124, baseline: 1400, inAt: 0.75, outAt: 2.875 });

  return function update(t, g) {
    // power-on at 0.500: navy silhouette → blue in 120ms with one flicker frame
    const power = kf(t, [[0.5, 0], [0.533, 0.85], [0.55, 0.45], [0.583, 1]]);
    const openL = ease.outCubic(seg(t, 0.5, 0.62));
    const openR = ease.outCubic(seg(t, 0.5 + 1 / FPS, 0.62 + 1 / FPS));
    const [bl, br] = blinkPair(g);
    // anticipation into the hit, then 1 → 1.1 → 1 on the product's overshoot curve
    const punch = t < HIT
      ? 1 - 0.03 * ease.inQuad(seg(t, 1.75, HIT))
      : kf(t, [[HIT, 0.97], [HIT + 0.05, 1.1, ease.outCubic], [HIT + 0.35, 1, ease.pop]]);
    const lookY = LOOK_DOWN * ease.ui(seg(t, 1.75, 2.0));
    const prompt = glitchOn(t);

    orb.set({
      x: ORB.x, y: ORB.y, scale: BASE * punch * (1 + heart(t)),
      color: mixHex(DARK, BLUE, power), shadow: 0.8 * power,
      blink: [Math.max(1 - openL, bl), Math.max(1 - openR, br)], lookY,
    });
    css(body, { borderColor: `rgba(255,255,255,${(0.3 * power).toFixed(3)})` });
    css(eyes, { opacity: prompt ? 0 : lerp(0.2, 1, power).toFixed(3) });
    css(face, { opacity: prompt ? 1 : 0, transform: `translateY(${(lookY * 2 * (SIZE / 34)).toFixed(2)}px)` });

    log.update(logScroll(g));
    ring.update(t, { at: HIT, x: ORB.x, y: ORB.y, r0: (ORB.d / 2) * 1.1, r1: 900, dur: 0.6, peak: 0.9 });
    cap.update(t);
  };
}

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const content = el('div', { style: { position: 'absolute', inset: 0 } }, root);
    const shot = buildShot(content);
    // glitch slices: an unmoving clip window holding a sideways-shifted, opaque copy of the shot
    const slices = SLICES[0].map(() => {
      const clip = el('div', { style: { position: 'absolute', inset: 0, display: 'none', zIndex: 80 } }, root);
      const inner = el('div', { style: { position: 'absolute', inset: 0 } }, clip);
      el('div', { style: { position: 'absolute', left: -40, top: 0, width: W + 80, height: H, background: '#0D0D0F' } }, inner);
      return { clip, inner, update: buildShot(inner) };
    });
    const flash = createFlash(root);
    return { content, shot, slices, flash };
  },

  update(t, ctx, s, g) {
    s.shot(t, g);
    s.flash.update(t, HIT, 0.2);
    const [dx, dy] = shake(t, HIT, 6, 0.2);
    css(s.content, { transform: dx || dy ? `translate(${dx.toFixed(2)}px, ${dy.toFixed(2)}px)` : 'none' });

    const on = glitchOn(t);
    const set = SLICES[Math.min(1, Math.max(0, frameOf(t) - frameOf(GLITCH)))];
    s.slices.forEach((sl, i) => {
      css(sl.clip, { display: on ? 'block' : 'none' });
      if (!on) return;
      const [y0, y1, off] = set[i];
      css(sl.clip, { clipPath: `inset(${y0}px 0px ${H - y1}px 0px)` });
      css(sl.inner, { transform: `translateX(${off}px)` });
      sl.update(t, g);
    });
  },
};
