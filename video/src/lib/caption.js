// Subtitle system (the cut has no voice-over: captions carry the whole story).
// 9:16 frame: captions sit in the top zone above the picture. Layouts: L (x=84) and C (centred);
// default baseline y=470 for the last line, extra lines stack upward.
// Markup in `zh`: [词] → accent colour; [词|#hex] → that colour; <12> → Space Mono 700 in accent;
// <12|#hex> → mono in that colour. Latin and digits elsewhere fall to Unbounded via var(--zh).
import { el, css, seg, ease, lerp, FPS, W, H } from './core.js';

export const CAP = {
  white: '#F4F4F5',
  accent: '#3B82F6',
  en: '#8E8E98',
  fact: '#C4C4CC',
  left: 84,
  baseline: 470,
  size: 112,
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
 * createCaption(parent, opts) → { root, update(localT), chars, lines }
 * opts: zh | lines (array of zh lines), en?, fact?, layout 'L'|'C', size (px), baseline (last line), x (left for L),
 *       inAt, outAt (local seconds; outAt null = stays to scene end), factAt?, enAt?, lineGap?,
 *       hard (whole line hard-cut with scale 1.12→1 over 8 frames)
 */
export function createCaption(parent, o) {
  const size = o.size || CAP.size;
  const baseline = o.baseline || CAP.baseline;
  const layout = o.layout || 'L';
  const left = o.x ?? CAP.left;
  const centred = layout === 'C';
  const root = el('div', { cls: 'caption', style: { position: 'absolute', left: 0, top: 0, width: W, height: H, pointerEvents: 'none', zIndex: 50 } }, parent);
  const at = (extra = 0) => (centred ? { left: 0, right: 0, textAlign: 'center' } : { left: left + extra });

  const lines = o.lines || [o.zh];
  const lineGap = o.lineGap ?? size * 1.16;
  const chars = [];
  const lineEls = lines.map((zh, li) => {
    const top = baseline - (lines.length - 1 - li) * lineGap - size * 0.86;
    const line = el('div', {
      cls: 'zh',
      style: {
        position: 'absolute', top, whiteSpace: 'pre', fontSize: size, lineHeight: 1, fontWeight: 900, color: CAP.white,
        letterSpacing: '-0.01em', ...at(), transformOrigin: centred ? '50% 60%' : '0% 60%',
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

  const below = baseline + 40;
  const enEl = o.en
    ? el('div', {
        text: o.en.toUpperCase(),
        style: {
          position: 'absolute', top: below - 24 * 0.8 + 6, fontFamily: 'var(--display)', fontWeight: 500, fontSize: 24, letterSpacing: '0.14em',
          color: CAP.en, whiteSpace: 'pre', ...at(4),
        },
      }, root)
    : null;
  const factEl = o.fact
    ? el('div', {
        text: o.fact,
        style: {
          position: 'absolute', top: below + (o.en ? 52 : 6), fontFamily: 'var(--mono)', fontWeight: 400, fontSize: 28,
          color: CAP.fact, whiteSpace: 'pre', ...at(4),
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
  return { root, update, chars, lines: lineEls, en: enEl, fact: factEl };
}
