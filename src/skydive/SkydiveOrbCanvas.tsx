import { useEffect, useRef } from "react";

const ORB_CSS = 76;
const CLOUD_RADIUS = 24;
const CURSOR_SCALE = 0.88;
const DOCKED_ARROW_ANGLE = -0.58;

function buildUniform6LobeCloudPath(cx: number, cy: number, radius: number): Path2D {
  const N = 6;
  const ringR = radius * 0.50;
  const lobeR = radius * 0.50;
  const filletR = radius * 0.24;
  const baseRot = (12 * Math.PI) / 180;

  const lobes: { x: number; y: number; r: number }[] = [];
  for (let i = 0; i < N; i++) {
    const ang = baseRot + (i * Math.PI * 2) / N;
    lobes.push({ x: cx + Math.cos(ang) * ringR, y: cy + Math.sin(ang) * ringR, r: lobeR });
  }

  const fillets: {
    fx: number;
    fy: number;
    exitAngOnA: number;
    enterAngOnB: number;
    startAngOnF: number;
    endAngOnF: number;
    enterX: number;
    enterY: number;
  }[] = [];

  for (let i = 0; i < N; i++) {
    const a = lobes[i];
    const b = lobes[(i + 1) % N];
    const dx = b.x - a.x;
    const dy = b.y - a.y;
    const L = Math.hypot(dx, dy);
    const ux = dx / L;
    const uy = dy / L;
    const nx = uy;
    const ny = -ux;

    const Ra = a.r + filletR;
    const Rb = b.r + filletR;
    const proj = (Ra * Ra - Rb * Rb + L * L) / (2 * L);
    const h = Math.sqrt(Math.max(0, Ra * Ra - proj * proj));

    const fx = a.x + proj * ux + h * nx;
    const fy = a.y + proj * uy + h * ny;
    const exitX = a.x + (a.r / Ra) * (fx - a.x);
    const exitY = a.y + (a.r / Ra) * (fy - a.y);
    const enterX = b.x + (b.r / Rb) * (fx - b.x);
    const enterY = b.y + (b.r / Rb) * (fy - b.y);

    fillets.push({
      fx,
      fy,
      exitAngOnA: Math.atan2(exitY - a.y, exitX - a.x),
      enterAngOnB: Math.atan2(enterY - b.y, enterX - b.x),
      startAngOnF: Math.atan2(exitY - fy, exitX - fx),
      endAngOnF: Math.atan2(enterY - fy, enterX - fx),
      enterX,
      enterY,
    });
  }

  const path = new Path2D();
  for (let i = 0; i < N; i++) {
    const prev = fillets[(i - 1 + N) % N];
    const curr = fillets[i];
    const lobe = lobes[i];
    if (i === 0) path.moveTo(prev.enterX, prev.enterY);
    path.arc(lobe.x, lobe.y, lobe.r, prev.enterAngOnB, curr.exitAngOnA, false);
    path.arc(curr.fx, curr.fy, filletR, curr.startAngOnF, curr.endAngOnF, true);
  }
  path.closePath();
  return path;
}

function buildCursorPathCentered(s = CURSOR_SCALE): Path2D {
  const p = new Path2D();
  p.moveTo(-3.6 * s, -10.8 * s);
  p.bezierCurveTo(-1.7 * s, -14.8 * s, 1.7 * s, -14.8 * s, 3.6 * s, -10.8 * s);
  p.lineTo(11.8 * s, 5.9 * s);
  p.bezierCurveTo(13.5 * s, 9.4 * s, 10.9 * s, 13.2 * s, 7.1 * s, 12.1 * s);
  p.lineTo(2.3 * s, 10.4 * s);
  p.bezierCurveTo(0.8 * s, 9.8 * s, -0.8 * s, 9.8 * s, -2.3 * s, 10.4 * s);
  p.lineTo(-7.1 * s, 12.1 * s);
  p.bezierCurveTo(-10.9 * s, 13.2 * s, -13.5 * s, 9.4 * s, -11.8 * s, 5.9 * s);
  p.closePath();
  return p;
}

function lerpColor(a: [number, number, number], b: [number, number, number], t: number): string {
  const r = Math.round(a[0] + (b[0] - a[0]) * t);
  const g = Math.round(a[1] + (b[1] - a[1]) * t);
  const bl = Math.round(a[2] + (b[2] - a[2]) * t);
  return `rgb(${r},${g},${bl})`;
}

/**
 * 6-Lobe Liquid-Glass Cloud Orb with orbiting caustics, double-rim glass refraction hairline,
 * velvety inner cushion bevel, and docked matte charcoal-slate cursor.
 */
export function SkydiveOrbCanvas({
  size = 64,
  detached = false,
  lightTheme = false,
  animate = true,
}: {
  size?: number;
  detached?: boolean;
  lightTheme?: boolean;
  animate?: boolean;
}) {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 3);
    const w = Math.round(ORB_CSS * dpr);
    const h = Math.round(ORB_CSS * dpr);
    canvas.width = w;
    canvas.height = h;

    const cx = ORB_CSS / 2;
    const cy = ORB_CSS / 2;
    const cloudPath = buildUniform6LobeCloudPath(cx, cy, CLOUD_RADIUS);
    const cursorPath = buildCursorPathCentered();

    const invPath = new Path2D();
    invPath.rect(-300, -300, ORB_CSS + 600, ORB_CSS + 600);
    invPath.addPath(cloudPath);

    const makeBevel = (blur: number, alpha: number) => {
      const off = document.createElement("canvas");
      off.width = w;
      off.height = h;
      const octx = off.getContext("2d")!;
      octx.setTransform(dpr, 0, 0, dpr, 0, 0);
      octx.clip(cloudPath);
      octx.translate(-2000, 0);
      octx.shadowColor = `rgba(255,255,255,${alpha})`;
      octx.shadowBlur = blur * dpr;
      octx.shadowOffsetX = 2000 * dpr;
      octx.shadowOffsetY = 0;
      octx.fillStyle = "#fff";
      octx.fill(invPath, "evenodd");
      return off;
    };

    const bevelWide = makeBevel(8.5, 0.9);
    const bevelRim = makeBevel(3.0, 0.95);

    let rafId = 0;
    const t0 = performance.now();

    const draw = (now: number) => {
      const t = animate ? (now - t0) / 1000 : 0.6;
      const breath = animate ? 0.5 + 0.5 * Math.sin((t * Math.PI * 2) / 3.4) : 0.45;
      const scale = 1 + breath * 0.048;

      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, ORB_CSS, ORB_CSS);

      const lightAngle = -Math.PI * 0.72 + 0.14 * Math.sin(t * 0.58);
      const lx = Math.cos(lightAngle);
      const ly = Math.sin(lightAngle);

      ctx.save();
      ctx.translate(cx, cy);
      ctx.scale(scale, scale);
      ctx.translate(-cx, -cy);

      const pal = lightTheme
        ? {
            topEx: [164, 214, 255] as [number, number, number],
            topIn: [238, 248, 255] as [number, number, number],
            midEx: [86, 166, 252] as [number, number, number],
            midIn: [182, 224, 255] as [number, number, number],
            coreEx: [52, 128, 236] as [number, number, number],
            coreIn: [128, 192, 252] as [number, number, number],
          }
        : {
            topEx: [196, 222, 246] as [number, number, number],
            topIn: [242, 249, 255] as [number, number, number],
            midEx: [142, 180, 226] as [number, number, number],
            midIn: [208, 232, 252] as [number, number, number],
            coreEx: [108, 144, 198] as [number, number, number],
            coreIn: [166, 200, 236] as [number, number, number],
          };

      // Soft grounded shadow
      ctx.save();
      ctx.shadowColor = lightTheme ? "rgba(28, 86, 174, 0.18)" : "rgba(0, 0, 0, 0.36)";
      ctx.shadowBlur = 9;
      ctx.shadowOffsetY = 3;
      ctx.fillStyle = lerpColor(pal.midEx, pal.midIn, breath);
      ctx.fill(cloudPath);
      ctx.restore();

      // Liquid-glass clipped interior
      ctx.save();
      ctx.clip(cloudPath);

      const bodyGrad = ctx.createLinearGradient(
        cx + lx * CLOUD_RADIUS * 1.05,
        cy + ly * CLOUD_RADIUS * 1.05,
        cx - lx * CLOUD_RADIUS * 1.05,
        cy - ly * CLOUD_RADIUS * 1.05,
      );
      bodyGrad.addColorStop(0, lerpColor(pal.topEx, pal.topIn, breath));
      bodyGrad.addColorStop(0.45, lerpColor(pal.midEx, pal.midIn, breath));
      bodyGrad.addColorStop(1, lerpColor(pal.coreEx, pal.coreIn, breath));
      ctx.fillStyle = bodyGrad;
      ctx.fillRect(0, 0, ORB_CSS, ORB_CSS);

      // Orbiting inner caustics
      ctx.save();
      ctx.globalCompositeOperation = "screen";
      const c1x = cx + Math.cos(t * 0.41) * (CLOUD_RADIUS * 0.34);
      const c1y = cy + Math.sin(t * 0.29) * (CLOUD_RADIUS * 0.32) - breath * 1.6;
      const g1 = ctx.createRadialGradient(c1x, c1y, 1, c1x, c1y, CLOUD_RADIUS * 0.68);
      g1.addColorStop(0, "rgba(210, 242, 255, 0.34)");
      g1.addColorStop(1, "rgba(255,255,255,0)");
      ctx.fillStyle = g1;
      ctx.fillRect(0, 0, ORB_CSS, ORB_CSS);

      const c2x = cx + Math.cos(t * -0.33 + 1.4) * (CLOUD_RADIUS * 0.3);
      const c2y = cy + Math.sin(t * 0.53) * (CLOUD_RADIUS * 0.28);
      const g2 = ctx.createRadialGradient(c2x, c2y, 1, c2x, c2y, CLOUD_RADIUS * 0.56);
      g2.addColorStop(0, "rgba(166, 186, 242, 0.24)");
      g2.addColorStop(1, "rgba(255,255,255,0)");
      ctx.fillStyle = g2;
      ctx.fillRect(0, 0, ORB_CSS, ORB_CSS);
      ctx.restore();

      // Velvety broad inner bevel & Fresnel rim
      ctx.globalAlpha = 0.52 + breath * 0.3;
      ctx.drawImage(bevelWide, 0, 0, ORB_CSS, ORB_CSS);
      ctx.globalAlpha = 0.58 + breath * 0.32;
      ctx.drawImage(bevelRim, 0, 0, ORB_CSS, ORB_CSS);
      ctx.globalAlpha = 1.0;

      // Top-left glass meniscus glint
      ctx.save();
      ctx.globalCompositeOperation = "screen";
      const sx = cx + lx * CLOUD_RADIUS * 0.42;
      const sy = cy + ly * CLOUD_RADIUS * 0.42 - breath * 1.1;
      ctx.translate(sx, sy);
      ctx.rotate(lightAngle + Math.PI * 0.5);
      ctx.scale(1.0, 0.45);
      const spec = ctx.createRadialGradient(0, 0, 0, 0, 0, CLOUD_RADIUS * 0.32);
      spec.addColorStop(0, `rgba(255,255,255,${(0.34 + breath * 0.2).toFixed(3)})`);
      spec.addColorStop(1, "rgba(255,255,255,0)");
      ctx.fillStyle = spec;
      ctx.beginPath();
      ctx.arc(0, 0, CLOUD_RADIUS * 0.32, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();

      ctx.restore(); // end clip

      // Double-rim refraction hairline
      const outerRim = ctx.createLinearGradient(
        cx + lx * CLOUD_RADIUS,
        cy + ly * CLOUD_RADIUS,
        cx - lx * CLOUD_RADIUS,
        cy - ly * CLOUD_RADIUS,
      );
      outerRim.addColorStop(0, "rgba(255, 255, 255, 0.90)");
      outerRim.addColorStop(0.48, "rgba(220, 238, 255, 0.22)");
      outerRim.addColorStop(1, "rgba(195, 232, 255, 0.56)");
      ctx.lineWidth = 1.15;
      ctx.strokeStyle = outerRim;
      ctx.stroke(cloudPath);

      // Docked matte charcoal-slate cursor (or recessed slot when detached)
      ctx.save();
      ctx.translate(cx, cy + 0.5);
      ctx.rotate(DOCKED_ARROW_ANGLE);
      if (detached) {
        ctx.fillStyle = lightTheme ? "rgba(58, 92, 138, 0.26)" : "rgba(44, 58, 82, 0.44)";
        ctx.fill(cursorPath);
      } else {
        const arrowGrad = ctx.createLinearGradient(-8, -12, 8, 12);
        arrowGrad.addColorStop(0, "#364250");
        arrowGrad.addColorStop(0.55, "#2b3542");
        arrowGrad.addColorStop(1, "#212934");
        ctx.fillStyle = arrowGrad;
        ctx.fill(cursorPath);
      }
      ctx.restore();

      ctx.restore();

      if (animate) {
        rafId = requestAnimationFrame(draw);
      }
    };

    rafId = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(rafId);
  }, [detached, lightTheme, animate]);

  return (
    <canvas
      ref={canvasRef}
      style={{ width: size, height: size }}
      className="block pointer-events-none select-none"
      aria-hidden="true"
    />
  );
}
