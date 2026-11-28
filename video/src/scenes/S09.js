// S09 · 16:40 — tests go green; the orb hops into its speech-bubble shape with ∩ eyes and says one line.
import { el, css, seg, ease, lerp } from '../lib/core.js';
import { blinkPair } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';
import { createBubble } from '../lib/surface.js';
import { kStage, chatHop, ui } from './_g3-day2.js';

const T_HOP = 0.5; // 18.500 chat-hop + bubble corner + smiling eyes
const T_SAY = 0.75; // 18.750 small-talk bubble grows from the tail corner
const ORB_SIZE = 256; // hop peaks at 1.06 × 240

export default {
  mount(root) {
    const { desk, win } = kStage(root, { orbSize: ORB_SIZE, win: { title: '终端' } });

    const term = el('div', { cls: 'mono', style: { position: 'absolute', left: 36, top: 30, right: 36, color: '#8E8E98', fontSize: 24, lineHeight: '38px', whiteSpace: 'pre' } }, win.body);
    for (const line of ['test sync::retry_backoff ... ok', 'test sync::resume_from_offset ... ok', 'test store::roundtrip ... ok', 'test config::parse_defaults ... ok']) {
      el('div', { text: line }, term);
    }
    el('div', { text: 'test result: ok. 42 passed; 0 failed', style: { marginTop: 18, fontSize: 30, lineHeight: '42px', fontWeight: 500, color: '#10B981' } }, term);
    const prompt = el('div', { style: { marginTop: 8, display: 'flex', alignItems: 'center', gap: 12, color: '#C4C4CC' } }, term);
    el('span', { text: '$' }, prompt);
    const caret = el('span', { style: { display: 'inline-block', width: 13, height: 26, background: '#C4C4CC' } }, prompt);

    const layer = el('div', { style: { position: 'absolute', inset: 0, zIndex: 35, pointerEvents: 'none' } }, root);
    const bubble = createBubble(layer, { text: '测试终于全绿了，漂亮', x: 482, y: 640, k: 4, chevron: false });

    const cap = createCaption(root, {
      zh: '它会搭话，有分寸', en: 'SMALL TALK, RARELY.', fact: '闲聊 · 每小时最多 2 句 · 可关闭',
      layout: 'L', inAt: 0, factAt: 1.0,
    });
    return { desk, caret, bubble, cap };
  },

  update(t, ctx, s, gt) {
    // terminal caret: 1s steps
    css(s.caret, { opacity: Math.floor(gt * 2) % 2 === 0 ? 1 : 0 });

    const hop = chatHop(t, T_HOP);
    const chat = ui(t, T_HOP, 0.26);
    const smile = seg(t, T_HOP, T_HOP + 0.2);
    // eyes read the green line, then turn toward what it is saying
    const toBubble = ease.inOutCubic(seg(t, T_HOP, T_SAY + 0.1));
    s.desk.set({
      cam: 1,
      orbOffset: [0, hop.dy],
      orbScaleMul: hop.s,
      orb: { blink: blinkPair(gt), chat, smile, look: lerp(0.7, 0.5, toBubble), lookY: lerp(-0.45, 0.05, toBubble) },
    });
    s.bubble.update(t, { inAt: T_SAY, style: 'grow' });
    s.cap.update(t);
  },
};
