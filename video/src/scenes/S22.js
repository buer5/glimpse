// S22 (46–48): typing "/" opens the slash menu, a 1:1 replica of commands.png; the selection walks
// down the list while the right zone counts the commands up to 30+ (31 in slashCommands.ts).
import { el, css, seg, ease, lerp, FPS } from '../lib/core.js';
import { createCaption } from '../lib/caption.js';
import { createPanelStage, updatePanelStage } from './_g5-drop.js';

const ROWS = [
  ['/help', '', '列出所有命令'],
  ['/clear', '', '开始新对话'],
  ['/compact', '', '把当前对话压缩成摘要，后面的请求更省 token'],
  ['/goal', '<要达成的条件 | clear>', '设定目标：Agent 持续工作直到达成'],
  ['/plan', '<任务>', '切到 Plan 模式：先调研出计划，再逐步审批执行'],
  ['/subagents', '[任务]', '用子代理并行调研：各自查、只回传结论，省…'],
  ['/detail', '', '看上一次答复的详细版本：只显示这一次，不记进对话'],
  ['/btw', '<问题>', '顺口问一句：不打断当前任务，也不记进对话'],
  ['/context', '', '看看这段对话占了多少上下文'],
];
// selection: local time → row index (every 15 frames), 1.75 jumps back to /goal
const SEL = [[0.25, 0], [0.5, 1], [0.75, 2], [1.0, 3], [1.25, 4], [1.5, 5], [1.75, 3]];
const MENU_AT = 0.25;

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const ps = createPanelStage(root);
    const { panel } = ps;

    // menu above the composer (panel coordinates: composer top ≈ 506)
    const menu = el('div', {
      style: {
        position: 'absolute', left: 12, right: 12, bottom: 34 + 84 + 6 - 4.6, padding: 4, borderRadius: 10,
        background: '#18181a', border: '1px solid rgba(255,255,255,0.09)', boxShadow: '0 8px 24px rgba(0,0,0,0.18)',
        transformOrigin: '100% 100%', zIndex: 5,
      },
    }, panel.root);
    el('div', { text: '命令 · ↑↓ 选择 · Enter 执行', style: { fontSize: 11, color: '#8E8E98', padding: '4px 8px 6px' } }, menu);
    const rows = ROWS.map(([cmd, args, desc]) => {
      const row = el('div', {
        style: { display: 'flex', alignItems: 'baseline', gap: 7, padding: '6.5px 8px', borderRadius: 6, whiteSpace: 'nowrap', overflow: 'hidden' },
      }, menu);
      el('span', { text: cmd, style: { fontFamily: 'var(--ui-mono)', fontWeight: 700, fontSize: 13, color: '#F4F4F5' } }, row);
      if (args) el('span', { text: args, style: { fontFamily: 'var(--ui-mono)', fontSize: 11.5, color: '#8E8E98' } }, row);
      el('span', { text: desc, style: { fontSize: 12, color: '#C4C4CC', overflow: 'hidden', textOverflow: 'ellipsis' } }, row);
      return row;
    });

    // top zone under the caption: odometer 00 → 30, then a blue "+"
    const big = el('div', {
      cls: 'mono',
      style: { position: 'absolute', left: 72, top: 352, fontSize: 210, fontWeight: 700, lineHeight: 1, color: '#F4F4F5', letterSpacing: '-0.04em', display: 'flex' },
    }, root);
    const num = el('span', { text: '00' }, big);
    const plus = el('span', { text: '+', style: { color: '#3B82F6', display: 'inline-block', transformOrigin: '30% 60%' } }, big);
    const label = el('div', { cls: 'mono', text: 'slash commands', style: { position: 'absolute', left: 480, top: 510, fontSize: 28, color: '#8E8E98', letterSpacing: '0.06em' } }, root);

    const cap = createCaption(root, { zh: '敲个 [/]，它就上岗', en: '30+ SLASH COMMANDS.', baseline: 290, inAt: 0 });
    return { ps, menu, rows, num, plus, label, cap };
  },
  update(t, ctx, s) {
    const { panel } = s.ps;
    // panel holds the finished session from S18; the slash is typed at 0.25
    updatePanelStage(s.ps, 40);
    const open = ease.ui(seg(t, -0.02, 0.16));
    css(panel.root, { opacity: open, transform: `translateY(${lerp(8, 0, open)}px)` });
    panel.update(40, { composer: t >= MENU_AT ? '/' : '', caretOn: Math.floor(t * 2) % 2 === 0 });

    const m = ease.ui(seg(t, MENU_AT, MENU_AT + 0.16));
    css(s.menu, { opacity: m, transform: `translateY(${lerp(4, 0, m)}px) scale(${lerp(0.96, 1, m)})`, display: t < MENU_AT ? 'none' : 'block' });
    let sel = -1;
    for (const [at, i] of SEL) if (t >= at) sel = i;
    const flash = t >= 1.75 ? 1 - seg(t, 1.75, 1.95) : 0;
    s.rows.forEach((r, i) => css(r, { background: i === sel ? (flash > 0 ? `rgba(59,130,246,${0.16 + 0.3 * flash})` : '#1d293e') : 'transparent' }));

    // 00 → 30 over 0.25–1.25 (32nd-note steps), "+" pops at 1.25
    const p = seg(t, 0.25, 1.25);
    const n = Math.round(ease.outCubic(p) * 30);
    s.num.textContent = String(n).padStart(2, '0');
    const pp = seg(t, 1.25, 1.25 + 8 / FPS);
    css(s.plus, { opacity: t >= 1.25 ? 1 : 0, transform: `scale(${lerp(1.3, 1, ease.outBack(pp))})` });
    css(s.label, { opacity: ease.ui(seg(t, 0.25, 0.55)) });
    s.cap.update(t);
  },
};
