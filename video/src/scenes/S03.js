// S03 · 5–6.5s. The desktop fades up (8 frames), the orb pops into its real seat bottom-left (5.250),
// then the camera pushes in on it to the corner close-up K (5.500–6.000) and it blinks (6.000).
// The eyes stay on the caption while the camera moves.
import { css, seg, kf, ease } from '../lib/core.js';
import { blinkPair } from '../lib/orb.js';
import { createDesk } from '../lib/desk.js';
import { createCaption } from '../lib/caption.js';
import { createHudTwin } from './_g1.js';

const POP = 5.25;
const PUSH = [5.5, 6.0];
const pushEase = ease.bezier(0.65, 0, 0.35, 1);
const GAZE = { x: 308, y: 420 }; // centre of the 「开机即在」 line

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const desk = createDesk(root, { orbSize: 240 });
    const cap = createCaption(root, {
      zh: '开机即在', en: 'STARTS WITH WINDOWS. STAYS QUIET.', fact: '静默自启 · 开机 30 秒内不弹气泡',
      layout: 'L', inAt: POP - 5, factAt: 5.75 - 5, outAt: 6.375 - 5,
    });
    const twin = createHudTwin(root);
    return { desk, cap, twin };
  },

  update(t, ctx, s, g) {
    css(s.desk.root, { opacity: ease.outQuad(seg(g, 5.0, 5.0 + 8 / 60)).toFixed(3) });
    const cam = pushEase(seg(g, PUSH[0], PUSH[1]));
    const pop = kf(g, [[POP, 0], [POP + 0.17, 1.08, ease.outCubic], [POP + 0.3, 1, ease.inOutQuad]]);
    const o = s.desk.orbScreen(cam);
    const dx = GAZE.x - o.x;
    const dy = GAZE.y - o.y;
    const len = Math.hypot(dx, dy) || 1;
    s.desk.set({
      cam,
      orb: { scale: pop, opacity: ease.outQuad(seg(g, POP, POP + 0.05)), look: (0.8 * dx) / len, lookY: (0.8 * dy) / len, blink: blinkPair(g) },
    });
    s.cap.update(t);
    // the HUD fades in over 4.8–5.1: hold its twin underneath until it is opaque
    s.twin.update(g, g < 5.1);
  },
};
