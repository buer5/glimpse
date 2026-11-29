// Shared pieces for S16–S18 (the drop): the agent's run-state motion, the panel stage with the
// agent.png conversation, rolling digit strips and the giant cloud's styling hooks.
import { el, css, attr, seg, ease, lerp, clamp, MONO_ADV } from '../lib/core.js';
import { createPanel, PANEL_STAGE } from '../lib/panel.js';

/** Run state starts half a beat after the drop and ends when the reply is complete. */
export const RUN_FROM = 32.5;
export const RUN_TO = 38.0;
const cssEaseInOut = ease.bezier(0.42, 0, 0.58, 1);
/** CSS `ease` (the >_ fade-in curve in the app). */
export const cssEase = ease.bezier(0.25, 0.1, 0.25, 1);
/** Camera / return-home curve from the design system. */
export const camEase = ease.bezier(0.65, 0, 0.35, 1);

/** agent-turn: 0° → 14° → 0°, 2.4 s, ease-in-out per half; eased back to 0 as the run ends. */
export function turn(gt) {
  if (gt < RUN_FROM || gt >= RUN_TO) return 0;
  const ph = ((gt - RUN_FROM) % 2.4) / 2.4;
  const r = ph < 0.5 ? 14 * cssEaseInOut(ph * 2) : 14 * (1 - cssEaseInOut(ph * 2 - 1));
  return r * (1 - ease.inOutQuad(seg(gt, RUN_TO - 0.25, RUN_TO)));
}

/** agent-cursor: 1 s steps(1); phased so the >_ is lit through the 34.0 match cut. */
export function cursorOn(gt) {
  if (gt < RUN_FROM || gt >= RUN_TO) return true;
  return Math.floor((gt - RUN_FROM) * 2) % 2 === 1;
}

/** Handles into an orb built by createOrb (children: glow, ring, body, morph, eyes). */
export function orbParts(orb) {
  const [, , body, morph, eyes] = orb.root.children;
  const face = morph.querySelector('g');
  // The app scales the prompt around (17,17) of the 34-unit box.
  css(face, { transformBox: 'view-box', transformOrigin: '17px 17px' });
  return { body, morph, eyes, face, path: morph.querySelector('path') };
}

/** Cloud stroke in 34-unit box space for a given on-screen stroke at a given display size. */
export const strokeUnits = (px, display) => px / (display / 34);
/** Display size the drop ends on (460 px, pushed in 2 % over the hold). */
export const DROP_D = 460;
export const PUSH = 1.02;
export const CLOUD_STROKE = strokeUnits(4, DROP_D);

export function setStroke(parts, units) {
  attr(parts.path, 'stroke-width', units.toFixed(4));
}

// ------------------------------------------------------------------ panel stage

/** The conversation exactly as docs/screenshots/agent.png shows it, in global seconds. */
export const SCRIPT = [
  { at: -10, type: 'user', text: '同步老是失败，帮我看看日志找出原因并修好' },
  { at: 34.5, type: 'say', text: '先找日志和配置。' },
  { at: 34.75, type: 'step', text: '查找了 2 次' },
  { at: 35.25, type: 'say', text: '超时都出在同步任务上，看一下配置。' },
  { at: 35.75, type: 'step', text: '读取了 1 个文件，写入了 1 个文件' },
  { at: 37.0, type: 'say', text: '原因：`config.json` 里同步超时只有 500ms，日志里 12 次 `timeout` 都来自同步任务。' },
  { at: 37.5, type: 'bullet', text: '`config.json`：`timeout_ms` 改为 5000' },
  { at: 37.75, type: 'say', text: '重启同步服务后生效；要看完整分析，输入 /detail。' },
  { at: 38.0, type: 'changes', files: [['修改', 'config.json', 1, 1]] },
];

/** RunBar while the agent works (global seconds → what it is doing, ops · elapsed). */
const RUN = [
  [34.5, '在想下一步', '0 个操作 · 1 秒'],
  [34.75, '正在搜索 timeout', '1 个操作 · 3 秒'],
  [35.0, '正在查找文件 config.*', '2 个操作 · 5 秒'],
  [35.75, '正在读取 config.json', '3 个操作 · 8 秒'],
  [36.25, '正在修改 config.json', '4 个操作 · 11 秒'],
  [37.0, '在想下一步', '4 个操作 · 14 秒'],
];
export function runState(gt) {
  if (gt < RUN[0][0] || gt >= RUN_TO) return null;
  let r = RUN[0];
  for (const k of RUN) if (gt >= k[0]) r = k;
  return { doing: r[1], count: r[2] };
}

/** Panel stage P: 420×620 panel scaled 1.9 at PANEL_STAGE, inside a camera box the shots can push.
 *  extra: script items appended after the agent.png conversation (later shots in the same session). */
export function createPanelStage(parent, extra = []) {
  const cam = el('div', { style: { position: 'absolute', inset: 0, transformOrigin: '0 0' } }, parent);
  const box = el('div', {
    style: {
      position: 'absolute', left: PANEL_STAGE.x, top: PANEL_STAGE.y, width: 420, height: 620,
      transform: `scale(${PANEL_STAGE.scale})`, transformOrigin: '0 0',
    },
  }, cam);
  const panel = createPanel(box, { agents: true, script: [...SCRIPT, ...extra] });
  const first = panel.items.find((it) => it.avatar);
  const ps = { cam, box, panel, first, avatar: first.avatar, av: first.avatar.root.parentElement, center: null };
  matchScreenshot(ps);
  return ps;
}

/**
 * Fit this panel's geometry to agent.png (measured in screenshot pixels ÷ 1.25) so the 38.25
 * dissolve lands line on line: header type, bubble box, avatar size, tool rows, code chips,
 * bullet indent, row spacing and the composer's height above the masked status row.
 */
const FIT = {
  avatar: { s: 0.78, dy: -4.4 },
  pad: 29,
  user: [1, 24.3],
  // margin below each item, in SCRIPT order (user, say, step, say, step, say, bullet, say, changes)
  below: [null, 3.6, 7.4, 4.4, 8.2, 3.2, 2.4, 10.4, 0],
  reasonLine: 22,
};
function matchScreenshot(ps) {
  const { panel } = ps;
  const [, title, pill] = panel.header.children;
  css(panel.header, { paddingLeft: 15, gap: 9 });
  css(title, { fontSize: 14, fontWeight: 600, letterSpacing: '-0.03em' });
  css(pill, { fontSize: 12, fontWeight: 500, marginRight: -6 });
  pill.firstElementChild.setAttribute('width', 14);
  pill.firstElementChild.setAttribute('height', 14);
  panel.items.forEach((it, i) => {
    const kids = [...it.wrap.children];
    if (it.type !== 'user') css(it.wrap, { marginBottom: FIT.below[i] });
    if (it.type === 'user') {
      css(it.wrap, { margin: `${FIT.user[0]}px 0 ${FIT.user[1]}px` });
      css(kids[0], { padding: '11.35px 14px' });
    } else if (it.type === 'say' || it.type === 'bullet') {
      css(it.wrap, { paddingLeft: FIT.pad });
      const line = it.line.node;
      if (it.line.chips.length && it.type === 'say') css(line, { lineHeight: `${FIT.reasonLine}px` });
      for (const ch of it.line.chips) css(ch.node, { fontSize: 11, lineHeight: 1.3, padding: '1px 4px', background: '#232324' });
      if (it.type === 'bullet') {
        css(line, { paddingLeft: 18 });
        css(kids.find((k) => k !== line), { left: 30 });
      }
    } else if (it.type === 'step') {
      css(it.wrap, { paddingLeft: FIT.pad });
    } else if (it.type === 'tool') {
      const [ic, verb, target, chev] = kids;
      css(it.wrap, { paddingLeft: FIT.pad + 0.4, gap: 5 });
      const svg = ic.firstElementChild;
      svg.setAttribute('width', 13);
      svg.setAttribute('height', 13);
      css(verb, { fontSize: 11.5, fontWeight: 500 });
      css(target, { fontSize: 10.7, marginLeft: 1 });
      css(chev, { marginLeft: 0 });
    } else if (it.type === 'changes') {
      css(it.wrap, { marginTop: 40 });
    } else if (it.type === 'actions') {
      css(it.wrap, { paddingLeft: FIT.pad - 0.8, gap: 12.2, marginTop: 6 });
      for (const k of kids) {
        k.firstElementChild.setAttribute('width', 14);
        k.firstElementChild.setAttribute('height', 14);
      }
    }
  });
  css(panel.composer, { bottom: 29.4 });
  css(panel.input, { left: 13, fontSize: 13 });
}

/** ui-pop (180 ms, 4 px) per message; the avatar holds still while its line pops in. */
export function updatePanelStage(ps, gt, state = {}) {
  ps.panel.update(gt, { run: runState(gt), ...state });
  for (const it of ps.panel.items) {
    const p = ease.ui(seg(gt, it.at, it.at + 0.18));
    css(it.wrap, { opacity: p, transform: `translateY(${lerp(4, 0, p)}px)` });
  }
  const pf = ease.ui(seg(gt, ps.first.at, ps.first.at + 0.18));
  css(ps.av, { transform: `translateY(${FIT.avatar.dy - lerp(4, 0, pf)}px) scale(${FIT.avatar.s})` });
  ps.avatar.set({ x: 11, y: 11, cloud: 1, shadow: 0, cursor: cursorOn(gt), rotate: turn(gt) });
}

/** Screen-space centre of the first reply's avatar (its rest position; transforms cancel). */
export function avatarCenter(ps) {
  if (!ps.center) {
    const a = ps.av.getBoundingClientRect();
    const r = ps.panel.root.getBoundingClientRect();
    ps.center = { x: PANEL_STAGE.x + a.left - r.left + a.width / 2, y: PANEL_STAGE.y + a.top - r.top + a.height / 2, d: a.width };
  }
  return ps.center;
}

// ------------------------------------------------------------------ digit strips

/**
 * A clipped column of glyph cells (mono, line-height 1) for odometers and slot machines.
 * set(pos): pos is a cell index (fractional while rolling).
 */
export function createStrip(parent, { cells, size, x, top, color = '#F4F4F5', weight = 700 }) {
  const w = size * MONO_ADV;
  const box = el('div', { style: { position: 'absolute', left: x, top, width: w, height: size, overflow: 'hidden' } }, parent);
  const strip = el('div', { style: { position: 'absolute', left: 0, top: 0, width: w } }, box);
  const nodes = cells.map((c) => el('div', {
    text: c,
    style: { height: size, lineHeight: `${size}px`, fontSize: size, textAlign: 'center', fontFamily: 'var(--mono)', fontWeight: weight, fontVariantNumeric: 'tabular-nums', color },
  }, strip));
  return {
    box,
    nodes,
    set(pos) {
      css(strip, { transform: `translateY(${(-pos * size).toFixed(2)}px)` });
    },
  };
}

// ------------------------------------------------------------------ colour

const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
export function mix(a, b, p) {
  const A = rgb(a);
  const B = rgb(b);
  const q = clamp(p);
  return `rgb(${A.map((v, i) => Math.round(lerp(v, B[i], q))).join(',')})`;
}

/** Texture word: Space Mono 26px #8E8E98 at 60 %. */
export function textureWord(parent, text, { cx, baseline }) {
  return el('div', {
    text,
    style: {
      position: 'absolute', left: cx - 400, width: 800, top: baseline - 26 * 0.86, height: 26, lineHeight: '26px',
      textAlign: 'center', fontFamily: 'var(--mono)', fontWeight: 500, fontSize: 26, color: '#8E8E98', letterSpacing: '0.04em',
    },
  }, parent);
}

export const CHECK_PATH = 'M20 6 9 17l-5-5';
