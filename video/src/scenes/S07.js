// S07 · 14:00 — a meeting starts sharing the screen; the orb folds into a point of light and steps out.
import { el, css, seg, ease, lerp } from '../lib/core.js';
import { DESK } from '../lib/desk.js';
import { WIN } from './_g2-day.js';
import { blinkPair } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';
import { createRing } from '../lib/fxkit.js';
import { kStage, mixHex, ui } from './_g3-day2.js';

const ORB = DESK.orbK;
const T_BAR = 0.25; // 14.250 share bar slides down
const T_GONE = 0.5; // 14.500 orb collapses
const COLLAPSE = 0.18;

export default {
  mount(root) {
    const { desk, win } = kStage(root, { orbSize: 280, win: { ...WIN, title: '周会 · 4 人' } });

    // 2×2 generic call grid with initial avatars
    const grid = el('div', { style: { position: 'absolute', inset: 12, display: 'grid', gridTemplateColumns: '1fr 1fr', gridTemplateRows: '1fr 1fr', gap: 10 } }, win.body);
    ['A', 'L', 'M', 'K'].forEach((ch, i) => {
      const tile = el('div', {
        style: {
          position: 'relative', background: '#26262A', borderRadius: 10, display: 'flex', alignItems: 'center', justifyContent: 'center',
          boxShadow: i === 0 ? 'inset 0 0 0 2px rgba(255,255,255,0.22)' : 'none',
        },
      }, grid);
      el('div', {
        text: ch,
        style: {
          width: 76, height: 76, borderRadius: '50%', background: '#3A3A41', color: '#E4E4E7', display: 'flex', alignItems: 'center', justifyContent: 'center',
          fontFamily: 'var(--display)', fontWeight: 600, fontSize: 32,
        },
      }, tile);
      el('div', { style: { position: 'absolute', left: 16, bottom: 14, width: 54, height: 8, borderRadius: 4, background: 'rgba(255,255,255,0.10)' } }, tile);
    });

    // generic "sharing your screen" bar, top-centre of W
    const bar = el('div', {
      style: {
        position: 'absolute', left: 540 - 240, top: WIN.y + 14, width: 480, height: 56, borderRadius: 10, background: '#1C1C1F',
        border: '1px solid rgba(255,255,255,0.09)', boxShadow: '0 14px 36px rgba(0,0,0,0.5)', display: 'flex', alignItems: 'center',
        padding: '0 10px 0 22px', boxSizing: 'border-box', zIndex: 20,
      },
    }, root);
    el('div', { style: { width: 12, height: 12, borderRadius: 6, background: '#FF99A4', marginRight: 14, flexShrink: 0 } }, bar);
    el('div', { text: '正在共享屏幕', style: { fontFamily: 'var(--zh)', fontWeight: 500, fontSize: 28, color: '#F4F4F5', flex: 1, whiteSpace: 'nowrap' } }, bar);
    el('div', {
      text: '停止共享',
      style: {
        height: 38, padding: '0 16px', borderRadius: 8, border: '1px solid rgba(255,255,255,0.14)', display: 'flex', alignItems: 'center',
        fontFamily: 'var(--zh)', fontWeight: 500, fontSize: 22, color: '#C4C4CC', whiteSpace: 'nowrap',
      },
    }, bar);

    // ripple left where the orb was
    const fxLayer = el('div', { style: { position: 'absolute', inset: 0, zIndex: 32, pointerEvents: 'none' } }, root);
    const ripple = createRing(fxLayer, { color: 'rgba(255,255,255,0.4)', width: 1 });

    const cap = createCaption(root, {
      lines: ['你一共享，', '它就[消失]'], en: 'SHARE YOUR SCREEN. IT STEPS OUT.', fact: '靠窗口标题与进程名识别',
      layout: 'L', inAt: 0, factAt: 0.75,
    });
    return { desk, bar, ripple, cap };
  },

  update(t, ctx, s, gt) {
    // share bar: 180ms, translateY(-16px) → 0, opacity 0 → 1
    const b = ui(t, T_BAR, 0.18);
    css(s.bar, { opacity: b, transform: `translateY(${lerp(-16, 0, b)}px)`, display: t < T_BAR ? 'none' : 'flex' });

    // eyes: on the call, then a quick glance up at the bar the moment it lands
    const glance = ease.outCubic(seg(t, T_BAR + 0.06, T_BAR + 0.18));
    const look = lerp(0.45, 1, glance);
    const lookY = lerp(-0.15, -0.75, glance);

    // collapse: 180ms ease-in to an 8px point of light (scale 0.033), whitening as it shrinks, then gone
    const c = seg(t, T_GONE, T_GONE + COLLAPSE);
    const scale = lerp(1, 0.033, ease.inCubic(c));
    const color = mixHex('#2563eb', '#ffffff', ease.inQuad(seg(t, T_GONE + 0.1, T_GONE + COLLAPSE)));
    const opacity = 1 - seg(t, T_GONE + COLLAPSE, T_GONE + COLLAPSE + 0.07);
    s.desk.set({
      cam: 1,
      showOrb: opacity > 0,
      orb: { blink: blinkPair(gt), look, lookY, scale, color, opacity, shadow: 1 - c },
    });

    // 1px ripple out to 300px, 400ms fade
    s.ripple.update(t, { at: T_GONE + COLLAPSE - 0.04, x: ORB.x, y: ORB.y, r0: 4, r1: 150, dur: 0.4, peak: 1 });
    s.cap.update(t);
  },
};
