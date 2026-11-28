// S04 · 6.5–8.5 · K close-up, "你在忙，它不出声".
// You type in state_machine.rs; every 6 frames a hollow dot (the typing *signal*, never the keys)
// drifts from the caret onto the orb rim, which flashes for one frame. The orb only looks.
import { css } from '../lib/core.js';
import { blinkPair } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';
import { createStage, createCode, createDots, dotHit, outBefore } from './_g2-day.js';

export default {
  mount(root, ctx) {
    const stage = createStage(root, { title: 'state_machine.rs' });
    const code = createCode(stage.win);
    const dots = createDots(stage.fx);
    const cap = createCaption(root, {
      zh: '你在忙，它不出声',
      en: "IT KNOWS YOU'RE TYPING. NEVER WHAT.",
      fact: '只知道你在打字，不知道你打了什么',
      layout: 'L',
      inAt: 0,
      factAt: 0.5,
      outAt: outBefore(ctx),
    });
    return { stage, code, dots, cap };
  },
  update(t, ctx, s, tg) {
    s.stage.desk.set({ cam: 1, orb: { blink: blinkPair(tg), look: 1 } });
    s.code.update(tg, { caretOn: true });
    s.dots.update(tg);
    css(s.stage.rim, { opacity: dotHit(tg) ? 1 : 0 });
    s.cap.update(t);
  },
};
