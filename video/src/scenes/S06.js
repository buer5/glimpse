// S06 · 11–14 · K close-up, the glance counter "扫视 N · 开口 0".
// Every 15 frames the foreground window hard-cuts to another generic greyscale wireframe; the orb
// glances at it and lets a [[SILENT]] drift off. At 12.500 the terminal shows a real compile error:
// the scan arc turns half a circle and the real HOOK bubble pops — "扫视 7 · 开口 1".
import { el, css, seg, lerp, ease, hash, FPS } from '../lib/core.js';
import { blinkPair } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';
import { createBubble } from '../lib/surface.js';
import { createStage, texText, outBefore, ORB, BODY } from './_g2-day.js';

const SW = 11.0; // first switch; one window every 0.25 s
const HOOK = 12.5;
const TITLES = ['proposal.md', 'budget.csv', 'article.html', '~/projects', 'canvas.svg', 'paper.pdf', 'terminal'];
const C = { bar: '#26262A', light: '#2E2E33', dim: '#1C1C20', hair: 'rgba(255,255,255,0.07)', deep: '#0F0F11' };

const box = (parent, x, y, w, h, bg = C.bar, r = 6, extra = {}) =>
  el('div', { style: { position: 'absolute', left: x, top: y, width: w, height: h, background: bg, borderRadius: r, ...extra } }, parent);
const hline = (parent, x, y, w) => box(parent, x, y, w, 1, C.hair, 0);
const vline = (parent, x, y, h) => box(parent, x, y, 1, h, C.hair, 0);

// ------------------------------------------------------------------ greyscale wireframes (body 1100×316)
const WIRES = [
  // document
  (L) => {
    box(L, 250, 30, 360, 22, C.light, 8);
    box(L, 250, 66, 180, 10, C.dim, 5);
    [600, 584, 596, 430].forEach((w, i) => box(L, 250, 100 + i * 26, w, 11, C.bar, 5.5));
    box(L, 250, 222, 230, 16, C.light, 8);
    [600, 548, 590].forEach((w, i) => box(L, 250, 254 + i * 26, w, 11, C.bar, 5.5));
  },
  // spreadsheet
  (L) => {
    [60, 44, 44, 90].forEach((w, i) => box(L, 24 + i * 76, 14, w, 12, C.dim, 6));
    hline(L, 0, 40, 1100);
    const x0 = 56, colW = 130, rowH = 30, y0 = 52;
    box(L, 0, y0, 1100, rowH, C.dim, 0);
    for (let r = 0; r <= 9; r++) hline(L, 0, y0 + r * rowH, 1100);
    vline(L, x0, y0, 316 - y0);
    for (let c = 1; c <= 8; c++) vline(L, x0 + c * colW, y0, 316 - y0);
    for (let c = 0; c < 8; c++) box(L, x0 + c * colW + 14, y0 + 11, 40 + (c % 3) * 14, 8, C.light, 4);
    for (let r = 1; r < 9; r++) {
      box(L, 18, y0 + r * rowH + 11, 20, 8, C.dim, 4);
      for (let c = 0; c < 8; c++) {
        if (hash(r * 13 + c, 3) < 0.22) continue;
        const w = c >= 5 ? 44 + hash(r * 7 + c, 5) * 36 : 30 + hash(r * 7 + c, 9) * 70;
        const x = c >= 5 ? x0 + (c + 1) * colW - 14 - w : x0 + c * colW + 14;
        box(L, x, y0 + r * rowH + 10, w, 10, C.bar, 5);
      }
    }
  },
  // web article
  (L) => {
    box(L, 24, 12, 1052, 30, '#1F1F1F', 15);
    box(L, 48, 23, 240, 8, C.light, 4);
    box(L, 120, 64, 520, 22, C.light, 8);
    box(L, 120, 94, 380, 22, C.light, 8);
    box(L, 120, 130, 160, 10, C.dim, 5);
    const img = box(L, 120, 156, 580, 170, C.dim, 10, { overflow: 'hidden' });
    el('svg', {
      attrs: { width: 580, height: 170, viewBox: '0 0 580 170' },
      html: '<path d="M0 0L580 170M580 0L0 170" stroke="rgba(255,255,255,0.06)" stroke-width="1.5"/>',
      style: { position: 'absolute', inset: 0 },
    }, img);
    for (let i = 0; i < 3; i++) {
      const y = 64 + i * 84;
      box(L, 770, y, 230, 70, 'transparent', 10, { border: `1px solid ${C.hair}` });
      box(L, 788, y + 18, 140, 10, C.bar, 5);
      box(L, 788, y + 40, 100, 8, C.dim, 4);
    }
  },
  // folder
  (L) => {
    vline(L, 200, 0, 316);
    [120, 96, 132, 84, 110, 70].forEach((w, i) => box(L, 28, 24 + i * 40, w, 12, i === 1 ? C.light : C.bar, 6));
    for (let r = 0; r < 2; r++)
      for (let c = 0; c < 6; c++) {
        const x = 258 + c * 136, y = 34 + r * 140;
        box(L, x, y, 34, 14, '#2A2A2F', 5);
        box(L, x, y + 8, 84, 62, '#2A2A2F', 8);
        box(L, x + 4, y + 82, 60 + hash(r * 6 + c, 2) * 20, 10, C.bar, 5);
      }
  },
  // design canvas
  (L) => {
    box(L, 210, 0, 680, 316, C.deep, 0);
    const dots = el('svg', { attrs: { width: 680, height: 316 }, style: { position: 'absolute', left: 210, top: 0 } }, L);
    let d = '';
    for (let y = 12; y < 316; y += 24) for (let x = 12; x < 680; x += 24) d += `M${x} ${y}h1.5v1.5h-1.5z`;
    el('path', { attrs: { d, fill: 'rgba(255,255,255,0.07)' } }, dots);
    vline(L, 210, 0, 316);
    vline(L, 890, 0, 316);
    [130, 110, 150, 96, 120, 84, 140].forEach((w, i) => box(L, 24 + (i % 3 === 2 ? 18 : 0), 22 + i * 38, w, 11, i === 2 ? C.light : C.bar, 5.5));
    [150, 120, 160, 90, 140].forEach((w, i) => box(L, 914, 24 + i * 52, w, 11, C.bar, 5.5));
    box(L, 300, 36, 500, 260, '#1C1C20', 4);
    box(L, 330, 62, 200, 18, C.light, 6);
    box(L, 330, 94, 140, 10, C.bar, 5);
    box(L, 590, 70, 170, 170, '#2A2A2F', 85);
    box(L, 330, 140, 210, 100, '#26262A', 10);
    const sel = box(L, 582, 62, 186, 186, 'transparent', 0, { border: '1px solid rgba(255,255,255,0.55)' });
    for (const [x, y] of [[-5, -5], [179, -5], [-5, 179], [179, 179]]) box(sel, x, y, 9, 9, '#F4F4F5', 1.5);
  },
  // PDF
  (L) => {
    [44, 44, 120, 60].forEach((w, i) => box(L, 24 + i * 70, 14, w, 12, C.dim, 6));
    hline(L, 0, 40, 1100);
    box(L, 0, 41, 1100, 275, C.deep, 0);
    box(L, 300, 60, 500, 300, '#1C1C20', 4);
    box(L, 410, 86, 280, 16, C.light, 8);
    box(L, 480, 114, 140, 9, C.bar, 4.5);
    for (let col = 0; col < 2; col++)
      for (let i = 0; i < 8; i++) box(L, 330 + col * 228, 146 + i * 20, i === 7 ? 120 : 212 - hash(i * 2 + col, 8) * 18, 8, C.bar, 4);
  },
];

function terminal(L) {
  box(L, 0, 0, 1100, 316, '#0E0E10', 0);
  const err = 'error: cannot find derive macro `Serialize` in this scope';
  const rows = [
    ['$ cargo build', '#8E8E98'],
    [err, '#FF99A4'],
    ['  --> src/state_machine.rs:12:10', '#6B6B74'],
    [err, '#FF99A4'],
    ['  --> src/state_machine.rs:31:10', '#6B6B74'],
    [err, '#FF99A4'],
  ];
  rows.forEach(([text, color], i) =>
    el('div', { cls: 'mono', text, style: { position: 'absolute', left: 32, top: 22 + i * 46, fontSize: 28, lineHeight: '40px', fontWeight: 500, color, whiteSpace: 'pre' } }, L),
  );
}

const setText = (node, text) => {
  if (node.textContent !== text) node.textContent = text;
};

/** Rolling digit inside a caption char span (translateY 4 frames). */
function rollDigit(span) {
  span.textContent = '';
  css(span, { position: 'relative' });
  el('span', { text: '0', style: { visibility: 'hidden' } }, span);
  const clip = el('span', { style: { position: 'absolute', left: 0, top: 0, right: 0, bottom: 0, overflow: 'hidden' } }, span);
  const mk = () => el('span', { style: { position: 'absolute', left: 0, top: 0, width: '100%', textAlign: 'center' } }, clip);
  return { a: mk(), b: mk() };
}

export default {
  mount(root, ctx) {
    const stage = createStage(root, { title: TITLES[0] });
    const layers = [...WIRES, terminal].map((build) => {
      const L = el('div', { style: { position: 'absolute', left: 0, top: 0, width: BODY.w, height: BODY.h, overflow: 'hidden', display: 'none' } }, stage.win.body);
      build(L);
      return L;
    });
    const silent = texText(stage.fx, '[[SILENT]]');
    const bubble = createBubble(root, { text: '缺少 serde 的 derive 特性', x: ORB.x + ORB.r + 32, y: ORB.y + ORB.r, k: 4 });

    const cap = createCaption(root, {
      zh: '扫视 <0|#F4F4F5> · 开口 <0|#F4F4F5>',
      en: 'SPEAKS ONLY WHEN IT MATTERS.',
      layout: 'L',
      inAt: 0.25,
      outAt: outBefore(ctx),
    });
    const zeros = cap.chars.filter((c) => c.textContent === '0');
    const n = rollDigit(zeros[0]);
    zeros[1].textContent = '';
    const m = el('span', { text: '0', style: { display: 'inline-block', transformOrigin: '50% 70%' } }, zeros[1]);
    return { stage, layers, silent, bubble, cap, n, m };
  },

  update(t, ctx, s, tg) {
    const idx = Math.min(6, Math.max(0, Math.floor((tg - SW) / 0.25 + 1e-6)));
    const since = tg - (SW + idx * 0.25);

    // ---- window: hard cut every 15 frames
    s.layers.forEach((L, i) => css(L, { display: i === idx ? 'block' : 'none' }));
    setText(s.stage.win.title, TITLES[idx]);

    // ---- orb: glance toward the window and back (15 frames) on each cut; looks at the bubble after HOOK
    let look;
    if (idx < 6) {
      const p = seg(since, 0, 0.25);
      look = p < 0.35 ? ease.outCubic(p / 0.35) : 1 - ease.inOutCubic((p - 0.35) / 0.65);
    } else look = ease.outCubic(seg(tg, HOOK, HOOK + 6 / FPS));
    const arcOn = tg >= HOOK ? Math.min(seg(tg, HOOK, HOOK + 3 / FPS), 1 - seg(tg, HOOK + 0.55, HOOK + 0.55 + 6 / FPS)) : 0;
    s.stage.desk.set({
      cam: 1,
      orb: { blink: blinkPair(tg), look, lookY: idx === 6 ? 0.25 * look : 0, ring: arcOn > 0 ? -90 + ((tg - HOOK) / 1.1) * 360 : null, ringOpacity: arcOn },
    });

    // ---- [[SILENT]] drifts off the orb's upper right on every silent glance
    if (idx < 6) {
      const q = seg(since, 0, 0.25);
      const o = 0.6 * Math.min(seg(q, 0, 0.16), 1 - ease.inQuad(seg(q, 0.5, 1)));
      css(s.silent, {
        opacity: o,
        left: ORB.x + 96 + (idx % 2) * 18,
        top: ORB.y - ORB.r - 34 + (idx % 3) * 6,
        transform: `translateY(${lerp(0, -12, ease.outCubic(q)).toFixed(2)}px)`,
      });
    } else css(s.silent, { opacity: 0 });

    // ---- HOOK bubble
    s.bubble.update(tg, { inAt: HOOK, style: 'pop' });

    // ---- counter: 扫视 N rolls on each cut; 开口 jumps to a blue 1 at HOOK
    s.cap.update(t);
    const N = idx + 1;
    const rp = ease.outCubic(seg(since, 0, 4 / FPS));
    setText(s.n.a, String(N));
    if (idx > 0 && rp < 1) {
      setText(s.n.b, String(N - 1));
      css(s.n.a, { transform: `translateY(${lerp(104, 0, rp).toFixed(2)}px)` });
      css(s.n.b, { opacity: 1, transform: `translateY(${lerp(0, -104, rp).toFixed(2)}px)` });
    } else {
      css(s.n.a, { transform: 'none' });
      css(s.n.b, { opacity: 0 });
    }
    const spoke = tg >= HOOK;
    setText(s.m, spoke ? '1' : '0');
    css(s.m, { color: spoke ? '#3B82F6' : '#F4F4F5', transform: `scale(${spoke ? lerp(1.2, 1, ease.outCubic(seg(tg, HOOK, HOOK + 8 / FPS))).toFixed(4) : 1})` });
  },
};
