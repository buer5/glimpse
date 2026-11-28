// Parallel deterministic render. The frame range is cut into segments (motion-blur windows become
// their own segments); a pool of browsers takes segments from a queue, pipes PNGs into one x264
// encoder per segment, and the segments are concatenated losslessly, then muxed with the soundtrack.
// Blur segments render SUB sub-frames per frame across a 180° shutter, averaged by ffmpeg tmix.
//   node render/render.mjs [--from 0] [--to <dur>] [--workers 3] [--scale 1] [--crf 15]
//                          [--out main.mp4] [--audio audio/music.wav|none] [--only sceneId] [--noblur]
import fs from 'node:fs';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { ROOT, startServer, launch, openStage, capture, parseArgs } from './common.mjs';

const args = parseArgs(process.argv.slice(2));
const workers = Number(args.workers || 3);
const scale = Number(args.scale || 1);
const crf = String(args.crf || 15);
const SUB = 7;
const SHUTTER = 0.5; // fraction of a frame
const CHUNK = 240;
const out = path.resolve(ROOT, args.out || 'main.mp4');
const audio = args.audio === 'none' ? null : path.resolve(ROOT, args.audio || 'audio/music.wav');
const segDir = path.join(ROOT, 'build', 'segments');
fs.rmSync(segDir, { recursive: true, force: true });
fs.mkdirSync(segDir, { recursive: true });
const query = args.only ? `only=${args.only}` : '';

const server = await startServer();
const probe = await launch();
const { page: probePage } = await openStage(probe, server.base, { scale, query });
const { duration, fps, blur } = await probePage.evaluate(() => ({ duration: window.__duration, fps: window.__fps, blur: window.__blur }));
await probe.close();

const from = Math.round(Number(args.from || 0) * fps);
const to = Math.round(Number(args.to ?? duration) * fps);
const isBlur = (f) => !args.noblur && blur.some(([a, b]) => f >= Math.round(a * fps) && f < Math.round(b * fps));

// contiguous runs of equal blur state, then chunked for load balancing
const segments = [];
for (let f = from; f < to; ) {
  const b = isBlur(f);
  let g = f;
  while (g < to && isBlur(g) === b && g - f < CHUNK) g++;
  segments.push({ a: f, b: g, sub: b ? SUB : 1, idx: segments.length });
  f = g;
}
const total = to - from;
const blurFrames = segments.filter((s) => s.sub > 1).reduce((n, s) => n + s.b - s.a, 0);
console.log(`render ${total} frames (${(total / fps).toFixed(2)}s @${fps}fps, scale ${scale}), ${segments.length} segments, ${blurFrames} motion-blurred, ${workers} workers`);

function encoder(file, sub) {
  const vf = ['scale=out_color_matrix=bt709:out_range=tv', 'format=yuv420p'];
  if (sub > 1) vf.unshift(`tmix=frames=${sub}`, `select='eq(mod(n\\,${sub})\\,${sub - 1})'`, `setpts=N/(${fps}*TB)`);
  const ff = spawn('ffmpeg', [
    '-hide_banner', '-loglevel', 'error', '-y',
    '-f', 'image2pipe', '-framerate', String(fps * sub), '-c:v', 'png', '-i', '-',
    '-vf', vf.join(','), '-r', String(fps),
    // Memory is tight (16 GB shared with browsers): short lookahead, few refs, 2 threads per encoder.
    '-c:v', 'libx264', '-preset', 'slow', '-crf', crf, '-tune', 'animation',
    '-x264-params', `keyint=${fps * 2}:min-keyint=${fps}:rc-lookahead=12:ref=3:threads=2`,
    '-color_primaries', 'bt709', '-color_trc', 'bt709', '-colorspace', 'bt709',
    file,
  ], { stdio: ['pipe', 'inherit', 'inherit'] });
  const done = new Promise((res, rej) => ff.on('close', (c) => (c === 0 ? res() : rej(new Error(`ffmpeg exit ${c}`)))));
  return { ff, done };
}

let doneFrames = 0;
let lastLog = 0;
const started = performance.now();
function report() {
  const now = performance.now();
  if (now - lastLog < 4000 && doneFrames < total) return;
  lastLog = now;
  const el = (now - started) / 1000;
  console.log(`  ${doneFrames}/${total} frames · ${(doneFrames / el).toFixed(1)} fps · eta ${((total - doneFrames) / Math.max(1e-3, doneFrames / el)).toFixed(0)}s`);
}

const queue = [...segments];
async function work() {
  const browser = await launch();
  const { page, cdp } = await openStage(browser, server.base, { scale, query });
  for (let seg = queue.shift(); seg; seg = queue.shift()) {
    seg.file = path.join(segDir, `seg_${String(seg.idx).padStart(3, '0')}.mp4`);
    const { ff, done } = encoder(seg.file, seg.sub);
    for (let f = seg.a; f < seg.b; f++) {
      for (let k = 0; k < seg.sub; k++) {
        // trailing shutter: the last sub-frame sits exactly on the frame time
        const t = seg.sub === 1 ? f / fps : (f - SHUTTER + (SHUTTER * k) / (seg.sub - 1)) / fps;
        await page.evaluate((x) => window.__seek(x), Math.max(0, t));
        const png = await capture(cdp);
        if (!ff.stdin.write(png)) await new Promise((r) => ff.stdin.once('drain', r));
      }
      doneFrames++;
      report();
    }
    ff.stdin.end();
    await done;
  }
  await browser.close();
}

await Promise.all(Array.from({ length: Math.min(workers, segments.length) }, () => work()));
server.close();

const list = path.join(segDir, 'list.txt');
fs.writeFileSync(list, segments.map((s) => `file '${s.file.replace(/\\/g, '/')}'`).join('\n'));
const videoOnly = path.join(ROOT, 'build', 'video_only.mp4');
await run(['-hide_banner', '-loglevel', 'error', '-y', '-f', 'concat', '-safe', '0', '-i', list, '-c', 'copy', videoOnly]);
fs.rmSync(segDir, { recursive: true, force: true });

if (audio && fs.existsSync(audio)) {
  const offset = (from / fps).toFixed(3);
  await run(['-hide_banner', '-loglevel', 'error', '-y', '-i', videoOnly, '-ss', offset, '-i', audio,
    '-map', '0:v', '-map', '1:a', '-c:v', 'copy', '-c:a', 'aac', '-b:a', '320k', '-ar', '48000', '-shortest', '-movflags', '+faststart', out]);
} else {
  await run(['-hide_banner', '-loglevel', 'error', '-y', '-i', videoOnly, '-c', 'copy', '-movflags', '+faststart', out]);
}
fs.rmSync(videoOnly, { force: true });
console.log(`done → ${out} in ${((performance.now() - started) / 1000).toFixed(1)}s`);

function run(a) {
  return new Promise((res, rej) => {
    const p = spawn('ffmpeg', a, { stdio: 'inherit' });
    p.on('close', (c) => (c === 0 ? res() : rej(new Error(`ffmpeg exit ${c}`))));
  });
}
