// S16 · 32.0–34.0 — THE DROP. On the downbeat: 02:59 flips to 03:00, a 2-frame white flash, the
// giant orb bursts out behind the clock and morphs into the >_ cloud, three shock rings, 8 px shake.
// The clock rises to the top, then flies home into the HUD slot (HUD takes over at 33.8).
import { el, css, seg, ease, lerp, clamp, MONO_ADV } from '../lib/core.js';
import { HUD_GEO } from '../lib/hud.js';
import { createOrb, blinkPair } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';
import { createRing, createFlash, shake } from '../lib/fxkit.js';
import { orbParts, setStroke, turn, cursorOn, cssEase, camEase, CLOUD_STROKE, DROP_D, PUSH } from './_g5-drop.js';

const DROP = 32.0;
const ORB = { x: 540, y: 880, size: 520 };
// Central clock (same geometry as S15): Space Mono 700 170px, glyph box centred on (540, 880).
const CLK = { cx: 540, cy: 880, size: 170 };
const SLOT = CLK.size * MONO_ADV;
// HUD clock slot (hud.js HUD_GEO): line box centre.
const HUD = { cx: HUD_GEO.left + HUD_GEO.slotW * 2.5, cy: HUD_GEO.top + 24, size: 40 };
const TOP_Y = 330; // the clock's perch above the cloud before it flies home
const RINGS = [32.0, 32.133, 32.267];
const flipEase = ease.outCubic;

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const world = el('div', { style: { position: 'absolute', inset: 0 } }, root);

    const rings = RINGS.map(() => createRing(world, { color: '#3B82F6', width: 2 }));
    const orb = createOrb(world, { size: ORB.size });
    const parts = orbParts(orb);

    // Clock: five fixed-advance slots; changing digits roll 4 frames (old up and out, new up from below).
    const clock = el('div', {
      style: {
        position: 'absolute', left: CLK.cx - SLOT * 2.5, top: CLK.cy - CLK.size / 2, width: SLOT * 5, height: CLK.size,
        fontFamily: 'var(--mono)', fontWeight: 700, fontSize: CLK.size, lineHeight: `${CLK.size}px`, color: '#F4F4F5',
        fontVariantNumeric: 'tabular-nums', transformOrigin: '50% 50%',
      },
    }, world);
    const from = '02:59';
    const to = '03:00';
    const slots = [...to].map((c, i) => {
      const box = el('div', { style: { position: 'absolute', left: i * SLOT, top: 0, width: SLOT, height: CLK.size, overflow: 'hidden', textAlign: 'center' } }, clock);
      if (c === ':') return { colon: el('div', { text: ':', style: { position: 'absolute', inset: 0 } }, box) };
      const cur = el('div', { text: c, style: { position: 'absolute', left: 0, right: 0, top: 0 } }, box);
      const old = from[i] !== c ? el('div', { text: from[i], style: { position: 'absolute', left: 0, right: 0, top: 0 } }, box) : null;
      return { cur, old };
    });

    const cap = createCaption(world, { zh: '它还醒着。', en: 'STILL UP. ON IT.', layout: 'C', size: 140, baseline: 1340, hard: true, inAt: 0, outAt: 1.88 });
    const flash = createFlash(root);
    return { world, rings, orb, parts, clock, slots, cap, flash };
  },

  update(t, ctx, s, gt) {
    const [dx, dy] = shake(gt, DROP, 8, 0.25);
    css(s.world, { transform: `translate(${dx.toFixed(2)}px, ${dy.toFixed(2)}px)` });
    s.flash.update(gt, DROP, 0.2);

    // ---- orb: burst 0.6 → 1 (8 frames, pop), circle → cloud 460 ms (pop), slow 2 % push over the hold
    const burst = lerp(0.6, 1, ease.pop(seg(gt, DROP, DROP + 8 / 60)));
    const push = lerp(1, PUSH, ease.inOutQuad(seg(gt, 32.25, 34.0)));
    const display = DROP_D * burst * push;
    const scale = display / ORB.size;
    const cloud = ease.pop(seg(gt, DROP, DROP + 0.46));
    const rot = turn(gt);
    s.orb.set({ x: ORB.x, y: ORB.y, scale, cloud, face: 'prompt', cursor: cursorOn(gt), rotate: rot, blink: blinkPair(gt), glow: 0 });
    setStroke(s.parts, CLOUD_STROKE);
    // Eyes out in 160 ms (opacity → 0, scale → 0.5); >_ fades in 180 ms from 32.133, pops 0.55 → 1 over 260 ms.
    const eyesOut = cssEase(seg(gt, DROP, DROP + 0.16));
    css(s.parts.eyes, { opacity: 1 - eyesOut, transform: `scale(${lerp(1, 0.5, eyesOut)})` });
    const fIn = cssEase(seg(gt, 32.133, 32.313));
    const fScale = lerp(0.55, 1, ease.pop(seg(gt, 32.133, 32.393)));
    css(s.parts.face, { opacity: fIn, transform: `scale(${fScale.toFixed(4)}) rotate(${(-rot).toFixed(3)}deg)` });
    // The app's cloud drop-shadow (scaled) plus the hit glow, which decays to nothing in 0.5 s.
    const k = ORB.size / 34;
    const g = 0.45 * (1 - ease.outQuad(seg(gt, DROP, DROP + 0.5)));
    const glow = g > 0.001 ? ` drop-shadow(0 0 ${(40 / scale).toFixed(1)}px rgba(59,130,246,${g.toFixed(3)}))` : '';
    css(s.orb.root, { filter: `drop-shadow(0 ${(2 * k).toFixed(1)}px ${(5 * k).toFixed(1)}px rgba(0,0,0,0.28))${glow}` });

    // ---- shock rings from the cloud's edge to 1500 px across, 750 ms ease-out, 0.9 → 0
    const edge = (at) => (DROP_D / 2) * (16.5 / 17) * lerp(0.6, 1, ease.pop(seg(at, DROP, DROP + 8 / 60)));
    s.rings.forEach((r, i) => r.update(gt, { at: RINGS[i], x: ORB.x, y: ORB.y, r0: edge(RINGS[i]), r1: 900, dur: 0.75, peak: 0.9 }));

    // ---- clock: flip (frame 0 already a quarter through), shrink to 96 px at (960,150) by 32.25,
    // fly home to the HUD 33.5–33.8 (700 → 500 weight, 70 %), then cross-fade under the HUD.
    const flip = flipEase(clamp((gt - DROP + 1 / 60) / (4 / 60)));
    for (const sl of s.slots) {
      if (sl.colon) {
        css(sl.colon, { opacity: Math.floor(gt * 2) % 2 === 0 ? 1 : 0.25 });
        continue;
      }
      if (!sl.old) continue;
      css(sl.cur, { transform: `translateY(${lerp(CLK.size, 0, flip).toFixed(2)}px)` });
      css(sl.old, { transform: `translateY(${lerp(0, -CLK.size, flip).toFixed(2)}px)`, opacity: flip >= 1 ? 0 : 1 });
    }
    const up = ease.ui(seg(gt, DROP, 32.25));
    const home = camEase(seg(gt, 33.5, 33.8));
    const sTop = 96 / CLK.size;
    const sHud = HUD.size / CLK.size;
    const cs = lerp(lerp(1, sTop, up), sHud, home);
    const cx = lerp(CLK.cx, HUD.cx, home);
    const cy = lerp(lerp(CLK.cy, TOP_Y, up), HUD.cy, home);
    const hudA = 0.7 * ease.ui(seg(gt, 33.8, 34.1));
    const op = gt < 33.8 ? lerp(1, 0.7, home) : (0.7 - hudA) / (1 - hudA);
    css(s.clock, {
      transform: `translate(${(cx - CLK.cx).toFixed(2)}px, ${(cy - CLK.cy).toFixed(2)}px) scale(${cs.toFixed(4)})`,
      opacity: op.toFixed(3),
      fontWeight: 700,
    });

    s.cap.update(t);
  },
};
