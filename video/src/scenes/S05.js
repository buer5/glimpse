// S05 · 8.5–11 · K close-up, "你停手，它看一眼".
// Typing stops → 4 s idle countdown (compressed to one second) → scan state → one frame is captured
// as a card, a copy goes through the orb to the configured model API, and the in-memory frame is
// pixelated and zeroed block by block.
import { el, css, attr, seg, lerp, kf, ease, hash, FPS, W, H } from '../lib/core.js';
import { blinkPair, lookAt } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';
import { createStage, createCode, createDots, paintCodeWindow, texText, outBefore, ORB, WIN, TYPE } from './_g2-day.js';

const T = { stop: 8.5, scan: 9.5, rise: 9.75, send: 10.0, land: 10.25, zero: 10.25, gone: 10.75, cut: 11.0 };
const RING_R = ORB.r + 18;
const CARD = { x: 640, y: 1170, s: 0.25 }; // resting card: 240×105 right of the orb, above the taskbar
const NODE = { x: 900, y: 1340 };
const RISE_C = { x: 860, y: 900 }; // control points of the card's rise and the copy's dive
const DIVE_C = { x: 420, y: 1090 };
const BLOCK = 32; // canvas px at window scale = 8px on the 0.25 card
const BLACK = [5, 5, 6];

const quad = (a, b, c, p) => (1 - p) * (1 - p) * a + 2 * p * (1 - p) * b + p * p * c;

function cardShell(parent) {
  const wrap = el('div', {
    style: {
      position: 'absolute', left: 0, top: 0, width: WIN.w, height: WIN.h, borderRadius: 32, overflow: 'hidden', opacity: 0,
      border: '4px solid rgba(255,255,255,0.16)', boxSizing: 'border-box', transformOrigin: '50% 50%',
      boxShadow: '0 40px 90px rgba(0,0,0,0.55)', background: '#18181B',
    },
  }, parent);
  const cv = el('canvas', { attrs: { width: WIN.w, height: WIN.h }, style: { position: 'absolute', left: -4, top: -4, width: WIN.w, height: WIN.h } }, wrap);
  return { wrap, cv, g: cv.getContext('2d') };
}
/** hair: keep the card edge at a constant on-screen width (px) whatever the scale. */
function placeCard(card, x, y, s, o, hair = 0) {
  css(card.wrap, { opacity: o, transform: `translate(${(x - WIN.w / 2).toFixed(2)}px, ${(y - WIN.h / 2).toFixed(2)}px) scale(${s.toFixed(4)})` });
  if (hair) css(card.wrap, { borderWidth: Math.max(4, hair / s) });
}

/** Canvas pass: original → 4px blocks (3 frames) → 8px blocks, then random blocks go black. */
function mosaic(s, tg) {
  let key;
  let B = 0;
  let dark = 0;
  if (tg < T.zero) key = 'o';
  else if (tg < T.zero + 3 / FPS) {
    B = BLOCK / 2;
    key = 'm16';
  } else {
    B = BLOCK;
    dark = Math.floor(ease.inOutQuad(seg(tg, T.zero + 5 / FPS, T.gone)) * s.avg[BLOCK].out.length);
    key = `m32:${dark}`;
  }
  if (key === s.mosaicKey) return;
  s.mosaicKey = key;
  const g = s.card.g;
  if (!B) return g.putImageData(s.orig, 0, 0);
  const { cols, out } = s.avg[B];
  out.forEach((c, i) => {
    const k = B === BLOCK && s.rank[i] < dark ? BLACK : c;
    g.fillStyle = `rgb(${k[0] | 0},${k[1] | 0},${k[2] | 0})`;
    g.fillRect((i % cols) * B, Math.floor(i / cols) * B, B, B);
  });
}

export default {
  mount(root, ctx) {
    const stage = createStage(root, { title: 'state_machine.rs' });
    const code = createCode(stage.win);
    const dots = createDots(stage.fx);
    const fx = stage.fx;

    // countdown ring r+18 with four tick dots (12 / 3 / 6 / 9)
    const svg = el('svg', { attrs: { width: W, height: H, viewBox: `0 0 ${W} ${H}` }, style: { position: 'absolute', left: 0, top: 0, overflow: 'visible' } }, fx);
    const circ = 2 * Math.PI * RING_R;
    const ring = el('circle', {
      attrs: {
        cx: ORB.x, cy: ORB.y, r: RING_R, fill: 'none', stroke: '#3B82F6', 'stroke-width': 2, 'stroke-linecap': 'round',
        'stroke-dasharray': `${circ.toFixed(2)} ${circ.toFixed(2)}`, transform: `rotate(-90 ${ORB.x} ${ORB.y})`, opacity: 0,
      },
    }, svg);
    const ticks = [-90, 0, 90, 180].map((a) =>
      el('circle', { attrs: { cx: ORB.x + RING_R * Math.cos((a * Math.PI) / 180), cy: ORB.y + RING_R * Math.sin((a * Math.PI) / 180), r: 2, fill: 'rgba(255,255,255,0.22)', opacity: 0 } }, svg),
    );
    const countTex = texText(fx, '4s · 延时', { left: ORB.x + RING_R * 0.72 + 22, top: ORB.y - RING_R * 0.72 - 40 });

    // line to the model API node
    const a = Math.atan2(NODE.y - ORB.y, NODE.x - ORB.x);
    const L0 = { x: ORB.x + Math.cos(a) * (ORB.r + 10), y: ORB.y + Math.sin(a) * (ORB.r + 10) };
    const L1 = { x: NODE.x - Math.cos(a) * 11, y: NODE.y - Math.sin(a) * 11 };
    const lineLen = Math.hypot(L1.x - L0.x, L1.y - L0.y);
    const line = el('line', { attrs: { x1: L0.x, y1: L0.y, x2: L1.x, y2: L1.y, stroke: '#3B82F6', 'stroke-width': 1, 'stroke-dasharray': `${lineLen} ${lineLen}`, opacity: 0 } }, svg);
    const node = el('div', { style: { position: 'absolute', left: NODE.x - 7, top: NODE.y - 7, width: 14, height: 14, borderRadius: '50%', border: '2px solid #3B82F6', boxSizing: 'border-box', opacity: 0 } }, fx);
    const pulse = el('div', { style: { position: 'absolute', left: 0, top: 0, borderRadius: '50%', border: '1.5px solid #3B82F6', boxSizing: 'border-box', opacity: 0 } }, fx);
    const nodeLabel = el('div', { cls: 'mono', text: '模型 API', style: { position: 'absolute', left: NODE.x - 200, width: 400, textAlign: 'center', top: NODE.y + 24, fontSize: 30, fontWeight: 400, color: '#C4C4CC', whiteSpace: 'pre', opacity: 0 } }, fx);

    // capture frame on the window (2 frames, 2px white)
    const frame = el('div', { style: { position: 'absolute', left: WIN.x - 5, top: WIN.y - 5, width: WIN.w + 10, height: WIN.h + 10, border: '2px solid #FFFFFF', borderRadius: 15, boxSizing: 'border-box', opacity: 0 } }, fx);

    // screenshot card (stays above the orb, later zeroed) + the copy that goes through the orb
    const card = cardShell(fx);
    const copy = cardShell(fx);
    css(copy.wrap, { borderColor: 'rgba(255,255,255,0.3)' });
    const cardTex = texText(fx, '1280px · JPEG 78 · 仅内存', { left: CARD.x - 300, width: 600, textAlign: 'center', top: CARD.y - 45 - 46 });
    const zeroTex = texText(fx, '用完即清零', { left: CARD.x - 300, width: 600, textAlign: 'center', top: CARD.y - 45 - 46 });

    const cap = createCaption(root, {
      zh: '你停手，它看一眼',
      en: 'IT TAKES A GLIMPSE.',
      fact: '截图只发给你配置的模型接口 · 用完即清零',
      layout: 'L',
      inAt: 0,
      factAt: T.send - ctx.start,
      outAt: outBefore(ctx),
    });
    const enEl = [...cap.root.children].find((n) => n.textContent === 'IT TAKES A GLIMPSE.');
    enEl.innerHTML = 'IT TAKES A <span style="color:#F4F4F5">GLIMPSE</span>.';

    return { stage, code, dots, ring, circ, ticks, countTex, line, lineLen, L0, L1, node, pulse, nodeLabel, frame, card, copy, cardTex, zeroTex, cap, mosaicKey: '' };
  },

  ready(ctx, s) {
    // The captured frame: the editor exactly as it stood when typing stopped (caret on).
    paintCodeWindow(s.card.g, TYPE.end);
    s.copy.g.drawImage(s.card.cv, 0, 0);
    const img = s.card.g.getImageData(0, 0, WIN.w, WIN.h);
    s.orig = img;
    // per-block averages for the 4px and 8px (on-screen) mosaic passes
    s.avg = {};
    for (const B of [BLOCK / 2, BLOCK]) {
      const cols = Math.ceil(WIN.w / B), rows = Math.ceil(WIN.h / B);
      const out = [];
      for (let by = 0; by < rows; by++)
        for (let bx = 0; bx < cols; bx++) {
          let r = 0, g = 0, b = 0, n = 0;
          for (let y = by * B; y < Math.min(WIN.h, (by + 1) * B); y += 2)
            for (let x = bx * B; x < Math.min(WIN.w, (bx + 1) * B); x += 2) {
              const i = (y * WIN.w + x) * 4;
              r += img.data[i]; g += img.data[i + 1]; b += img.data[i + 2]; n++;
            }
          out.push([r / n, g / n, b / n]);
        }
      s.avg[B] = { cols, rows, out };
    }
    // random blackout order for the 8px pass
    const N = s.avg[BLOCK].out.length;
    s.order = Array.from({ length: N }, (_, i) => i).sort((p, q) => hash(p, 41) - hash(q, 41));
    s.rank = new Int32Array(N);
    s.order.forEach((blk, r) => (s.rank[blk] = r));
  },

  update(t, ctx, s, tg) {
    // ---- orb: idle (eyes on the window) → scan look + 93° arc → settles back before the cut
    const scanLook = lookAt(tg - T.scan + 0.4, 0.8);
    let look = tg < T.scan ? 1 : scanLook;
    look = lerp(look, 0, ease.inOutCubic(seg(tg, T.gone, T.cut - 2 / FPS)));
    const ringOn = tg >= T.scan ? Math.min(seg(tg, T.scan, T.scan + 3 / FPS), 1 - seg(tg, T.gone, T.gone + 0.2)) : 0;
    const gulp = kf(tg, [[T.send - 4 / FPS, 1], [T.send + 2 / FPS, 0.955, ease.outQuad], [T.send + 0.2, 1, ease.outCubic]]);
    s.stage.desk.set({
      cam: 1,
      orbScaleMul: gulp,
      orb: { blink: blinkPair(tg), look, ring: ringOn > 0 ? ((tg - T.scan) / 1.1) * 360 : null, ringOpacity: ringOn },
    });
    css(s.stage.rim, { opacity: tg >= T.send && tg < T.send + 1 / FPS ? 1 : 0 });

    // ---- window: frozen code, caret blinks in 1 s steps
    s.code.update(tg, { caretOn: Math.floor((tg - T.stop) / 0.5) % 2 === 0 });
    css(s.frame, { opacity: tg >= T.scan && tg < T.scan + 2 / FPS ? 1 : 0 });

    // ---- typing dots freeze 4 frames, then fade 200ms
    s.dots.update(tg, { freezeAt: T.stop, fade: 1 - seg(tg, T.stop + 4 / FPS, T.stop + 4 / FPS + 0.2) });

    // ---- countdown 8.5 → 9.5
    const cd = seg(tg, T.stop, T.scan);
    const cdOn = tg < T.scan ? seg(tg, T.stop, T.stop + 3 / FPS) : 1 - seg(tg, T.scan, T.scan + 4 / FPS);
    attr(s.ring, 'stroke-dashoffset', (-s.circ * cd).toFixed(2)); // tail runs clockwise past 12 → 3 → 6 → 9
    attr(s.ring, 'opacity', tg < T.scan ? cdOn : 0);
    s.ticks.forEach((tk, i) => {
      const on = tg >= T.stop + i * 0.25;
      attr(tk, 'fill', on ? '#F4F4F5' : 'rgba(255,255,255,0.22)');
      attr(tk, 'r', on ? lerp(3.2, 2, ease.outCubic(seg(tg, T.stop + i * 0.25, T.stop + i * 0.25 + 6 / FPS))) : 2);
      attr(tk, 'opacity', cdOn.toFixed(3));
    });
    const ctIn = ease.ui(seg(tg, T.stop, T.stop + 0.2));
    css(s.countTex, { opacity: 0.6 * Math.min(ctIn, 1 - seg(tg, T.scan, T.scan + 4 / FPS)), transform: `translateY(${lerp(8, 0, ctIn)}px)` });

    // ---- captured card rises from the window to above the orb (9.5 → 9.75)
    const rp = ease.ui(seg(tg, T.scan, T.rise));
    const cx = quad(WIN.x + WIN.w / 2, RISE_C.x, CARD.x, rp);
    const cy = quad(WIN.y + WIN.h / 2, RISE_C.y, CARD.y, rp);
    const cs = lerp(1, CARD.s, rp);
    const cardOut = 1 - seg(tg, T.gone, T.gone + 0.2);
    const cardOn = tg >= T.scan ? Math.min(seg(tg, T.scan, T.scan + 3 / FPS), cardOut) : 0;
    placeCard(s.card, cx, cy, cs, cardOn);
    mosaic(s, tg);

    // ---- the copy dives into the orb (9.75 → 10.0), then rides the line to the API (10.0 → 10.25)
    if (tg >= T.rise && tg < T.send) {
      const p = ease.inQuad(seg(tg, T.rise, T.send));
      const x = quad(CARD.x, DIVE_C.x, ORB.x, p);
      const y = quad(CARD.y, DIVE_C.y, ORB.y, p);
      placeCard(s.copy, x, y, lerp(CARD.s, CARD.s * 0.3, p), 1 - seg(p, 0.7, 0.95), 1);
    } else if (tg >= T.send && tg < T.land) {
      const p = ease.inOutCubic(seg(tg, T.send, T.land));
      const x = lerp(s.L0.x, s.L1.x, p);
      const y = lerp(s.L0.y, s.L1.y, p);
      placeCard(s.copy, x, y, CARD.s * lerp(0.3, 0.16, seg(p, 0.75, 1)), Math.min(seg(tg, T.send, T.send + 2 / FPS), 1 - seg(p, 0.8, 1)), 1);
    } else placeCard(s.copy, 0, 0, 0.1, 0);

    // ---- line + node
    const outAll = 1 - ease.inOutQuad(seg(tg, T.gone, T.gone + 0.2));
    const lp = ease.outCubic(seg(tg, T.send, T.send + 9 / FPS));
    attr(s.line, 'stroke-dashoffset', (s.lineLen * (1 - lp)).toFixed(2));
    attr(s.line, 'opacity', tg >= T.send ? outAll : 0);
    const nIn = ease.ui(seg(tg, T.send, T.send + 6 / FPS));
    const filled = tg >= T.land && tg < T.land + 0.2;
    css(s.node, { opacity: tg >= T.send ? nIn * outAll : 0, background: filled ? '#3B82F6' : 'transparent', transform: `scale(${lerp(0.4, 1, nIn)})` });
    css(s.nodeLabel, { opacity: tg >= T.send ? nIn * outAll : 0, transform: `translateY(${lerp(-8, 0, nIn)}px)` });
    const pp = seg(tg, T.land, T.land + 0.35);
    const pr = lerp(7, 34, ease.outCubic(pp));
    css(s.pulse, { opacity: tg >= T.land && pp < 1 ? 0.8 * (1 - pp) : 0, left: NODE.x - pr, top: NODE.y - pr, width: pr * 2, height: pr * 2 });

    // ---- texture labels over the card
    const tIn = ease.ui(seg(tg, T.rise - 4 / FPS, T.rise + 0.15));
    css(s.cardTex, { opacity: tg < T.zero ? 0.6 * tIn : 0, transform: `translateY(${lerp(8, 0, tIn)}px)` });
    const zIn = ease.ui(seg(tg, T.zero, T.zero + 6 / FPS));
    css(s.zeroTex, { opacity: tg >= T.zero ? 0.6 * zIn * cardOut : 0, transform: `translateY(${lerp(8, 0, zIn)}px)` });

    s.cap.update(t);
  }
};
