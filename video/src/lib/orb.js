// The Glimpse mascot, rebuilt 1:1 from src/styles/global.css + src/shared/AgentCloud.tsx
// (34px design box), driven by explicit parameters instead of CSS timers.
import { el, css, attr, clamp, lerp, seg, ease } from './core.js';

export const BLUE = '#2563eb';
export const BLUE_LIGHT = '#3b82f6';
const BORDER_BLEND = '#6692f1'; // white 30% over #2563eb, as in the app

/** CSS orb-blink (5.6s): scaleY 1 → 0.12 → 1 between 93% and 100%. Returns 0 (open) .. 1 (shut). */
export function blinkAt(t, period = 5.6, offset = 0) {
  const p = (((t + offset) % period) + period) % period / period;
  if (p < 0.93) return 0;
  if (p < 0.96) return seg(p, 0.93, 0.96);
  return 1 - seg(p, 0.96, 1);
}
/** The cut's six scripted blinks (storyboard): 20 frames, scaleY 1 → 0.12 → 1, right eye one frame late. */
export const BLINKS = [1.25, 6.0, 20.25, 23.0, 61.0, 68.5];
/** Scripted blink at global time t → [left, right] closure 0..1 (0 = open). */
export function blinkPair(t, times = BLINKS) {
  const one = (x) => {
    for (const b of times) {
      const p = (x - b) / (20 / 60);
      if (p >= 0 && p <= 1) return p < 0.4 ? ease.inQuad(p / 0.4) : 1 - ease.outQuad((p - 0.4) / 0.6);
    }
    return 0;
  };
  return [one(t), one(t - 1 / 60)];
}

/** CSS orb-look (1.6s ease-in-out): eyes drift -1 → 1 → -1. */
export function lookAt(t, period = 1.6) {
  const p = ((t % period) + period) % period / period;
  return p < 0.5 ? lerp(-1, 1, ease.inOutQuad(p * 2)) : lerp(1, -1, ease.inOutQuad(p * 2 - 1));
}

/** Five-arc body: R = pentagon radius, r = arc radius. Circle: R=r=16.5; cloud: R=14.6, r=10.2. */
function bodyPath(m) {
  const R = lerp(16.5, 14.6, m);
  const r = lerp(16.5, 10.2, m);
  const pts = [];
  for (let i = 0; i < 5; i++) {
    const a = (-90 + i * 72) * (Math.PI / 180);
    pts.push([17 + R * Math.cos(a), 17 + R * Math.sin(a)]);
  }
  let d = `M${pts[0][0].toFixed(3)} ${pts[0][1].toFixed(3)}`;
  for (let i = 1; i <= 5; i++) {
    const p = pts[i % 5];
    d += ` A${r.toFixed(3)} ${r.toFixed(3)} 0 0 1 ${p[0].toFixed(3)} ${p[1].toFixed(3)}`;
  }
  return d + ' Z';
}

const LINE = { fill: 'none', stroke: '#fff', 'stroke-width': 2.4, 'stroke-linecap': 'round', 'stroke-linejoin': 'round' };
const FACES = {
  prompt: `<polyline points="11.5,13 16,17 11.5,21" ${a(LINE)}/><rect class="cursor" x="18" y="19.6" width="6.5" height="2.4" rx="1.2" fill="#fff"/>`,
  happy: `<g ${a(LINE)}><polyline points="10.5,18.5 13,15.5 15.5,18.5"/><polyline points="18.5,18.5 21,15.5 23.5,18.5"/></g>`,
  wide: `<g ${a({ ...LINE, 'stroke-width': 2.2 })}><circle cx="12.5" cy="17" r="2.4"/><circle cx="21.5" cy="17" r="2.4"/></g>`,
  smile: `<circle cx="12.5" cy="15" r="1.7" fill="#fff"/><circle cx="21.5" cy="15" r="1.7" fill="#fff"/><path d="M12.5 19.5 Q17 23.2 21.5 19.5" ${a(LINE)}/>`,
  code: `<g ${a({ ...LINE, 'stroke-width': 2.2 })}><polyline points="11.5,13.5 8.5,17 11.5,20.5"/><line x1="18.6" y1="12.5" x2="15.4" y2="21.5"/><polyline points="22.5,13.5 25.5,17 22.5,20.5"/></g>`,
  heart: `<path d="M17 22 C11 18 11.6 12.6 14.6 12.6 C16 12.6 17 14 17 14 C17 14 18 12.6 19.4 12.6 C22.4 12.6 23 18 17 22 Z" fill="#fff"/>`,
  dots: `<circle cx="11.5" cy="17" r="1.7" fill="#fff"/><circle cx="17" cy="17" r="1.7" fill="#fff"/><circle cx="22.5" cy="17" r="1.7" fill="#fff"/>`,
  wink: `<g ${a(LINE)}><polyline points="10.5,18.5 13,15.5 15.5,18.5"/><line x1="19" y1="17.5" x2="24" y2="17.5"/></g>`,
};
function a(o) {
  return Object.entries(o).map(([k, v]) => `${k}="${v}"`).join(' ');
}

/**
 * createOrb(parent, {size}) → { root, set(params) }
 * set({ x, y, scale, opacity, blink, look, lookY, closed, smile, cloud, face, cursor,
 *       ring, chat, color, glow, rotate, shadow })
 *  - x, y: centre in parent px            - blink 0..1 or [left, right], closed 0..1, smile 0..1
 *  - look/lookY: -1..1 eye drift          - cloud 0..1 morph into the Agents cloud
 *  - face: key of FACES (shown on cloud)  - cursor: bool, prompt cursor visible
 *  - ring: null | degrees (scan ring)     - chat 0..1: speech-bubble corner
 *  - glow 0..1: hype halo (video only)    - rotate: cloud body rotation (deg)
 */
export function createOrb(parent, { size = 120 } = {}) {
  const k = size / 34;
  // Create at the largest size a shot shows, then only scale down (never upscale a raster).
  const root = el('div', { cls: 'orb-v', style: { position: 'absolute', left: 0, top: 0, width: size, height: size } }, parent);
  const glow = el('div', {
    style: {
      position: 'absolute', left: -size * 1.6, top: -size * 1.6, width: size * 4.2, height: size * 4.2,
      borderRadius: '50%', background: `radial-gradient(circle, rgba(59,130,246,0.55) 0%, rgba(37,99,235,0.22) 28%, rgba(37,99,235,0) 62%)`,
      opacity: 0, pointerEvents: 'none',
    },
  }, root);
  const ring = el('svg', { attrs: { viewBox: '0 0 46 46' }, style: { position: 'absolute', left: -7 * k, top: -7 * k, width: size + 14 * k, height: size + 14 * k, overflow: 'visible', opacity: 0 } }, root);
  el('circle', { attrs: { cx: 23, cy: 23, r: 21, fill: 'none', stroke: BLUE_LIGHT, 'stroke-width': 2, 'stroke-linecap': 'round', 'stroke-dasharray': '34 98' } }, ring);
  const body = el('div', {
    style: {
      position: 'absolute', inset: 0, borderRadius: '50%', background: BLUE,
      border: `${Math.max(1, k * 0.9)}px solid rgba(255,255,255,0.3)`, boxSizing: 'border-box',
      boxShadow: `0 ${2 * k}px ${10 * k}px rgba(0,0,0,0.35)`,
    },
  }, root);
  const morph = el('svg', { attrs: { viewBox: '0 0 34 34' }, style: { position: 'absolute', inset: 0, width: size, height: size, overflow: 'visible', opacity: 0 } }, root);
  const morphBody = el('path', { attrs: { fill: BLUE, stroke: BORDER_BLEND, 'stroke-width': 1, 'stroke-linejoin': 'round' } }, morph);
  const faceG = el('g', { style: { transformBox: 'fill-box', transformOrigin: '50% 50%' } }, morph);
  const eyes = el('div', { style: { position: 'absolute', inset: 0, display: 'flex', alignItems: 'center', justifyContent: 'center', gap: 6 * k } }, root);
  const eyeL = el('div', {}, eyes);
  const eyeR = el('div', {}, eyes);
  let currentFace = null;

  function set(p = {}) {
    const {
      x = size / 2, y = size / 2, scale = 1, opacity = 1, blink = 0, look = 0, lookY = 0, closed = 0, smile = 0,
      cloud = 0, face = 'prompt', cursor = true, ring: ringDeg = null, ringOpacity = 1, chat = 0, color = BLUE,
      glow: glowAmt = 0, rotate = 0, shadow = 1,
    } = p;
    css(root, { transform: `translate(${x - size / 2}px, ${y - size / 2}px) scale(${scale})`, opacity });
    css(glow, { opacity: clamp(glowAmt) });

    // body: plain orb until the cloud takes over (the app hides the div as soon as the cloud shows)
    const showCloud = cloud > 0.001;
    const corner = lerp(50, 14, chat);
    css(body, {
      opacity: showCloud ? 0 : 1,
      background: color,
      borderRadius: `50% 50% 50% ${corner}%`,
      boxShadow: shadow ? `0 ${2 * k}px ${10 * k}px rgba(0,0,0,${0.35 * shadow})` : 'none',
    });
    css(morph, { opacity: showCloud ? 1 : 0, transform: `rotate(${rotate}deg)` });
    if (showCloud) {
      attr(morphBody, 'd', bodyPath(clamp(cloud, 0, 1.15)));
      attr(morphBody, 'fill', color);
    }
    if (face !== currentFace) {
      faceG.innerHTML = FACES[face] || FACES.prompt;
      currentFace = face;
    }
    const faceIn = ease.pop(seg(cloud, 0.45, 1));
    css(faceG, { opacity: faceIn, transform: `scale(${lerp(0.55, 1, faceIn)}) rotate(${-rotate}deg)` });
    const cur = faceG.querySelector('.cursor');
    if (cur) css(cur, { opacity: cursor ? 1 : 0 });

    // eyes
    const eyesVis = 1 - seg(cloud, 0, 0.5);
    css(eyes, { opacity: eyesVis, transform: `translate(${look * 2.5 * k}px, ${lookY * 2 * k}px) scale(${lerp(0.5, 1, eyesVis)})` });
    const sm = smile > 0.5;
    const blinks = Array.isArray(blink) ? blink : [blink, blink];
    for (const [i, e] of [eyeL, eyeR].entries()) {
      if (sm) {
        css(e, {
          width: 7 * k, height: 4 * k, background: 'transparent', border: `${2 * k}px solid #fff`, borderBottom: 'none',
          borderRadius: `${4 * k}px ${4 * k}px 0 0`, transform: `scale(${lerp(0.6, 1, ease.outBack(seg(smile, 0.5, 1)))})`, boxSizing: 'border-box',
        });
      } else {
        const w = lerp(4, 6, closed) * k;
        const h = lerp(8, 1.5, closed) * k;
        css(e, {
          width: w, height: h, background: '#fff', border: 'none', borderRadius: `${lerp(2, 1, closed) * k}px`,
          transform: `scaleY(${lerp(1, 0.12, blinks[i])})`, boxSizing: 'border-box',
        });
      }
    }

    // scan ring
    if (ringDeg === null) css(ring, { opacity: 0 });
    else css(ring, { opacity: ringOpacity, transform: `rotate(${ringDeg}deg)` });
  }
  set();
  return { root, set, size };
}
