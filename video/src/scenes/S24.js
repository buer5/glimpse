// S24 placeholder: replaced by the scene build. Window 50s–52s.
import { el, css } from '../lib/core.js';
import { createCaption } from '../lib/caption.js';

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    el('div', { cls: 'mono', text: 'S24', style: { position: 'absolute', left: 860, top: 380, fontSize: 120, color: '#26262A' } }, root);
    const cap = createCaption(root, { zh: "放多少权，你说了算", layout: 'C', inAt: 0.1 });
    return { cap };
  },
  update(t, ctx, s) {
    if (s.cap) s.cap.update(t);
  },
};
