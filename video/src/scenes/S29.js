// S29 (64–66.5): end card. Real app icon + wordmark, the one big line, the checkable facts and the
// single official download channel.
import { el, css, seg, ease, lerp, splitChars } from '../lib/core.js';

const DL_ICON = '<svg xmlns="http://www.w3.org/2000/svg" width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="#3B82F6" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="display:block"><path d="M12 15V3"/><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/></svg>';

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const img = el('img', { attrs: { src: '../assets/icon.png' }, style: { position: 'absolute', left: 530 - 110, top: 540 - 110, width: 220, height: 220 } }, root);
    const word = el('div', { text: 'Glimpse', style: { position: 'absolute', left: 710, top: 390, fontFamily: 'Inter', fontWeight: 600, fontSize: 120, letterSpacing: '-0.03em', lineHeight: 1, color: '#F4F4F5' } }, root);
    const tag = el('div', { cls: 'zh', style: { position: 'absolute', left: 714, top: 536, fontSize: 56, fontWeight: 900, lineHeight: 1, color: '#F4F4F5', whiteSpace: 'pre' } }, root);
    const tagChars = splitChars(tag, '未来，住在屏幕角落');
    tagChars.slice(5).forEach((c) => (c.style.color = '#3B82F6'));
    const facts = el('div', { cls: 'mono', text: 'Windows · 开源 MIT · OpenAI 兼容 / Gemini / Claude', style: { position: 'absolute', left: 716, top: 640, fontSize: 30, color: '#C4C4CC' } }, root);
    const dl = el('div', { style: { position: 'absolute', left: 714, top: 706, display: 'flex', alignItems: 'center', gap: 14 } }, root);
    el('span', { html: DL_ICON }, dl);
    el('span', { cls: 'mono', text: 'github.com/buer5/glimpse/releases', style: { fontSize: 34, fontWeight: 500, color: '#3B82F6' } }, dl);
    const only = el('div', { text: '只认官方 Releases', style: { position: 'absolute', left: 766, top: 764, fontSize: 26, color: '#8E8E98', fontFamily: 'var(--zh)' } }, root);
    return { img, word, tagChars, facts, dl, only };
  },
  update(t, ctx, s) {
    const a = ease.ui(seg(t, 0, 8 / 60));
    css(s.img, { opacity: a, transform: `scale(${lerp(0.92, 1, a)})` });
    const w = ease.ui(seg(t, 0.05, 0.35));
    css(s.word, { opacity: w, transform: `translateX(${lerp(-16, 0, w)}px)` });
    s.tagChars.forEach((c, i) => {
      const p = ease.ui(seg(t, 0.3 + i * 0.033, 0.5 + i * 0.033));
      css(c, { opacity: p, transform: `translateY(${lerp(20, 0, p)}px)` });
    });
    const up = (el, at) => {
      const p = ease.ui(seg(t, at, at + 0.3));
      css(el, { opacity: p, transform: `translateY(${lerp(10, 0, p)}px)` });
    };
    up(s.facts, 0.85);
    up(s.dl, 1.25);
    up(s.only, 1.4);
  },
};
