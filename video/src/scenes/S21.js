// S21 (44–46): five permission modes. The composer's mode button opens its menu (AgentModeMenu,
// opening upward); the pointer walks Plan → 只读 → 默认 → Auto → Turbo, and Turbo asks first.
import { el, css, seg, ease, lerp, FPS } from '../lib/core.js';
import { createCaption } from '../lib/caption.js';
import { updatePanelStage } from './_g5-drop.js';
import { clippedPanel, frame, applyCam, screenPoint, localRect, pointer, icon, COL } from './_g7-more.js';

// src/panel/tabs/agentUi.tsx AGENT_MODES
const MODES = [
  ['Plan', '先调研出计划，每一步修改都问你', '#8b5cf6', 'list-checks'],
  ['只读', '只读取和查找，修改留给你来做', '#64748b', 'eye'],
  ['默认', '读取直接执行，修改和命令先问你', '#2563eb', 'shield-check'],
  ['Auto', '工作区内直接执行，危险命令先问你', '#10b981', 'zap'],
  ['Turbo', '所有操作直接执行', '#f97316', 'rocket'],
];
const CURRENT = 3;
const CLICK = 0.12;
const WALK = [0.4, 0.6, 0.8, 1.0, 1.2];
const PICK = 1.4;
const ELEVATED = '#1c1c1e';

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const { ps } = clippedPanel(root);
    const R = ps.panel.root;
    const chev = ps.panel.mode.lastElementChild;

    const menu = el('div', {
      style: {
        position: 'absolute', right: 60, bottom: 124, width: 236, padding: 4, borderRadius: 12, border: `1px solid ${COL.hair}`,
        background: ELEVATED, boxShadow: '0 8px 24px rgba(0,0,0,0.18)', transformOrigin: '100% 100%', zIndex: 6, display: 'none',
      },
    }, R);
    const list = el('div', {}, menu);
    const rows = MODES.map(([label, desc, color, ic], i) => {
      const row = el('div', { style: { padding: '6px 8px', borderRadius: 8, display: 'flex', alignItems: 'center', gap: 10 } }, list);
      const ico = el('span', { html: icon(ic, 16, color, 2), style: { display: 'flex', flexShrink: 0 } }, row);
      const txt = el('span', { style: { flex: 1, minWidth: 0 } }, row);
      el('span', { text: label, style: { display: 'block', fontSize: 12, fontWeight: 600, color: COL.text } }, txt);
      el('span', { text: desc, style: { display: 'block', fontSize: 10.5, lineHeight: 1.375, color: COL.muted } }, txt);
      if (i === CURRENT) el('span', { html: icon('check', 14, COL.text2, 2), style: { display: 'flex', flexShrink: 0 } }, row);
      return { row, ico };
    });
    // Turbo asks first: the menu swaps to the confirmation.
    const confirm = el('div', { style: { padding: 8, display: 'none' } }, menu);
    const head = el('div', { style: { display: 'flex', alignItems: 'center', gap: 6, fontSize: 12.5, fontWeight: 600, color: '#f97316' } }, confirm);
    head.innerHTML = `${icon('rocket', 16, '#f97316', 2)}<span>开启 Turbo？</span>`;
    el('div', { text: 'Agent 会直接执行所有操作，包括改写、删除文件和运行任意命令，工作区内外都一样。适合你完全信任的任务。', style: { marginTop: 6, fontSize: 11.5, lineHeight: 1.625, color: COL.text2 } }, confirm);
    const btns = el('div', { style: { marginTop: 10, display: 'flex', justifyContent: 'flex-end', gap: 6 } }, confirm);
    el('span', { text: '取消', style: { height: 28, padding: '0 12px', borderRadius: 14, fontSize: 12, color: COL.text2, display: 'flex', alignItems: 'center' } }, btns);
    el('span', { text: '开启 Turbo', style: { height: 28, padding: '0 12px', borderRadius: 14, fontSize: 12, fontWeight: 600, color: '#fff', background: '#f97316', display: 'flex', alignItems: 'center' } }, btns);

    const ptr = pointer(root);
    const cap = createCaption(root, { lines: ['放多少权，', '[你说了算]'], en: 'FIVE PERMISSION MODES.', fact: 'Plan · 只读 · 默认 · Auto · Turbo', factAt: 0.6 });
    return { ps, menu, list, rows, confirm, chev, ptr, cap };
  },

  ready(ctx, s) {
    updatePanelStage(s.ps, 40);
    css(s.menu, { display: 'block' });
    const m = localRect(s.ps, s.menu);
    s.rowAt = s.rows.map((r) => {
      const b = localRect(s.ps, r.row);
      return { x: b.x + b.w * 0.42, y: b.y + b.h / 2 };
    });
    const btn = localRect(s.ps, s.ps.panel.mode);
    s.btnAt = { x: btn.x + btn.w / 2, y: btn.y + btn.h / 2 };
    css(s.menu, { display: 'none' });
    s.cam = frame(1.75, { x: m.x + m.w / 2 - 20, y: m.y + m.h / 2 + 40 }, { x: 540, y: 1200 });
  },

  update(t, ctx, s) {
    updatePanelStage(s.ps, 40);
    const c = { ...s.cam, k: s.cam.k * lerp(0.94, 1, ease.ui(seg(t, 0, 0.5))) };
    applyCam(s.ps, c);

    // menu-pop: opacity, 4px, 0.96 → 1 over 150 ms
    const open = ease.ui(seg(t, CLICK, CLICK + 0.15));
    css(s.menu, { display: t >= CLICK ? 'block' : 'none', opacity: open, transform: `translateY(${4 * (1 - open)}px) scale(${0.96 + 0.04 * open})` });
    css(s.chev, { transform: `rotate(${180 * open}deg)` });
    const asked = t >= PICK;
    css(s.list, { display: asked ? 'none' : 'block' });
    css(s.confirm, { display: asked ? 'block' : 'none' });

    let hover = -1;
    WALK.forEach((at, i) => {
      if (t >= at) hover = i;
    });
    s.rows.forEach((r, i) => {
      const on = i === hover || (i === CURRENT && hover < 0);
      css(r.row, { background: on ? 'rgba(255,255,255,0.07)' : 'transparent' });
      const since = t - WALK[i];
      css(r.ico, { transform: `scale(${since >= 0 && since < 8 / FPS ? lerp(1.35, 1, ease.outCubic(since / (8 / FPS))) : 1})` });
    });

    // Pointer: clicks the mode button, then rides the rows.
    let target = s.btnAt;
    if (hover >= 0) target = s.rowAt[hover];
    const prev = hover > 0 ? s.rowAt[hover - 1] : s.btnAt;
    const since = hover >= 0 ? t - WALK[hover] : t;
    const mv = ease.ui(seg(since, 0, 0.12));
    const tip = { x: lerp(prev.x, target.x, hover >= 0 ? mv : 1), y: lerp(prev.y, target.y, hover >= 0 ? mv : 1) };
    const sp = screenPoint(c, tip.x, tip.y);
    const enter = ease.ui(seg(t, 0, CLICK));
    const press = (t >= CLICK - 0.04 && t < CLICK + 0.06) || (t >= PICK - 0.04 && t < PICK + 0.06) ? 1 : 0;
    s.ptr.set(sp.x + lerp(180, 0, enter), sp.y + lerp(220, 0, enter), asked ? 1 - seg(t, PICK + 0.2, PICK + 0.35) : enter, press);

    s.cap.update(t);
  },
};
