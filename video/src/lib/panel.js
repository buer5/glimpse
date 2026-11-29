// High-fidelity replica of the Glimpse panel (dark theme, 420×620 logical px, as in
// docs/screenshots/agent.png at 1.25× DPI), in the fonts Windows renders it with (Segoe UI,
// Microsoft YaHei UI, Cascadia Mono). Content appears on a timed script.
import { el, css, seg, ease, lerp, clamp } from './core.js';
import { icon } from './icons.js';
import { createOrb } from './orb.js';

const C = {
  bg: '#111112',
  hair: 'rgba(255,255,255,0.09)',
  text: '#f4f4f5',
  text2: '#c4c4cc',
  muted: '#8e8e98',
  userBubble: '#172337',
  chip: '#2e2e2f',
  composer: '#1f1f1f',
  blue: '#3b82f6',
  green: '#22c55e',
  menuBg: '#18181a',
  menuSel: '#1d293e',
  surface: '#1a1a1b',
  danger: '#ff99a4',
  success: '#6ccb8f',
};
export const PANEL_COL = C;

/** Inline markup: `code` → mono chip. Returns array of {kind:'text'|'code', text}. */
function parseInline(s) {
  const out = [];
  s.split(/(`[^`]+`)/).forEach((part) => {
    if (!part) return;
    if (part.startsWith('`')) out.push({ kind: 'code', text: part.slice(1, -1) });
    else out.push({ kind: 'text', text: part });
  });
  return out;
}

/** Build a line whose characters can be revealed one by one. Returns {node, chars:[span], chips:[{node, from}]} */
function richLine(parent, text, style) {
  const node = el('div', { style }, parent);
  const chars = [];
  const chips = [];
  for (const part of parseInline(text)) {
    if (part.kind === 'code') {
      const chip = el('span', {
        style: {
          fontFamily: 'var(--ui-mono)', fontSize: '0.9em', fontWeight: 600, background: C.chip, borderRadius: 5,
          padding: '1px 6px', margin: '0 3px', color: C.text, display: 'inline-block', lineHeight: 1.5,
        },
      }, node);
      chips.push({ node: chip, from: chars.length });
      for (const c of part.text) chars.push(el('span', { text: c }, chip));
    } else {
      for (const c of part.text) chars.push(el('span', { text: c }, node));
    }
  }
  return { node, chars, chips };
}

function revealChars(line, n) {
  line.chars.forEach((c, i) => css(c, { opacity: i < n ? 1 : 0 }));
  line.chips.forEach((ch) => css(ch.node, { opacity: n > ch.from ? 1 : 0 }));
}

/**
 * createPanel(parent, opts) → { root, update(t, state) }
 *  opts.agents: Agents mode on (blue pill, cloud avatars)   opts.script: timed items
 *  item types:
 *   {at, type:'user', text}                       right-aligned bubble
 *   {at, type:'say', text, cps?}                   assistant line (supports `code`); first 'say' gets the avatar
 *   {at, type:'step', text, open?}                 muted summary row with chevron
 *   {at, type:'tool', icon:'file-text'|'pencil'|'square-terminal'|'globe'|'search', verb, target}
 *   {at, type:'bullet', text, cps?}
 *   {at, type:'actions'}                           copy / thumbs-down / book icons
 *   {at, type:'gap', h}
 *   {at, type:'notice', text}                      12px secondary line at the avatar indent
 *   {at, type:'changes', files:[[kind, name, added, removed]]}   ChangesCard under the answer
 *  update(t, {composer, caret, footer, highlight}) — composer text typed by the caller.
 */
/** Panel stage P (9:16): 420×620 × 1.9 = 798×1178, centred, top at y 600 under the caption zone. */
export const PANEL_STAGE = { x: 141, y: 600, scale: 1.9 };

export function createPanel(parent, { agents = true, script = [], width = 420, height = 620, placeholder = '交给 Agent 做点什么... @ 引用文件 · / 命令', footerLeft = '正常扫描 · 轻量档 · 游戏抑制', footer = true } = {}) {
  const root = el('div', {
    style: {
      position: 'absolute', left: 0, top: 0, width, height, background: C.bg, borderRadius: 14,
      border: `1px solid ${C.hair}`, overflow: 'hidden', fontFamily: 'var(--ui)', color: C.text,
      boxShadow: '0 30px 80px rgba(0,0,0,0.55), 0 0 0 1px rgba(0,0,0,0.4)', transformOrigin: '0 0',
    },
  }, parent);

  // header
  const header = el('div', { style: { position: 'absolute', left: 0, right: 0, top: 0, height: 48, display: 'flex', alignItems: 'center', padding: '0 14px 0 16px', gap: 10 } }, root);
  el('div', { html: icon('menu', 18, C.text2, 2) }, header);
  el('div', { text: 'Glimpse', style: { fontSize: 15.5, fontWeight: 700, letterSpacing: '-0.01em', flex: 1 } }, header);
  const pill = el('div', {
    style: {
      display: 'flex', alignItems: 'center', gap: 6, height: 28, padding: '0 11px', borderRadius: 14,
      fontSize: 13, fontWeight: 600,
    },
  }, header);
  pill.innerHTML = `${icon('bot', 15, 'currentColor', 2)}<span>Agents</span>`;
  for (const name of ['plus', 'pin', 'x']) el('div', { html: icon(name, 17, C.text2, 2), style: { marginLeft: 8 } }, header);

  // message list
  const list = el('div', { style: { position: 'absolute', left: 0, right: 0, top: 56, bottom: 132, overflow: 'hidden' } }, root);
  const inner = el('div', { style: { position: 'absolute', left: 0, right: 0, top: 0, padding: '6px 16px 0 16px' } }, list);

  const items = [];
  let avatarDone = false;
  for (const it of script) {
    const wrap = el('div', { style: { position: 'relative', opacity: 0 } }, inner);
    const entry = { ...it, wrap };
    if (it.type === 'user') {
      css(wrap, { display: 'flex', justifyContent: 'flex-end', margin: '8px 0 22px' });
      el('div', {
        text: it.text,
        style: { maxWidth: '86%', padding: '9px 14px', borderRadius: '16px 16px 6px 16px', background: C.userBubble, fontSize: 13, lineHeight: 1.7, fontWeight: 500 },
      }, wrap);
    } else if (it.type === 'say' || it.type === 'bullet') {
      css(wrap, { paddingLeft: 30, margin: '0 0 6px' });
      if (it.type === 'say' && !avatarDone) {
        const av = el('div', { style: { position: 'absolute', left: -2, top: 1, width: 22, height: 22 } }, wrap);
        entry.avatar = createOrb(av, { size: 22 });
        entry.avatar.set({ x: 11, y: 11, cloud: agents ? 1 : 0, shadow: 0 });
        avatarDone = true;
      }
      const line = richLine(wrap, it.text, {
        fontSize: 13, lineHeight: 1.75, fontWeight: 500, color: C.text,
        paddingLeft: it.type === 'bullet' ? 22 : 0, position: 'relative',
      });
      if (it.type === 'bullet') el('div', { style: { position: 'absolute', left: 37, top: 10, width: 5, height: 5, borderRadius: 3, background: C.text2 } }, wrap);
      entry.line = line;
    } else if (it.type === 'step') {
      css(wrap, { paddingLeft: 30, margin: '0 0 7px', display: 'flex', alignItems: 'center', gap: 4, fontSize: 12, color: C.muted });
      el('span', { text: it.text }, wrap);
      el('span', { html: icon(it.open ? 'chevron-down' : 'chevron-right', 13, C.muted, 2) }, wrap);
    } else if (it.type === 'tool') {
      css(wrap, { paddingLeft: 30, margin: '0 0 7px', display: 'flex', alignItems: 'center', gap: 7, fontSize: 12, color: C.text2 });
      el('span', { html: icon(it.icon || 'file-text', 14, C.text2, 2) }, wrap);
      el('span', { text: it.verb, style: { fontWeight: 600 } }, wrap);
      el('span', { text: it.target, style: { fontFamily: 'var(--ui-mono)', color: C.muted, fontSize: 12 } }, wrap);
      el('span', { html: icon('chevron-right', 13, C.muted, 2) }, wrap);
    } else if (it.type === 'actions') {
      css(wrap, { paddingLeft: 30, margin: '6px 0 8px', display: 'flex', gap: 14 });
      for (const n of ['copy', 'thumbs-down', 'book-open']) el('span', { html: icon(n, 15, C.muted, 2) }, wrap);
    } else if (it.type === 'gap') {
      css(wrap, { height: it.h || 10 });
    } else if (it.type === 'notice') {
      css(wrap, { paddingLeft: 30, margin: '0 0 8px', fontSize: 12, lineHeight: 1.625, color: C.text2 });
      entry.line = richLine(wrap, it.text, {});
    } else if (it.type === 'changes') {
      // ChangesCard: ml-30, 10px radius, header row h-8 with 撤销, then one row per file.
      css(wrap, { marginLeft: 30, marginTop: 14, borderRadius: 10, border: `1px solid ${C.hair}`, background: C.surface, fontSize: 12 });
      const head = el('div', { style: { height: 32, padding: '0 12px', display: 'flex', alignItems: 'center', justifyContent: 'space-between', borderBottom: `1px solid ${C.hair}` } }, wrap);
      entry.title = el('span', { text: `这一轮改动了 ${it.files.length} 个文件`, style: { color: C.text2 } }, head);
      entry.undo = el('span', { text: '撤销', style: { height: 24, padding: '0 8px', borderRadius: 6, fontSize: 11.5, color: C.text2, display: 'flex', alignItems: 'center' } }, head);
      const body = el('div', { style: { padding: '4px 0' } }, wrap);
      entry.rows = it.files.map(([kind, name, add, rem]) => {
        const row = el('div', { style: { padding: '2px 12px', display: 'flex', alignItems: 'center', gap: 8 } }, body);
        el('span', { text: kind, style: { fontSize: 11, color: C.muted } }, row);
        el('span', { text: name, style: { flex: 1, fontFamily: 'var(--ui-mono)', fontSize: 11.5, fontWeight: 600 } }, row);
        const n = el('span', { style: { fontFamily: 'var(--ui-mono)', fontSize: 11 } }, row);
        if (add) el('span', { text: `+${add}`, style: { color: C.success } }, n);
        if (add && rem) n.append(' ');
        if (rem) el('span', { text: `−${rem}`, style: { color: C.danger } }, n);
        return row;
      });
    }
    items.push(entry);
  }

  // run bar (RunBar): above the composer while the agent works — pulse dot, what it is doing, ops · time
  const runBar = el('div', { style: { position: 'absolute', left: 20, right: 20, bottom: 34 + 84 + 6, height: 24, display: 'none', alignItems: 'center', gap: 8, fontSize: 11.5, color: C.muted } }, root);
  const runDot = el('span', { style: { width: 6, height: 6, borderRadius: 3, background: C.blue, flexShrink: 0 } }, runBar);
  const runDoing = el('span', { style: { flex: 1, color: C.text2, whiteSpace: 'nowrap', overflow: 'hidden' } }, runBar);
  const runCount = el('span', { style: { fontFamily: 'var(--ui-mono)', flexShrink: 0 } }, runBar);

  // composer
  const comp = el('div', {
    style: {
      position: 'absolute', left: 12, right: 12, bottom: 34, height: 84, borderRadius: 14, background: C.composer,
      border: `1px solid ${C.hair}`,
    },
  }, root);
  const input = el('div', { style: { position: 'absolute', left: 16, right: 16, top: 13, fontSize: 13.5, color: C.muted, whiteSpace: 'nowrap', overflow: 'hidden' } }, comp);
  const inputText = el('span', { text: placeholder }, input);
  const caret = el('span', { style: { display: 'inline-block', width: 1.5, height: 16, background: C.blue, verticalAlign: '-3px', marginLeft: 1, opacity: 0 } }, input);
  const bar = el('div', { style: { position: 'absolute', left: 14, right: 10, bottom: 9, height: 30, display: 'flex', alignItems: 'center', gap: 6, fontSize: 12.5 } }, comp);
  const agentsLbl = el('div', { style: { display: 'flex', alignItems: 'center', gap: 5, color: C.blue, fontWeight: 600, flex: 1 } }, bar);
  agentsLbl.innerHTML = `${icon('bot', 14, C.blue, 2)}<span>Agents</span>`;
  const think = el('div', { style: { display: 'flex', alignItems: 'center', gap: 4, color: C.text2, marginRight: 10 } }, bar);
  think.innerHTML = `${icon('brain', 14, C.text2, 2)}<span>思考</span>${icon('chevron-down', 12, C.muted, 2)}`;
  const mode = el('div', { style: { display: 'flex', alignItems: 'center', gap: 4, color: C.text2, marginRight: 8 } }, bar);
  mode.innerHTML = `${icon('zap', 14, C.green, 2)}<span>Auto</span>${icon('chevron-down', 12, C.muted, 2)}`;
  const send = el('div', { style: { width: 30, height: 30, borderRadius: 15, display: 'flex', alignItems: 'center', justifyContent: 'center' } }, bar);
  send.innerHTML = icon('arrow-up', 16, '#ffffff', 2.2);

  // footer
  const foot = el('div', { style: { position: 'absolute', left: 16, right: 16, bottom: 10, display: 'flex', justifyContent: 'space-between', fontSize: 11.5, color: C.muted } }, root);
  const footL = el('span', { text: footerLeft }, foot);
  el('span', { text: 'Shift+Enter 换行' }, foot);
  // The cut masks the status row with the panel colour (same treatment as the screenshot dissolve).
  if (!footer) css(foot, { visibility: 'hidden' });

  function update(t, state = {}) {
    const { composer = '', caretOn = false, scroll = 0, agentsOn = agents, running = false, run = null } = state;
    css(runBar, { display: run ? 'flex' : 'none' });
    if (run) {
      runDoing.textContent = run.doing;
      runCount.textContent = run.count;
      css(runDot, { opacity: 0.45 + 0.55 * (0.5 + 0.5 * Math.cos(t * Math.PI * 2)) });
    }
    css(pill, agentsOn ? { background: C.blue, color: '#fff' } : { background: 'transparent', color: C.text2 });
    css(agentsLbl, { opacity: agentsOn ? 1 : 0 });
    for (const it of items) {
      const p = ease.ui(seg(t, it.at, it.at + 0.28));
      css(it.wrap, { opacity: p, transform: `translateY(${lerp(6, 0, p)}px)` });
      if (it.line) {
        const total = it.line.chars.length;
        const n = it.cps ? Math.floor(Math.max(0, t - it.at) * it.cps) : t >= it.at ? total : 0;
        revealChars(it.line, n);
      }
      if (it.avatar) it.avatar.set({ x: 11, y: 11, cloud: agentsOn ? 1 : 0, shadow: 0, cursor: running ? Math.floor(t * 2) % 2 === 0 : true });
    }
    css(inner, { transform: `translateY(${-scroll}px)` });
    if (composer) {
      inputText.textContent = composer;
      css(input, { color: C.text });
    } else {
      inputText.textContent = placeholder;
      css(input, { color: C.muted });
    }
    css(caret, { opacity: caretOn ? 1 : 0 });
    css(send, { background: composer ? C.blue : '#2a3446', opacity: composer ? 1 : 0.75 });
  }
  update(0);
  return { root, update, setFooter: (s) => (footL.textContent = s), composer: comp, input, inputText, list, inner, header, pill, send, items, mode, runBar };
}
