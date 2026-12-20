import { useEffect, useId, useRef, useState, useSyncExternalStore } from "react";
import { NOTIF_BLUE } from "./bloub/decor";
import { BotEngine, type BotFrame } from "./bloub/engine";
import { DEMI_VIEWBOX as VB, RAYON as R } from "./bloub/repere";
import { COLORS, COLOR_BY_ID, SHAPES, SHAPE_BY_ID, mixHex, type ColorId, type ShapeId } from "./bloub/skins";
import { POSES, type StateId } from "./bloub/states";
import type { Bot } from "./types";

/** What a colleague is doing, shown by how its avatar moves. */
export type BotState = "idle" | "thinking" | "working" | "waiting" | "blocked" | "done";

export const BOT_STATE_LABEL: Record<BotState, string> = {
  idle: "空闲",
  thinking: "在想",
  working: "工作中",
  waiting: "等你确认",
  blocked: "卡住了",
  done: "做完了",
};

/** Each status plays one of the measured animations of the bloub engine. */
const MOTION: Record<BotState, StateId> = {
  idle: "idle",
  thinking: "thinking",
  working: "orbit",
  waiting: "notify",
  blocked: "alert",
  done: "wink",
};

export const BOT_SHAPES: ShapeId[] = SHAPES.map((s) => s.id);
export const BOT_COLORS: ColorId[] = COLORS.map((c) => c.id);

export const BOT_SHAPE_LABEL: Record<ShapeId, string> = {
  cercle: "圆球",
  galet: "卵石",
  squircle: "圆角方",
  capsule: "胶囊",
  triangle: "三角",
  hexagone: "六边形",
  nuage: "云朵",
  goutte: "水滴",
};

function hash(text: string): number {
  let h = 0;
  for (const ch of text.toLowerCase()) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return h;
}

/** The colleague's shape and color: the one it picked, else one drawn from its handle. */
export function botLook(bot: Pick<Bot, "handle" | "look">): { shape: ShapeId; color: ColorId } {
  const [shape, color] = bot.look.split(":");
  const h = hash(bot.handle);
  return {
    shape: SHAPE_BY_ID.has(shape) ? (shape as ShapeId) : BOT_SHAPES[h % BOT_SHAPES.length],
    color: COLOR_BY_ID.has(color) ? (color as ColorId) : BOT_COLORS[(h >>> 3) % BOT_COLORS.length],
  };
}

/** Returns the fill color for a bot; `encre` stays true black in both light and dark themes. */
export function botInk(color: ColorId, _dark: boolean): string {
  return COLOR_BY_ID.get(color)!.hex;
}

const subscribeTheme = (fire: () => void) => {
  const obs = new MutationObserver(fire);
  obs.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
  return () => obs.disconnect();
};
const isDark = () => document.documentElement.classList.contains("dark");

/* One clock for every avatar on the page, so a roster costs one animation frame loop. */
const ticks = new Set<(t: number) => void>();
let raf = 0;
let last = 0;
let clock = 0;
function loop(ms: number) {
  raf = requestAnimationFrame(loop);
  // A hidden window suspends frames; resume without jumping ahead.
  clock += last ? Math.min((ms - last) / 1000, 0.064) : 0;
  last = ms;
  for (const tick of ticks) tick(clock);
}
function onTick(tick: (t: number) => void) {
  ticks.add(tick);
  if (!raf) {
    last = 0;
    raf = requestAnimationFrame(loop);
  }
  return () => {
    ticks.delete(tick);
    if (ticks.size === 0) {
      cancelAnimationFrame(raf);
      raf = 0;
    }
  };
}

const still = matchMedia("(prefers-reduced-motion: reduce)");

/** Framed on the ball itself; rings and particles spill past the edge on purpose. */
const FRAME = 116;

/** A colleague's face: one shape with eyes cut through it, morphing with what it does. */
export function BotAvatar({
  bot,
  state = "idle",
  size = 32,
  title,
  frozen = false,
}: {
  bot: Pick<Bot, "handle" | "look">;
  state?: BotState;
  size?: number;
  title?: string;
  /** Draw one fixed pose: for pickers that show many avatars at once. */
  frozen?: boolean;
}) {
  const { shape, color } = botLook(bot);
  const dark = useSyncExternalStore(subscribeTheme, isDark);
  const ink = botInk(color, dark);
  const paper = dark ? "#0d0d0f" : "#f8f8f7";
  // For black (`encre`) bots on dark canvas, keep eyes crisp white and add a subtle contour ring.
  const eyeFill = dark && color === "encre" ? "#f4f4f5" : paper;
  const motion = MOTION[state];
  const radii = SHAPE_BY_ID.get(shape)!.radii;

  const engine = useRef<BotEngine | null>(null);
  engine.current ??= new BotEngine(R, motion, radii, null);
  const [frame, setFrame] = useState<BotFrame>(() => engine.current!.sample(POSES[motion]));
  const uid = useId().replace(/:/g, "");

  useEffect(() => {
    const e = engine.current!;
    if (frozen || still.matches) {
      // Settled at once: no morph from the previous look, the state's most legible pose.
      e.setShape(radii, -10);
      e.reset(motion, 0);
      setFrame(e.sample(POSES[motion]));
      return;
    }
    e.setState(motion, clock);
    e.setShape(radii, clock);
  }, [motion, radii, frozen]);

  useEffect(() => {
    if (frozen || still.matches) return;
    // Small avatars sit in lists; a lower frame rate keeps a full roster cheap.
    const step = size <= 40 ? 1 / 24 : 0;
    let next = 0;
    return onTick((t) => {
      if (t < next) return;
      next = t + step;
      setFrame(engine.current!.sample(t));
    });
  }, [frozen, size]);

  const dot = (d: BotFrame["dots"][number], key: string) => {
    const fill = d.color ?? (d.depth === undefined ? ink : mixHex(paper, ink, d.depth));
    return d.d ? (
      <path key={key} d={d.d} fill={fill} opacity={d.opacity} transform={`translate(${d.x} ${d.y}) rotate(${d.rot ?? 0}) scale(${R})`} />
    ) : (
      <circle key={key} cx={d.x} cy={d.y} r={d.r} fill={fill} opacity={d.opacity} />
    );
  };

  return (
    <svg
      width={size}
      height={size}
      viewBox={`${-FRAME} ${-FRAME} ${FRAME * 2} ${FRAME * 2}`}
      role="img"
      aria-label={title ?? `@${bot.handle} · ${BOT_STATE_LABEL[state]}`}
      className="shrink-0 overflow-visible"
    >
      {title && <title>{title}</title>}
      <defs>
        {/* The eyes are holes in the body, so they clip themselves at its edge. */}
        <mask id={`${uid}-m`} maskUnits="userSpaceOnUse" x={-VB} y={-VB} width={VB * 2} height={VB * 2}>
          <path d={frame.bodyPath} fill="#fff" />
          {frame.eyes.map((eye, i) => (
            <path key={i} d={eye.d} transform={eye.matrix} opacity={eye.alpha} fill="#000" />
          ))}
          {frame.notch && <circle cx={frame.notch.x} cy={frame.notch.y} r={frame.notch.r} fill="#000" />}
        </mask>
        {frame.arcs.map((arc) => (
          <linearGradient
            key={arc.id}
            id={`${uid}-${arc.id}`}
            gradientUnits="userSpaceOnUse"
            x1={arc.grad.x1}
            y1={arc.grad.y1}
            x2={arc.grad.x2}
            y2={arc.grad.y2}
          >
            {arc.grad.stops.map((c, i) => (
              <stop key={i} offset={i / (arc.grad.stops.length - 1)} stopColor={c} />
            ))}
          </linearGradient>
        ))}
      </defs>
      <g fill="none" strokeLinecap="round">
        {frame.arcs.map((arc) => (
          <path key={arc.id} d={arc.back} stroke={`url(#${uid}-${arc.id})`} strokeWidth={arc.width} opacity={arc.opacity} />
        ))}
      </g>
      {frame.dotsBehind && <g>{frame.dots.map((d, i) => dot(d, `b${i}`))}</g>}
      <g opacity={frame.bodyAlpha}>
        {/* An opaque backing, so rings passing behind the body do not show through the eyes. */}
        <path d={frame.bodyPath} fill={eyeFill} />
        <g mask={`url(#${uid}-m)`}>
          <rect x={-VB} y={-VB} width={VB * 2} height={VB * 2} fill={ink} />
        </g>
        {dark && color === "encre" && (
          <path d={frame.bodyPath} fill="none" stroke="rgba(255,255,255,0.22)" strokeWidth={3.5} />
        )}
      </g>
      {!frame.dotsBehind && <g>{frame.dots.map((d, i) => dot(d, `f${i}`))}</g>}
      {frame.notif && <circle cx={frame.notif.x} cy={frame.notif.y} r={frame.notif.r} fill={NOTIF_BLUE} />}
      <g fill="none" strokeLinecap="round">
        {frame.arcs.map((arc) => (
          <path key={arc.id} d={arc.front} stroke={`url(#${uid}-${arc.id})`} strokeWidth={arc.width} opacity={arc.opacity} />
        ))}
      </g>
    </svg>
  );
}
