import { useEffect, useRef, useState } from "react";
import { itemsOn, type Agenda, type DayItem } from "../../shared/planner/agenda";
import { isAllDay } from "../../shared/schedule";
import { titleOf } from "../planning/WeekGrid";

/** The hours over the band, the band itself for one lane of events, and the dots and their words under it. */
const HOURS = 22;
const LANE = 44;
const GAP = 4;
const DOTS = 18;
const WORDS = 20;
/** Narrowest an event is drawn, so its name can be read. */
const EVENT_MIN = 132;

const minutes = (clock: string) => Number(clock.slice(0, 2)) * 60 + Number(clock.slice(3, 5));
const two = (n: number) => String(n).padStart(2, "0");

/** Puts each event in the first lane where it has room beside the ones before it. */
function pack<T extends { left: number; width: number }>(things: T[]): { placed: (T & { lane: number })[]; lanes: number } {
  const ends: number[] = [];
  const placed = [...things]
    .sort((a, b) => a.left - b.left)
    .map((t) => {
      let lane = ends.findIndex((end) => end <= t.left);
      if (lane < 0) lane = ends.length;
      ends[lane] = t.left + t.width + GAP;
      return { ...t, lane };
    });
  return { placed, lanes: ends.length };
}

const clockOf = (i: DayItem): string | null =>
  i.kind === "reminder" ? i.at : i.kind === "todo" && !i.late ? i.note.due_time : null;

/** What has the day but no time of its own: whole-day events, special days, todos due some time today. */
export const wholeDay = (agenda: Agenda, day: string): string[] =>
  itemsOn(agenda, day)
    .filter((i) => (i.kind === "event" ? isAllDay(i.event) : clockOf(i) === null && !(i.kind === "todo" && i.late)))
    .map(titleOf);

/** Today from morning to night: events in a band, a dot for whatever is due, and where the day is now. Only the
 *  next thing due is spelled out; pointing at another dot tells what that one is. */
export function DayTimeline({ agenda, day }: { agenda: Agenda; day: string }) {
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const [pointed, setPointed] = useState<string | null>(null);
  useEffect(() => {
    const el = box.current!;
    const ro = new ResizeObserver(() => setWidth(el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const items = itemsOn(agenda, day);
  const events = items.flatMap((i) =>
    i.kind === "event" && !isAllDay(i.event)
      ? [
          {
            key: i.key,
            event: i.event,
            from: i.event.start.startsWith(day) ? minutes(i.event.start.slice(11)) : 0,
            to: i.event.end.startsWith(day) ? minutes(i.event.end.slice(11)) : 24 * 60,
          },
        ]
      : []
  );
  const marks = items.flatMap((i) => {
    const at = clockOf(i);
    return at ? [{ key: i.key, at, text: titleOf(i) }] : [];
  });

  const first = Math.min(8, ...events.map((e) => Math.floor(e.from / 60)), ...marks.map((m) => Math.floor(minutes(m.at) / 60)));
  const last = Math.min(24, Math.max(22, ...events.map((e) => Math.ceil(e.to / 60)), ...marks.map((m) => Math.ceil(minutes(m.at) / 60))));
  const x = (min: number) => ((min - first * 60) / ((last - first) * 60)) * width;
  const clock = agenda.now.slice(11);
  const now = minutes(clock);
  const nowShown = now >= first * 60 && now <= last * 60;

  const band = pack(
    events.map((e) => {
      const w = Math.max(EVENT_MIN, x(e.to) - x(e.from));
      return { ...e, left: Math.max(GAP, Math.min(x(e.from), width - w - GAP)), width: w };
    })
  );
  const bandHeight = Math.max(1, band.lanes) * (LANE + GAP) + GAP;
  const told = marks.find((m) => m.key === pointed) ?? marks.find((m) => m.at >= clock);
  const toldAt = told ? x(minutes(told.at)) : 0;

  return (
    <div ref={box} className="relative" style={{ height: HOURS + bandHeight + (marks.length > 0 ? DOTS + WORDS : 0) }}>
      {width > 0 && (
        <>
          {Array.from({ length: Math.floor((last - first) / 4) + 1 }, (_, i) => first + i * 4)
            .filter((h) => !nowShown || Math.abs(x(h * 60) - x(now)) > 48)
            .map((h) => (
              <span
                key={h}
                className="absolute top-0 font-mono-num text-micro text-[var(--text-muted)]"
                style={{ left: x(h * 60), transform: `translateX(${h === first ? "0" : h === last ? "-100%" : "-50%"})` }}
              >
                {two(h)}:00
              </span>
            ))}
          <div className="absolute inset-x-0 rounded-[var(--r-row)] bg-[var(--bg-subtle)]" style={{ top: HOURS, height: bandHeight }}>
            {band.placed.map((e) => {
              const past = e.event.end <= agenda.now;
              return (
                <div
                  key={e.key}
                  title={[e.event.title, `${e.event.start.slice(11)}–${e.event.end.slice(11)}`, e.event.location].filter(Boolean).join(" · ")}
                  className={`absolute px-2.5 flex flex-col justify-center rounded-[var(--r-nested)] overflow-hidden ${
                    past ? "text-[var(--text-muted)]" : "bg-[var(--accent-soft)] text-[var(--accent-text)]"
                  }`}
                  style={{ left: e.left, width: e.width, top: GAP + e.lane * (LANE + GAP), height: LANE }}
                >
                  <span className="truncate text-ui font-semibold leading-[1.4]">{e.event.title}</span>
                  <span className="truncate text-caption leading-[1.4]">
                    <span className="font-mono-num">{e.event.start.slice(11)}</span>
                    {e.event.location && ` · ${e.event.location}`}
                  </span>
                </div>
              );
            })}
          </div>
          {nowShown && (
            <>
              <span
                className="absolute top-0 -translate-x-1/2 font-mono-num text-micro font-semibold text-[var(--accent-text)]"
                style={{ left: Math.min(width - 18, Math.max(18, x(now))) }}
              >
                {clock}
              </span>
              <span
                className="absolute w-0.5 -translate-x-1/2 rounded-full bg-[var(--accent)]"
                style={{ left: x(now), top: HOURS - 3, height: bandHeight + 6 }}
              />
            </>
          )}
          {marks.map((m) => (
            <button
              key={m.key}
              type="button"
              aria-label={`${m.at} ${m.text}`}
              onMouseEnter={() => setPointed(m.key)}
              onMouseLeave={() => setPointed(null)}
              onFocus={() => setPointed(m.key)}
              onBlur={() => setPointed(null)}
              className="absolute w-5 -translate-x-1/2 flex items-center justify-center"
              style={{ left: Math.min(width - 6, Math.max(6, x(minutes(m.at)))), top: HOURS + bandHeight, height: DOTS }}
            >
              <span
                className={`rounded-full transition-[width,height] duration-120 ${
                  m === told ? "w-2 h-2 bg-[var(--accent)]" : m.at < clock ? "w-1.5 h-1.5 bg-[var(--border-strong)]" : "w-1.5 h-1.5 bg-[var(--text-muted)]"
                }`}
              />
            </button>
          ))}
          {told && (
            <p
              className="absolute truncate text-ui text-[var(--text-secondary)]"
              style={{
                top: HOURS + bandHeight + DOTS,
                height: WORDS,
                ...(toldAt > width / 2 ? { right: Math.max(0, width - toldAt - 4) } : { left: Math.max(0, toldAt - 4) }),
                maxWidth: width / 2,
              }}
            >
              <span className="mr-1.5 font-mono-num text-[var(--text-muted)]">{told.at}</span>
              {told.text}
            </p>
          )}
        </>
      )}
    </div>
  );
}
