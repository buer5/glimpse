// S02 · 3–5s title. The orb collapses to a point as the logs fall away; the 24h clock opens in its
// place and rewinds 19 hours (03 → 08, fast then slow) while the ring drains 79% → 0%. At 4.500 the
// clock and ring fly to their HUD seats; the global HUD takes over from 4.800 on top of an exact twin.
import { el, css, seg, lerp, kf, ease } from '../lib/core.js';
import { createOrb } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';
import {
  createLog, logScroll, ORB, BLUE, LOOK_DOWN, REWIND, hourAfter, rewindPos, flipsDone, FLIP,
  HUDG, colonOn, makeClock, createHudTwin, createRingSvg, setRing,
} from './_g1.js';

const FONT = 170; // central clock: Space Mono 700, 170px (the HUD clock's DOM at 4.25×)
const S = FONT / HUDG.clock.size;
const C = { x: 540, y: 820 }; // clock and ring centre (the S01 orb's seat)
const RING = { r: 310, width: 10 }; // 620px ring keeps the five 106px glyph cells clear of the stroke
const FLY = [4.5, 4.8];
const flyEase = ease.bezier(0.16, 1, 0.3, 1);

// Digit reels: a digit's reel advances only on the flips that change it.
function reelFor(digit) {
  const values = [String(hourAfter(0)).padStart(2, '0')[digit]];
  const times = [];
  REWIND.forEach((tk, i) => {
    const v = String(hourAfter(i + 1)).padStart(2, '0')[digit];
    if (v !== values[values.length - 1]) {
      values.push(v);
      times.push(tk);
    }
  });
  return { values, times };
}
const TENS = reelFor(0);
const ONES = reelFor(1);

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const log = createLog(root);
    const ring = createRingSvg(root);
    const clock = makeClock(root, S, '03:00', { 0: TENS.values, 1: ONES.values });
    css(clock.root, { fontWeight: 700 });
    const delta = el('div', { cls: 'mono', text: '−0h', style: { position: 'absolute', left: 0, right: 0, textAlign: 'center', top: C.y + 112, height: 40, lineHeight: '40px', fontSize: 32, fontWeight: 400, color: '#8E8E98', whiteSpace: 'pre' } }, root);
    const orb = createOrb(root, { size: ORB.d });
    const twin = createHudTwin(root);
    const cap = createCaption(root, { zh: '它的 <24> 小时', en: '24 HOURS IN THE CORNER', layout: 'C', size: 124, baseline: 1400, inAt: 0.5, outAt: 1.875 });
    return { log, ring, clock, delta, orb, twin, cap };
  },

  update(t, ctx, s, g) {
    // the S01 wall reverses and drops out in 0.3s
    const drop = seg(g, 3.0, 3.3);
    css(s.log.root, { display: drop < 1 ? 'block' : 'none' });
    if (drop < 1) s.log.update(logScroll(3.0) - 520 * ease.inQuad(drop), 1 - ease.outQuad(drop));

    // the orb (S01's last pose) shrinks to a point, 180ms ease-in
    const shrink = ease.inCubic(seg(g, 3.0, 3.18));
    s.orb.set({ x: ORB.x, y: ORB.y, scale: 1 - shrink, opacity: shrink < 1 ? 1 : 0, color: BLUE, shadow: 0.8, lookY: LOOK_DOWN });

    // fly to the HUD seats
    const f = flyEase(seg(g, FLY[0], FLY[1]));
    const flown = g >= FLY[1];

    // ring opens out of the vanishing orb, drains with the flips, then flies top-right
    const pos = rewindPos(g);
    const rOpen = kf(g, [[3.0, 150], [3.3, RING.r, ease.ui]]);
    const R = HUDG.ring;
    setRing(s.ring, {
      cx: lerp(C.x, R.cx, f), cy: lerp(C.y, R.cy, f), r: lerp(rOpen, R.r, f), width: lerp(RING.width, R.width, f),
      frac: (19 - pos) / 24, opacity: flown ? 0 : ease.outQuad(seg(g, 3.0, 3.08)), // the twin carries the ring once seated
    });

    // reels: the next value drops in from above (time running backwards)
    const reelPos = (times) => times.reduce((p, tk) => p + ease.outCubic(seg(g, tk, tk + FLIP)), 0);
    css(s.clock.slots[0].reel, { transform: `translateY(${(reelPos(TENS.times) * s.clock.slots[0].h).toFixed(2)}px)` });
    css(s.clock.slots[1].reel, { transform: `translateY(${(reelPos(ONES.times) * s.clock.slots[1].h).toFixed(2)}px)` });
    css(s.clock.slots[2].colon, { opacity: g >= FLY[0] ? colonOn(g) : 1 });

    const appear = ease.ui(seg(g, 3.04, 3.24));
    const sc = lerp(lerp(0.9, 1, appear), 1 / S, f);
    const w = s.clock.width;
    const h = s.clock.height;
    const x0 = C.x - (w / 2) * lerp(0.9, 1, appear);
    const y0 = C.y - (h / 2) * lerp(0.9, 1, appear);
    css(s.clock.root, {
      display: flown ? 'none' : 'flex',
      transform: `translate(${lerp(x0, HUDG.clock.left, f).toFixed(2)}px, ${lerp(y0, HUDG.clock.top, f).toFixed(2)}px) scale(${sc.toFixed(5)})`,
      opacity: (appear * lerp(1, HUDG.clock.opacity, f)).toFixed(3),
      fontWeight: Math.round(lerp(700, HUDG.clock.weight, f)),
    });
    s.twin.update(g, flown);

    // −Nh counts the flips, then clears just as the flight starts
    const n = flipsDone(g);
    s.delta.textContent = `−${n}h`;
    css(s.delta, { opacity: (ease.outQuad(seg(g, REWIND[0], REWIND[0] + 0.1)) * (1 - ease.outQuad(seg(g, FLY[0] - 0.08, FLY[0] + 0.02)))).toFixed(3) });

    s.cap.update(t);
  },
};
