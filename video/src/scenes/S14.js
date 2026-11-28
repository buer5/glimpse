// S14 (29.0–31.5): panel stage P. The panel opens with the app's flyout motion (180ms, 8px × 1.5 → 0),
// Agents on, sync.log attached in the composer, the night empty state (夜深了 before 05:00).
// 29.25–30.583 the prompt types at 4 frames a character; 31.0 send: button press, the list switches to
// the user bubble (ui-pop) and the composer goes to its running state.
import { el, css, seg, ease, lerp } from '../lib/core.js';
import { createPanel, PANEL_STAGE } from '../lib/panel.js';
import { createCaption } from '../lib/caption.js';
import { createOrb } from '../lib/orb.js';
import { icon } from '../lib/icons.js';
import { glyph } from './_g4night.js';

const PROMPT = '同步老是失败，帮我看看日志找出原因并修好';
const TYPE_AT = 0.25; // 29.250
const PER_CHAR = 4 / 60;
const SEND_AT = 2.0; // 31.000
const open = ease.bezier(0.16, 1, 0.3, 1);
const C = { text: '#F4F4F5', text2: '#C4C4CC', muted: '#8E8E98', accent: '#3B82F6', hair: 'rgba(255,255,255,0.09)', surface: 'rgba(255,255,255,0.06)' };
const STARTERS = [
  { icon: icon('scan-eye', 16, C.accent, 1.75), title: '扫一眼屏幕', desc: '看看当前窗口有什么值得注意' },
  { icon: glyph('triangle-alert', 16, C.text2), title: '解释当前报错', desc: '定位原因并给出修复步骤' },
  { icon: icon('book-open', 16, C.text2, 1.75), title: '总结当前内容', desc: '提炼窗口里的核心要点' },
  { icon: glyph('list', 16, C.text2), title: '整理待办事项', desc: '根据上下文梳理下一步' },
];

/** ChatTab empty state (Agents on, key configured), laid out like the app: px-5 pt-6, 2×2 starter cards. */
function emptyState(list) {
  const root = el('div', { style: { position: 'absolute', inset: 0, padding: '16px 20px 14px', display: 'flex', flexDirection: 'column' } }, list);
  const top = el('div', { style: { flex: 1 } }, root);
  const av = el('div', { style: { position: 'relative', width: 40, height: 40 } }, top);
  const orb = createOrb(av, { size: 40 });
  orb.set({ x: 20, y: 20, cloud: 1, shadow: 0 });
  // The panel avatar draws the cloud without an outline.
  orb.root.querySelector('svg path').setAttribute('stroke', 'none');
  el('div', { text: '夜深了', style: { marginTop: 16, fontSize: 22, fontWeight: 600, letterSpacing: '-0.025em', lineHeight: 1.45, color: C.text } }, top);
  el('div', { text: '有什么可以帮你？', style: { marginTop: 4, fontSize: 14, lineHeight: 1.5, color: C.text2 } }, top);
  const grid = el('div', { style: { marginTop: 20, display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 } }, top);
  for (const s of STARTERS) {
    const card = el('div', { style: { display: 'flex', flexDirection: 'column', alignItems: 'flex-start', gap: 2, padding: 12, borderRadius: 12, border: `1px solid ${C.hair}`, background: C.surface } }, grid);
    el('span', { html: s.icon, style: { marginBottom: 6 } }, card);
    el('span', { text: s.title, style: { fontSize: 12.5, fontWeight: 600, color: C.text, lineHeight: 1.5 } }, card);
    el('span', { text: s.desc, style: { fontSize: 11, lineHeight: 1.45, color: C.muted } }, card);
  }
  el('div', { text: '双击角落小球扫屏 · 把文件拖到小球上投喂 · 截图用完即删', style: { marginTop: 18, fontSize: 11, lineHeight: 1.625, color: C.muted } }, root);
  return root;
}

/** Attachments row inside the composer, above the text (Attachments.tsx: 36px tile, name, path). */
function attachment(composer) {
  const row = el('div', { style: { position: 'absolute', left: 12, right: 12, top: 12, height: 36, display: 'flex', alignItems: 'center', gap: 10 } }, composer);
  el('span', {
    html: glyph('file', 16, C.text2),
    style: { width: 36, height: 36, flexShrink: 0, borderRadius: 8, background: 'rgba(255,255,255,0.08)', display: 'flex', alignItems: 'center', justifyContent: 'center' },
  }, row);
  const names = el('span', { style: { display: 'flex', flexDirection: 'column', minWidth: 0 } }, row);
  el('span', { text: 'sync.log', style: { fontSize: 12, lineHeight: 1.45, color: C.text } }, names);
  el('span', { text: 'D:\\sync\\logs\\sync.log', style: { fontSize: 10.5, lineHeight: 1.45, color: C.muted, fontFamily: 'var(--mono)' } }, names);
  return row;
}

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const rise = el('div', { style: { position: 'absolute', inset: 0 } }, root);
    const stage = el('div', {
      style: { position: 'absolute', left: PANEL_STAGE.x, top: PANEL_STAGE.y, width: 420, height: 620, transform: `scale(${PANEL_STAGE.scale})`, transformOrigin: '0 0' },
    }, rise);
    const panel = createPanel(stage, { agents: true, footer: false, script: [{ at: SEND_AT, type: 'user', text: PROMPT }] });
    const empty = emptyState(panel.list);
    const att = attachment(panel.composer);
    // Send button holds both faces: arrow (idle) and the filled stop square shown while the Agent runs.
    panel.send.innerHTML = '';
    const arrow = el('span', { html: icon('arrow-up', 16, '#ffffff', 2.2) }, panel.send);
    const stop = el('span', { html: glyph('square', 14, '#ffffff', 1.75, '#ffffff'), style: { display: 'none' } }, panel.send);

    const cap = createCaption(root, { zh: '你说一句——', en: 'JUST SAY IT.', layout: 'R', size: 120, inAt: TYPE_AT });
    // A lighter dash so the punctuation does not read as another 一 at weight 900.
    for (const c of cap.chars.slice(-2)) css(c, { fontWeight: 400 });
    return { rise, panel, empty, att, arrow, stop, cap };
  },

  update(t, ctx, s) {
    const { panel } = s;
    // win-flyout-open: opacity 0→1, translateY 8px→0 (×1.5 on stage), 180ms cubic-bezier(0.16,1,0.3,1).
    // Starts one frame before the cut so the cut frame already shows the panel lifting.
    const o = open(seg(t + 1 / 60, 0, 0.18));
    css(s.rise, { opacity: o, transform: `translateY(${lerp(12, 0, o)}px)` });

    const sent = t >= SEND_AT;
    const n = Math.min([...PROMPT].length, Math.floor((t - TYPE_AT) / PER_CHAR + 1e-6));
    const draft = !sent && n > 0 ? [...PROMPT].slice(0, n).join('') : '';
    panel.update(t, { composer: draft, caretOn: draft !== '', agentsOn: true });

    // Composer: focused (accent 55% border); with the attachment it grows by its 48px row.
    css(panel.composer, { borderColor: 'rgba(59,130,246,0.55)', height: sent ? 84 : 132 });
    css(panel.input, { top: sent ? 13 : 61 });
    css(panel.list, { bottom: sent ? 132 : 180 });
    css(s.att, { display: sent ? 'none' : 'flex' });
    css(s.empty, { display: sent ? 'none' : 'flex' });

    // ui-pop for the user bubble: 180ms, up 4px, fade in.
    const bubble = panel.items[0].wrap;
    const p = ease.ui(seg(t, SEND_AT, SEND_AT + 0.18));
    css(bubble, { opacity: p, transform: `translateY(${lerp(4, 0, p)}px)` });

    // Send: press to 0.94 and back over 120ms; the Agent is now running, so the button is the stop key.
    const press = t < SEND_AT ? 1 : t < SEND_AT + 0.04 ? lerp(1, 0.94, ease.outCubic(seg(t, SEND_AT, SEND_AT + 0.04))) : lerp(0.94, 1, ease.ui(seg(t, SEND_AT + 0.04, SEND_AT + 0.12)));
    css(panel.send, { transform: `scale(${press})`, ...(sent ? { background: C.accent, opacity: 1 } : {}) });
    css(s.arrow, { display: sent ? 'none' : 'block' });
    css(s.stop, { display: sent ? 'block' : 'none' });
    if (sent) panel.inputText.textContent = '补充或纠正，Agent 下一步就会看到…';

    s.cap.update(t);
  },
};
