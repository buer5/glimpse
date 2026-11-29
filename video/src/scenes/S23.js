// S23 (49.5–52): a reminder. /remind 09:30 is typed and confirmed in the chat; the night runs out on
// the HUD (03:16 → 09:30), and at 09:30 the corner orb hops and shows the HOOK phrase 「提醒 · 看同步结果」.
import { el, css, seg, ease, lerp, frameOf, FPS } from '../lib/core.js';
import { createCaption } from '../lib/caption.js';
import { createDesk, DESK } from '../lib/desk.js';
import { createBubble } from '../lib/surface.js';
import { createRing } from '../lib/fxkit.js';
import { updatePanelStage } from './_g5-drop.js';
import { chatHop } from './_g3-day2.js';
import { clippedPanel, frame, applyCam, localRect, slashMenu } from './_g7-more.js';

const T0 = 49.5;
const CMD = [...'/remind 09:30 看同步结果'];
const ENTER = 0.7;
const AWAY = [0.8, 1.05]; // panel drops away, the desk comes up
const RING = 1.25; // 09:30 on the HUD
const ORB = DESK.orbK;

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const desk = createDesk(root, { orbSize: 300 });
    css(desk.root, { zIndex: 1 });
    const fx = el('div', { style: { position: 'absolute', inset: 0, zIndex: 35, pointerEvents: 'none' } }, root);
    const rings = [0, 1].map(() => createRing(fx, { color: '#3B82F6', width: 2 }));
    const bubble = createBubble(root, { text: '提醒 · 看同步结果', x: ORB.x + 140 + 24, y: ORB.y + 50, k: 3.4 });
    css(bubble.root, { zIndex: 40 });

    const panelLayer = el('div', { style: { position: 'absolute', inset: 0, zIndex: 20 } }, root);
    const { ps } = clippedPanel(panelLayer, [{ at: T0 + ENTER + 0.02, type: 'notice', text: '已设提醒 · 今天 09:30 · 看同步结果' }]);
    const menu = slashMenu(ps.panel.root, '/remind', '<时间> <内容> | clear', '到点在角落提醒你，例如 /remind 30m 喝水');
    const notice = ps.panel.items[ps.panel.items.length - 1];

    const cap1 = createCaption(root, { zh: '定个提醒，', baseline: 340, inAt: 0 });
    const cap2 = createCaption(root, { zh: '到点它[叫你]', en: 'ON TIME, IN THE CORNER.', fact: '/remind · 也可以直接说「半小时后提醒我」', inAt: RING, factAt: RING + 0.35 });
    return { desk, rings, bubble, panelLayer, ps, menu, notice, cap1, cap2 };
  },

  ready(ctx, s) {
    updatePanelStage(s.ps, T0 + 1);
    const n = localRect(s.ps, s.notice.wrap);
    s.scroll = Math.max(0, n.y + n.h + 10 - (620 - 132));
    s.cam = frame(1.55, { x: 210, y: 440 }, { x: 540, y: 1200 });
  },

  update(t, ctx, s, g) {
    // ---- chat: type, Enter, the confirmation notice
    const n = Math.min(CMD.length, Math.floor(frameOf(t) / 2) + 1);
    const draft = t < ENTER ? CMD.slice(0, n).join('') : '';
    updatePanelStage(s.ps, g, { composer: draft, caretOn: t < ENTER, scroll: s.scroll * ease.ui(seg(t, ENTER, ENTER + 0.2)) });
    css(s.ps.panel.composer, { borderColor: 'rgba(59,130,246,0.55)' });
    s.menu.set(/^\/\S+$/.test(draft) ? ease.ui(seg(t, 2 / 60, 2 / 60 + 0.12)) : null);
    applyCam(s.ps, s.cam);
    const away = ease.inCubic(seg(t, AWAY[0], AWAY[1]));
    css(s.panelLayer, { display: away >= 1 ? 'none' : 'block', opacity: 1 - away, transform: `translateY(${(260 * away).toFixed(2)}px)` });

    // ---- the corner at 09:30: the orb waits, then hops and shows the reminder
    const up = ease.ui(seg(t, AWAY[0] + 0.1, AWAY[1] + 0.1));
    const hop = chatHop(t, RING, 34);
    const lookB = ease.outCubic(seg(t, RING, RING + 6 / FPS));
    s.desk.set({
      cam: 1,
      brightness: lerp(0.5, 1, up),
      orbScaleMul: hop.s * lerp(0.9, 1, up),
      orbOffset: [0, hop.dy],
      orb: { look: lerp(0, 1, lookB), lookY: lerp(-0.6, 0.3, lookB), chat: lookB, glow: 0.35 * (1 - seg(t, RING, RING + 0.6)) * (t >= RING ? 1 : 0) },
    });
    s.rings.forEach((r, i) => r.update(t, { at: RING + i * 0.25, x: ORB.x, y: ORB.y + hop.dy, r0: 150, r1: 520, dur: 0.6, peak: 0.8 }));
    s.bubble.update(t, { inAt: RING + 0.05, style: 'pop' });

    s.cap1.update(t);
    s.cap2.update(t);
  },
};
