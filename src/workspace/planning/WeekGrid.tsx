import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { itemsOn, type Agenda, type DayItem } from "../../shared/planner/agenda";
import { todayKey } from "../../shared/lifeParser";
import { dayAfter, dayOf, isAllDay, WEEKDAY } from "../../shared/schedule";
import type { CalendarEvent } from "../../shared/types";

/** The least height of an hour. In a tall window the hours share what room there is. */
const HOUR = 44;
/** The height of a line for something due at a time. */
const MARK = 18;
/** The first hour in view, earlier where the week starts earlier. What comes in the night is a scroll away. */
const MORNING = 8;
const DAWN = 6;
const COLUMNS = "52px repeat(7, minmax(76px, 1fr))";

const two = (n: number) => String(n).padStart(2, "0");
const minutes = (clock: string) => Number(clock.slice(0, 2)) * 60 + Number(clock.slice(3, 5));

export const titleOf = (i: DayItem) =>
  i.kind === "event" ? i.event.title : i.kind === "reminder" ? i.reminder.text : i.kind === "todo" ? i.note.content : i.countdown.title;

interface Placed {
  event: CalendarEvent;
  from: number;
  to: number;
  lane: number;
  lanes: number;
}

/** The timed events of `day`; those that overlap share its width. */
function placeOn(items: DayItem[], day: string): Placed[] {
  const spans = items
    .flatMap((i) => (i.kind === "event" && !isAllDay(i.event) ? [i.event] : []))
    .map((event) => ({
      event,
      from: event.start.startsWith(day) ? minutes(event.start.slice(11)) : 0,
      to: event.end.startsWith(day) ? minutes(event.end.slice(11)) : 24 * 60,
    }))
    .sort((a, b) => a.from - b.from || b.to - a.to);
  const placed: Placed[] = [];
  let group: Placed[] = [];
  const close = () => {
    const lanes = Math.max(0, ...group.map((p) => p.lane + 1));
    placed.push(...group.map((p) => ({ ...p, lanes })));
    group = [];
  };
  for (const span of spans) {
    if (group.every((p) => p.to <= span.from)) close();
    const taken = group.filter((p) => p.to > span.from).map((p) => p.lane);
    let lane = 0;
    while (taken.includes(lane)) lane += 1;
    group.push({ ...span, lane, lanes: 1 });
  }
  close();
  return placed;
}

/** When a reminder or a todo is due on its day; whole-day things have no time. */
const dueAt = (i: DayItem): string | null =>
  i.kind === "reminder" ? i.at : i.kind === "todo" && !i.late ? i.note.due_time : null;

interface Due {
  item: DayItem;
  at: string;
}

type Scale = (minute: number) => number;

/** The box of an event. A short one is tall enough to read. */
const boxOf = (p: Placed, y: Scale) => ({ top: y(p.from) + 2, height: Math.max(22, y(p.to) - y(p.from) - 4) });

/** Where the things due on a day stand: at their time, clear of the events and of each other. What falls into an event is marked on it. */
function placeDue(due: Due[], placed: Placed[], y: Scale) {
  const beside: (Due & { top: number })[] = [];
  const within = new Map<Placed, Due[]>();
  for (const one of due) {
    const at = minutes(one.at);
    const event = placed.find((p) => p.from <= at && at < p.to);
    if (event) {
      within.set(event, [...(within.get(event) ?? []), one]);
      continue;
    }
    let top = y(at) - MARK / 2;
    for (const p of placed) {
      const box = boxOf(p, y);
      if (top < box.top + box.height && top + MARK > box.top) top = at < p.from ? box.top - MARK : box.top + box.height;
    }
    const last = beside[beside.length - 1];
    beside.push({ ...one, top: last ? Math.max(top, last.top + MARK) : top });
  }
  return { beside, within };
}

/** Seven days side by side: whole-day things on top, the rest by the hour. */
export function WeekGrid({
  agenda,
  monday,
  selected,
  onSelect,
  onNew,
}: {
  agenda: Agenda;
  monday: string;
  /** The day that is open beside the week. */
  selected: string | null;
  /** A day, or one of the things on it. */
  onSelect: (day: string, item?: string) => void;
  onNew: (day: string, time: string) => void;
}) {
  const today = todayKey();
  const days = Array.from({ length: 7 }, (_, i) => dayAfter(monday, i)).map((day) => {
    const items = itemsOn(agenda, day);
    return {
      day,
      placed: placeOn(items, day),
      due: items.flatMap((item) => {
        const at = dueAt(item);
        return at ? [{ item, at }] : [];
      }),
      whole: items.filter((i) => (i.kind === "event" ? isAllDay(i.event) : dueAt(i) === null)),
    };
  });
  // Working hours, stretched to whatever starts earlier or ends later this week.
  const starts = days.flatMap((d) => [...d.placed.map((p) => p.from), ...d.due.map((m) => minutes(m.at))]);
  const ends = days.flatMap((d) => [...d.placed.map((p) => p.to), ...d.due.map((m) => minutes(m.at) + 20)]);
  const first = Math.min(MORNING, ...starts.map((m) => Math.floor(m / 60)));
  const last = Math.min(24, Math.max(21, ...ends.map((m) => Math.ceil(m / 60))));
  const hours = Array.from({ length: last - first }, (_, i) => first + i);
  const nowAt = minutes(agenda.now.slice(11));
  const scroller = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState(0);
  useLayoutEffect(() => {
    const box = scroller.current!;
    const measure = () => setRoom(box.clientHeight);
    measure();
    const resized = new ResizeObserver(measure);
    resized.observe(box);
    return () => resized.disconnect();
  }, []);
  const hour = Math.max(HOUR, Math.floor(room / hours.length));
  const y: Scale = (minute) => ((minute - first * 60) / 60) * hour;
  const opens = Math.min(MORNING, ...starts.map((m) => Math.floor(m / 60)).filter((h) => h >= DAWN));
  useEffect(() => {
    scroller.current!.scrollTop = (opens - first) * HOUR;
  }, [monday, opens, first]);

  return (
    <div className="h-full flex flex-col min-w-[600px]">
      <div className="shrink-0 grid gap-x-1 py-2 pr-2" style={{ gridTemplateColumns: COLUMNS }}>
        <span />
        {days.map(({ day }) => (
          <button
            key={day}
            type="button"
            aria-pressed={day === selected}
            onClick={() => onSelect(day)}
            className={`h-10 flex items-center justify-center gap-2 rounded-xl text-ui cursor-pointer hover:bg-[var(--bg-subtle)] ${
              day === selected ? "bg-[var(--bg-subtle)]" : ""
            } ${day === today ? "font-semibold" : "text-[var(--text-secondary)]"}`}
          >
            周{WEEKDAY[dayOf(day).getDay()]}
            <span
              className={`min-w-7 h-7 px-1 inline-flex items-center justify-center rounded-lg font-mono-num text-title font-semibold ${
                day === today ? "bg-[var(--accent)] text-[var(--accent-fg)]" : "text-[var(--text-primary)]"
              }`}
            >
              {dayOf(day).getDate()}
            </span>
          </button>
        ))}
      </div>

      {days.some((d) => d.whole.length > 0) && (
        <div className="shrink-0 grid gap-x-1 pb-2 pr-2" style={{ gridTemplateColumns: COLUMNS }}>
          <span className="pr-2 pt-1 text-right text-micro text-[var(--text-muted)]">全天</span>
          {days.map(({ day, whole }) => (
            <div key={day} className="min-w-0 space-y-1">
              {whole.map((i) => (
                <button
                  key={i.key}
                  type="button"
                  title={titleOf(i)}
                  onClick={() => onSelect(day, i.key)}
                  className="block w-full h-[26px] px-2 rounded-md bg-[var(--bg-subtle)] text-left text-ui text-[var(--text-secondary)] truncate cursor-pointer hover:text-[var(--text-primary)]"
                >
                  {titleOf(i)}
                </button>
              ))}
            </div>
          ))}
        </div>
      )}

      <div ref={scroller} className="flex-1 min-h-0 overflow-y-auto glass-scroll border-t border-[var(--border-hairline)]">
        <div className="relative grid min-h-full pr-2" style={{ gridTemplateColumns: COLUMNS, height: hours.length * hour }}>
          <div className="relative">
            {hours.slice(1).map((h) => (
              <span
                key={h}
                className="absolute right-2 -translate-y-1/2 font-mono-num text-micro text-[var(--text-muted)]"
                style={{ top: y(h * 60) }}
              >
                {two(h)}:00
              </span>
            ))}
          </div>
          {days.map(({ day, placed, due }) => {
            const { beside, within } = placeDue(due, placed, y);
            return (
              <div key={day} className="relative min-w-0 border-l border-[var(--border-hairline)]">
                {hours.map((h) => (
                  <button
                    key={h}
                    type="button"
                    tabIndex={-1}
                    aria-label={`${day} ${two(h)}:00 新建日程`}
                    onClick={() => onNew(day, `${two(h)}:00`)}
                    className={`group absolute inset-x-0 cursor-pointer ${h > first ? "border-t border-[var(--border-hairline)]" : ""}`}
                    style={{ top: y(h * 60), height: hour }}
                  >
                    <span className="absolute inset-[3px] rounded-lg group-hover:bg-[var(--bg-subtle)]" />
                  </button>
                ))}
                {day === today && nowAt >= first * 60 && nowAt < last * 60 && (
                  <span className="absolute inset-x-0 h-0.5 rounded-full bg-[var(--accent)]" style={{ top: y(nowAt) - 1 }} />
                )}
                {beside.map(({ item, at, top }) => (
                  <button
                    key={item.key}
                    type="button"
                    title={`${at} ${titleOf(item)}`}
                    onClick={() => onSelect(day, item.key)}
                    className="absolute inset-x-1.5 z-[1] flex items-center gap-1.5 text-micro leading-none text-[var(--text-secondary)] cursor-pointer hover:text-[var(--text-primary)]"
                    style={{ top, height: MARK }}
                  >
                    <span className="w-1.5 h-1.5 shrink-0 rounded-full bg-[var(--text-muted)]" />
                    <span className="truncate">{titleOf(item)}</span>
                  </button>
                ))}
                {placed.map((p) => {
                  const { event, lane, lanes } = p;
                  const { top, height } = boxOf(p, y);
                  const inside = within.get(p) ?? [];
                  return (
                    <button
                      key={`${event.id}@${event.start}`}
                      type="button"
                      title={[event.title, `${event.start.slice(11)}–${event.end.slice(11)}`, event.location].filter(Boolean).join(" · ")}
                      onClick={() => onSelect(day, `${event.id}@${event.start}`)}
                      className={`absolute z-[2] flex rounded-lg pl-2 ${inside.length > 0 ? "pr-5" : "pr-2"} text-left text-ui leading-[1.35] overflow-hidden cursor-pointer ${
                        event.end <= agenda.now
                          ? "bg-[var(--bg-subtle)] text-[var(--text-muted)]"
                          : "bg-[var(--accent-soft)] text-[var(--accent-text)]"
                      } ${height >= 38 ? "flex-col py-1" : "items-center gap-1.5"}`}
                      style={{
                        top,
                        height,
                        left: `calc(${(lane / lanes) * 100}% + 3px)`,
                        width: `calc(${100 / lanes}% - 6px)`,
                      }}
                    >
                      <span className="max-w-full truncate font-semibold">{event.title}</span>
                      <span className="shrink-0 font-mono-num text-micro">{event.start.slice(11)}</span>
                      {inside.map(({ item, at }) => (
                        <span
                          key={item.key}
                          title={`${at} ${titleOf(item)}`}
                          className="absolute right-0 w-5 flex items-center justify-center"
                          style={{ top: Math.min(Math.max(y(minutes(at)) - top - MARK / 2, 2), height - MARK - 2), height: MARK }}
                        >
                          <span className="w-1.5 h-1.5 rounded-full bg-current" />
                        </span>
                      ))}
                    </button>
                  );
                })}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
