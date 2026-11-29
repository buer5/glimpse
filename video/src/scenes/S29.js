// S29 (64–66.5): end card. Real app icon, the wordmark, the one big line, the checkable facts and the
// single official download channel, stacked down the centre of the 9:16 frame.
import { el, css, seg, ease, lerp, splitChars } from '../lib/core.js';

const DL_ICON = '<svg xmlns="http://www.w3.org/2000/svg" width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="#3B82F6" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="display:block"><path d="M12 15V3"/><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/></svg>';
const row = (top, style = {}) => ({ position: 'absolute', left: 0, right: 0, top, textAlign: 'center', whiteSpace: 'pre', ...style });

export default {
  mount(root) {
    css(root, { background: '#0D0D0F' });
    const img = el('img', { attrs: { src: '../assets/icon.png' }, style: { position: 'absolute', left: 540 - 120, top: 470, width: 240, height: 240 } }, root);
    const word = el('div', { text: 'Glimpse', style: row(770, { fontFamily: 'var(--display)', fontWeight: 700, fontSize: 116, letterSpacing: '-0.02em', lineHeight: 1, color: '#F4F4F5' }) }, root);
    const tag = el('div', { cls: 'zh', style: row(940, { fontSize: 76, fontWeight: 900, lineHeight: 1, color: '#F4F4F5' }) }, root);
    const tagChars = splitChars(tag, '未来，住在屏幕角落');
    tagChars.slice(5).forEach((c) => (c.style.color = '#3B82F6'));
    const facts = el('div', { cls: 'mono', text: 'Windows · 开源 MIT · 应用内一键更新', style: row(1080, { fontSize: 28, color: '#C4C4CC' }) }, root);
    const models = el('div', { cls: 'mono', text: 'OpenAI 兼容 / Gemini / Claude', style: row(1126, { fontSize: 28, color: '#C4C4CC' }) }, root);
    const dl = el('div', { style: { position: 'absolute', left: 0, right: 0, top: 1210, display: 'flex', justifyContent: 'center', alignItems: 'center', gap: 12 } }, root);
    el('span', { html: DL_ICON }, dl);
    el('span', { cls: 'mono', text: 'github.com/buer5/glimpse/releases', style: { fontSize: 30, fontWeight: 700, color: '#3B82F6' } }, dl);
    const only = el('div', { text: '只认官方 Releases', style: row(1270, { fontSize: 26, color: '#8E8E98', fontFamily: 'var(--zh)' }) }, root);
    return { img, word, tagChars, facts, models, dl, only };
  },
  update(t, ctx, s) {
    const a = ease.ui(seg(t, 0, 8 / 60));
    css(s.img, { opacity: a, transform: `scale(${lerp(0.92, 1, a)})` });
    const w = ease.ui(seg(t, 0.05, 0.35));
    css(s.word, { opacity: w, transform: `translateY(${lerp(16, 0, w)}px)` });
    s.tagChars.forEach((c, i) => {
      const p = ease.ui(seg(t, 0.3 + i * 0.033, 0.5 + i * 0.033));
      css(c, { opacity: p, transform: `translateY(${lerp(20, 0, p)}px)` });
    });
    const up = (node, at) => {
      const p = ease.ui(seg(t, at, at + 0.3));
      css(node, { opacity: p, transform: `translateY(${lerp(10, 0, p)}px)` });
    };
    up(s.facts, 0.8);
    up(s.models, 0.9);
    up(s.dl, 1.2);
    up(s.only, 1.35);
  },
};
