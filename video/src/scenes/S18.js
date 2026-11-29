// S18 · 37.0–40.0 — the fix. The reply concludes (agent.png, word for word); the right zone strikes
// 500 and slot-rolls 5000, a check pops, then the replica dissolves into the real screenshot.
import { el, css, seg, ease, lerp, MONO_ADV } from '../lib/core.js';
import { createCaption } from '../lib/caption.js';
import { PANEL_STAGE } from '../lib/panel.js';
import { createPanelStage, updatePanelStage, createStrip, textureWord, CHECK_PATH } from './_g5-drop.js';

const NUM = { cx: 540, cy: 482, size: 200 };
const CW = NUM.size * MONO_ADV;
const TOP = NUM.cy - NUM.size * 0.495; // digit glyph box centred on cy
const ROLL = 37.5;
const STAG = 4 / 60;
const ROLL_DUR = 0.1; // 4 columns, 4 frames apart, 300 ms in all
const SHOT = new URL('../../assets/agent.png', import.meta.url).href;
const DISSOLVE = [38.25, 38.5];

// Each column: [shown, two passing digits, landed, one spare below for the overshoot]
const COLS = [
  ['5', '8', '2', '5', '1'],
  ['0', '6', '3', '0', '7'],
  ['0', '4', '9', '0', '2'],
  ['', '7', '1', '0', '5'],
];

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const ps = createPanelStage(root);

    // Real screenshot (525×775 at 1.25×) laid exactly over the replica.
    const S = PANEL_STAGE.scale;
    const shot = el('div', {
      style: {
        position: 'absolute', left: PANEL_STAGE.x, top: PANEL_STAGE.y, width: 420 * S, height: 620 * S, borderRadius: 14 * S,
        overflow: 'hidden', opacity: 0, background: '#111112',
      },
    }, root);
    el('img', { attrs: { src: SHOT, alt: '' }, style: { position: 'absolute', left: 0, top: 0, width: 420 * S, height: 620 * S, display: 'block' } }, shot);
    el('div', { style: { position: 'absolute', inset: 0, borderRadius: 14 * S, border: `${S}px solid rgba(255,255,255,0.09)` } }, shot);
    const label = el('div', {
      text: '实机截图',
      style: { position: 'absolute', right: 1080 - PANEL_STAGE.x - 420 * PANEL_STAGE.scale, top: PANEL_STAGE.y - 46, height: 30, lineHeight: '30px', fontFamily: 'var(--mono)', fontWeight: 400, fontSize: 28, color: '#C4C4CC', whiteSpace: 'pre' },
    }, root);

    // Right zone X: timeout_ms · 500 → 5000
    const zone = el('div', { style: { position: 'absolute', inset: 0 } }, root);
    const tex = textureWord(zone, 'timeout_ms', { cx: NUM.cx, baseline: TOP + NUM.size * 0.14 - 30 });
    const num = el('div', { style: { position: 'absolute', inset: 0 } }, zone);
    const cols = COLS.map((cells) => createStrip(num, { cells, size: NUM.size, x: 0, top: TOP }));
    const strike = el('div', { style: { position: 'absolute', top: NUM.cy - 3, height: 6, left: 0, width: 0, background: '#3B82F6' } }, zone);

    const check = el('div', {
      style: { position: 'absolute', left: NUM.cx + 2 * CW + 40, top: NUM.cy - 40, width: 80, height: 80, borderRadius: '50%', background: '#2563EB', display: 'flex', alignItems: 'center', justifyContent: 'center', opacity: 0 },
      html: `<svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" style="display:block"><path d="${CHECK_PATH}"/></svg>`,
    }, root);

    const cap = createCaption(root, { zh: '改配置，修好了', en: 'FIXES THE CONFIG.', baseline: 300, inAt: 0, outAt: 2.88 });
    return { ps, shot, label, zone, tex, num, cols, strike, check, cap };
  },

  update(t, ctx, s, gt) {
    updatePanelStage(s.ps, gt);

    // ---- dissolve to the real screenshot (15 frames), then the label
    const dz = ease.inOutQuad(seg(gt, DISSOLVE[0], DISSOLVE[1]));
    css(s.shot, { opacity: dz.toFixed(3) });
    const lp = ease.ui(seg(gt, 38.5, 38.7));
    css(s.label, { opacity: lp.toFixed(3), transform: `translateY(${lerp(4, 0, lp).toFixed(2)}px)` });

    // ---- right zone
    const inP = ease.ui(seg(gt, 37.0, 37.2));
    const outP = ease.inQuad(seg(gt, 39.88, 40.0));
    const dim = lerp(1, 0.45, ease.inOutQuad(seg(gt, DISSOLVE[0], DISSOLVE[1])));
    css(s.zone, { opacity: (inP * (1 - outP) * dim).toFixed(3), transform: `translateY(${(lerp(12, 0, inP) - 8 * outP).toFixed(2)}px)` });
    css(s.tex, { opacity: 0.6 });

    // Layout opens from 3 to 4 columns as the roll starts; every column rolls 3 cells, 4 frames apart.
    const open = ease.ui(seg(gt, ROLL, ROLL + 0.15));
    const n = lerp(3, 4, open);
    const left0 = NUM.cx - (CW * n) / 2;
    s.cols.forEach((c, i) => {
      css(c.box, { left: Math.round((left0 + i * CW) * 100) / 100 });
      const a = ROLL + i * STAG;
      c.set(3 * ease.pop(seg(gt, a, a + ROLL_DUR)));
    });
    const struck = ease.ui(seg(gt, 37.25, 37.25 + 0.16));
    // 500 dims as it is struck and comes back up as 5000 rolls in.
    css(s.num, { opacity: lerp(lerp(1, 0.5, struck), 1, ease.ui(seg(gt, ROLL, ROLL + 0.15))).toFixed(3) });

    // Strike: 6 px blue line drawn left → right across 500 in 160 ms; its tail chases off as the roll starts.
    const x0 = NUM.cx - (CW * 3) / 2 - 20;
    const x1 = NUM.cx + (CW * 3) / 2 + 20;
    const head = lerp(x0, x1, struck);
    const tail = lerp(x0, x1, ease.inOutQuad(seg(gt, ROLL, ROLL + 0.12)));
    css(s.strike, { left: tail, width: Math.max(0, head - tail), opacity: head - tail > 0.5 ? 1 : 0 });

    // ---- check: 80 px blue disc, 0.6 → 1 in 160 ms (pop), held 0.4 s, then fades
    const cp = seg(gt, 38.0, 38.16);
    const cOut = ease.inQuad(seg(gt, 38.4, 38.55));
    css(s.check, { opacity: (Math.min(1, cp * 3) * (1 - cOut)).toFixed(3), transform: `scale(${lerp(0.6, 1, ease.pop(cp)).toFixed(4)})` });

    s.cap.update(t);
  },
};
