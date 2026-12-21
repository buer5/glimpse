import { useEffect, useRef, useState } from "react";
import type { ControlRunSnapshot, ControlSafetyTier } from "../shared/types";
import { SkydiveBarCanvas } from "./SkydiveBarApp";
import {
  buildCursorPathTipAnchored,
  SkydiveOrbCanvas,
  Spring,
} from "./SkydiveOrbCanvas";

type DemoPreset = "idle" | "listening" | "running" | "approval";
type DrawTool = "arrow" | "circle" | "box" | "line";

interface DrawPoint {
  x: number;
  y: number;
}

interface InkAnnotation {
  kind: DrawTool;
  points: DrawPoint[];
  color: string;
  cum: number[];
  progress: number;
  alpha: number;
  fading: boolean;
}

interface CalloutItem {
  id: number;
  x: number;
  y: number;
  text: string;
  fullText: string;
}

interface RippleItem {
  id: number;
  x: number;
  y: number;
}

function computeArcLengths(pts: DrawPoint[]): number[] {
  const cum = [0];
  for (let i = 1; i < pts.length; i++) {
    cum.push(cum[i - 1] + Math.hypot(pts[i].x - pts[i - 1].x, pts[i].y - pts[i - 1].y));
  }
  return cum;
}

function makeSnapshot(preset: DemoPreset): ControlRunSnapshot {
  const base: ControlRunSnapshot = {
    run_id: "demo-run",
    goal: "打开设置并检查网络状态",
    dry_run: false,
    safety_tier: "guarded_auto",
    active_router_tier: "hybrid",
    voice_listening: false,
    fallback_notice: null,
    status: "idle",
    step: 0,
    cost_usd: 0,
    message: "",
    pending_approval: null,
    history: [],
  };
  if (preset === "listening") return { ...base, voice_listening: true };
  if (preset === "running") return { ...base, status: "running", step: 2 };
  if (preset === "approval") {
    return {
      ...base,
      status: "waiting_approval",
      step: 3,
      pending_approval: {
        action: "点击「确认删除临时缓存」",
        reason: "高危操作确认",
      },
    };
  }
  return base;
}

export function SkydiveDemo() {
  const [preset, setPreset] = useState<DemoPreset>("listening");
  const [tier, setTier] = useState<ControlSafetyTier>("guarded_auto");
  const [goalInput, setGoalInput] = useState("");
  const [bgLight, setBgLight] = useState(false);
  const [tool, setTool] = useState<DrawTool>("arrow");
  const [inkColor, setInkColor] = useState("#f5c842");
  const [soundEnabled, setSoundEnabled] = useState(true);
  const [cursorOut, setCursorOut] = useState(false);
  const [callouts, setCallouts] = useState<CalloutItem[]>([]);
  const [ripples, setRipples] = useState<RippleItem[]>([]);

  const drawCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const cursorCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const cursorStageRef = useRef<HTMLDivElement | null>(null);
  const annotationsRef = useRef<InkAnnotation[]>([]);
  const draggingRef = useRef<{ active: boolean; start: DrawPoint; cur: DrawPoint; pts: DrawPoint[] }>({
    active: false,
    start: { x: 0, y: 0 },
    cur: { x: 0, y: 0 },
    pts: [],
  });
  const cursorSpringsRef = useRef({
    x: new Spring(420, 260, 22, 1.0),
    y: new Spring(240, 260, 22, 1.0),
    bank: new Spring(0, 280, 20, 1.0),
    scale: new Spring(0.01, 320, 19, 1.0),
    out: false,
  });
  const motesRef = useRef(
    Array.from({ length: 18 }, (_, i) => ({
      x: 80 + ((i * 137) % 1100),
      y: 90 + ((i * 97) % 620),
      vx: (i % 2 === 0 ? 1 : -1) * (8 + (i % 5) * 3),
      vy: -6 - (i % 4) * 3,
      r: 1.4 + (i % 3) * 0.7,
      phase: i * 0.7,
    })),
  );
  const audioCtxRef = useRef<AudioContext | null>(null);
  const calloutSeqRef = useRef(1);

  const playGlassSound = (kind: "pop" | "draw" | "dock") => {
    if (!soundEnabled) return;
    try {
      const Ctx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      if (!Ctx) return;
      if (!audioCtxRef.current) audioCtxRef.current = new Ctx();
      const actx = audioCtxRef.current;
      if (actx.state === "suspended") void actx.resume();
      const now = actx.currentTime;
      const osc = actx.createOscillator();
      const gain = actx.createGain();
      osc.type = "sine";
      if (kind === "pop") {
        osc.frequency.setValueAtTime(520, now);
        osc.frequency.exponentialRampToValueAtTime(860, now + 0.08);
        gain.gain.setValueAtTime(0.035, now);
        gain.gain.exponentialRampToValueAtTime(0.0001, now + 0.11);
      } else if (kind === "draw") {
        osc.frequency.setValueAtTime(680, now);
        osc.frequency.exponentialRampToValueAtTime(980, now + 0.06);
        gain.gain.setValueAtTime(0.025, now);
        gain.gain.exponentialRampToValueAtTime(0.0001, now + 0.09);
      } else {
        osc.frequency.setValueAtTime(640, now);
        osc.frequency.exponentialRampToValueAtTime(380, now + 0.12);
        gain.gain.setValueAtTime(0.03, now);
        gain.gain.exponentialRampToValueAtTime(0.0001, now + 0.13);
      }
      osc.connect(gain);
      gain.connect(actx.destination);
      osc.start(now);
      osc.stop(now + 0.14);
    } catch {
      // ignore audio errors
    }
  };

  useEffect(() => {
    const drawCanvas = drawCanvasRef.current;
    const cursorCanvas = cursorCanvasRef.current;
    if (!drawCanvas || !cursorCanvas) return;
    const dctx = drawCanvas.getContext("2d");
    const cctx = cursorCanvas.getContext("2d");
    if (!dctx || !cctx) return;

    const CURSOR_CSS = 160;
    const cursorPathTip = buildCursorPathTipAnchored();
    let dpr = Math.min(window.devicePixelRatio || 1, 3);

    const resize = () => {
      dpr = Math.min(window.devicePixelRatio || 1, 3);
      drawCanvas.width = Math.round(window.innerWidth * dpr);
      drawCanvas.height = Math.round(window.innerHeight * dpr);
      cursorCanvas.width = Math.round(CURSOR_CSS * dpr);
      cursorCanvas.height = Math.round(CURSOR_CSS * dpr);
    };
    resize();
    window.addEventListener("resize", resize);

    let rafId = 0;
    let lastMs = performance.now();
    const tick = (now: number) => {
      const dt = Math.min((now - lastMs) / 1000, 0.05);
      lastMs = now;
      const t = now / 1000;

      // Step detached cursor springs
      const cs = cursorSpringsRef.current;
      cs.x.step(dt);
      cs.y.step(dt);
      cs.bank.step(dt);
      cs.scale.step(dt);

      if (cursorStageRef.current) {
        const visible = cs.out || cs.scale.value > 0.06;
        cursorStageRef.current.style.opacity = visible ? "1" : "0";
        cursorStageRef.current.style.transform = `translate3d(${(cs.x.value - CURSOR_CSS / 2).toFixed(1)}px, ${(cs.y.value - CURSOR_CSS / 2).toFixed(1)}px, 0)`;
      }

      // Draw detached cursor with crisp white outline & velocity smear
      cctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      cctx.clearRect(0, 0, CURSOR_CSS, CURSOR_CSS);
      if (cs.scale.value > 0.05) {
        cctx.save();
        cctx.translate(CURSOR_CSS / 2, CURSOR_CSS / 2);
        cctx.rotate(-0.61 + cs.bank.value);
        cctx.scale(cs.scale.value, cs.scale.value);
        cctx.shadowColor = "rgba(0,0,0,0.34)";
        cctx.shadowBlur = 10;
        cctx.shadowOffsetY = 4;
        cctx.lineWidth = 2.6;
        cctx.strokeStyle = "rgba(255,255,255,0.92)";
        cctx.stroke(cursorPathTip);
        const grad = cctx.createLinearGradient(-8, 0, 8, 28);
        grad.addColorStop(0, "#364250");
        grad.addColorStop(1, "#212934");
        cctx.fillStyle = grad;
        cctx.fill(cursorPathTip);
        cctx.restore();
      }

      // Draw annotations + luminous glass motes
      dctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      dctx.clearRect(0, 0, window.innerWidth, window.innerHeight);

      for (const m of motesRef.current) {
        m.x += m.vx * dt;
        m.y += m.vy * dt;
        if (m.y < -20) m.y = window.innerHeight + 20;
        if (m.x < -20) m.x = window.innerWidth + 20;
        if (m.x > window.innerWidth + 20) m.x = -20;
        const a = 0.14 + 0.12 * Math.sin(t * 1.8 + m.phase);
        dctx.fillStyle = `rgba(186, 224, 255, ${a.toFixed(3)})`;
        dctx.beginPath();
        dctx.arc(m.x, m.y, m.r, 0, Math.PI * 2);
        dctx.fill();
      }

      const list = annotationsRef.current;
      for (let i = list.length - 1; i >= 0; i--) {
        const ann = list[i];
        ann.progress = Math.min(1, ann.progress + dt * 2.8);
        if (ann.fading) {
          ann.alpha -= dt * 2.4;
          if (ann.alpha <= 0) {
            list.splice(i, 1);
            continue;
          }
        }
        dctx.save();
        dctx.globalAlpha = Math.max(0, ann.alpha);
        dctx.strokeStyle = ann.color;
        dctx.lineWidth = 3.2;
        dctx.lineCap = "round";
        dctx.lineJoin = "round";
        dctx.shadowColor = ann.color;
        dctx.shadowBlur = 8;

        const p0 = ann.points[0];
        const p1 = ann.points[ann.points.length - 1];
        if (ann.kind === "box") {
          dctx.strokeRect(
            Math.min(p0.x, p1.x),
            Math.min(p0.y, p1.y),
            Math.abs(p1.x - p0.x) * ann.progress,
            Math.abs(p1.y - p0.y) * ann.progress,
          );
        } else if (ann.kind === "circle") {
          const rx = Math.abs(p1.x - p0.x) / 2;
          const ry = Math.abs(p1.y - p0.y) / 2;
          dctx.beginPath();
          dctx.ellipse((p0.x + p1.x) / 2, (p0.y + p1.y) / 2, rx, ry, 0, 0, Math.PI * 2 * ann.progress);
          dctx.stroke();
        } else {
          dctx.beginPath();
          dctx.moveTo(p0.x, p0.y);
          const endIdx = Math.max(1, Math.floor((ann.points.length - 1) * ann.progress));
          for (let k = 1; k <= endIdx; k++) {
            dctx.lineTo(ann.points[k].x, ann.points[k].y);
          }
          dctx.stroke();
          if (ann.kind === "arrow" && ann.progress > 0.75) {
            const ang = Math.atan2(p1.y - p0.y, p1.x - p0.x);
            const head = 12;
            dctx.beginPath();
            dctx.moveTo(p1.x, p1.y);
            dctx.lineTo(p1.x - head * Math.cos(ang - 0.45), p1.y - head * Math.sin(ang - 0.45));
            dctx.moveTo(p1.x, p1.y);
            dctx.lineTo(p1.x - head * Math.cos(ang + 0.45), p1.y - head * Math.sin(ang + 0.45));
            dctx.stroke();
          }
        }
        dctx.restore();
      }

      rafId = requestAnimationFrame(tick);
    };

    rafId = requestAnimationFrame(tick);
    return () => {
      cancelAnimationFrame(rafId);
      window.removeEventListener("resize", resize);
    };
  }, []);

  const spawnCallout = (x: number, y: number, fullText: string) => {
    const id = calloutSeqRef.current++;
    setCallouts((prev) => [...prev.slice(-4), { id, x, y, text: "", fullText }]);
    let idx = 0;
    const iv = window.setInterval(() => {
      idx += 2;
      setCallouts((prev) =>
        prev.map((c) => (c.id === id ? { ...c, text: c.fullText.slice(0, idx) } : c)),
      );
      if (idx >= fullText.length) window.clearInterval(iv);
    }, 24);
  };

  const spawnRipple = (x: number, y: number) => {
    const id = Date.now() + Math.random();
    setRipples((prev) => [...prev, { id, x, y }]);
    window.setTimeout(() => {
      setRipples((prev) => prev.filter((r) => r.id !== id));
    }, 450);
  };

  const runGuidedDemo = () => {
    playGlassSound("pop");
    setPreset("running");
    setCursorOut(true);
    const cs = cursorSpringsRef.current;
    cs.out = true;
    cs.scale.set(1.0);
    const cx = Math.min(window.innerWidth - 180, window.innerWidth * 0.58);
    const cy = Math.min(window.innerHeight - 160, 290);
    cs.x.set(cx);
    cs.y.set(cy);
    cs.bank.kick(-1.4);

    window.setTimeout(() => {
      playGlassSound("draw");
      spawnRipple(cx, cy);
      annotationsRef.current.push({
        kind: "arrow",
        points: [
          { x: cx - 90, y: cy - 45 },
          { x: cx, y: cy },
        ],
        color: inkColor,
        cum: computeArcLengths([
          { x: cx - 90, y: cy - 45 },
          { x: cx, y: cy },
        ]),
        progress: 0.05,
        alpha: 1,
        fading: false,
      });
      spawnCallout(cx + 18, cy - 18, "已定位目标控件并准备执行点击");
    }, 320);

    window.setTimeout(() => {
      playGlassSound("dock");
      cs.out = false;
      cs.scale.set(0.01);
      setCursorOut(false);
    }, 2400);
  };

  const clearAnnotations = () => {
    for (const a of annotationsRef.current) a.fading = true;
    setCallouts([]);
    playGlassSound("dock");
  };

  const snap = makeSnapshot(preset);

  return (
    <div
      onMouseDown={(e) => {
        if ((e.target as HTMLElement).closest("button, input")) return;
        const pt = { x: e.clientX, y: e.clientY };
        draggingRef.current = { active: true, start: pt, cur: pt, pts: [pt] };
        spawnRipple(pt.x, pt.y);
      }}
      onMouseMove={(e) => {
        if (!draggingRef.current.active) return;
        const pt = { x: e.clientX, y: e.clientY };
        draggingRef.current.cur = pt;
        draggingRef.current.pts.push(pt);
      }}
      onMouseUp={() => {
        if (!draggingRef.current.active) return;
        const { start, cur, pts } = draggingRef.current;
        draggingRef.current.active = false;
        if (Math.hypot(cur.x - start.x, cur.y - start.y) > 14) {
          const finalPts = tool === "line" ? pts : [start, cur];
          annotationsRef.current.push({
            kind: tool,
            points: finalPts,
            color: inkColor,
            cum: computeArcLengths(finalPts),
            progress: 0.2,
            alpha: 1,
            fading: false,
          });
          playGlassSound("draw");
        }
      }}
      className={`relative h-full w-full overflow-y-auto px-6 py-8 flex flex-col items-center gap-8 ${
        bgLight ? "bg-[#E9F3FF] text-[#111827]" : "bg-[#171719] text-[#EAEAEA]"
      }`}
    >
      <canvas ref={drawCanvasRef} className="fixed inset-0 pointer-events-none z-20" />

      <div
        ref={cursorStageRef}
        className="fixed top-0 left-0 w-[160px] h-[160px] pointer-events-none z-50 opacity-0"
      >
        <canvas ref={cursorCanvasRef} className="w-[160px] h-[160px] block" />
      </div>

      {ripples.map((r) => (
        <span
          key={r.id}
          style={{ left: r.x, top: r.y }}
          className="fixed w-5 h-5 -translate-x-1/2 -translate-y-1/2 rounded-full border border-[#EAF7FF] bg-[#B4DCFF]/20 pointer-events-none z-40 animate-ping"
        />
      ))}

      {callouts.map((c) => (
        <div
          key={c.id}
          style={{ left: c.x, top: c.y }}
          className="group fixed z-30 inline-flex items-center gap-2 px-3 py-1.5 rounded-full bg-[#101218]/90 border border-white/15 text-[#f8fafc] text-[12px] shadow-lg"
        >
          <span>{c.text}</span>
          <button
            type="button"
            onClick={() => setCallouts((prev) => prev.filter((item) => item.id !== c.id))}
            className="opacity-0 group-hover:opacity-100 w-4 h-4 rounded-full bg-white/10 hover:bg-[#ef4444] text-[10px] flex items-center justify-center cursor-pointer transition-opacity"
          >
            ×
          </button>
        </div>
      ))}

      <div className="relative z-10 w-full max-w-[780px] flex flex-wrap items-center justify-between gap-3 border-b border-white/10 pb-4">
        <div>
          <h1 className="text-[16px] font-semibold tracking-tight">Skydive Liquid-Glass Web Demo</h1>
          <p className="text-[12px] opacity-65 mt-0.5">6 瓣液态玻璃云朵指针 + 离巢批注与流式 Callout</p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {(["arrow", "circle", "box", "line"] as DrawTool[]).map((t) => (
            <button
              key={t}
              type="button"
              onClick={() => setTool(t)}
              className={`h-7 px-2.5 rounded-[7px] text-[11.5px] cursor-pointer ${
                tool === t ? "bg-[#2563EB] text-white" : "border border-white/15 bg-white/5 hover:bg-white/10"
              }`}
            >
              {t}
            </button>
          ))}
          {["#f5c842", "#60a5fa", "#4ade80", "#f472b6"].map((col) => (
            <button
              key={col}
              type="button"
              onClick={() => setInkColor(col)}
              style={{ backgroundColor: col }}
              className={`w-5 h-5 rounded-full cursor-pointer border ${
                inkColor === col ? "border-white scale-110" : "border-white/25"
              }`}
              aria-label={`Ink ${col}`}
            />
          ))}
          <button
            type="button"
            onClick={runGuidedDemo}
            className="h-7 px-3 rounded-[7px] bg-[#2563EB] hover:bg-[#1D4ED8] text-white text-[11.5px] cursor-pointer"
          >
            引导演示
          </button>
          <button
            type="button"
            onClick={clearAnnotations}
            className="h-7 px-2.5 rounded-[7px] border border-white/15 bg-white/5 hover:bg-white/10 text-[11.5px] cursor-pointer"
          >
            清屏
          </button>
          <button
            type="button"
            onClick={() => setSoundEnabled((v) => !v)}
            className="h-7 px-2.5 rounded-[7px] border border-white/15 bg-white/5 hover:bg-white/10 text-[11.5px] cursor-pointer"
          >
            {soundEnabled ? "音效开" : "音效关"}
          </button>
          <button
            type="button"
            onClick={() => setBgLight((v) => !v)}
            className="h-7 px-2.5 rounded-[7px] border border-white/15 bg-white/5 hover:bg-white/10 text-[11.5px] cursor-pointer"
          >
            {bgLight ? "深色" : "浅色"}
          </button>
        </div>
      </div>

      <section className="relative z-10 w-full max-w-[780px] rounded-[12px] border border-white/10 bg-black/20 p-6 flex flex-col items-center gap-5">
        <div className="flex flex-wrap items-center justify-center gap-2">
          {(
            [
              ["idle", "1. 待命（Control computer）"],
              ["listening", "2. 语音监听（Listening + 云朵）"],
              ["running", "3. 运行中（Talk or type）"],
              ["approval", "4. 高危确认（Confirm Pill）"],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              onClick={() => {
                playGlassSound("pop");
                setPreset(id);
              }}
              className={`h-8 px-3 rounded-full text-[12px] cursor-pointer transition-colors ${
                preset === id
                  ? "bg-[#2563EB] text-white font-medium"
                  : "border border-white/12 bg-white/5 hover:bg-white/10 opacity-80"
              }`}
            >
              {label}
            </button>
          ))}
        </div>

        <div className="w-full min-h-[196px] rounded-[10px] border border-dashed border-white/15 flex items-center justify-center p-6">
          <SkydiveBarCanvas
            snap={snap}
            goalInput={goalInput}
            tier={tier}
            onGoalInputChange={setGoalInput}
            onSubmit={() => {
              playGlassSound("pop");
              setPreset("running");
              setGoalInput("");
            }}
            onToggleVoice={() => {
              playGlassSound("pop");
              setPreset((p) => (p === "listening" ? "idle" : "listening"));
            }}
            onToggleTier={() => setTier((t) => (t === "dry_run" ? "guarded_auto" : "dry_run"))}
            onStop={() => {
              playGlassSound("dock");
              setPreset("idle");
            }}
            onClose={() => {
              playGlassSound("dock");
              setPreset("idle");
            }}
            onApproval={(ok) => setPreset(ok ? "running" : "idle")}
          />
        </div>
      </section>

      <section className="relative z-10 w-full max-w-[780px] grid grid-cols-1 md:grid-cols-2 gap-4">
        <div className="rounded-[12px] border border-white/10 bg-black/20 p-5 flex flex-col items-center gap-3">
          <span className="text-[11.5px] opacity-65 self-start">云朵指针（嵌入态 vs 弹出凹槽态）</span>
          <div className="flex items-center gap-8 py-3">
            <SkydiveOrbCanvas size={128} detached={cursorOut} lightTheme={bgLight} />
            <SkydiveOrbCanvas size={128} detached lightTheme={bgLight} />
          </div>
        </div>

        <div className="rounded-[12px] border border-white/10 bg-black/20 p-5 flex flex-col items-center justify-center gap-5">
          <span className="text-[11.5px] opacity-65 self-start">胶囊对照</span>
          <SkydiveBarCanvas
            snap={makeSnapshot("idle")}
            goalInput=""
            tier={tier}
            onGoalInputChange={() => {}}
            onSubmit={() => {}}
            onToggleVoice={() => setPreset("listening")}
            onToggleTier={() => setTier((t) => (t === "dry_run" ? "guarded_auto" : "dry_run"))}
            onStop={() => {}}
            onClose={() => {}}
            onApproval={() => {}}
          />
          <SkydiveBarCanvas
            snap={makeSnapshot("running")}
            goalInput=""
            tier={tier}
            onGoalInputChange={() => {}}
            onSubmit={() => {}}
            onToggleVoice={() => {}}
            onStop={() => setPreset("idle")}
            onClose={() => {}}
            onApproval={() => {}}
          />
        </div>
      </section>
    </div>
  );
}
