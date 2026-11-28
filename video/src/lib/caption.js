// Subtitle system (the cut has no voice-over: captions carry the whole story).
// Layouts: L (x=120), R (x=880, right zone beside the panel), C (centred); baseline y=860.
// Markup in `zh`: [词] → accent colour; [词|#hex] → that colour; <12> → JetBrains Mono 700 in accent;
// <12|#hex> → mono in that colour.
import { el, css, seg, ease, lerp, FPS } from './core.js';

export const CAP = {
  white: '#F4F4F5',
  accent: '#3B82F6',
  en: '#8E8E98',
  fact: '#C4C4CC',
  baseline: 860,
  factBaseline: 944,
  size: 104,
};

function parse(zh) {
  const out = [];
  const re = /\[([^\]|]+)(?:\|([^\]]+))?\]|<([^>|]+)(?:\|([^>]+))?>/g;
  let last = 0;
  let m;
  while ((m = re.exec(zh))) {
    if (m.index > last) out.push({ text: zh.slice(last, m.index) });
    if (m[1] != null) out.push({ text: m[1], color: m[2] || CAP.accent });
    else out.push({ text: m[3], color: m[4] || CAP.accent, mono: true });
    last = re.lastIndex;
  }
  if (last < zh.length) out.push({ text: zh.slice(last) });
  return out;
}

/**
 * createCaption(parent, opts) → { root, update(localT) }
 * opts: zh, en?, fact?, layout 'L'|'R'|'C', size (px), baseline, x (override left for L/R),
 *       inAt, outAt (local seconds; outAt null = stays to scene end), factAt?, enAt?,
 *       hard (whole line hard-cut with scale 1.12→1 over 8 frames), lines (array of zh lines instead of zh)
 */
export function createCaption(parent, o) {
  const size = o.size || CAP.size;
  const baseline = o.baseline || CAP.baseline;
  const layout = o.layout || 'L';
  const left = o.x ?? (layout === 'R' ? 880 : 120);
  const root = el('div', { cls: 'caption', style: { position: 'absolute', left: 0, top: 0, width: 1920, height: 1080, pointerEvents: 'none', zIndex: 50 } }, parent);

  const lines = o.lines || [o.zh];
  const lineGap = o.lineGap ?? size * 1.2;
  const chars = [];
  const lineEls = lines.map((zh, li) => {
    const top = baseline - (lines.length - 1 - li) * lineGap - size * 0.86;
    const line = el('div', {
      cls: 'zh',
      style: {
        position: 'absolute', top, whiteSpace: 'pre', fontSize: size, lineHeight: 1, fontWeight: 900, color: CAP.white,
        letterSpacing: '-0.01em', ...(layout === 'C' ? { left: 0, right: 0, textAlign: 'center' } : { left }),
        transformOrigin: layout === 'C' ? '50% 60%' : '0% 60%',
      },
    }, root);
    for (const part of parse(zh)) {
      for (const c of [...part.text]) {
        const span = el('span', {
          cls: 'ch',
          text: c,
          style: {
            ...(part.color ? { color: part.color } : {}),
            ...(part.mono ? { fontFamily: 'var(--mono)', fontWeight: 700, fontVariantNumeric: 'tabular-nums', letterSpacing: '-0.02em' } : {}),
          },
        }, line);
        chars.push(span);
      }
    }
    return line;
  });

  const below = baseline + 44;
  const enEl = o.en
    ? el('div', {
        text: o.en.toUpperCase(),
        style: {
          position: 'absolute', top: below - 28 * 0.8 + 6, fontFamily: 'Inter, var(--zh)', fontWeight: 500, fontSize: 28, letterSpacing: '0.16em',
          color: CAP.en, whiteSpace: 'pre', ...(layout === 'C' ? { left: 0, right: 0, textAlign: 'center' } : { left: left + 4 }),
        },
      }, root)
    : null;
  const factEl = o.fact
    ? el('div', {
        text: o.fact,
        style: {
          position: 'absolute', top: (o.factBaseline || CAP.factBaseline) - 30 * 0.82 + (o.en ? 20 : 0), fontFamily: 'var(--mono)', fontWeight: 500, fontSize: 30,
          color: CAP.fact, whiteSpace: 'pre', ...(layout === 'C' ? { left: 0, right: 0, textAlign: 'center' } : { left: left + 4 }),
        },
      }, root)
    : null;

  const inAt = o.inAt ?? 0;
  const outAt = o.outAt ?? null;
  const enAt = o.enAt ?? inAt + 0.15;
  const factAt = o.factAt ?? inAt + 0.5;
  const step = 2 / FPS;

  function update(t) {
    const out = outAt == null ? 0 : ease.inQuad(seg(t, outAt, outAt + 0.12));
    css(root, { opacity: 1 - out, transform: `translateY(${-8 * out}px)`, display: t < inAt - 0.001 || out >= 1 ? 'none' : 'block' });
    if (o.hard) {
      const p = ease.outCubic(seg(t, inAt, inAt + 8 / FPS));
      for (const l of lineEls) css(l, { transform: `scale(${lerp(1.12, 1, p)})` });
      for (const c of chars) css(c, { opacity: t >= inAt ? 1 : 0, transform: 'none' });
    } else {
      chars.forEach((c, i) => {
        const p = ease.ui(seg(t, inAt + i * step, inAt + i * step + 0.2));
        css(c, { opacity: p, transform: `translateY(${lerp(24, 0, p)}px)` });
      });
    }
    if (enEl) {
      const p = ease.ui(seg(t, enAt, enAt + 0.3));
      css(enEl, { opacity: p, transform: `translateY(${lerp(10, 0, p)}px)` });
    }
    if (factEl) {
      const p = ease.ui(seg(t, factAt, factAt + 0.3));
      css(factEl, { opacity: p, transform: `translateY(${lerp(10, 0, p)}px)` });
    }
  }
  update(0);
  return { root, update, chars, lines: lineEls };
}
