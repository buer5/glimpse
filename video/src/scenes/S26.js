// S26 placeholder: replaced by the scene build. Window 56s–58s.
import { el, css } from '../lib/core.js';
import { createCaption } from '../lib/caption.js';

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    el('div', { cls: 'mono', text: 'S26', style: { position: 'absolute', left: 860, top: 380, fontSize: 120, color: '#26262A' } }, root);
    const cap = null;
    return { cap };
  },
  update(t, ctx, s) {
    if (s.cap) s.cap.update(t);
  },
};
