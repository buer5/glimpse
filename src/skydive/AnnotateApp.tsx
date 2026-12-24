import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../shared/ipc";
import type { Drawing, SkydiveAct } from "../shared/types";
import { Pointer, POINTER_SHAPE, stillness, type Spot } from "./pointer";
import { loadSounds, play } from "./sounds";

/** How long a drawing takes to go. Matches `.mark[data-gone]`. */
const GOING_MS = 220;
/** How long a line and the words take to appear. Match `mark-draw` and `mark-write`. */
const DRAWING_MS = 420;
const WRITING_MS = 360;
/** Between a shape and what stands beside it. */
const GAP = 14;
const EDGE = 10;
/** Taps heard for a text, however long it is. */
const MOST_TAPS = 24;

type Box = { x: number; y: number; w: number; h: number };
type Shown = Drawing & { gone?: boolean };
/** A ring where it clicked, or the keys it pressed: there and gone. */
type Glimpse = { id: number; at: Spot; keys: string };

function useWindowSize() {
  const [size, setSize] = useState({ w: window.innerWidth, h: window.innerHeight });
  useEffect(() => {
    const read = () => setSize({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener("resize", read);
    return () => window.removeEventListener("resize", read);
  }, []);
  return size;
}

/** The window is stretched over the monitor as it comes up; until then places on it are wrong. */
async function covering() {
  for (let i = 0; i < 20 && Math.abs(window.innerWidth - window.screen.width) > 2; i++) {
    await new Promise((resolve) => window.setTimeout(resolve, 16));
  }
}

/** One stroke of the pen: an ellipse that overshoots its start a little, a rounded box, a line under the words, an
 *  arrow that comes in from the side the text is on, or the points as they were given. */
function pathOf(shape: Drawing["shape"], b: Box, points: { x: number; y: number }[], from: { x: number; y: number }): string {
  switch (shape) {
    case "circle": {
      const [cx, cy] = [b.x + b.w / 2, b.y + b.h / 2];
      const [rx, ry] = [Math.max(16, b.w / 2 + 9), Math.max(16, b.h / 2 + 8)];
      const at = (deg: number, k = 1) => `${cx + Math.cos((deg * Math.PI) / 180) * rx * k} ${cy + Math.sin((deg * Math.PI) / 180) * ry * k}`;
      return `M ${at(-100, 1.03)} A ${rx} ${ry} 0 1 1 ${at(-120)} A ${rx} ${ry} 0 0 1 ${at(-78, 1.05)}`;
    }
    case "box": {
      const [x, y, w, h] = [b.x - 5, b.y - 5, b.w + 10, b.h + 10];
      const r = Math.min(9, w / 2, h / 2);
      return `M ${x + r} ${y} H ${x + w - r} Q ${x + w} ${y} ${x + w} ${y + r} V ${y + h - r} Q ${x + w} ${y + h} ${x + w - r} ${y + h} H ${x + r} Q ${x} ${y + h} ${x} ${y + h - r} V ${y + r} Q ${x} ${y} ${x + r} ${y}`;
    }
    case "underline": {
      const y = b.y + b.h + 4;
      return `M ${b.x} ${y} Q ${b.x + b.w / 2} ${y + 4} ${b.x + b.w} ${y - 1}`;
    }
    case "arrow": {
      const tip = { x: Math.min(Math.max(from.x, b.x), b.x + b.w), y: Math.min(Math.max(from.y, b.y), b.y + b.h) };
      return `M ${from.x} ${from.y} Q ${from.x + (tip.x - from.x) * 0.2} ${from.y + (tip.y - from.y) * 0.75} ${tip.x} ${tip.y}`;
    }
    case "line":
      if (points.length < 2) return "";
      return points.slice(1).reduce((d, p, i) => {
        const next = points[i + 2];
        return next ? `${d} Q ${p.x} ${p.y} ${(p.x + next.x) / 2} ${(p.y + next.y) / 2}` : `${d} L ${p.x} ${p.y}`;
      }, `M ${points[0].x} ${points[0].y}`);
    case "note": {
      const tip = { x: Math.min(Math.max(from.x, b.x), b.x + b.w), y: Math.min(Math.max(from.y, b.y), b.y + b.h) };
      return `M ${tip.x} ${tip.y} Q ${tip.x + (from.x - tip.x) * 0.56} ${tip.y + (from.y - tip.y) * 0.06} ${from.x} ${from.y}`;
    }
    case "strike": {
      const y = b.y + b.h / 2;
      return `M ${b.x - 4} ${y + 1} L ${b.x + b.w + 4} ${y - 1}`;
    }
    case "range":
      return `M ${b.x} ${b.y + b.h} V ${b.y} H ${b.x + b.w} V ${b.y + b.h}`;
    case "text":
    case "score":
      return "";
  }
}

/** Where the words fit: under what they are about, else over it, to the right or to the left. */
function placeFor(b: Box, size: { w: number; h: number }, win: { w: number; h: number }) {
  const keep = (n: number, most: number) => Math.min(Math.max(n, EDGE), Math.max(EDGE, most - EDGE));
  const midX = keep(b.x + b.w / 2 - size.w / 2, win.w - size.w);
  const midY = keep(b.y + b.h / 2 - size.h / 2, win.h - size.h);
  const [under, over] = [b.y + b.h + GAP, b.y - GAP - size.h];
  const [right, left] = [b.x + b.w + GAP, b.x - GAP - size.w];
  if (under + size.h <= win.h - EDGE) return { x: midX, y: under };
  if (over >= EDGE) return { x: midX, y: over };
  if (right + size.w <= win.w - EDGE) return { x: right, y: midY };
  if (left >= EDGE) return { x: left, y: midY };
  return { x: midX, y: midY };
}

function Mark({ mark: m, win, pointer }: { mark: Shown; win: { w: number; h: number }; pointer: Pointer }) {
  const words = useRef<HTMLDivElement>(null);
  const line = useRef<SVGPathElement>(null);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  // It is drawn once the pointer is there.
  const [begun, setBegun] = useState(false);
  useLayoutEffect(() => {
    if (words.current) setSize({ w: words.current.offsetWidth, h: words.current.offsetHeight });
  }, [m.text, m.count, m.shape]);
  const [x, y, w, h] = m.at;
  const worded = Boolean(m.text) || m.count !== null;
  const box: Box = { x: x * win.w, y: y * win.h, w: w * win.w, h: h * win.h };
  // An arrow or a thin line needs room for itself between the words and the place.
  const reach = m.shape === "arrow" || m.shape === "note" ? 46 : m.shape === "text" || m.shape === "score" ? -GAP : 8;
  const about = { x: box.x - reach, y: box.y - reach, w: box.w + reach * 2, h: box.h + reach * 2 };
  const spot = placeFor(about, size ?? { w: 0, h: 0 }, win);
  const middle = { x: box.x + box.w / 2, y: box.y + box.h / 2 };
  const from = worded && size ? { x: spot.x + size.w / 2, y: spot.y > middle.y ? spot.y : spot.y + size.h } : { x: middle.x + 54, y: middle.y + 60 };
  const d = pathOf(m.shape, box, m.points.map(([px, py]) => ({ x: px * win.w, y: py * win.h })), from);
  const measured = !worded || size !== null;

  const start = useRef<Spot>(middle);
  start.current = { x: spot.x + 14, y: spot.y + (size?.h ?? 0) / 2 };
  const end = useRef<Spot>(middle);
  end.current = { x: spot.x + (size?.w ?? 0) + 8, y: spot.y + (size?.h ?? 0) + 4 };
  useEffect(() => {
    if (!measured) return;
    if (stillness()) {
      setBegun(true);
      return;
    }
    let wanted = true;
    pointer.run(async () => {
      await covering();
      if (!wanted) return;
      const path = line.current;
      await pointer.fly(path ? path.getPointAtLength(0) : start.current);
      setBegun(true);
      if (path) await pointer.trace(path, DRAWING_MS);
      else await pointer.pull(end.current, WRITING_MS);
    });
    return () => {
      wanted = false;
    };
  }, [measured, pointer]);

  // Words written over old ones, and a number that has gone up, bring the pointer back to them.
  const said = `${m.text}|${m.count}|${m.struck}`;
  const before = useRef(said);
  useEffect(() => {
    if (before.current === said) return;
    before.current = said;
    pointer.run(async () => {
      await pointer.fly(end.current);
      if (m.shape === "score") play("click");
    });
  }, [said, m.shape, pointer]);

  return (
    <div className="mark" data-gone={m.gone} data-begun={begun} data-shape={m.shape} data-ink={m.ink ?? undefined}>
      {d && measured && (
        <svg width={win.w} height={win.h}>
          {m.shape === "range" && <rect x={box.x} y={box.y} width={box.w} height={box.h} className="mark-fill" />}
          <path d={d} pathLength={1} className="mark-edge" />
          <path ref={line} d={d} pathLength={1} className="mark-line" />
          {m.shape === "arrow" && <ArrowTip d={d} />}
        </svg>
      )}
      {worded && (
        <div ref={words} className="mark-words" data-struck={m.struck} style={{ left: spot.x, top: spot.y }}>
          <span key={`words ${m.text}`}>
            <em>{m.text}</em>
          </span>
          {m.count !== null && <b key={`count ${m.count}`}>{m.count}</b>}
          <i key={`pen ${m.text} ${m.count}`} />
        </div>
      )}
    </div>
  );
}

/** The two strokes at the end of an arrow, along the way it comes in. */
function ArrowTip({ d }: { d: string }) {
  const [, , , , cx, cy, x, y] = d.split(" ").map(Number);
  const turn = (Math.atan2(y - cy, x - cx) * 180) / Math.PI;
  const strokes = "M -10 -6 L 0 0 L -10 6";
  return (
    <g transform={`translate(${x} ${y}) rotate(${turn})`}>
      <g className="mark-tip">
        <path d={strokes} className="mark-tip-edge" />
        <path d={strokes} />
      </g>
    </g>
  );
}

/** What Skydive points out on the screen, and the pointer that leaves its cloud to draw, click and press keys. */
export function AnnotateApp() {
  const [marks, setMarks] = useState<Shown[]>([]);
  const [glimpses, setGlimpses] = useState<Glimpse[]>([]);
  const [pointer] = useState(() => new Pointer((out) => void api.tellPointerOut(out)));
  const count = useRef(0);
  const win = useWindowSize();

  const show = useCallback((at: Spot, keys = "") => {
    count.current += 1;
    const id = count.current;
    setGlimpses((cur) => [...cur, { id, at, keys }]);
  }, []);

  useEffect(() => {
    void loadSounds();
    let sweep = 0;
    let taps = 0;
    const px = ([x, y]: [number, number]) => ({ x: x * window.innerWidth, y: y * window.innerHeight });
    const drawn = ({ drawn: now, home }: { drawn: Drawing[]; home: [number, number] }) => {
      pointer.home = () => px(home);
      setMarks((cur) => [
        ...cur.filter((m) => !now.some((n) => n.id === m.id)).map((m) => ({ ...m, gone: true })),
        ...now,
      ]);
      window.clearTimeout(sweep);
      sweep = window.setTimeout(() => setMarks((cur) => cur.filter((m) => !m.gone)), GOING_MS);
    };
    const press = () => {
      show(pointer.at);
      play("click");
    };
    const done = (act: SkydiveAct) => {
      pointer.home = () => px(act.home);
      if (act.kind === "home") return pointer.goHome();
      pointer.run(async () => {
        await covering();
        if (act.at) await pointer.fly(px(act.at));
        switch (act.kind) {
          case "click":
            press();
            break;
          case "double":
            press();
            window.setTimeout(press, 110);
            break;
          case "drag":
            press();
            await pointer.pull(px(act.to!), 260);
            press();
            break;
          case "key":
            // Beside the pointer, or under the bar when it has not been out.
            show(pointer.isOut ? { x: pointer.at.x + 8, y: pointer.at.y - 26 } : { x: pointer.home().x, y: pointer.home().y + 78 }, act.keys);
            play("key");
            break;
          case "type": {
            window.clearInterval(taps);
            let left = Math.min(act.typed, MOST_TAPS);
            taps = window.setInterval(() => {
              if (left-- > 0) play("key");
              else window.clearInterval(taps);
            }, 45);
            // Out of the way of what is being written.
            if (pointer.isOut) await pointer.fly({ x: pointer.at.x + 38, y: pointer.at.y + 30 });
            break;
          }
        }
      });
    };
    const heard = [api.onAnnotations(drawn), api.onSkydiveAct(done)];
    // What was drawn while this page was opening.
    heard[0].then(() => api.listAnnotations()).then(drawn).catch(() => {});
    return () => {
      window.clearTimeout(sweep);
      window.clearInterval(taps);
      heard.forEach((un) => un.then((stop) => stop()));
    };
  }, [pointer, show]);

  return (
    <>
      {marks.map((m) => (
        <Mark key={m.id} mark={m} win={win} pointer={pointer} />
      ))}
      {glimpses.map((g) => (
        <div
          key={g.id}
          className={g.keys ? "keycap" : "ripple"}
          style={{ left: g.at.x, top: g.at.y }}
          onAnimationEnd={() => setGlimpses((cur) => cur.filter((c) => c.id !== g.id))}
        >
          {g.keys}
        </div>
      ))}
      <div ref={pointer.attach} className="pointer">
        <svg width="24" height="24">
          <path d={POINTER_SHAPE} />
        </svg>
      </div>
    </>
  );
}
