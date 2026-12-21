import { useEffect, useRef } from "react";

export const ORB_CSS = 164;
export const CLOUD_RADIUS = 46;
export const CURSOR_SCALE_BASE = 1.08;
export const DOCKED_ARROW_ANGLE = -0.61;
export const CURSOR_TIP_LOCAL_Y = -15.98;

export class Spring {
  value: number;
  target: number;
  vel: number;
  stiffness: number;
  damping: number;
  mass: number;

  constructor(initial: number, stiffness = 320, damping = 22, mass = 1.0) {
    this.value = initial;
    this.target = initial;
    this.vel = 0;
    this.stiffness = stiffness;
    this.damping = damping;
    this.mass = mass;
  }

  set(t: number) {
    this.target = t;
  }

  snap(v: number) {
    this.value = v;
    this.target = v;
    this.vel = 0;
  }

  kick(impulse: number) {
    this.vel += impulse;
  }

  tune(stiffness: number, damping: number, mass = 1.0) {
    this.stiffness = stiffness;
    this.damping = damping;
    this.mass = mass;
  }

  step(dt: number) {
    const h = Math.min(dt, 0.032);
    const sub = h > 0.016 ? 2 : 1;
    const sh = h / sub;
    for (let i = 0; i < sub; i++) {
      const f = -this.stiffness * (this.value - this.target) - this.damping * this.vel;
      this.vel += (f / this.mass) * sh;
      this.value += this.vel * sh;
    }
  }
}

export function buildUniform6LobeCloudPath(cx: number, cy: number, radius: number): Path2D {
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

export function buildCursorPathCentered(s = CURSOR_SCALE_BASE): Path2D {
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

export function buildCursorPathTipAnchored(s = CURSOR_SCALE_BASE): Path2D {
  const ty = -CURSOR_TIP_LOCAL_Y;
  const p = new Path2D();
  p.moveTo(-3.6 * s, -10.8 * s + ty);
  p.bezierCurveTo(-1.7 * s, -14.8 * s + ty, 1.7 * s, -14.8 * s + ty, 3.6 * s, -10.8 * s + ty);
  p.lineTo(11.8 * s, 5.9 * s + ty);
  p.bezierCurveTo(13.5 * s, 9.4 * s + ty, 10.9 * s, 13.2 * s + ty, 7.1 * s, 12.1 * s + ty);
  p.lineTo(2.3 * s, 10.4 * s + ty);
  p.bezierCurveTo(0.8 * s, 9.8 * s + ty, -0.8 * s, 9.8 * s + ty, -2.3 * s, 10.4 * s + ty);
  p.lineTo(-7.1 * s, 12.1 * s + ty);
  p.bezierCurveTo(-10.9 * s, 13.2 * s + ty, -13.5 * s, 9.4 * s + ty, -11.8 * s, 5.9 * s + ty);
  p.closePath();
  return p;
}

function lerpColorLinear(a: [number, number, number], b: [number, number, number], t: number): string {
  const k = Math.max(0, Math.min(1, t));
  const r = Math.round(a[0] + (b[0] - a[0]) * k);
  const g = Math.round(a[1] + (b[1] - a[1]) * k);
  const bl = Math.round(a[2] + (b[2] - a[2]) * k);
  return `rgb(${r},${g},${bl})`;
}

function evalBreathPhase(t: number, period = 3.3): number {
  const u = (((t % period) + period) % period) / period;
  if (u < 0.42) return 0.5 * (1 - Math.cos(Math.PI * (u / 0.42)));
  const ex = (u - 0.42) / 0.58;
  return 0.5 * (1 + Math.cos(Math.PI * Math.pow(ex, 1.15)));
}

function bakeBevel(
  bctx: CanvasRenderingContext2D,
  cloudPath: Path2D,
  dpr: number,
  blur: number,
  ox: number,
  oy: number,
  col: string,
) {
  bctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  bctx.clearRect(0, 0, ORB_CSS, ORB_CSS);
  bctx.save();
  bctx.clip(cloudPath);
  const inv = new Path2D();
  inv.rect(-150, -150, ORB_CSS + 300, ORB_CSS + 300);
  inv.addPath(cloudPath);
  bctx.translate(-1400, 0);
  bctx.shadowColor = col;
  bctx.shadowBlur = blur * dpr;
  bctx.shadowOffsetX = (1400 + ox) * dpr;
  bctx.shadowOffsetY = oy * dpr;
  bctx.fillStyle = "#fff";
  bctx.fill(inv, "evenodd");
  bctx.restore();
}

function bakeSlot(
  sctx: CanvasRenderingContext2D,
  cursorPathCentered: Path2D,
  dpr: number,
  cx: number,
  cy: number,
  fillTop: string,
  fillBot: string,
  innerShadowCol: string,
  rimLightCol: string,
) {
  sctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  sctx.clearRect(0, 0, ORB_CSS, ORB_CSS);
  sctx.save();
  sctx.translate(cx, cy + 0.5);
  sctx.rotate(DOCKED_ARROW_ANGLE);

  const invCursor = new Path2D();
  invCursor.rect(-120, -120, 240, 240);
  invCursor.addPath(cursorPathCentered);

  const cavGrad = sctx.createLinearGradient(-10, -12, 10, 14);
  cavGrad.addColorStop(0, fillTop);
  cavGrad.addColorStop(1, fillBot);
  sctx.fillStyle = cavGrad;
  sctx.fill(cursorPathCentered);

  sctx.save();
  sctx.clip(cursorPathCentered);
  sctx.save();
  sctx.translate(-1200, 0);
  sctx.shadowColor = innerShadowCol;
  sctx.shadowBlur = 3.2 * dpr;
  sctx.shadowOffsetX = (1200 + 1.1) * dpr;
  sctx.shadowOffsetY = 1.4 * dpr;
  sctx.fillStyle = "#000";
  sctx.fill(invCursor, "evenodd");
  sctx.restore();

  sctx.save();
  sctx.translate(-1200, 0);
  sctx.shadowColor = rimLightCol;
  sctx.shadowBlur = 1.8 * dpr;
  sctx.shadowOffsetX = (1200 - 0.9) * dpr;
  sctx.shadowOffsetY = -1.1 * dpr;
  sctx.fillStyle = "#fff";
  sctx.fill(invCursor, "evenodd");
  sctx.restore();
  sctx.restore();

  sctx.restore();
}

export function SkydiveOrbCanvas({
  size = 128,
  detached = false,
  lightTheme = false,
  animate = true,
  jellyAngle = -2.1,
}: {
  size?: number;
  detached?: boolean;
  lightTheme?: boolean;
  animate?: boolean;
  jellyAngle?: number;
}) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const springsRef = useRef({
    stretch: new Spring(0, 300, 15, 1.0),
    pull: new Spring(0, 300, 17, 1.0),
    arrowScale: new Spring(1, 350, 18, 1.0),
    prevDetached: detached,
  });

  useEffect(() => {
    const sp = springsRef.current;
    if (sp.prevDetached !== detached) {
      sp.prevDetached = detached;
      if (detached) {
        sp.stretch.tune(330, 16, 1.0);
        sp.stretch.kick(2.0);
        sp.pull.kick(5.5);
      } else {
        sp.stretch.tune(280, 13, 1.0);
        sp.stretch.kick(-2.2);
        sp.pull.kick(1.3);
        sp.arrowScale.snap(0.84);
        sp.arrowScale.set(1.0);
        sp.arrowScale.kick(3.2);
      }
    } else {
      sp.stretch.kick(-2.4);
      sp.arrowScale.snap(0.86);
      sp.arrowScale.set(1.0);
      sp.arrowScale.kick(2.8);
    }
  }, [detached]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 3);
    canvas.width = Math.round(ORB_CSS * dpr);
    canvas.height = Math.round(ORB_CSS * dpr);

    const cx = ORB_CSS / 2;
    const cy = ORB_CSS / 2;
    const cloudPath = buildUniform6LobeCloudPath(cx, cy, CLOUD_RADIUS);
    const cursorPath = buildCursorPathCentered();

    const bevelWide = document.createElement("canvas");
    bevelWide.width = canvas.width;
    bevelWide.height = canvas.height;
    const bwCtx = bevelWide.getContext("2d")!;
    bakeBevel(bwCtx, cloudPath, dpr, 13.0, 2.2, 2.8, "rgba(255,255,255,0.68)");

    const bevelRim = document.createElement("canvas");
    bevelRim.width = canvas.width;
    bevelRim.height = canvas.height;
    const brCtx = bevelRim.getContext("2d")!;
    bakeBevel(brCtx, cloudPath, dpr, 2.8, 0.8, 1.0, "rgba(255,255,255,0.92)");

    const slotCanvas = document.createElement("canvas");
    slotCanvas.width = canvas.width;
    slotCanvas.height = canvas.height;
    const slotCtx = slotCanvas.getContext("2d")!;
    if (lightTheme) {
      bakeSlot(
        slotCtx,
        cursorPath,
        dpr,
        cx,
        cy,
        "rgba(58, 92, 138, 0.28)",
        "rgba(88, 128, 178, 0.20)",
        "rgba(18, 42, 76, 0.34)",
        "rgba(255, 255, 255, 0.60)",
      );
    } else {
      bakeSlot(
        slotCtx,
        cursorPath,
        dpr,
        cx,
        cy,
        "rgba(44, 58, 82, 0.44)",
        "rgba(70, 92, 124, 0.32)",
        "rgba(12, 20, 34, 0.50)",
        "rgba(235, 246, 255, 0.44)",
      );
    }

    const noiseCanvas = document.createElement("canvas");
    noiseCanvas.width = 48;
    noiseCanvas.height = 48;
    const nctx = noiseCanvas.getContext("2d")!;
    const img = nctx.createImageData(48, 48);
    for (let i = 0; i < img.data.length; i += 4) {
      const v = 118 + Math.floor(Math.random() * 20);
      img.data[i] = v;
      img.data[i + 1] = v;
      img.data[i + 2] = v;
      img.data[i + 3] = 10;
    }
    nctx.putImageData(img, 0, 0);
    const noisePattern = ctx.createPattern(noiseCanvas, "repeat");

    const pal = lightTheme
      ? {
          topEx: [164, 214, 255] as [number, number, number],
          topIn: [238, 248, 255] as [number, number, number],
          midEx: [86, 166, 252] as [number, number, number],
          midIn: [182, 224, 255] as [number, number, number],
          coreEx: [52, 128, 236] as [number, number, number],
          coreIn: [128, 192, 252] as [number, number, number],
          causticA: "rgba(200, 244, 255, 0.36)",
          causticB: "rgba(176, 196, 255, 0.28)",
        }
      : {
          topEx: [196, 222, 246] as [number, number, number],
          topIn: [242, 249, 255] as [number, number, number],
          midEx: [142, 180, 226] as [number, number, number],
          midIn: [208, 232, 252] as [number, number, number],
          coreEx: [108, 144, 198] as [number, number, number],
          coreIn: [166, 200, 236] as [number, number, number],
          causticA: "rgba(210, 242, 255, 0.32)",
          causticB: "rgba(166, 186, 242, 0.24)",
        };

    let rafId = 0;
    let lastMs = performance.now();

    const draw = (now: number) => {
      const dt = Math.min((now - lastMs) / 1000, 0.05);
      lastMs = now;
      const t = now / 1000;
      const sp = springsRef.current;
      sp.stretch.step(dt);
      sp.pull.step(dt);
      sp.arrowScale.step(dt);

      const breath = animate ? evalBreathPhase(t, 3.3) : 0.45;
      const uniformBreathScale = 1 + breath * 0.052;
      const colorT = Math.min(1, breath);

      const lightAngle = -Math.PI * 0.72 + (animate ? 0.16 * Math.sin(t * 0.58) : 0);
      const lx = Math.cos(lightAngle);
      const ly = Math.sin(lightAngle);

      const d = Math.max(-0.28, Math.min(0.32, sp.stretch.value));
      const sPar = 1 + d;
      const sPerp = 1 / Math.sqrt(Math.max(0.55, sPar));
      const pullPx = sp.pull.value;

      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, ORB_CSS, ORB_CSS);

      ctx.save();
      ctx.translate(cx + Math.cos(jellyAngle) * pullPx, cy + Math.sin(jellyAngle) * pullPx);
      ctx.scale(uniformBreathScale, uniformBreathScale);
      ctx.rotate(jellyAngle);
      ctx.scale(sPar, sPerp);
      ctx.rotate(-jellyAngle);
      ctx.translate(-cx, -cy);

      // Grounded soft shadow
      ctx.save();
      ctx.shadowColor = lightTheme ? "rgba(28, 86, 174, 0.18)" : "rgba(0, 0, 0, 0.36)";
      ctx.shadowBlur = 14;
      ctx.shadowOffsetY = 5;
      ctx.fillStyle = lerpColorLinear(pal.midEx, pal.midIn, colorT);
      ctx.fill(cloudPath);
      ctx.restore();

      ctx.save();
      ctx.clip(cloudPath);

      // Layer 1: Swaying translucent sky-to-periwinkle body
      const bodyGrad = ctx.createLinearGradient(
        cx + lx * CLOUD_RADIUS * 1.05,
        cy + ly * CLOUD_RADIUS * 1.05,
        cx - lx * CLOUD_RADIUS * 1.05,
        cy - ly * CLOUD_RADIUS * 1.05,
      );
      bodyGrad.addColorStop(0.0, lerpColorLinear(pal.topEx, pal.topIn, colorT));
      bodyGrad.addColorStop(0.45, lerpColorLinear(pal.midEx, pal.midIn, colorT));
      bodyGrad.addColorStop(1.0, lerpColorLinear(pal.coreEx, pal.coreIn, colorT));
      ctx.fillStyle = bodyGrad;
      ctx.fillRect(0, 0, ORB_CSS, ORB_CSS);

      // Layer 2: Orbiting inner caustics at coprime frequencies
      ctx.save();
      ctx.globalCompositeOperation = "screen";
      const c1x = cx + Math.cos(t * 0.41) * (CLOUD_RADIUS * 0.34);
      const c1y = cy + Math.sin(t * 0.29) * (CLOUD_RADIUS * 0.32) - breath * 2.2;
      const g1 = ctx.createRadialGradient(c1x, c1y, 1, c1x, c1y, CLOUD_RADIUS * 0.68);
      g1.addColorStop(0, pal.causticA);
      g1.addColorStop(1, "rgba(255,255,255,0)");
      ctx.fillStyle = g1;
      ctx.fillRect(0, 0, ORB_CSS, ORB_CSS);

      const c2x = cx + Math.cos(t * -0.33 + 1.4) * (CLOUD_RADIUS * 0.30);
      const c2y = cy + Math.sin(t * 0.53) * (CLOUD_RADIUS * 0.28);
      const g2 = ctx.createRadialGradient(c2x, c2y, 1, c2x, c2y, CLOUD_RADIUS * 0.56);
      g2.addColorStop(0, pal.causticB);
      g2.addColorStop(1, "rgba(255,255,255,0)");
      ctx.fillStyle = g2;
      ctx.fillRect(0, 0, ORB_CSS, ORB_CSS);
      ctx.restore();

      // Layer 3: Velvety broad inner cushion bevel + tight Fresnel frost
      ctx.globalAlpha = 0.52 + colorT * 0.32;
      ctx.drawImage(bevelWide, 0, 0, ORB_CSS, ORB_CSS);
      ctx.globalAlpha = 0.58 + colorT * 0.34;
      ctx.drawImage(bevelRim, 0, 0, ORB_CSS, ORB_CSS);
      ctx.globalAlpha = 1.0;

      // Layer 4: Subtle curved top-left glass meniscus glint
      ctx.save();
      ctx.globalCompositeOperation = "screen";
      const sx = cx + lx * CLOUD_RADIUS * 0.42;
      const sy = cy + ly * CLOUD_RADIUS * 0.42 - breath * 1.4;
      ctx.translate(sx, sy);
      ctx.rotate(lightAngle + Math.PI * 0.5);
      ctx.scale(1.0, 0.45);
      const spec = ctx.createRadialGradient(0, 0, 0, 0, 0, CLOUD_RADIUS * 0.32);
      spec.addColorStop(0, `rgba(255,255,255,${(0.36 + colorT * 0.22).toFixed(3)})`);
      spec.addColorStop(1, "rgba(255,255,255,0)");
      ctx.fillStyle = spec;
      ctx.beginPath();
      ctx.arc(0, 0, CLOUD_RADIUS * 0.32, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();

      if (noisePattern) {
        ctx.save();
        ctx.globalCompositeOperation = "overlay";
        ctx.fillStyle = noisePattern;
        ctx.fillRect(0, 0, ORB_CSS, ORB_CSS);
        ctx.restore();
      }

      ctx.restore(); // end clip

      // Layer 5: Double-rim glass refraction hairline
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

      // Layer 6: Docked matte charcoal-slate cursor or recessed slot
      if (detached) {
        ctx.drawImage(slotCanvas, 0, 0, ORB_CSS, ORB_CSS);
      } else {
        const as = Math.max(0.75, Math.min(1.25, sp.arrowScale.value));
        ctx.save();
        ctx.translate(cx, cy + 0.5);
        ctx.rotate(DOCKED_ARROW_ANGLE);
        ctx.scale(as, as);
        const arrowGrad = ctx.createLinearGradient(-8, -12, 8, 12);
        arrowGrad.addColorStop(0, "#364250");
        arrowGrad.addColorStop(0.55, "#2b3542");
        arrowGrad.addColorStop(1, "#212934");
        ctx.fillStyle = arrowGrad;
        ctx.fill(cursorPath);
        ctx.restore();
      }

      ctx.restore();

      if (animate) {
        rafId = requestAnimationFrame(draw);
      }
    };

    rafId = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(rafId);
  }, [detached, lightTheme, animate, jellyAngle]);

  return (
    <canvas
      ref={canvasRef}
      style={{ width: size, height: size }}
      className="block pointer-events-none select-none"
      aria-hidden="true"
    />
  );
}
