# Glimpse 宣传片工程

47.5 秒、竖版 9:16（1080×1920）、60fps、120 BPM，无旁白。画面是 HTML/SVG/Canvas 动态图形，由无头 Chrome 逐帧确定性渲染；配乐用 numpy/scipy 程序合成。

字体：中文 Noto Sans SC，英文与数字 Unbounded，等宽 Space Mono；片中复刻的应用界面用 Windows 实际渲染的 Segoe UI、Microsoft YaHei UI 和 Cascadia Mono。

| 交付物 | 说明 |
| --- | --- |
| `main.mp4` | 成片，H.264 1080×1920 60fps，AAC 320k |
| `cover.png` | 竖版封面 3:4 |
| `cover34.png` | 横版封面 4:3 |
| `publish.md` | 各平台发布文案 |

## 目录

```
video/
├── src/                 舞台与镜头
│   ├── timeline.js      镜头窗口、剪辑表 cut（成片由哪些源时间段拼成）、运动模糊区间
│   ├── scenes/S01–S30   每个镜头一个模块：mount(root) 建 DOM，update(t) 按时间摆位
│   └── lib/             共享组件：小球 orb、面板 panel、桌面 desk、字幕 caption、HUD、特效
├── audio/               synth.py 合成引擎，score.py 编排，输出 music.wav
├── covers/              封面页面
├── render/              渲染脚本
└── assets/              真实截图与应用图标
```

## 渲染

需要 Node.js、pnpm、Python 3（numpy、scipy、soundfile）、ffmpeg，以及本机 Chrome 或 Edge。

```powershell
pnpm install
python audio/score.py                                   # 生成 audio/music.wav（按剪辑后的输出时间编排）
node render/render.mjs                                  # 渲染 main.mp4（默认 3 路并行）
node render/still.mjs --from 28 --to 34 --every 0.5 --sheet    # 抽帧检查，输出到 build/stills/
node render/still.mjs --page /covers/cover.html --size 1080x1440 --scale 1.3333333 --out cover.png
node render/still.mjs --page /covers/cover34.html --size 1440x1080 --scale 1.3333333 --out cover34.png
```

`render.mjs` 参数：`--from/--to` 秒数区间，`--workers` 并行浏览器数，`--crf` 画质，`--noblur` 关闭运动模糊，`--audio none` 只出画面。
