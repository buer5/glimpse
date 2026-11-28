// S13 (27.5–29.0): same stage as S12, camera pushes in on the terminal (1 → 1.06). Lines 7/12 … 12/12;
// at 28.75 the wall freezes and drops to 40% except the last line.
import { css, seg, ease, lerp } from '../lib/core.js';
import { createCaption } from '../lib/caption.js';
import { createNightDesk } from './_g4night.js';

const camCurve = ease.bezier(0.65, 0, 0.35, 1);

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const desk = createNightDesk(root);
    const cap = createCaption(root, { zh: '第 <12|#FF99A4> 次超时', en: 'TIMEOUT #12', layout: 'C', inAt: 0 });
    return { desk, cap };
  },
  update(t, ctx, s, T) {
    s.desk.update(T, { scale: lerp(1, 1.06, camCurve(seg(t, 0, ctx.dur))) });
    s.cap.update(t);
  },
};
