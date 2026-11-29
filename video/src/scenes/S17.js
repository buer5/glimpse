// S17 · 34.0–37.0 — match cut: the giant cloud arcs down into the reply avatar while the panel fades
// in beneath it; the agent works through the log (lines from agent.png), and the right zone counts
// timeout ×00 → ×12 on 32nd notes.
import { el, css, seg, ease, lerp, MONO_ADV } from '../lib/core.js';
import { createOrb } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';
import {
  orbParts, setStroke, turn, cursorOn, camEase, CLOUD_STROKE, DROP_D, PUSH,
  createPanelStage, updatePanelStage, avatarCenter, createStrip, textureWord, mix,
} from './_g5-drop.js';

const CUT = 34.0;
const LAND = 34.5;
const ORB = { x: 540, y: 880, size: 520 };
const ARC = { x: 260, y: 520 }; // control point of the flight's quadratic arc
// Top-zone counter under the caption: Space Mono 700 110px, baseline 545, centred.
const CNT = { cx: 540, baseline: 545, size: 110 };
const TICK0 = 34.75;
const TICK = 1 / 16; // 32nd note at 120 BPM
const RED = '#FF99A4';

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const ps = createPanelStage(root);

    // Right zone X
    const zone = el('div', { style: { position: 'absolute', inset: 0 } }, root);
    const tex = textureWord(zone, 'sync.log', { cx: CNT.cx, baseline: 418 });
    const cw = CNT.size * MONO_ADV;
    const left = CNT.cx - (cw * 11) / 2;
    const top = CNT.baseline - CNT.size * 0.86;
    const counter = el('div', { style: { position: 'absolute', inset: 0 } }, zone);
    el('div', {
      text: 'timeout ×',
      style: {
        position: 'absolute', left, top, height: CNT.size, lineHeight: `${CNT.size}px`, fontSize: CNT.size, whiteSpace: 'pre',
        fontFamily: 'var(--mono)', fontWeight: 700, color: '#C4C4CC', fontVariantNumeric: 'tabular-nums',
      },
    }, counter);
    const tens = createStrip(counter, { cells: ['0', '1'], size: CNT.size, x: left + cw * 9, top });
    const ones = createStrip(counter, { cells: '0123456789012'.split(''), size: CNT.size, x: left + cw * 10, top });

    const orb = createOrb(root, { size: ORB.size });
    const parts = orbParts(orb);
    const cap = createCaption(root, { zh: '读日志，找原因', en: 'READS THE LOGS.', baseline: 300, inAt: 0.5, outAt: 2.88 });
    return { ps, zone, tex, counter, tens, ones, orb, parts, cap };
  },

  update(t, ctx, s, gt) {
    // ---- panel: S14's state (user bubble sent) fades in under the cloud over 8 frames
    updatePanelStage(s.ps, gt);
    css(s.ps.box, { opacity: ease.outQuad(seg(gt, CUT, CUT + 8 / 60)).toFixed(3) });
    const av = avatarCenter(s.ps);

    // ---- match cut: arc + shrink from the drop's 469 px cloud to the 33 px avatar
    const p = seg(gt, CUT, LAND);
    const u = camEase(p);
    const x = (1 - u) * (1 - u) * ORB.x + 2 * (1 - u) * u * ARC.x + u * u * av.x;
    const y = (1 - u) * (1 - u) * ORB.y + 2 * (1 - u) * u * ARC.y + u * u * av.y;
    const d0 = DROP_D * PUSH;
    const d = Math.exp(lerp(Math.log(d0), Math.log(av.d), u));
    const scale = d / ORB.size;
    const rot = turn(gt);
    const shown = gt < LAND + 0.18;
    s.orb.set({ x, y, scale, cloud: 1, face: 'prompt', cursor: cursorOn(gt), rotate: rot, opacity: shown ? 1 : 0, glow: 0 });
    setStroke(s.parts, lerp(CLOUD_STROKE, 1, u));
    css(s.parts.face, { opacity: 1, transform: `rotate(${(-rot).toFixed(3)}deg)` });
    const k = ORB.size / 34;
    const sh = 0.28 * (1 - u);
    css(s.orb.root, { filter: sh > 0.002 ? `drop-shadow(0 ${(2 * k).toFixed(1)}px ${(5 * k).toFixed(1)}px rgba(0,0,0,${sh.toFixed(3)}))` : 'none' });

    // ---- right zone: timeout ×00 → ×12, one step per 32nd note, each step rolls up in 3 frames
    const inP = ease.ui(seg(gt, TICK0, TICK0 + 0.2));
    const outP = ease.inQuad(seg(gt, 36.88, 37.0));
    css(s.zone, { opacity: (inP * (1 - outP)).toFixed(3), transform: `translateY(${(lerp(12, 0, inP) - 8 * outP).toFixed(2)}px)` });
    css(s.tex, { opacity: 0.6 });
    const n = Math.max(0, Math.min(12, Math.floor((gt - TICK0) / TICK + 1e-6)));
    const roll = n > 0 ? ease.outCubic(seg(gt, TICK0 + n * TICK, TICK0 + n * TICK + 3 / 60)) : 1;
    s.ones.set(n > 0 ? n - 1 + roll : 0);
    s.tens.set(n < 10 ? 0 : n === 10 ? roll : 1);
    const red = mix('#F4F4F5', RED, ease.outQuad(seg(gt, 35.55, 35.65)));
    for (const node of [...s.ones.nodes, ...s.tens.nodes]) css(node, { color: red });

    s.cap.update(t);
  },
};
