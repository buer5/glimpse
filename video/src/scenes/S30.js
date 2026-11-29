// S30 (68–71): back in the corner. The last scripted blink at 68.5, then the comment-bait question;
// the frame fades to black over the final half second.
import { el, css, seg, ease, lerp } from '../lib/core.js';
import { createDesk } from '../lib/desk.js';
import { blinkPair } from '../lib/orb.js';
import { createCaption } from '../lib/caption.js';

export default {
  mount(root) {
    const desk = createDesk(root, { orbSize: 300 });
    const cap = createCaption(root, { zh: '它眨了几次眼？', en: 'Count the blinks.', size: 120, inAt: 1.2 });
    const black = el('div', { style: { position: 'absolute', inset: 0, background: '#0D0D0F', opacity: 0, zIndex: 80 } }, root);
    return { desk, cap, black };
  },
  update(t, ctx, s, gt) {
    const inP = ease.ui(seg(t, 0, 0.2));
    const up = ease.inOutCubic(seg(t, 1.0, 1.4));
    s.desk.set({ cam: 1, orb: { blink: blinkPair(gt), look: lerp(0, 0.35, up), lookY: lerp(0, -0.9, up), scale: lerp(0.94, 1, inP) } });
    s.cap.update(t);
    css(s.black, { opacity: ease.inOutCubic(seg(t, 2.5, 3.0)) });
  },
};
