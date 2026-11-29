// S11 (22.0–26.0): the privacy low point. A generic browser types the title 网上银行 - 输入密码;
// 23.0 scripted blink; 23.5 the window-title keywords 银行 / 密码 get a blue rule underline (privacy hit);
// 24.0 the orb closes its eyes and greys out while a six-blade iris half-closes over the page and opens
// again (never shuts); 24.5 a 不截图 stamp lands on the form.
import { el, css, attr, seg, ease, lerp, clamp } from '../lib/core.js';
import { createOrb, blinkPair } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';
import { mixHex, glyph } from './_g4night.js';
import { icon } from '../lib/icons.js';

const WIN = { x: 60, y: 600, w: 960, h: 560 };
const BAR = 56; // title bar
const TOOL = 52; // address-bar row
const CONTENT = { top: BAR + TOOL, h: WIN.h - BAR - TOOL };
const ORB = { x: 540, y: 1390, size: 300 };
const TITLE = [['网上'], ['银行', true], [' - 输入'], ['密码', true]];
const CLOSE_AT = 2.0; // 24.000
const HIT_AT = 1.5; // 23.500
const STAMP_AT = 2.5; // 24.500
const IRIS_R = 205;

const block = (parent, style) => el('div', { style: { position: 'absolute', ...style } }, parent);

/** Six-blade iris: blades fill the ring between the rim (R) and a hexagonal opening; c=0 fully open, c=1 half shut. */
function irisShape(c, cx, cy, R) {
  const ri = R * (1 - 0.5 * c); // opening inradius: R → R/2
  const rc = ri / Math.cos(Math.PI / 6);
  const rot = Math.PI / 6 + (c * 38 * Math.PI) / 180; // blades rotate in as they close
  const V = Array.from({ length: 6 }, (_, k) => {
    const a = rot + (k * Math.PI) / 3;
    return [cx + rc * Math.cos(a), cy + rc * Math.sin(a)];
  });
  const f = (p) => `${p[0].toFixed(2)} ${p[1].toFixed(2)}`;
  const blades = `M${cx + R} ${cy} A${R} ${R} 0 1 1 ${cx - R} ${cy} A${R} ${R} 0 1 1 ${cx + R} ${cy} Z M${V.map(f).join(' L')} Z`;
  // Seams: each opening edge runs on past its vertex out to the rim, as on a real diaphragm.
  let seams = `M${V.map(f).join(' L')} Z`;
  for (let k = 0; k < 6; k++) {
    const a = V[(k + 5) % 6];
    const b = V[k];
    const dx = b[0] - a[0];
    const dy = b[1] - a[1];
    const n = Math.hypot(dx, dy);
    seams += ` M${f(b)} L${f([b[0] + (dx / n) * 2 * R, b[1] + (dy / n) * 2 * R])}`;
  }
  return { blades, seams };
}

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    // Slow push for the whole shot (window + orb); captions stay put.
    const cam = el('div', { style: { position: 'absolute', inset: 0, transformOrigin: '540px 1000px' } }, root);

    // ---- generic browser window
    const win = el('div', {
      style: {
        position: 'absolute', left: WIN.x, top: WIN.y, width: WIN.w, height: WIN.h, background: '#141416', borderRadius: 12,
        border: '1px solid rgba(255,255,255,0.09)', overflow: 'hidden', boxShadow: '0 24px 60px rgba(0,0,0,0.45)',
      },
    }, cam);
    const title = el('div', { style: { position: 'absolute', left: 30, top: 0, height: BAR, display: 'flex', alignItems: 'center', fontFamily: 'var(--ui)', fontSize: 34, fontWeight: 700, color: '#F4F4F5', whiteSpace: 'pre' } }, win);
    const chars = [];
    const rules = [];
    for (const [text, hit] of TITLE) {
      const group = el('span', { style: { position: 'relative', display: 'inline-block', lineHeight: 1.2 } }, title);
      for (const c of [...text]) chars.push(el('span', { text: c }, group));
      if (hit) rules.push(block(group, { left: 0, right: 0, bottom: -5, height: 3, background: '#3B82F6', transformOrigin: '0 50%', transform: 'scaleX(0)' }));
    }
    const ctrls = el('div', { style: { position: 'absolute', right: 22, top: 0, height: BAR, display: 'flex', alignItems: 'center', gap: 22 } }, win);
    el('span', { html: glyph('minus', 22, '#8E8E98', 1.75) }, ctrls);
    el('span', { html: glyph('square', 18, '#8E8E98', 2) }, ctrls);
    el('span', { html: icon('x', 22, '#8E8E98', 1.75) }, ctrls);
    // address bar: grey block, a placeholder bar instead of a URL
    const addr = block(win, { left: 24, right: 24, top: BAR + 8, height: 34, borderRadius: 17, background: '#1F1F1F' });
    block(addr, { left: 22, top: 12, width: 280, height: 10, borderRadius: 5, background: 'rgba(255,255,255,0.10)' });
    block(win, { left: 0, right: 0, top: CONTENT.top - 1, height: 1, background: 'rgba(255,255,255,0.06)' });

    // ---- login form (no logo, no copy): heading bar, account, password, button
    const content = block(win, { left: 0, right: 0, top: CONTENT.top, height: CONTENT.h, overflow: 'hidden' });
    const form = block(content, { left: (WIN.w - 420) / 2, top: 62, width: 420, height: 308 });
    const field = (top, labelW) => {
      block(form, { left: 0, top, width: labelW, height: 10, borderRadius: 5, background: 'rgba(255,255,255,0.12)' });
      return block(form, { left: 0, top: top + 22, width: 420, height: 56, borderRadius: 10, background: '#1F1F1F', border: '1px solid rgba(255,255,255,0.09)' });
    };
    block(form, { left: 120, top: 0, width: 180, height: 18, borderRadius: 9, background: 'rgba(255,255,255,0.16)' });
    const acct = field(48, 72);
    block(acct, { left: 20, top: 22, width: 150, height: 10, borderRadius: 5, background: 'rgba(255,255,255,0.10)' });
    const pass = field(146, 56);
    el('div', { cls: 'mono', text: '••••••', style: { position: 'absolute', left: 20, top: 0, height: 54, lineHeight: '54px', fontSize: 30, fontWeight: 500, color: '#F4F4F5', letterSpacing: '0.12em' } }, pass);
    const btn = block(form, { left: 0, top: 252, width: 420, height: 56, borderRadius: 10, background: '#2A2A2E' });
    block(btn, { left: 178, top: 23, width: 64, height: 10, borderRadius: 5, background: 'rgba(255,255,255,0.22)' });

    // ---- iris over the content area
    const cx = WIN.w / 2;
    const cy = CONTENT.h / 2;
    const iris = el('svg', { attrs: { width: WIN.w, height: CONTENT.h, viewBox: `0 0 ${WIN.w} ${CONTENT.h}` }, style: { position: 'absolute', left: 0, top: 0, opacity: 0 } }, content);
    const clipId = 'g4-iris-clip';
    const cp = el('clipPath', { attrs: { id: clipId } }, el('defs', {}, iris));
    el('circle', { attrs: { cx, cy, r: IRIS_R } }, cp);
    const blades = el('path', { attrs: { fill: '#000', 'fill-opacity': 0.85, 'fill-rule': 'evenodd' } }, iris);
    const seams = el('path', { attrs: { fill: 'none', stroke: 'rgba(255,255,255,0.18)', 'stroke-width': 1.5, 'stroke-linejoin': 'round', 'clip-path': `url(#${clipId})` } }, iris);
    const rim = el('circle', { attrs: { cx, cy, r: IRIS_R, fill: 'none', stroke: 'rgba(255,255,255,0.22)', 'stroke-width': 2 } }, iris);

    // ---- 不截图 stamp
    const stamp = el('div', {
      cls: 'mono',
      text: '不截图',
      style: {
        position: 'absolute', left: cx, top: cy, transform: 'translate(-50%, -50%)', padding: '14px 34px', border: '2px solid #F4F4F5',
        background: '#141416', color: '#F4F4F5', fontSize: 56, fontWeight: 700, lineHeight: 1.25, letterSpacing: '0.08em', whiteSpace: 'nowrap', display: 'none',
      },
    }, content);

    // ---- orb (right), looking at the window
    const orb = createOrb(cam, { size: ORB.size });

    // Night: the whole picture sits 10% lower; captions stay above it at full white.
    block(root, { inset: 0, background: '#000', opacity: 0.1 });

    // Two beats: the keywords land (看到密码), then the eyes shut (它先闭眼).
    const cap1 = createCaption(root, { zh: '看到密码，', baseline: 470 - 130, inAt: 0.5 });
    const cap = createCaption(root, {
      zh: '它先[闭眼]', en: 'IT CLOSES ITS EYES.', fact: '规则：密码 · 银行 · 支付 · Password · InPrivate',
      inAt: CLOSE_AT, factAt: 3.0,
    });
    return { cam, chars, rules, iris, blades, seams, rim, stamp, orb, cap, cap1 };
  },

  update(t, ctx, s, T) {
    css(s.cam, { transform: `scale(${lerp(1, 1.015, ease.inOutQuad(seg(t, 0, ctx.dur)))})` });

    // Title types one character every 6 frames: first at 22.000, last at 23.000.
    const n = Math.floor(t * 10 + 1e-6) + 1;
    s.chars.forEach((c, i) => css(c, { opacity: i < n ? 1 : 0 }));
    const hit = ease.ui(seg(t, HIT_AT, HIT_AT + 0.16));
    for (const r of s.rules) css(r, { transform: `scaleX(${hit})` });

    // Iris: 24.000 close to half (200ms), hold 120ms, reopen by 24.520. It never shuts.
    const c = t < CLOSE_AT + 0.2 ? ease.outCubic(seg(t, CLOSE_AT, CLOSE_AT + 0.2)) : 1 - ease.inOutCubic(seg(t, CLOSE_AT + 0.32, CLOSE_AT + 0.52));
    if (c > 0.001) {
      const g = irisShape(c, WIN.w / 2, CONTENT.h / 2, IRIS_R);
      attr(s.blades, 'd', g.blades);
      attr(s.seams, 'd', g.seams);
      css(s.iris, { opacity: clamp(c * 4) });
    } else css(s.iris, { opacity: 0 });

    const sp = ease.outCubic(seg(t, STAMP_AT, STAMP_AT + 8 / 60));
    css(s.stamp, { display: t >= STAMP_AT ? 'block' : 'none', transform: `translate(-50%, -50%) scale(${lerp(1.2, 1, sp)})` });

    // Orb: open eyes on the window; scripted blink ④ at 23.0; 24.0 privacy close (240ms) and no more blinks.
    const shut = ease.ui(seg(t, CLOSE_AT, CLOSE_AT + 0.24));
    s.orb.set({
      x: ORB.x, y: ORB.y, scale: 1,
      blink: t < CLOSE_AT ? blinkPair(T) : 0,
      look: lerp(-0.2, 0, shut), lookY: lerp(-1, -0.2, shut),
      closed: shut, color: mixHex('#2563EB', '#52525B', shut),
    });

    s.cap1.update(t);
    s.cap.update(t);
  },
};
