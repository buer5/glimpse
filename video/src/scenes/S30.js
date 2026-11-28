// S30 (68–72): back in the corner. The last scripted blink at 68.5, then the comment-bait question;
// the frame fades to black over the final half second.
import { el, css, seg, ease, lerp } from '../lib/core.js';
import { createDesk } from '../lib/desk.js';
import { blinkPair } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';

export default {
  mount(root) {
    const desk = createDesk(root, { orbSize: 260 });
    const cap = createCaption(root, { zh: '它眨了几次眼？', en: 'Count the blinks.', layout: 'L', x: 620, size: 110, baseline: 570, inAt: 1.5 });
    const black = el('div', { style: { position: 'absolute', inset: 0, background: '#0D0D0F', opacity: 0, zIndex: 80 } }, root);
    return { desk, cap, black };
  },
  update(t, ctx, s, gt) {
    const inP = ease.ui(seg(t, 0, 0.2));
    s.desk.set({ cam: 1, orb: { blink: blinkPair(gt), look: lerp(0, 1, ease.inOutCubic(seg(t, 1.2, 1.6))), scale: lerp(0.94, 1, inP) } });
    s.cap.update(t);
    css(s.black, { opacity: ease.inOutCubic(seg(t, 3.5, 4.0)) });
  },
};
