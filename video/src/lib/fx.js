// Global finishing layer: animated film grain (breaks up banding in dark glows) + vignette.
// Mounted by the timeline as the top-most scene.
import { el, css, frameOf, rng } from './core.js';

const TILES = 6;
const TILE = 256;

function grainTile(seed) {
  const c = document.createElement('canvas');
  c.width = c.height = TILE;
  const g = c.getContext('2d');
  const img = g.createImageData(TILE, TILE);
  const r = rng(seed);
  for (let i = 0; i < img.data.length; i += 4) {
    const v = Math.floor(r() * 255);
    img.data[i] = img.data[i + 1] = img.data[i + 2] = v;
    img.data[i + 3] = 255;
  }
  g.putImageData(img, 0, 0);
  return c.toDataURL('image/png');
}

/**
 * fx({grain, vignette, boost, off}) → scene module. grain = opacity of the overlay-blended noise;
 * boost = [[a,b]] windows where grain rises to 0.05 (hits); off = windows with no grain.
 */
export function fx({ grain = 0.035, vignette = 0, boost = [], off = [] } = {}) {
  return {
    mount(root) {
      css(root, { pointerEvents: 'none' });
      const tiles = Array.from({ length: TILES }, (_, i) => grainTile(1013 + i * 77));
      const vig = vignette
        ? el('div', { cls: 'fill', style: { background: `radial-gradient(ellipse 75% 70% at 50% 50%, rgba(0,0,0,0) 55%, rgba(0,0,0,${vignette}) 100%)` } }, root)
        : null;
      const noise = el('div', { cls: 'fill', style: { mixBlendMode: 'overlay', opacity: grain, backgroundSize: `${TILE}px ${TILE}px` } }, root);
      return { tiles, noise, vig };
    },
    update(t, ctx, s) {
      const f = frameOf(t);
      // New grain every 2 frames (30 Hz), shifted so the tile seams never line up twice.
      const k = Math.floor(f / 2);
      const inside = (w) => w.some(([a, b]) => t >= a && t < b);
      const level = inside(off) ? 0 : inside(boost) ? 0.05 : grain;
      css(s.noise, { opacity: level, backgroundImage: `url(${s.tiles[k % TILES]})`, backgroundPosition: `${(k * 97) % TILE}px ${(k * 61) % TILE}px` });
    },
  };
}
