// Stage runtime: mounts every scene once, then window.__seek(t) poses the whole frame for time t.
import { W, H, FPS } from './lib/core.js';
import { timeline } from './timeline.js';

const stage = document.getElementById('stage');
const params = new URLSearchParams(location.search);
const only = params.get('only'); // render a single scene id (for isolated previews)

const scenes = timeline.scenes
  .filter((s) => !only || s.id === only)
  .map((s, i) => {
    const root = document.createElement('div');
    root.className = 'scene';
    root.dataset.id = s.id;
    root.style.zIndex = String(s.z ?? i + 1);
    stage.appendChild(root);
    const ctx = { W, H, FPS, id: s.id, start: s.start, end: s.end, dur: s.end - s.start, root, bpm: timeline.bpm };
    const state = s.mod.mount ? s.mod.mount(root, ctx) : undefined;
    return { ...s, root, ctx, state, visible: false };
  });

// The edit: output time is a sequence of source windows (timeline.cut). Every layer (scenes, HUD,
// grain) is posed at the mapped source time, so trimming never touches scene code.
const cut = timeline.cut || [[0, timeline.duration]];
const cutStarts = [];
let acc = 0;
for (const [a, b] of cut) {
  cutStarts.push(acc);
  acc += b - a;
}
const outDuration = acc;
function toSource(T) {
  for (let i = cut.length - 1; i >= 0; i--) if (T >= cutStarts[i] - 1e-9) return cut[i][0] + Math.min(T - cutStarts[i], cut[i][1] - cut[i][0] - 1e-6);
  return cut[0][0];
}
/** Source window [a,b] → list of output windows it covers. */
function toOutput([a, b]) {
  const out = [];
  cut.forEach(([ca, cb], i) => {
    const lo = Math.max(a, ca);
    const hi = Math.min(b, cb);
    if (hi > lo) out.push([cutStarts[i] + lo - ca, cutStarts[i] + hi - ca]);
  });
  return out;
}

function seek(T) {
  const t = toSource(T);
  for (const s of scenes) {
    const on = t >= s.start && t < s.end;
    if (on !== s.visible) {
      s.root.style.display = on ? 'block' : 'none';
      s.visible = on;
    }
    if (on) s.mod.update(t - s.start, s.ctx, s.state, t);
  }
}

async function ready() {
  await document.fonts.ready;
  const probes = ['900 40px "Noto Sans SC"', '700 40px "Noto Sans SC"', '500 40px "Noto Sans SC"', '900 40px "Unbounded"', '600 40px "Unbounded"', '400 40px "Unbounded"', '400 40px "Space Mono"', '700 40px "Space Mono"'];
  await Promise.all(probes.map((f) => document.fonts.load(f, '你的电脑醒了 Glimpse 0123')));
  await Promise.all([...document.images].map((img) => (img.complete ? img.decode().catch(() => {}) : new Promise((r) => (img.onload = img.onerror = r)))));
  // Scenes measure their own layout in ready(), so each is laid out (shown) while it runs.
  for (const s of scenes) {
    if (!s.mod.ready) continue;
    s.root.style.display = 'block';
    await s.mod.ready(s.ctx, s.state);
    s.root.style.display = 'none';
  }
  seek(0);
}

window.__duration = outDuration;
window.__blur = (timeline.blur || []).flatMap(toOutput);
window.__cut = cut.map(([a, b], i) => ({ src: [a, b], out: [cutStarts[i], cutStarts[i] + b - a] }));
window.__toSource = toSource;
window.__fps = FPS;
window.__seek = seek;
window.__ready = ready().then(() => true);
