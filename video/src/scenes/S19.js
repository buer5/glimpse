// S19 (40–42 s) · /goal: a new session types "/goal 所有测试通过"; the right zone runs the goal loop
// as a pipeline into a finish gate — Finish without goal_met is stamped back, tests go red → green,
// and goal_met: true lights the gate. Stage P, caption R.
import { el, css, seg, ease, lerp, frameOf, FPS } from '../lib/core.js';
import { createCaption } from '../lib/caption.js';
import { shake } from '../lib/fxkit.js';
import { createSessionPanel, glyph, surfaceBox, COL } from './_g6-combo1.js';

const CMD = [...'/goal 所有测试通过'];
const ENTER = 0.75;
const GATE_X = 1784;
const GATE_TOP = 364;
const GATE_BOTTOM = 652;
const RIGHT = 1760; // cards stop at the gate
const ROW_TOP = [372, 444, 516, 588];
const ROW_H = 60;
const STAMP_AT = 1.0;
const MET_AT = 1.75;
const F8 = 8 / FPS;

const mono = { fontFamily: 'var(--mono)', fontVariantNumeric: 'tabular-nums' };

const ROWS = [
  { at: 0.75, dist: 440, dur: 0.25, parts: [['Finish', COL.text, 600], [' · ', COL.muted], ['goal_met', COL.text2], [' —', COL.muted]] },
  { at: 1.25, dist: 300, dur: 0.2, icon: 'square-terminal', parts: [['运行测试', COL.text], ['x', COL.danger], ['3 failed', COL.danger]] },
  { at: 1.5, dist: 300, dur: 0.2, icon: 'pencil', parts: [['修改 ', COL.text], ['src/sync.rs', COL.text2]] },
  { at: 1.7, dist: 300, dur: 0.12, icon: 'square-terminal', parts: [['运行测试', COL.text], ['check', COL.ok], ['42 passed', COL.ok]] },
];

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const P = createSessionPanel(root, { empty: true });

    const zone = el('div', { style: { position: 'absolute', inset: 0 } }, root);
    // Lanes the cards ride in on, and the finish gate they run into.
    const lanes = ROW_TOP.map((y) => el('div', { style: { position: 'absolute', left: 880, top: y + ROW_H / 2, width: GATE_X - 880, height: 1, background: 'rgba(255,255,255,0.07)', transformOrigin: '0 0' } }, zone));
    const gate = el('div', { style: { position: 'absolute', left: GATE_X - 1, top: GATE_TOP, width: 2, height: GATE_BOTTOM - GATE_TOP, borderRadius: 1, transformOrigin: '50% 0' } }, zone);
    // Flag pole (x 4 of 24) sits on the gate line.
    const flag = el('div', { html: glyph('flag', 30, 'currentColor', 1.75), style: { position: 'absolute', left: GATE_X - 5, top: GATE_TOP - 27.5 } }, zone);

    const rows = ROWS.map((r, i) => {
      const card = surfaceBox(zone, {
        right: 1920 - RIGHT, top: ROW_TOP[i], height: ROW_H, borderRadius: 14, padding: '0 26px', display: 'flex', alignItems: 'center', gap: 14,
        whiteSpace: 'nowrap', fontSize: 34, fontWeight: 500, letterSpacing: '-0.01em', ...mono,
      });
      const content = el('div', { style: { display: 'flex', alignItems: 'center', gap: 12 } }, card);
      if (r.icon) el('span', { html: glyph(r.icon, 30, COL.muted, 1.75) }, content);
      for (const [txt, color, w] of r.parts) {
        if (txt === 'x' || txt === 'check') el('span', { html: glyph(txt, 30, color, 2.6), style: { marginLeft: 4 } }, content);
        else el('span', { text: txt, style: { color, whiteSpace: 'pre', ...(w ? { fontWeight: w } : {}) } }, content);
      }
      return { card, content };
    });

    // Rubber stamp on the Finish card: double frame in danger pink, slammed at -6°.
    const stamp = el('div', {
      style: {
        position: 'absolute', left: '50%', top: '50%', padding: '9px 22px', border: `2px solid ${COL.danger}`, borderRadius: 8,
        background: 'rgba(17,17,18,0.9)', color: COL.danger, fontFamily: 'var(--zh)', fontWeight: 900, fontSize: 32, lineHeight: 1,
        letterSpacing: '0.04em', whiteSpace: 'pre', opacity: 0,
      },
    }, rows[0].card);
    el('div', { style: { position: 'absolute', inset: 4, border: `1px solid ${COL.danger}`, borderRadius: 5, opacity: 0.7 } }, stamp);
    el('span', { text: '退回 · 目标未确认', style: { position: 'relative' } }, stamp);

    const met = el('div', {
      text: 'goal_met: true',
      style: { position: 'absolute', right: 1920 - RIGHT, top: 664, fontSize: 72, fontWeight: 700, lineHeight: 1, color: COL.accent, letterSpacing: '-0.02em', transformOrigin: '100% 50%', ...mono },
    }, zone);

    const cap = createCaption(root, { zh: '不达目标，不收工', en: 'PROOF, OR KEEP GOING.', fact: '完成要拿本次真实输出作证', layout: 'R', inAt: 0, factAt: STAMP_AT });
    return { P, lanes, gate, flag, rows, stamp, met, cap };
  },

  update(t, ctx, s, g) {
    // Panel: typed 3 frames per character; Enter at 40.75 sets the goal.
    const f = frameOf(t);
    const n = Math.min(CMD.length, Math.floor(f / 3) + 1);
    const draft = t < ENTER ? CMD.slice(0, n).join('') : '';
    const menuOn = /^\/\S+$/.test(draft);
    s.P.update({
      composer: draft,
      caretOn: t < ENTER,
      focus: true,
      menu: menuOn ? ease.ui(seg(t, 3 / FPS, 3 / FPS + 0.16)) : null,
      empty: t < ENTER,
      notice: ease.ui(seg(t, ENTER, ENTER + 0.18)),
      goal: ease.ui(seg(t, ENTER, ENTER + 0.18)),
      grow: ease.ui(seg(t, ENTER, ENTER + 0.22)),
      T: g,
    });

    // Gate draws down at the cut, lights blue the frame goal_met arrives.
    const gIn = ease.ui(seg(t, 0.05, 0.4));
    const lit = t >= MET_AT;
    css(s.gate, { transform: `scaleY(${gIn})`, background: lit ? COL.accent : 'rgba(255,255,255,0.18)' });
    css(s.flag, { opacity: ease.ui(seg(t, 0.2, 0.45)), color: lit ? COL.accent : COL.muted, transform: `translateY(${lerp(6, 0, ease.ui(seg(t, 0.2, 0.45)))}px)` });

    ROWS.forEach((r, i) => {
      const lane = ease.ui(seg(t, r.at - 0.05, r.at + 0.15));
      css(s.lanes[i], { opacity: lane > 0 ? 1 : 0, transform: `scaleX(${lane})` });
      const p = seg(t, r.at, r.at + r.dur);
      const e = ease.ui(p);
      let x = lerp(-r.dist, 0, e);
      let y = 0;
      if (i === 0) {
        // Stamp hit: card knocked back 24px, short jolt.
        x += -24 * ease.outCubic(seg(t, STAMP_AT, STAMP_AT + F8));
        const [, sy] = shake(t, STAMP_AT, 4, 0.12);
        y = sy;
      }
      css(s.rows[i].card, { display: t >= r.at ? 'flex' : 'none', opacity: ease.outCubic(seg(p, 0, 0.45)), transform: `translate(${x}px, ${y}px)` });
    });
    const hit = seg(t, STAMP_AT, STAMP_AT + F8);
    css(s.rows[0].content, { opacity: lerp(1, 0.38, ease.outCubic(hit)) });
    css(s.stamp, {
      opacity: t >= STAMP_AT ? Math.min(1, (t - STAMP_AT) * FPS / 2 + 0.5) : 0,
      transform: `translate(-50%, -50%) translateX(28px) rotate(-6deg) scale(${lerp(1.4, 1, ease.outCubic(hit))})`,
    });

    // goal_met lights on the beat itself: no fade, a short settle from 1.08.
    css(s.met, { opacity: t >= MET_AT ? 1 : 0, transform: `scale(${lerp(1.08, 1, ease.outCubic(seg(t, MET_AT, MET_AT + F8)))})` });

    s.cap.update(t);
  },
};
