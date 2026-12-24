import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../shared/ipc";
import type { Drawing } from "../shared/types";

/** How long a drawing takes to go. Matches `.mark[data-gone]`. */
const GOING_MS = 220;
/** Between a shape and what stands beside it. */
const GAP = 14;
const EDGE = 10;

type Box = { x: number; y: number; w: number; h: number };
type Shown = Drawing & { gone?: boolean };

function useWindowSize() {
  const [size, setSize] = useState({ w: window.innerWidth, h: window.innerHeight });
  useEffect(() => {
    const read = () => setSize({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener("resize", read);
    return () => window.removeEventListener("resize", read);
  }, []);
  return size;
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
    case "text":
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

function Mark({ mark: m, win }: { mark: Shown; win: { w: number; h: number } }) {
  const words = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  useLayoutEffect(() => {
    if (words.current) setSize({ w: words.current.offsetWidth, h: words.current.offsetHeight });
  }, [m.text]);
  const [x, y, w, h] = m.at;
  const box: Box = { x: x * win.w, y: y * win.h, w: w * win.w, h: h * win.h };
  // An arrow needs room for itself between the words and the place.
  const reach = m.shape === "arrow" ? 46 : m.shape === "text" ? -GAP : 8;
  const about = { x: box.x - reach, y: box.y - reach, w: box.w + reach * 2, h: box.h + reach * 2 };
  const spot = placeFor(about, size ?? { w: 0, h: 0 }, win);
  const middle = { x: box.x + box.w / 2, y: box.y + box.h / 2 };
  const from = m.text && size ? { x: spot.x + size.w / 2, y: spot.y > middle.y ? spot.y : spot.y + size.h } : { x: middle.x + 54, y: middle.y + 60 };
  const d = pathOf(m.shape, box, m.points.map(([px, py]) => ({ x: px * win.w, y: py * win.h })), from);
  const ready = m.shape !== "arrow" || !m.text || size !== null;
  return (
    <div className="mark" data-gone={m.gone} data-passing={m.passing}>
      {d && ready && (
        <svg width={win.w} height={win.h}>
          {m.shape === "arrow" && (
            <defs>
              <marker id={`tip-${m.id}`} viewBox="-11 -7 13 14" markerWidth="13" markerHeight="14" markerUnits="userSpaceOnUse" orient="auto">
                <path d="M -9 -5.5 L 0 0 L -9 5.5" className="mark-tip" />
              </marker>
            </defs>
          )}
          <path d={d} pathLength={1} className="mark-edge" />
          <path d={d} pathLength={1} className="mark-line" markerEnd={m.shape === "arrow" ? `url(#tip-${m.id})` : undefined} />
        </svg>
      )}
      {m.text && (
        <div ref={words} className="mark-words" style={{ left: spot.x, top: spot.y, visibility: size ? undefined : "hidden" }}>
          <span>{m.text}</span>
        </div>
      )}
    </div>
  );
}

/** What Skydive points out on the screen, drawn as if by hand. What is no longer to be shown fades. */
export function AnnotateApp() {
  const [marks, setMarks] = useState<Shown[]>([]);
  const win = useWindowSize();
  useEffect(() => {
    let sweep = 0;
    const show = (now: Drawing[]) => {
      setMarks((cur) => [
        ...cur.filter((m) => !now.some((n) => n.id === m.id)).map((m) => ({ ...m, gone: true })),
        ...now,
      ]);
      window.clearTimeout(sweep);
      sweep = window.setTimeout(() => setMarks((cur) => cur.filter((m) => !m.gone)), GOING_MS);
    };
    const un = api.onAnnotations(show);
    // What was drawn while this page was opening.
    un.then(() => api.listAnnotations()).then(show).catch(() => {});
    return () => {
      window.clearTimeout(sweep);
      un.then((fn) => fn());
    };
  }, []);
  return (
    <>
      {marks.map((m) => (
        <Mark key={m.id} mark={m} win={win} />
      ))}
    </>
  );
}
