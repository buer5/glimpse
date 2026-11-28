// Render individual frames to PNG for review, optionally as a labelled contact sheet.
//   node render/still.mjs --times 0.5,3,7.25 [--name review] [--scale 0.5] [--only sceneId]
//   node render/still.mjs --from 10 --to 14 --every 0.25 --sheet [--cols 4]
//   node render/still.mjs --page /covers/cover.html --size 1080x1440 --out ../cover.png
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { ROOT, startServer, launch, openStage, capture, parseArgs } from './common.mjs';

const args = parseArgs(process.argv.slice(2));
const server = await startServer();
const browser = await launch();

if (args.page) {
  // Standalone page (covers): fixed viewport, no timeline.
  const [w, h] = String(args.size || '1920x1080').split('x').map(Number);
  const context = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: Number(args.scale || 1) });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto(`${server.base}${args.page}`);
  await page.evaluate(() => document.fonts.ready);
  await page.waitForFunction(() => window.__ready !== false, null, { timeout: 30000 });
  if (errors.length) throw new Error(errors.join('\n'));
  const out = path.resolve(ROOT, args.out || 'build/page.png');
  fs.mkdirSync(path.dirname(out), { recursive: true });
  await page.screenshot({ path: out, type: 'png' });
  console.log(out);
} else {
  const scale = Number(args.scale || 0.5);
  const { page, cdp } = await openStage(browser, server.base, { scale, query: args.only ? `only=${args.only}` : '' });
  const duration = await page.evaluate(() => window.__duration);
  let times;
  if (args.times) times = String(args.times).split(',').map(Number);
  else {
    const a = Number(args.from || 0), b = Number(args.to || duration), step = Number(args.every || 1);
    times = [];
    for (let t = a; t <= b + 1e-9; t += step) times.push(Math.round(t * 1000) / 1000);
  }
  const dir = path.join(ROOT, 'build', 'stills', String(args.name || 'review'));
  fs.rmSync(dir, { recursive: true, force: true });
  fs.mkdirSync(dir, { recursive: true });
  const files = [];
  for (let i = 0; i < times.length; i++) {
    await page.evaluate((t) => window.__seek(t), times[i]);
    const file = path.join(dir, `${String(i).padStart(3, '0')}_${times[i].toFixed(3)}s.png`);
    fs.writeFileSync(file, await capture(cdp));
    files.push(file);
  }
  if (args.sheet) {
    const cols = Number(args.cols || 4);
    const rows = Math.ceil(files.length / cols);
    const seq = path.join(dir, 'seq');
    fs.mkdirSync(seq);
    files.forEach((f, i) => fs.copyFileSync(f, path.join(seq, `${String(i).padStart(3, '0')}.png`)));
    const out = path.join(dir, 'sheet.png');
    const label = "drawtext=text='%{eif\\:n\\:d}':x=10:y=10:fontsize=28:fontcolor=yellow:box=1:boxcolor=black@0.6";
    spawnSync('ffmpeg', ['-hide_banner', '-loglevel', 'error', '-y', '-framerate', '1', '-i', path.join(seq, '%03d.png'),
      '-vf', `scale=${Number(args.cell || 640)}:-1,${label},tile=${cols}x${rows}:padding=6:color=0x303030`, '-frames:v', '1', out], { stdio: 'inherit' });
    console.log(`sheet: ${out}  (cell n = time ${times.map((t, i) => `${i}:${t}`).join(' ')})`);
  }
  for (const f of files) console.log(f);
}
await browser.close();
server.close();
