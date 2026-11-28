// S08 · split screen: what you see vs. what the recording sees. The opt-in capture switch flips on,
// a scan line wipes the orb out of the recording; on the left it stays and looks over at the gap.
import { el, css, seg, ease, lerp, hash, frameOf } from '../lib/core.js';
import { createOrb, blinkPair } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';
import { mixHex, ui } from './_g3-day2.js';

const FRAME = { top: 210, h: 510, w: 620 }; // mini desktops, mirrored 960px apart
const LEFT_X = 170;
const RIGHT_X = 1130;
const ORB_Y = 470;
const T_FLIP = 0.5; // 16.500 switch on
const T_SCAN = 0.75; // 16.750 scan line wipes the right orb
const SCAN_DUR = 0.12;

function miniDesk(parent, x, id) {
  const f = el('div', {
    style: {
      position: 'absolute', left: x, top: FRAME.top, width: FRAME.w, height: FRAME.h, borderRadius: 14, overflow: 'hidden',
      background: '#0D0D0F', border: '1px solid rgba(255,255,255,0.09)', boxSizing: 'border-box',
    },
  }, parent);
  const svg = el('svg', { attrs: { width: FRAME.w, height: FRAME.h }, style: { position: 'absolute', inset: 0 } }, f);
  const pat = el('pattern', { attrs: { id: `g3d2-grid-${id}`, width: 100, height: 100, patternUnits: 'userSpaceOnUse', x: 10, y: 10 } }, el('defs', {}, svg));
  el('path', { attrs: { d: 'M100 0H0V100', fill: 'none', stroke: 'rgba(255,255,255,0.035)', 'stroke-width': 1 } }, pat);
  el('rect', { attrs: { width: FRAME.w, height: FRAME.h, fill: `url(#${pat.id})` } }, svg);
  // a generic window on the same desktop
  const w = el('div', {
    style: { position: 'absolute', left: 330, top: 40, width: 250, height: 190, borderRadius: 10, background: '#141416', border: '1px solid rgba(255,255,255,0.09)' },
  }, f);
  el('div', { style: { position: 'absolute', left: 0, right: 0, top: 30, height: 1, background: 'rgba(255,255,255,0.06)' } }, w);
  [[20, 56, 150], [20, 84, 196], [20, 112, 120], [20, 140, 170]].forEach(([l, t, wd]) =>
    el('div', { style: { position: 'absolute', left: l, top: t, width: wd, height: 10, borderRadius: 5, background: 'rgba(255,255,255,0.08)' } }, w));
  // taskbar
  const tb = el('div', { style: { position: 'absolute', left: 0, right: 0, bottom: 0, height: 90, background: '#161618', borderTop: '1px solid rgba(255,255,255,0.09)' } }, f);
  for (let i = 0; i < 4; i++) el('div', { style: { position: 'absolute', left: 360 + i * 58, top: 23, width: 44, height: 44, borderRadius: 10, background: i === 1 ? '#2a2a30' : '#222226' } }, tb);
  return f;
}

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    miniDesk(root, LEFT_X, 'L');
    miniDesk(root, RIGHT_X, 'R');

    // halves' labels
    const label = { fontFamily: 'var(--zh)', fontWeight: 700, fontSize: 36, lineHeight: 1, color: '#C4C4CC', whiteSpace: 'nowrap' };
    el('div', { text: '你看到的', style: { position: 'absolute', left: LEFT_X, top: 150, ...label } }, root);
    const rec = el('div', { style: { position: 'absolute', left: RIGHT_X, top: 150, height: 36, display: 'flex', alignItems: 'center', gap: 14 } }, root);
    el('div', { style: { width: 12, height: 12, borderRadius: 6, background: '#FF99A4' } }, rec);
    el('div', { text: '录屏画面', style: label }, rec);

    // centre hairline, masked behind the switch group
    el('div', { style: { position: 'absolute', left: 960, top: 140, width: 1, height: 580, background: 'rgba(255,255,255,0.09)' } }, root);
    const group = el('div', { style: { position: 'absolute', left: 800, top: 495, width: 320, height: 205, background: '#0D0D0F' } }, root);
    el('div', {
      text: '防止被录屏 / 截屏捕获',
      style: { position: 'absolute', left: -20, right: -20, top: 20, textAlign: 'center', fontFamily: 'var(--zh)', fontWeight: 500, fontSize: 30, lineHeight: 1, color: '#F4F4F5', whiteSpace: 'nowrap' },
    }, group);
    el('div', {
      text: '默认关闭 · 可开启',
      style: { position: 'absolute', left: 0, right: 0, top: 160, textAlign: 'center', fontFamily: 'var(--mono)', fontWeight: 500, fontSize: 26, lineHeight: 1, color: '#8E8E98', whiteSpace: 'nowrap' },
    }, group);
    // the real 36×18 switch at 3×: 108×54, 3px outline, 36px thumb, 54px travel
    const track = el('div', {
      style: { position: 'absolute', left: 906 - 800, top: 573 - 495, width: 108, height: 54, borderRadius: 27, background: 'rgba(255,255,255,0.12)', border: '3px solid #8E8E98', boxSizing: 'border-box' },
    }, group);
    const on = el('div', { style: { position: 'absolute', inset: -3, borderRadius: 27, background: '#2563EB', opacity: 0 } }, track);
    const thumb = el('div', { style: { position: 'absolute', left: 6, top: 6, width: 36, height: 36, borderRadius: 18, background: '#E4E4E7' } }, track);

    // orbs: left stays, right sits in a clip box the scan line eats
    const orbsL = el('div', { style: { position: 'absolute', inset: 0, pointerEvents: 'none' } }, root);
    const orbL = createOrb(orbsL, { size: 220 });
    const clipR = el('div', { style: { position: 'absolute', inset: 0, pointerEvents: 'none' } }, root);
    const orbR = createOrb(clipR, { size: 220 });
    const scanLayer = el('div', { style: { position: 'absolute', left: RIGHT_X + 1, top: FRAME.top + 1, width: FRAME.w - 2, height: FRAME.h - 2, overflow: 'hidden', pointerEvents: 'none' } }, root);
    const scan = el('div', { style: { position: 'absolute', top: 0, bottom: 0, width: 2, background: '#FFFFFF', opacity: 0 } }, scanLayer);

    const cap = createCaption(root, { zh: '镜头里，它可以隐形', en: 'OPT-IN: INVISIBLE TO SCREEN CAPTURE.', layout: 'C', baseline: 880, inAt: 0 });
    return { on, thumb, orbL, orbR, clipR, scan, cap };
  },

  update(t, ctx, s, gt) {
    // switch: track to accent in 160ms, thumb slides 54px in 180ms
    const tr = ease.outCubic(seg(t, T_FLIP, T_FLIP + 0.16));
    const th = ui(t, T_FLIP, 0.18);
    css(s.on, { opacity: tr });
    css(s.thumb, { transform: `translateX(${54 * th}px)`, background: mixHex('#e4e4e7', '#ffffff', tr) });

    // scan line across the recording, left → right
    const p = seg(t, T_SCAN, T_SCAN + SCAN_DUR);
    const xs = lerp(-4, FRAME.w + 4, ease.inOutQuad(p)); // within scanLayer
    const live = t >= T_SCAN && p < 1;
    css(s.scan, { opacity: live ? 1 : 0, left: xs - 1 });
    const cut = t < T_SCAN ? 0 : RIGHT_X + 1 + xs;
    css(s.clipR, { clipPath: t < T_SCAN ? 'none' : `inset(0 0 0 ${cut}px)`, display: p >= 1 ? 'none' : 'block' });
    const over = live && cut > 1180 && cut < 1400;
    const jit = over ? (hash(frameOf(gt), 31) * 2 - 1) * 6 : 0;

    const blink = blinkPair(gt);
    // left orb keeps looking toward the gap; once the right one is gone it turns to the empty corner
    const turn = ease.inOutCubic(seg(t, T_SCAN + 0.1, T_SCAN + 0.34));
    s.orbL.set({ x: 330, y: ORB_Y, scale: 1, blink, look: lerp(0.55, 1, turn), lookY: lerp(0, -0.1, turn) });
    s.orbR.set({ x: 1290 + jit, y: ORB_Y, scale: 1, blink, look: -0.55 });
    s.cap.update(t);
  },
};
