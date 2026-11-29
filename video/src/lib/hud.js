// The 24-hour HUD (9:16): top-left flip clock, top-right 24h ring (08:00 = 0%), optional 延时 tag.
// Driven by one schedule for the whole cut so every scene agrees on the time of day.
import { el, css, seg, ease, lerp, FPS } from './core.js';

/** [globalTime, 'HH:MM', timelapse?] — a step function; the clock flips (4 frames) at each entry. */
export const CLOCK = [
  [4.8, '08:00'], [6.5, '10:24'],
  [11.0, '10:24', true], [11.25, '10:41', true], [11.5, '10:58', true], [11.75, '11:16', true], [12.0, '11:33', true], [12.25, '11:52', true],
  [14.0, '14:00'], [18.0, '16:40'], [20.0, '18:20'], [22.0, '21:10'],
  [26.0, '21:10', true], [26.5, '22:10', true], [27.0, '23:10', true], [27.25, '00:40', true],
  [27.5, '00:40', true], [27.75, '01:12', true], [28.0, '01:44', true], [28.25, '02:16', true], [28.5, '02:38', true], [28.75, '02:56', true],
  [29.0, '02:57'], [33.8, '03:00'], [34.0, '03:01'], [37.0, '03:03'], [40.0, '03:05'], [42.0, '03:08'], [44.0, '03:10'],
  [46.0, '03:12'], [47.5, '03:14'], [49.5, '03:16'],
  // S23: the night runs out to the 09:30 reminder.
  [50.25, '04:40', true], [50.375, '06:10', true], [50.5, '07:40', true], [50.625, '08:50', true], [50.75, '09:30'],
];
/** Seats of the clock (left/top of its 48px line box, 25px digit slots) and the ring centre. */
export const HUD_GEO = { left: 72, top: 104, slotW: 25, ringCx: 1080 - 72 - 32, ringCy: 128 };
/** Spans where the HUD is shown (central big clocks own the other moments). */
export const HUD_ON = [[4.8, 31.5], [33.8, 52.0]];

const minutesOf = (s) => {
  const [h, m] = s.split(':').map(Number);
  return h * 60 + m;
};
/** 0..1 through the day that starts at 08:00. */
export const ringOf = (s) => (((minutesOf(s) - 8 * 60) % 1440) + 1440) % 1440 / 1440;

function stateAt(t) {
  let i = -1;
  for (let k = 0; k < CLOCK.length; k++) if (CLOCK[k][0] <= t + 1e-9) i = k;
  if (i < 0) return { now: CLOCK[0][1], prev: CLOCK[0][1], since: 99, lapse: false };
  return { now: CLOCK[i][1], prev: i > 0 ? CLOCK[i - 1][1] : CLOCK[i][1], since: t - CLOCK[i][0], lapse: !!CLOCK[i][2] };
}

export const hud = {
  mount(root) {
    css(root, { pointerEvents: 'none' });
    const wrap = el('div', { style: { position: 'absolute', inset: 0 } }, root);
    const clock = el('div', {
      cls: 'mono',
      style: { position: 'absolute', left: HUD_GEO.left, top: HUD_GEO.top, height: 48, fontSize: 40, fontWeight: 700, color: '#F4F4F5', opacity: 0.7, display: 'flex', alignItems: 'center' },
    }, wrap);
    const slots = [];
    for (let i = 0; i < 5; i++) {
      if (i === 2) {
        slots.push({ colon: el('span', { text: ':', style: { display: 'inline-block', width: HUD_GEO.slotW, textAlign: 'center' } }, clock) });
        continue;
      }
      const box = el('span', { style: { position: 'relative', display: 'inline-block', width: HUD_GEO.slotW, height: 48, overflow: 'hidden' } }, clock);
      const a = el('span', { style: { position: 'absolute', left: 0, top: 0, width: HUD_GEO.slotW, height: 48, lineHeight: '48px', textAlign: 'center' } }, box);
      const b = el('span', { style: { position: 'absolute', left: 0, top: 0, width: HUD_GEO.slotW, height: 48, lineHeight: '48px', textAlign: 'center' } }, box);
      slots.push({ a, b });
    }
    const lapse = el('span', { text: '延时', style: { marginLeft: 16, fontFamily: 'var(--zh)', fontSize: 24, fontWeight: 700, color: '#8E8E98', padding: '2px 8px', border: '1px solid rgba(255,255,255,0.14)', borderRadius: 6 } }, clock);
    const R = 32;
    const ring = el('svg', { attrs: { width: 64, height: 64, viewBox: '0 0 64 64' }, style: { position: 'absolute', left: HUD_GEO.ringCx - 32, top: HUD_GEO.ringCy - 32 } }, wrap);
    el('circle', { attrs: { cx: 32, cy: 32, r: R - 4, fill: 'none', stroke: 'rgba(255,255,255,0.09)', 'stroke-width': 8 } }, ring);
    const arc = el('circle', {
      attrs: { cx: 32, cy: 32, r: R - 4, fill: 'none', stroke: '#2563EB', 'stroke-width': 8, 'stroke-linecap': 'round', transform: 'rotate(-90 32 32)', 'stroke-dasharray': `0 999` },
    }, ring);
    return { wrap, slots, lapse, arc, circ: 2 * Math.PI * (R - 4) };
  },
  update(t, ctx, s) {
    const on = HUD_ON.some(([a, b]) => t >= a && t < b);
    const fadeIn = Math.max(...HUD_ON.map(([a]) => (t >= a ? ease.ui(seg(t, a, a + 0.3)) : 0)));
    css(s.wrap, { display: on ? 'block' : 'none', opacity: fadeIn });
    if (!on) return;
    const st = stateAt(t);
    const p = ease.outCubic(seg(st.since, 0, 4 / FPS));
    const digits = st.now.replace(':', '');
    const prevDigits = st.prev.replace(':', '');
    let di = 0;
    for (const slot of s.slots) {
      if (slot.colon) {
        // Colon blinks on the beat (120 BPM).
        css(slot.colon, { opacity: Math.floor(t * 2) % 2 === 0 ? 1 : 0.25 });
        continue;
      }
      const n = digits[di];
      const o = prevDigits[di];
      di++;
      slot.a.textContent = n;
      if (n !== o && p < 1) {
        slot.b.textContent = o;
        css(slot.a, { transform: `translateY(${lerp(48, 0, p)}px)` });
        css(slot.b, { transform: `translateY(${lerp(0, -48, p)}px)`, opacity: 1 });
      } else {
        css(slot.a, { transform: 'none' });
        css(slot.b, { opacity: 0 });
      }
    }
    css(s.lapse, { opacity: st.lapse ? 1 : 0 });
    // Ring eases toward the new time over the same 4 frames.
    const r = lerp(ringOf(st.prev), ringOf(st.now), p);
    const len = s.circ * Math.max(0.001, r);
    s.arc.setAttribute('stroke-dasharray', `${len.toFixed(2)} 999`);
  },
};
