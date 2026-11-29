// S20 (42–44): the fix, made visible. The activity row opens to its tool lines, the edit opens as a
// red/green diff (DiffView), then the camera settles on the ChangesCard and a pointer comes to rest
// on 撤销.
import { el, css, seg, ease, lerp, FPS } from '../lib/core.js';
import { createCaption } from '../lib/caption.js';
import { updatePanelStage } from './_g5-drop.js';
import { clippedPanel, frame, mixFrame, applyCam, screenPoint, localRect, pointer, icon, COL } from './_g7-more.js';

const OPEN_GROUP = 0.15;
const OPEN_DIFF = 0.45;
const GLIDE = [0.95, 1.3];
const HOVER = 1.4;
const glide = ease.bezier(0.65, 0, 0.35, 1);

/** ToolLine: icon, verb, mono summary, chevron (11.5px secondary). */
function toolLine(parent, ic, verb, target) {
  const row = el('div', { style: { padding: '2px 0', display: 'flex', alignItems: 'center', gap: 6, fontSize: 11.5, color: COL.text2 } }, parent);
  el('span', { html: icon(ic, 12, COL.muted, 2) }, row);
  el('span', { text: verb }, row);
  el('span', { text: target, style: { fontFamily: 'var(--ui-mono)', fontSize: 11, color: COL.muted } }, row);
  const chev = el('span', { html: icon('chevron-right', 12, COL.muted, 2), style: { display: 'flex' } }, row);
  return { row, chev };
}

/** DiffView line: removed in danger tones, added in success tones, prefix at 60%. */
function diffLine(parent, sign, text) {
  const removed = sign === '-';
  const line = el('div', {
    style: {
      padding: '0 8px', whiteSpace: 'pre', background: removed ? 'rgba(255,153,164,0.12)' : 'rgba(108,203,143,0.12)',
      color: removed ? COL.danger : COL.success,
    },
  }, parent);
  el('span', { text: sign, style: { opacity: 0.6, marginRight: 6 } }, line);
  el('span', { text }, line);
  return line;
}

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const { ps } = clippedPanel(root);
    const step = ps.panel.items[4]; // 读取了 1 个文件，写入了 1 个文件
    const stepChev = step.wrap.lastElementChild;
    css(stepChev, { display: 'flex' });

    // Expanded activity group (pt-1, space-y-0.5) at the avatar indent, then the edit's diff.
    const group = el('div', { style: { height: 0, overflow: 'hidden', paddingLeft: 29 } });
    step.wrap.after(group);
    const box = el('div', { style: { paddingTop: 2, paddingBottom: 6 } }, group);
    toolLine(box, 'file-text', '读取', 'config.json');
    const edit = toolLine(box, 'pencil', '修改', 'config.json');
    const diffBox = el('div', { style: { height: 0, overflow: 'hidden' } }, box);
    const diff = el('div', {
      style: {
        marginLeft: 18, marginTop: 2, marginBottom: 4, borderRadius: 6, border: `1px solid ${COL.hair}`, overflow: 'hidden',
        fontFamily: 'var(--ui-mono)', fontSize: 10.5, lineHeight: 1.625,
      },
    }, diffBox);
    const lines = [diffLine(diff, '-', '  "timeout_ms": 500,'), diffLine(diff, '+', '  "timeout_ms": 5000,')];

    const card = ps.panel.items.find((it) => it.type === 'changes');
    const ptr = pointer(root);
    const cap1 = createCaption(root, { zh: '改了哪，[一眼看清]', baseline: 340, inAt: 0 });
    const cap2 = createCaption(root, { zh: '不满意，[一键撤销]', en: 'SEE EVERY CHANGE. UNDO IN ONE CLICK.', inAt: GLIDE[0] });
    return { ps, step, stepChev, group, box, edit, diffBox, diff, lines, card, ptr, cap1, cap2 };
  },

  ready(ctx, s) {
    updatePanelStage(s.ps, 40);
    s.hGroup = s.box.offsetHeight;
    s.hDiff = s.diff.offsetHeight + 6;
    // Rest layout (group closed): the diff region and the card, shifted by what opens above them.
    const stepR = localRect(s.ps, s.step.wrap);
    const cardR = localRect(s.ps, s.card.wrap);
    const undoR = localRect(s.ps, s.card.undo);
    s.camA = frame(1.55, { x: 210, y: stepR.y + (s.hGroup + s.hDiff) / 2 }, { x: 540, y: 1180 });
    const shift = s.hGroup + s.hDiff;
    s.camB = frame(1.8, { x: 250, y: cardR.y + shift + cardR.h / 2 }, { x: 540, y: 1190 });
    s.undoAt = { x: undoR.x + undoR.w / 2, y: undoR.y + shift + undoR.h / 2 };
  },

  update(t, ctx, s) {
    updatePanelStage(s.ps, 40);
    const g = ease.ui(seg(t, OPEN_GROUP, OPEN_GROUP + 0.2));
    const d = ease.ui(seg(t, OPEN_DIFF, OPEN_DIFF + 0.2));
    css(s.group, { height: (s.hGroup + s.hDiff * d) * g });
    css(s.diffBox, { height: s.hDiff * d });
    css(s.stepChev, { transform: `rotate(${90 * g}deg)` });
    css(s.edit.chev, { transform: `rotate(${90 * d}deg)` });
    // The two changed lines pulse once as they land.
    const pulse = Math.max(0, 1 - seg(t, OPEN_DIFF + 0.2, OPEN_DIFF + 0.6));
    s.lines.forEach((l, i) => css(l, { filter: `brightness(${(1 + 0.6 * pulse * (t >= OPEN_DIFF + 0.2 + i * 4 / FPS ? 1 : 0)).toFixed(3)})` }));

    // Camera: a slow push on the diff, then a glide down to the ChangesCard.
    const camA = { ...s.camA, k: s.camA.k * lerp(0.96, 1, ease.ui(seg(t, 0, 0.6))) };
    const c = mixFrame(camA, s.camB, glide(seg(t, GLIDE[0], GLIDE[1])));
    applyCam(s.ps, c);

    // Pointer: in from the lower right, comes to rest on 撤销; the button takes its hover state.
    const u = screenPoint(c, s.undoAt.x, s.undoAt.y);
    const pp = ease.ui(seg(t, 1.0, HOVER));
    const px = lerp(u.x + 260, u.x - 6, pp);
    const py = lerp(u.y + 420, u.y - 4, pp);
    s.ptr.set(px, py, t >= 1.0 ? Math.min(1, (t - 1.0) * 8) : 0);
    const hov = ease.ui(seg(t, HOVER, HOVER + 0.12));
    css(s.card.undo, { background: `rgba(255,255,255,${(0.08 * hov).toFixed(3)})`, color: hov > 0.5 ? COL.text : COL.text2, boxShadow: hov > 0 ? `0 0 0 ${(1.5 * hov).toFixed(2)}px rgba(59,130,246,${(0.9 * hov).toFixed(3)})` : 'none' });

    s.cap1.update(t);
    s.cap2.update(t);
  },
};
