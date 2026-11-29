// S24 (46–47.5): memory. /remember is typed (the slash menu narrows to it), Enter, and the notice
// 「记住了：…」 lands in the chat; from now on every answer takes it into account.
import { css, seg, ease, lerp, frameOf } from '../lib/core.js';
import { createCaption } from '../lib/caption.js';
import { updatePanelStage } from './_g5-drop.js';
import { clippedPanel, frame, applyCam, localRect, slashMenu } from './_g7-more.js';

const T0 = 46;
const CMD = [...'/remember 改配置前先备份一份'];
const ENTER = 0.75;
const FACT = '改配置前先备份一份';

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const { ps } = clippedPanel(root, [{ at: T0 + ENTER + 0.02, type: 'notice', text: `记住了：${FACT}` }]);
    const menu = slashMenu(ps.panel.root, '/remember', '<一条事实>', '记进记忆本，以后每次回答都会参考');
    const notice = ps.panel.items[ps.panel.items.length - 1];
    const cap = createCaption(root, { lines: ['说一次，', '它就[记住]'], en: 'IT REMEMBERS.', fact: '/remember · 记忆本 · 之后每次回答都参考', factAt: ENTER });
    return { ps, menu, notice, cap };
  },

  ready(ctx, s) {
    updatePanelStage(s.ps, T0 + 1);
    const n = localRect(s.ps, s.notice.wrap);
    // Scroll the list so the notice sits just above the composer (list bottom = 620 − 132).
    s.scroll = Math.max(0, n.y + n.h + 10 - (620 - 132));
    s.cam = frame(1.55, { x: 210, y: 440 }, { x: 540, y: 1200 });
  },

  update(t, ctx, s, g) {
    const n = Math.min(CMD.length, Math.floor(frameOf(t) / 2) + 1);
    const draft = t < ENTER ? CMD.slice(0, n).join('') : '';
    const sc = s.scroll * ease.ui(seg(t, ENTER, ENTER + 0.25));
    updatePanelStage(s.ps, g, { composer: draft, caretOn: t < ENTER, scroll: sc });
    css(s.ps.panel.composer, { borderColor: 'rgba(59,130,246,0.55)' });
    s.menu.set(/^\/\S+$/.test(draft) ? ease.ui(seg(t, 2 / 60, 2 / 60 + 0.12)) : null);
    applyCam(s.ps, { ...s.cam, k: s.cam.k * lerp(0.95, 1, ease.ui(seg(t, 0, 0.6))) });
    s.cap.update(t);
  },
};
