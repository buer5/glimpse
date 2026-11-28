// Shared pieces for S19–S21: the /goal session panel on stage P (empty state, slash menu,
// goal bar, running turn), the Agent cloud's run timing, and Lucide glyphs missing from lib/icons.
import { el, css, attr, ease } from '../lib/core.js';
import { createPanel, PANEL_STAGE } from '../lib/panel.js';
import { createOrb } from '../lib/orb.js';
import { icon } from '../lib/icons.js';

export const COL = {
  text: '#F4F4F5',
  text2: '#C4C4CC',
  muted: '#8E8E98',
  accent: '#3B82F6',
  blue: '#2563EB',
  danger: '#FF99A4',
  ok: '#10B981',
  hair: 'rgba(255,255,255,0.09)',
  surface: 'rgba(28,28,31,0.94)',
  surfaceBorder: '1px solid rgba(255,255,255,0.1)',
  surfaceShadow: '0 16px 64px rgba(0,0,0,0.45)',
};

// Lucide (ISC) nodes taken from node_modules/lucide-react, for glyphs lib/icons.js does not carry.
const NODES = {
  folder: [['path', { d: 'M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z' }]],
  'circle-x': [['circle', { cx: 12, cy: 12, r: 10 }], ['path', { d: 'm15 9-6 6' }], ['path', { d: 'm9 9 6 6' }]],
  'triangle-alert': [['path', { d: 'm21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3' }], ['path', { d: 'M12 9v4' }], ['path', { d: 'M12 17h.01' }]],
  list: [['path', { d: 'M3 5h.01' }], ['path', { d: 'M3 12h.01' }], ['path', { d: 'M3 19h.01' }], ['path', { d: 'M8 5h13' }], ['path', { d: 'M8 12h13' }], ['path', { d: 'M8 19h13' }]],
  flag: [['path', { d: 'M4 22V4a1 1 0 0 1 .4-.8A6 6 0 0 1 8 2c3 0 5 2 7.333 2q2 0 3.067-.8A1 1 0 0 1 20 4v10a1 1 0 0 1-.4.8A6 6 0 0 1 16 16c-3 0-5-2-8-2a6 6 0 0 0-4 1.528' }]],
  check: [['path', { d: 'M20 6 9 17l-5-5' }]],
};

/** Lucide glyph as SVG markup; falls back to lib/icons.js for the names it has. Stroke 1.75 = the app's. */
export function glyph(name, size, color, sw = 1.75) {
  const node = NODES[name];
  if (!node) return icon(name, size, color, sw);
  const body = node.map(([tag, a]) => `<${tag} ${Object.entries(a).map(([k, v]) => `${k}="${v}"`).join(' ')}/>`).join('');
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="${color}" stroke-width="${sw}" stroke-linecap="round" stroke-linejoin="round" style="display:block">${body}</svg>`;
}

const cssInOut = ease.bezier(0.42, 0, 0.58, 1);

/** agent-turn (2.4 s ease-in-out, 0° → 14° → 0°); dt = seconds since the run state began. */
export function agentTurn(dt) {
  if (dt <= 0) return 0;
  const p = (dt % 2.4) / 2.4;
  return 14 * (p < 0.5 ? cssInOut(p * 2) : 1 - cssInOut(p * 2 - 1));
}

/** agent-cursor (1 s steps(1)): visible for the first half of every second of the run. */
export const cursorOn = (dt) => dt < 0 || dt % 1 < 0.5;

/** typing-bounce (1.2 s, dots delayed 0/150/300 ms): translateY 0 → -3px → 0, opacity 0.5 ↔ 1. */
function typingDot(T, i) {
  const p = ((((T - 0.15 * i) % 1.2) + 1.2) % 1.2) / 1.2;
  const k = p < 0.3 ? cssInOut(p / 0.3) : p < 0.6 ? 1 - cssInOut((p - 0.3) / 0.3) : 0;
  return { y: -3 * k, o: 0.5 + 0.5 * k };
}

/** Panel avatars drop the orb's shadow and the cloud's outline (AssistantAvatar). */
function avatarOrb(parent, size) {
  const orb = createOrb(parent, { size });
  attr(orb.root.querySelector('path'), 'stroke', 'none');
  return orb;
}

const STARTERS = [
  { icon: 'scan-eye', title: '扫一眼屏幕', desc: '看看当前窗口有什么值得注意', accent: true },
  { icon: 'triangle-alert', title: '解释当前报错', desc: '定位原因并给出修复步骤' },
  { icon: 'book-open', title: '总结当前内容', desc: '提炼窗口里的核心要点' },
  { icon: 'list', title: '整理待办事项', desc: '根据上下文梳理下一步' },
];
export const GOAL_TEXT = '所有测试通过';
const NOTICE = `目标已设定：${GOAL_TEXT}。接下来的 Agent 任务会一直做到它达成；发一条任务开始吧。`;
const USER_TASK = '用子代理分别查同步超时：代码、日志、文档';
/** Global time the running turn's avatar entered the run state (S20 and S21 share its clock). */
const RUN_FROM = 41.9;
const GROW = 26; // goal bar row added on top of the composer (AutoHeight)

/** Screen centre of the running turn's 20px avatar (panel-local (26, 195) on stage P). */
export const AVATAR_SCREEN = { x: PANEL_STAGE.x + 26 * PANEL_STAGE.scale, y: PANEL_STAGE.y + 195 * PANEL_STAGE.scale };

/**
 * The session these shots share, on stage P (420×620 × 1.5 at (150, 75)).
 *  empty:   new session — greeting empty state, /goal slash menu (S19)
 *  running: goal set, notice, a task sent, the Agent working (S20, and S21's closing panel)
 * update({opacity, dy, composer, caretOn, focus, menu, empty, notice, goal, grow, T}) — T = global seconds.
 */
export function createSessionPanel(parent, { empty = false, running = false } = {}) {
  const wrap = el('div', { style: { position: 'absolute', left: PANEL_STAGE.x, top: PANEL_STAGE.y, width: 420, height: 620, transformOrigin: '0 0' } }, parent);
  const panel = createPanel(wrap, { agents: true, script: [], footer: false, ...(running ? { placeholder: '补充或纠正，Agent 下一步就会看到…' } : {}) });
  const R = panel.root;

  // Empty state (ChatTab isEmpty): 40px avatar, greeting by hour (03:xx → 夜深了), 2×2 starters, hint.
  let emptyG = null;
  let emptyAvatar = null;
  if (empty) {
    emptyG = el('div', { style: { position: 'absolute', left: 0, top: 0, width: 420, height: 500 } }, R);
    const av = el('div', { style: { position: 'absolute', left: 20, top: 72, width: 40, height: 40 } }, emptyG);
    emptyAvatar = avatarOrb(av, 40);
    el('div', { text: '夜深了', style: { position: 'absolute', left: 20, top: 128, fontSize: 22, fontWeight: 600, letterSpacing: '-0.025em', lineHeight: '33px', color: COL.text } }, emptyG);
    el('div', { text: '有什么可以帮你？', style: { position: 'absolute', left: 20, top: 165, fontSize: 14, lineHeight: '21px', color: COL.text2 } }, emptyG);
    const grid = el('div', { style: { position: 'absolute', left: 20, top: 206, width: 380, display: 'flex', flexWrap: 'wrap', gap: 8 } }, emptyG);
    for (const c of STARTERS) {
      const card = el('div', {
        style: {
          width: 186, display: 'flex', flexDirection: 'column', alignItems: 'flex-start', gap: 2, padding: 12, borderRadius: 12,
          border: `1px solid ${COL.hair}`, background: 'rgba(255,255,255,0.06)',
        },
      }, grid);
      el('div', { html: glyph(c.icon, 16, c.accent ? COL.accent : COL.text2), style: { marginBottom: 6 } }, card);
      el('div', { text: c.title, style: { fontSize: 12.5, fontWeight: 600, lineHeight: 1.5, color: COL.text } }, card);
      el('div', { text: c.desc, style: { fontSize: 11, lineHeight: 1.45, color: COL.muted, whiteSpace: 'nowrap' } }, card);
    }
    el('div', { text: '双击角落小球扫屏 · 把文件拖到小球上投喂 · 截图用完即删', style: { position: 'absolute', left: 20, top: 464, fontSize: 11, lineHeight: 1.625, color: COL.muted } }, emptyG);
  }

  // Notice row the /goal command adds (pl 30px, 12px secondary, leading-relaxed).
  const notice = el('div', { text: NOTICE, style: { position: 'absolute', left: 46, top: 64, width: 358, fontSize: 12, lineHeight: 1.625, color: COL.text2 } }, R);

  // Running turn: user bubble, then PendingRow (20px run avatar + typing dots).
  let pendAvatar = null;
  let dots = [];
  if (running) {
    el('div', {
      text: USER_TASK,
      style: {
        position: 'absolute', right: 16, top: 123, maxWidth: 333, padding: '9px 14px', borderRadius: '16px 16px 6px 16px',
        background: '#172337', fontSize: 13, lineHeight: 1.7, fontWeight: 500, color: COL.text, whiteSpace: 'nowrap',
      },
    }, R);
    const pend = el('div', { style: { position: 'absolute', left: 16, top: 183, display: 'flex', alignItems: 'flex-start', gap: 10 } }, R);
    const pav = el('div', { style: { position: 'relative', width: 20, height: 20, marginTop: 2 } }, pend);
    pendAvatar = avatarOrb(pav, 20);
    const line = el('div', { style: { display: 'flex', alignItems: 'center', gap: 8, height: 20, fontSize: 12, color: COL.muted } }, pend);
    const dw = el('span', { style: { display: 'inline-flex', gap: 3 } }, line);
    dots = [0, 1, 2].map(() => el('i', { style: { display: 'block', width: 4, height: 4, borderRadius: 4, background: COL.muted } }, dw));
    el('span', { text: 'Agent 正在工作…' }, line);
    // Generating: the send button is the stop button (filled Lucide square).
    panel.send.innerHTML = '<svg width="14" height="14" viewBox="0 0 24 24" fill="#fff" stroke="#fff" stroke-width="1.75" stroke-linejoin="round" style="display:block"><rect x="3" y="3" width="18" height="18" rx="2"/></svg>';
  }

  // Goal bar inside the composer, above the text (ChatTab: 目标 in accent + goal + clear button).
  const goalBar = el('div', { style: { position: 'absolute', left: 14, right: 14, top: 10, height: 20, display: 'flex', alignItems: 'center', gap: 6, fontSize: 11.5, color: COL.text2 } }, panel.composer);
  el('span', { text: '目标', style: { color: COL.accent, fontWeight: 500, flexShrink: 0 } }, goalBar);
  el('span', { text: GOAL_TEXT, style: { flex: 1 } }, goalBar);
  el('span', { html: icon('x', 12, COL.muted, 1.75), style: { width: 20, height: 20, display: 'flex', alignItems: 'center', justifyContent: 'center' } }, goalBar);

  // Slash menu filtered to /goal (matchSlash while the draft is "/g" … "/goal").
  let menu = null;
  if (empty) {
    menu = el('div', {
      style: {
        position: 'absolute', left: 12, right: 12, bottom: 124, padding: 4, borderRadius: 10, border: `1px solid ${COL.hair}`,
        background: '#18181A', boxShadow: '0 8px 24px rgba(0,0,0,0.18)', transformOrigin: '100% 100%',
      },
    }, R);
    el('div', { text: '命令 · ↑↓ 选择 · Enter 执行', style: { padding: '2px 8px 4px', fontSize: 10.5, color: COL.muted } }, menu);
    const row = el('div', { style: { padding: '6px 8px', borderRadius: 6, display: 'flex', alignItems: 'baseline', gap: 8, background: '#1D293E', whiteSpace: 'nowrap', overflow: 'hidden' } }, menu);
    el('span', { text: '/goal', style: { fontFamily: 'var(--mono)', fontSize: 12, fontWeight: 700, color: COL.text, flexShrink: 0 } }, row);
    el('span', { text: '<要达成的条件 | clear>', style: { fontFamily: 'var(--mono)', fontSize: 10.5, color: COL.muted, flexShrink: 0 } }, row);
    el('span', { text: '设定目标：Agent 持续工作直到达成', style: { fontSize: 11.5, color: COL.text2, overflow: 'hidden', textOverflow: 'ellipsis', minWidth: 0 } }, row);
  }

  function update({ opacity = 1, dy = 0, composer = '', caretOn = false, focus = false, menu: mp = null, empty: showEmpty = false, notice: np = 1, goal = 1, grow = 1, T = 0 } = {}) {
    css(wrap, { display: opacity <= 0.001 ? 'none' : 'block', opacity, transform: `translateY(${dy}px) scale(${PANEL_STAGE.scale})` });
    panel.update(0, { composer, caretOn });
    css(panel.composer, { height: 84 + GROW * grow, borderColor: focus ? 'rgba(59,130,246,0.55)' : COL.hair });
    css(panel.input, { top: 13 + GROW * grow });
    css(goalBar, { display: goal > 0 ? 'flex' : 'none', opacity: goal, transform: `translateY(${4 * (1 - goal)}px)` });
    css(notice, { display: np > 0 ? 'block' : 'none', opacity: np, transform: `translateY(${4 * (1 - np)}px)` });
    if (emptyG) {
      css(emptyG, { display: showEmpty ? 'block' : 'none' });
      emptyAvatar.set({ x: 20, y: 20, cloud: 1, shadow: 0, cursor: true });
    }
    if (menu) {
      const p = mp ?? 0;
      css(menu, { display: mp == null ? 'none' : 'block', opacity: p, transform: `translateY(${4 * (1 - p)}px) scale(${0.96 + 0.04 * p})` });
    }
    if (running) {
      css(panel.send, { background: COL.accent, opacity: 1 });
      pendAvatar.set({ x: 10, y: 10, cloud: 1, shadow: 0, rotate: agentTurn(T - RUN_FROM), cursor: cursorOn(T - RUN_FROM) });
      dots.forEach((d, i) => {
        const k = typingDot(T, i);
        css(d, { opacity: k.o, transform: `translateY(${k.y}px)` });
      });
    }
  }
  update();
  return { wrap, panel, update };
}

/** orb-surface card in screen space. */
export function surfaceBox(parent, style = {}) {
  return el('div', {
    style: {
      position: 'absolute', background: COL.surface, border: COL.surfaceBorder, boxShadow: COL.surfaceShadow, color: COL.text, ...style,
    },
  }, parent);
}

/** Quadratic Bézier point. */
export function quad(a, c, b, p) {
  const u = 1 - p;
  return { x: u * u * a.x + 2 * u * p * c.x + p * p * b.x, y: u * u * a.y + 2 * u * p * c.y + p * p * b.y };
}
