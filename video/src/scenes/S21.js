// S21 placeholder: replaced by the scene build. Window 44s–46s.
import { el, css } from '../lib/core.js';
import { createCaption } from '../lib/caption.js';

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    el('div', { cls: 'mono', text: 'S21', style: { position: 'absolute', left: 860, top: 380, fontSize: 120, color: '#26262A' } }, root);
    const cap = createCaption(root, { zh: "同一个坑，不踩两次", layout: 'C', inAt: 0.1 });
    return { cap };
  },
  update(t, ctx, s) {
    if (s.cap) s.cap.update(t);
  },
};
