// Deterministic motion toolkit. Every visual is a pure function of time t (seconds),
// so any frame can be rendered in any order by any worker.

export const W = 1080;
export const H = 1920;
/** Advance width of Space Mono (612/1000 em): slot width for odometers and clocks. */
export const MONO_ADV = 0.62;
export const FPS = 60;

export const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
export const lerp = (a, b, p) => a + (b - a) * p;
/** Progress of t through [a, b], clamped to 0..1. */
export const seg = (t, a, b) => (b === a ? (t >= b ? 1 : 0) : clamp((t - a) / (b - a)));
/** 0 → 1 → 0 window: rises over [a, a+fadeIn], holds, falls over [b-fadeOut, b]. */
export const win = (t, a, b, fadeIn = 0.3, fadeOut = 0.3, e = (p) => p) =>
  Math.min(e(seg(t, a, a + fadeIn)), e(1 - seg(t, b - fadeOut, b)));

export const ease = {
  linear: (p) => p,
  inQuad: (p) => p * p,
  outQuad: (p) => 1 - (1 - p) * (1 - p),
  inOutQuad: (p) => (p < 0.5 ? 2 * p * p : 1 - Math.pow(-2 * p + 2, 2) / 2),
  inCubic: (p) => p * p * p,
  outCubic: (p) => 1 - Math.pow(1 - p, 3),
  inOutCubic: (p) => (p < 0.5 ? 4 * p * p * p : 1 - Math.pow(-2 * p + 2, 3) / 2),
  inQuart: (p) => p * p * p * p,
  outQuart: (p) => 1 - Math.pow(1 - p, 4),
  inOutQuart: (p) => (p < 0.5 ? 8 * p ** 4 : 1 - Math.pow(-2 * p + 2, 4) / 2),
  inExpo: (p) => (p === 0 ? 0 : Math.pow(2, 10 * p - 10)),
  outExpo: (p) => (p === 1 ? 1 : 1 - Math.pow(2, -10 * p)),
  inOutExpo: (p) =>
    p === 0 ? 0 : p === 1 ? 1 : p < 0.5 ? Math.pow(2, 20 * p - 10) / 2 : (2 - Math.pow(2, -20 * p + 10)) / 2,
  outBack: (p, s = 1.70158) => 1 + (s + 1) * Math.pow(p - 1, 3) + s * Math.pow(p - 1, 2),
  inBack: (p, s = 1.70158) => (s + 1) * p * p * p - s * p * p,
  outElastic: (p) =>
    p === 0 ? 0 : p === 1 ? 1 : Math.pow(2, -10 * p) * Math.sin((p * 10 - 0.75) * ((2 * Math.PI) / 3)) + 1,
  /** Damped spring settling at 1. damping 0..1 (higher = less bounce), freq = oscillations. */
  spring: (p, damping = 0.45, freq = 2.2) =>
    p <= 0 ? 0 : 1 - Math.exp(-p * 10 * damping) * Math.cos(p * freq * 2 * Math.PI),
  /** CSS cubic-bezier(x1,y1,x2,y2) as a function. */
  bezier: (x1, y1, x2, y2) => {
    const cx = 3 * x1, bx = 3 * (x2 - x1) - cx, ax = 1 - cx - bx;
    const cy = 3 * y1, by = 3 * (y2 - y1) - cy, ay = 1 - cy - by;
    const sx = (u) => ((ax * u + bx) * u + cx) * u;
    const sy = (u) => ((ay * u + by) * u + cy) * u;
    const dsx = (u) => (3 * ax * u + 2 * bx) * u + cx;
    return (x) => {
      let u = x;
      for (let i = 0; i < 8; i++) {
        const d = dsx(u);
        if (Math.abs(d) < 1e-6) break;
        u -= (sx(u) - x) / d;
      }
      return sy(clamp(u));
    };
  },
};
/** The product's own UI curve: cubic-bezier(0.22, 1, 0.36, 1). */
ease.ui = ease.bezier(0.22, 1, 0.36, 1);
/** The product's overshoot curve (orb morph): cubic-bezier(0.34, 1.35, 0.5, 1). */
ease.pop = ease.bezier(0.34, 1.35, 0.5, 1);

/**
 * Keyframe interpolation. frames: [[time, value, easeIntoThisFrame?], ...] sorted by time.
 * value may be a number or an array of numbers.
 */
export function kf(t, frames) {
  if (t <= frames[0][0]) return frames[0][1];
  for (let i = 1; i < frames.length; i++) {
    const [t1, v1, e] = frames[i];
    if (t <= t1) {
      const [t0, v0] = frames[i - 1];
      const p = (e || ease.linear)(seg(t, t0, t1));
      return Array.isArray(v0) ? v0.map((a, k) => lerp(a, v1[k], p)) : lerp(v0, v1, p);
    }
  }
  return frames[frames.length - 1][1];
}

/** Per-item stagger: progress of item i when items start `each` seconds apart. */
export const stagger = (t, i, start, each, dur, e = ease.outCubic) => e(seg(t, start + i * each, start + i * each + dur));

/** mulberry32 seeded PRNG. */
export function rng(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let x = a;
    x = Math.imul(x ^ (x >>> 15), x | 1);
    x ^= x + Math.imul(x ^ (x >>> 7), x | 61);
    return ((x ^ (x >>> 14)) >>> 0) / 4294967296;
  };
}
/** Stateless hash → 0..1 for integer n (and optional salt). */
export function hash(n, salt = 0) {
  let x = Math.imul((n | 0) ^ Math.imul(salt | 0, 0x9e3779b1), 0x85ebca6b);
  x ^= x >>> 13;
  x = Math.imul(x, 0xc2b2ae35);
  x ^= x >>> 16;
  return (x >>> 0) / 4294967296;
}
/** Smooth 1D value noise in -1..1. */
export function noise1(x, salt = 0) {
  const i = Math.floor(x);
  const f = x - i;
  const u = f * f * (3 - 2 * f);
  return lerp(hash(i, salt), hash(i + 1, salt), u) * 2 - 1;
}

/** Frame-quantised time (avoids sub-frame jitter in steps/flicker effects). */
export const frameOf = (t) => Math.round(t * FPS);

// ---------------------------------------------------------------- DOM helpers

/**
 * el('div', {cls, style, text, html, attrs}, parent)
 * style is an object of CSS properties (camelCase or --vars).
 */
export function el(tag, props = {}, parent) {
  const svgTags = new Set(['svg', 'path', 'circle', 'rect', 'g', 'line', 'polyline', 'polygon', 'ellipse', 'defs', 'linearGradient', 'radialGradient', 'stop', 'filter', 'feGaussianBlur', 'feMerge', 'feMergeNode', 'text', 'tspan', 'mask', 'clipPath', 'use']);
  const node = svgTags.has(tag) ? document.createElementNS('http://www.w3.org/2000/svg', tag) : document.createElement(tag);
  if (props.cls) node.setAttribute('class', props.cls);
  if (props.text != null) node.textContent = props.text;
  if (props.html != null) node.innerHTML = props.html;
  if (props.attrs) for (const [k, v] of Object.entries(props.attrs)) node.setAttribute(k, v);
  if (props.style) css(node, props.style);
  if (parent) parent.appendChild(node);
  return node;
}

const STYLE_CACHE = new WeakMap();
/** Set inline styles, skipping values that did not change since the last call. */
export function css(node, style) {
  let cache = STYLE_CACHE.get(node);
  if (!cache) STYLE_CACHE.set(node, (cache = {}));
  for (const [k, v] of Object.entries(style)) {
    const val = typeof v === 'number' && !UNITLESS.has(k) ? `${v}px` : String(v);
    if (cache[k] === val) continue;
    cache[k] = val;
    if (k.startsWith('--') || k.includes('-')) node.style.setProperty(k, val);
    else node.style[k] = val;
  }
}
const UNITLESS = new Set(['opacity', 'zIndex', 'fontWeight', 'lineHeight', 'flex', 'scale', 'order', 'zoom']);

/** Set an attribute only when it changed. */
export function attr(node, name, value) {
  const v = String(value);
  if (node.getAttribute(name) !== v) node.setAttribute(name, v);
}

/** Split text into one span per character (keeps spaces). Returns the spans. */
export function splitChars(parent, text, cls = 'ch') {
  return [...text].map((c) => el('span', { cls, text: c === ' ' ? ' ' : c }, parent));
}

/** Typewriter: the first n characters of str at `cps` characters per second from `start`. */
export function typed(t, str, start, cps = 30) {
  const n = Math.floor(Math.max(0, t - start) * cps);
  const chars = [...str];
  return chars.slice(0, Math.min(chars.length, n)).join('');
}

/** "Decode" scramble: characters resolve left to right; unresolved ones flicker through glyphs. */
export function scramble(t, str, start, dur, glyphs = '01<>/\\{}[]#$%&*+=?ABCDEFGHJKLMNPQRSTUVWXYZ', salt = 7) {
  const chars = [...str];
  const p = seg(t, start, start + dur);
  const resolved = Math.floor(p * chars.length);
  const f = frameOf(t) >> 1;
  return chars
    .map((c, i) => (i < resolved || c === ' ' ? c : glyphs[Math.floor(hash(f * 131 + i, salt) * glyphs.length)]))
    .join('');
}

export const fmt = {
  clock: (h, m) => `${String(h).padStart(2, '0')}:${String(m).padStart(2, '0')}`,
};
