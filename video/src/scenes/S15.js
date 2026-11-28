// S15 (31.5–32.0): one silent beat. Black, no grain, no HUD; centre clock 02:59 with the >_ cursor block
// (6.5×2.4 → 52×19) lit at 31.5 and out at 31.75. S16 flips these same digits to 03:00 in place.
import { el, css } from '../lib/core.js';

/** Clock geometry S16 picks up: 180px JetBrains Mono 700, 180px line box centred on (960, 470). */
const BIG_CLOCK = { cx: 960, cy: 470, size: 180 };

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const line = el('div', {
      cls: 'mono',
      style: {
        position: 'absolute', left: 0, right: 0, top: BIG_CLOCK.cy - BIG_CLOCK.size / 2, height: BIG_CLOCK.size,
        lineHeight: `${BIG_CLOCK.size}px`, fontSize: BIG_CLOCK.size, fontWeight: 700, color: '#F4F4F5',
        textAlign: 'center', whiteSpace: 'nowrap',
      },
    }, root);
    el('span', { text: '02:59' }, line);
    // Sits on the baseline 24px right of the digits; the negative right margin keeps the digits centred on x=960.
    const cursor = el('span', {
      style: { display: 'inline-block', width: 52, height: 19, borderRadius: 9.5, background: '#F4F4F5', marginLeft: 24, marginRight: -76, verticalAlign: 'baseline' },
    }, line);
    return { cursor };
  },
  update(t, ctx, s) {
    css(s.cursor, { opacity: t < 0.25 ? 1 : 0 });
  },
};
