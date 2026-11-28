// S12 (26.0–27.5): desktop D at night. sync.log keeps timing out, one line every 15 frames (1/12 → 6/12);
// the corner orb sits idle and watches. The HUD runs the time-lapse 21:10 → 00:40.
import { css } from '../lib/core.js';
import { createCaption } from '../lib/caption.js';
import { createNightDesk } from './_g4night.js';

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const desk = createNightDesk(root);
    const cap = createCaption(root, { zh: '又失败了。', en: 'SYNC FAILED · AGAIN', layout: 'C', inAt: 0 });
    return { desk, cap };
  },
  update(t, ctx, s, T) {
    s.desk.update(T);
    s.cap.update(t);
  },
};
