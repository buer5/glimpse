import { useEffect, useRef } from "react";

export const ORB_CSS = 92;

// Script-extracted 1:1 subpixel cursor contour relative to cloud center; tip is at (-8.25, -8.25).
const OFFICIAL_CURSOR_REL_CENTER: readonly [number, number][] = [
  [-6.39, -9.39], [-8.25, -8.25], [-9.21, -6.30], [-9.16, -4.03],
  [-8.64, -1.72], [-7.95,  0.55], [-7.29,  2.85], [-6.66,  5.16],
  [-5.92,  7.42], [-4.91,  9.50], [-3.32, 11.02], [-1.23, 11.53],
  [ 0.82, 10.85], [ 2.29,  9.19], [ 3.17,  7.03], [ 4.18,  5.00],
  [ 5.90,  3.59], [ 7.97,  2.52], [ 9.76,  1.12], [10.68, -0.86],
  [10.46, -3.03], [ 9.15, -4.78], [ 7.14, -5.89], [ 4.92, -6.74],
  [ 2.67, -7.51], [ 0.38, -8.18], [-1.88, -8.90], [-4.14, -9.49],
];
const CURSOR_TIP_X = -8.25;
const CURSOR_TIP_Y = -8.25;

function tracePointerArrow(c: CanvasRenderingContext2D, scale = 1, fromCloudCenter = false) {
  const pts = OFFICIAL_CURSOR_REL_CENTER;
  const n = pts.length;
  const ox = fromCloudCenter ? 0 : -CURSOR_TIP_X;
  const oy = fromCloudCenter ? 0 : -CURSOR_TIP_Y;
  const px = (i: number) => (pts[(i + n) % n][0] + ox) * scale;
  const py = (i: number) => (pts[(i + n) % n][1] + oy) * scale;

  c.beginPath();
  const sx = (px(n - 1) + px(0)) * 0.5;
  const sy = (py(n - 1) + py(0)) * 0.5;
  c.moveTo(sx, sy);
  for (let i = 0; i < n; i++) {
    const x1 = px(i);
    const y1 = py(i);
    const x2 = (px(i) + px(i + 1)) * 0.5;
    const y2 = (py(i) + py(i + 1)) * 0.5;
    c.quadraticCurveTo(x1, y1, x2, y2);
  }
  c.closePath();
}

function smoothstep(e0: number, e1: number, x: number): number {
  const t = Math.max(0, Math.min(1, (x - e0) / (e1 - e0)));
  return t * t * (3 - 2 * t);
}

const lerp = (a: number, b: number, t: number) => a + (b - a) * t;

export function SkydiveOrbCanvas({
  size = ORB_CSS,
  detached = false,
  speaking = false,
  animate = true,
}: {
  size?: number;
  detached?: boolean;
  speaking?: boolean;
  animate?: boolean;
}) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const stateRef = useRef({
    speakBlend: speaking ? 1 : 0,
    slotHollow: detached ? 1 : 0,
    speaking,
    detached,
  });
  stateRef.current.speaking = speaking;
  stateRef.current.detached = detached;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const octx = canvas.getContext("2d");
    if (!octx) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const W = Math.round(ORB_CSS * dpr);
    const H = Math.round(ORB_CSS * dpr);
    canvas.width = W;
    canvas.height = H;

    const orbOff = document.createElement("canvas");
    orbOff.width = W;
    orbOff.height = H;
    const offCtx = orbOff.getContext("2d")!;
    const orbImgData = offCtx.createImageData(W, H);

    let rafId = 0;
    let lastMs = performance.now();

    const draw = (now: number) => {
      const dt = Math.min((now - lastMs) / 1000, 0.05);
      lastMs = now;
      const nowSec = now / 1000;
      const st = stateRef.current;

      const targetSpeak = st.speaking ? 1 : 0;
      st.speakBlend += (targetSpeak - st.speakBlend) * Math.min(1, dt * 4.5);
      const targetHollow = st.detached ? 1 : 0;
      st.slotHollow += (targetHollow - st.slotHollow) * Math.min(1, dt * 11);

      const sb = st.speakBlend;
      const silentBreath = animate ? 0.5 - 0.5 * Math.cos((nowSec / 5.4) * Math.PI * 2) : 0.4;
      const speechEnv = animate
        ? 0.5 + 0.28 * Math.sin(nowSec * 2.4) + 0.15 * Math.sin(nowSec * 3.85 + 0.9) + 0.07 * Math.cos(nowSec * 5.3)
        : 0.5;
      const breath = lerp(silentBreath, Math.max(0, Math.min(1, speechEnv)), sb);

      const R0 = 32.71 * (1 + silentBreath * 0.012 + sb * (0.020 + breath * 0.028));
      const A6 = R0 * (0.0649 + sb * (0.008 + breath * 0.006));
      const A12 = R0 * 0.0160;
      const phi6 = (13.14 * Math.PI) / 180;
      const phi12 = (-1.80 * Math.PI) / 180;
      const cx = ORB_CSS * 0.5;
      const cy = ORB_CSS * 0.5;

      const sCoreR = 128 + (silentBreath - 0.5) * 6;
      const sCoreG = 160 + (silentBreath - 0.5) * 7;
      const sCoreB = 200 + (silentBreath - 0.5) * 8;
      const sRimR = 198 + (silentBreath - 0.5) * 6;
      const sRimG = 214 + (silentBreath - 0.5) * 6;
      const sRimB = 231 + (silentBreath - 0.5) * 5;

      const vCoreR = 18 + breath * 22;
      const vCoreG = 118 + breath * 28;
      const vCoreB = 238 + breath * 14;
      const vRimR = 136 + breath * 30;
      const vRimG = 202 + breath * 24;
      const vRimB = 252 + breath * 3;

      const coreR = lerp(sCoreR, vCoreR, sb);
      const coreG = lerp(sCoreG, vCoreG, sb);
      const coreB = lerp(sCoreB, vCoreB, sb);
      const rimR = lerp(sRimR, vRimR, sb);
      const rimG = lerp(sRimG, vRimG, sb);
      const rimB = lerp(sRimB, vRimB, sb);
      const rimPow = lerp(2.25, 2.05, sb);

      const data = orbImgData.data;
      const invDpr = 1 / dpr;
      let idx = 0;

      for (let py = 0; py < H; py++) {
        const dy = py * invDpr - cy;
        const yNorm = Math.max(-1, Math.min(1, dy / R0));
        const skyR = -yNorm * lerp(10, 12, sb);
        const skyG = -yNorm * lerp(14, 15, sb);
        const skyB = -yNorm * lerp(9, 7, sb);

        for (let px = 0; px < W; px++) {
          const dx = px * invDpr - cx;
          const r = Math.hypot(dx, dy);
          if (r > R0 + A6 + A12 + 2.4) {
            data[idx] = 0;
            data[idx + 1] = 0;
            data[idx + 2] = 0;
            data[idx + 3] = 0;
            idx += 4;
            continue;
          }
          const th = Math.atan2(dy, dx);
          const Rth = R0 + A6 * Math.cos(6 * (th - phi6)) + A12 * Math.cos(12 * (th - phi12));
          const s = Rth - r;
          if (s <= -1.4) {
            data[idx] = 0;
            data[idx + 1] = 0;
            data[idx + 2] = 0;
            data[idx + 3] = 0;
            idx += 4;
            continue;
          }
          const alpha = smoothstep(-1.4, 1.4, s);
          const u = Math.max(0, Math.min(1, 1 - s / Rth));
          const w = Math.pow(u, rimPow);

          data[idx] = Math.max(0, Math.min(255, Math.round(coreR + (rimR - coreR) * w + skyR)));
          data[idx + 1] = Math.max(0, Math.min(255, Math.round(coreG + (rimG - coreG) * w + skyG)));
          data[idx + 2] = Math.max(0, Math.min(255, Math.round(coreB + (rimB - coreB) * w + skyB)));
          data[idx + 3] = Math.round(alpha * 255);
          idx += 4;
        }
      }

      offCtx.putImageData(orbImgData, 0, 0);

      octx.setTransform(dpr, 0, 0, dpr, 0, 0);
      octx.clearRect(0, 0, ORB_CSS, ORB_CSS);

      octx.save();
      octx.shadowColor = sb > 0.3 ? "rgba(20, 116, 232, 0.28)" : "rgba(0, 0, 0, 0.34)";
      octx.shadowBlur = 9;
      octx.shadowOffsetY = 2.5;
      octx.drawImage(orbOff, 0, 0, ORB_CSS, ORB_CSS);
      octx.restore();

      octx.save();
      octx.translate(cx, cy);
      if (st.slotHollow > 0.02) {
        octx.globalAlpha = st.slotHollow * 0.20;
        tracePointerArrow(octx, 1.0, true);
        octx.fillStyle = "rgba(18, 38, 72, 0.55)";
        octx.fill();
      }
      if (st.slotHollow < 0.98) {
        octx.globalAlpha = 1 - st.slotHollow;
        tracePointerArrow(octx, 1.0, true);
        octx.fillStyle = "#2e3946";
        octx.fill();
      }
      octx.restore();

      if (animate) {
        rafId = requestAnimationFrame(draw);
      }
    };

    rafId = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(rafId);
  }, [animate]);

  return (
    <canvas
      ref={canvasRef}
      style={{ width: size, height: size }}
      className="block pointer-events-none select-none"
      aria-hidden="true"
    />
  );
}
