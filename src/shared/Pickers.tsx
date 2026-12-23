import { useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { ChevronDownIcon, ChevronLeftIcon, ChevronRightIcon, ChevronUpIcon } from "./icons";

const pad = (n: number) => String(n).padStart(2, "0");
const ymd = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

/** A popup under (or above) `anchor`, closed by a click outside, Escape, scrolling or resizing. */
function Popover({
  anchor,
  onClose,
  width,
  height,
  children,
}: {
  anchor: RefObject<HTMLElement | null>;
  onClose: () => void;
  width: number;
  height: number;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  useLayoutEffect(() => {
    const r = anchor.current?.getBoundingClientRect();
    if (!r) return;
    const below = window.innerHeight - r.bottom - 12;
    const top = below >= height || below >= r.top ? r.bottom + 4 : Math.max(8, r.top - 4 - height);
    setPos({ left: Math.max(8, Math.min(r.left, window.innerWidth - width - 8)), top });
  }, [anchor, width, height]);
  useEffect(() => {
    const outside = (e: MouseEvent) => {
      const t = e.target as Node;
      if (!ref.current?.contains(t) && !anchor.current?.contains(t)) onClose();
    };
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    const moved = (e: Event) => {
      if (!(e.target instanceof Node && ref.current?.contains(e.target))) onClose();
    };
    document.addEventListener("mousedown", outside);
    document.addEventListener("keydown", key);
    window.addEventListener("resize", onClose);
    window.addEventListener("blur", onClose);
    window.addEventListener("scroll", moved, true);
    return () => {
      document.removeEventListener("mousedown", outside);
      document.removeEventListener("keydown", key);
      window.removeEventListener("resize", onClose);
      window.removeEventListener("blur", onClose);
      window.removeEventListener("scroll", moved, true);
    };
  }, [anchor, onClose]);
  if (!pos) return null;
  return createPortal(
    <div
      ref={ref}
      onMouseDown={(e) => e.preventDefault()}
      style={{ position: "fixed", left: pos.left, top: pos.top, width, maxHeight: height, zIndex: 9999 }}
      className="ui-select-menu"
    >
      {children}
    </div>,
    document.body
  );
}

const WEEKDAYS = ["一", "二", "三", "四", "五", "六", "日"];

/** A day as `YYYY-MM-DD` ("" for none), picked on a month calendar. */
export function DateInput({
  value,
  onChange,
  ariaLabel,
  title,
  placeholder = "选择日期",
  clearable = false,
  className = "",
}: {
  value: string;
  onChange: (value: string) => void;
  ariaLabel?: string;
  title?: string;
  placeholder?: string;
  /** The day may be left empty: the calendar offers to clear it. */
  clearable?: boolean;
  className?: string;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const picked = value ? new Date(`${value}T00:00:00`) : null;
  const [month, setMonth] = useState(() => {
    const d = picked ?? new Date();
    return new Date(d.getFullYear(), d.getMonth(), 1);
  });
  const show = () => {
    const d = picked ?? new Date();
    setMonth(new Date(d.getFullYear(), d.getMonth(), 1));
    setOpen(true);
  };
  const pick = (day: string) => {
    onChange(day);
    setOpen(false);
  };
  const today = ymd(new Date());
  // Six rows from the Monday on or before the 1st.
  const first = new Date(month);
  first.setDate(1 - ((month.getDay() + 6) % 7));
  const days = Array.from({ length: 42 }, (_, i) => new Date(first.getFullYear(), first.getMonth(), first.getDate() + i));
  const step = (n: number) => setMonth(new Date(month.getFullYear(), month.getMonth() + n, 1));

  return (
    <>
      <button
        ref={trigger}
        type="button"
        aria-label={ariaLabel}
        title={title}
        aria-expanded={open}
        onClick={() => (open ? setOpen(false) : show())}
        className={`ui-input ui-select-trigger font-mono-num ${className}`}
      >
        <span className={`truncate ${value ? "" : "font-sans text-[var(--text-muted)]"}`}>{value || placeholder}</span>
        <ChevronDownIcon className="w-3.5 h-3.5 shrink-0 text-[var(--text-muted)]" />
      </button>
      {open && (
        <Popover anchor={trigger} onClose={() => setOpen(false)} width={232} height={290}>
          <div className="flex items-center h-8 px-1">
            <button type="button" aria-label="上个月" onClick={() => step(-1)} className="ui-icon-btn !w-7 !h-7">
              <ChevronLeftIcon className="w-3.5 h-3.5" />
            </button>
            <span className="flex-1 text-center text-[12.5px] font-medium font-mono-num">
              {month.getFullYear()} 年 {month.getMonth() + 1} 月
            </span>
            <button type="button" aria-label="下个月" onClick={() => step(1)} className="ui-icon-btn !w-7 !h-7">
              <ChevronRightIcon className="w-3.5 h-3.5" />
            </button>
          </div>
          <div className="grid grid-cols-7 text-center text-[10.5px] text-[var(--text-muted)] py-1">
            {WEEKDAYS.map((w) => (
              <span key={w}>{w}</span>
            ))}
          </div>
          <div role="grid" className="grid grid-cols-7 gap-0.5">
            {days.map((d) => {
              const key = ymd(d);
              const inMonth = d.getMonth() === month.getMonth();
              const selected = key === value;
              return (
                <button
                  key={key}
                  type="button"
                  aria-label={key}
                  aria-selected={selected}
                  onClick={() => pick(key)}
                  className={`h-7 rounded-md text-[12px] font-mono-num cursor-pointer ${
                    selected
                      ? "bg-[var(--accent)] text-white"
                      : `hover:bg-[var(--bg-subtle)] ${inMonth ? "" : "text-[var(--text-muted)] opacity-60"} ${
                          key === today ? "text-[var(--accent-text,var(--accent))] font-semibold" : ""
                        }`
                  }`}
                >
                  {d.getDate()}
                </button>
              );
            })}
          </div>
          <div className="flex items-center justify-between pt-1.5 mt-1 border-t border-[var(--border-hairline)] text-[12px]">
            <button type="button" onClick={() => pick(today)} className="h-7 px-2 rounded-md text-[var(--accent-text,var(--accent))] hover:bg-[var(--bg-subtle)] cursor-pointer">
              今天
            </button>
            {clearable && value && (
              <button type="button" onClick={() => pick("")} className="h-7 px-2 rounded-md text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] cursor-pointer">
                清除
              </button>
            )}
          </div>
        </Popover>
      )}
    </>
  );
}

/** "930", "9:5", "21.30" → "09:30", "09:05", "21:30"; null when it is no time of day. */
export function readTime(text: string): string | null {
  const t = text.trim().replace(/[.：]/g, ":");
  const m = /^(\d{1,2})(?::?(\d{1,2}))?$/.exec(t.includes(":") ? t : t.length > 2 ? `${t.slice(0, -2)}:${t.slice(-2)}` : t);
  if (!m) return null;
  const h = Number(m[1]);
  const min = Number(m[2] ?? 0);
  return h < 24 && min < 60 ? `${pad(h)}:${pad(min)}` : null;
}

const SLOTS = Array.from({ length: 48 }, (_, i) => `${pad(Math.floor(i / 2))}:${i % 2 ? "30" : "00"}`);

/** A time of day as `HH:MM`: typed freely, or picked from half-hour steps. */
export function TimeInput({
  value,
  onChange,
  ariaLabel,
  disabled = false,
  className = "",
}: {
  value: string;
  onChange: (value: string) => void;
  ariaLabel?: string;
  disabled?: boolean;
  className?: string;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [text, setText] = useState(value);
  const [open, setOpen] = useState(false);
  useEffect(() => setText(value), [value]);
  // Opens at the current time, or at nine in the morning.
  const near = Math.max(0, SLOTS.findIndex((s) => s >= (value || "09:00")));
  const toNear = (el: HTMLDivElement | null) => {
    const slot = el?.children[near] as HTMLElement | undefined;
    if (el?.parentElement && slot) el.parentElement.scrollTop = slot.offsetTop - 80;
  };
  const commit = () => {
    const t = readTime(text);
    if (t && t !== value) onChange(t);
    else setText(value);
  };

  return (
    <div ref={box} className={`ui-input ui-select-trigger !cursor-text ${disabled ? "opacity-50 pointer-events-none" : ""} ${className}`}>
      <input
        aria-label={ariaLabel}
        value={text}
        disabled={disabled}
        placeholder="--:--"
        onFocus={() => setOpen(true)}
        onClick={() => setOpen(true)}
        onChange={(e) => setText(e.target.value)}
        onBlur={() => {
          commit();
          setOpen(false);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            commit();
            setOpen(false);
          }
        }}
        className="w-full min-w-0 bg-transparent outline-none font-mono-num"
      />
      <ChevronDownIcon className="w-3.5 h-3.5 shrink-0 text-[var(--text-muted)]" />
      {open && (
        <Popover anchor={box} onClose={() => setOpen(false)} width={Math.max(96, box.current?.offsetWidth ?? 96)} height={220}>
          <div ref={toNear}>
            {SLOTS.map((s, i) => (
              <button
                key={s}
                type="button"
                data-slot={i}
                data-selected={s === value ? "true" : "false"}
                onClick={() => {
                  onChange(s);
                  setText(s);
                  setOpen(false);
                }}
                className="ui-select-option font-mono-num"
              >
                {s}
              </button>
            ))}
          </div>
        </Popover>
      )}
    </div>
  );
}

/**
 * A number typed as text, with steppers; kept within `min`–`max` once the field is left. What is
 * typed stays as typed ("0." on the way to "0.5"); `onChange` gets it whenever it reads as a number
 * or is empty.
 */
export function NumberInput({
  value,
  onChange,
  min,
  max,
  step = 1,
  unit,
  placeholder,
  ariaLabel,
  className = "",
}: {
  value: number | string;
  onChange: (value: string) => void;
  min?: number;
  max?: number;
  step?: number;
  /** Stands behind the number. */
  unit?: string;
  placeholder?: string;
  ariaLabel?: string;
  className?: string;
}) {
  const [text, setText] = useState(String(value));
  useEffect(() => {
    setText((t) => (value !== "" && Number(t) === Number(value) ? t : String(value)));
  }, [value]);
  const clamp = (n: number) => Math.min(max ?? Infinity, Math.max(min ?? -Infinity, n));
  const set = (t: string) => {
    setText(t);
    if (!Number.isNaN(Number(t))) onChange(t);
  };
  const nudge = (dir: 1 | -1) => set(String(clamp(Number(((Number(text) || 0) + dir * step).toFixed(6)))));
  return (
    <div className={`ui-input ui-select-trigger !cursor-text !pr-0.5 ${className}`}>
      <input
        aria-label={ariaLabel}
        inputMode="decimal"
        value={text}
        placeholder={placeholder}
        onChange={(e) => {
          const t = e.target.value.replace(/[^\d.-]/g, "");
          if (/^-?\d*\.?\d*$/.test(t)) set(t);
        }}
        onBlur={() => {
          if (value === "" || text === "" || Number.isNaN(Number(text))) return setText(String(value));
          const n = clamp(Number(text));
          set(String(n));
        }}
        onKeyDown={(e) => {
          if (e.key === "ArrowUp" || e.key === "ArrowDown") {
            e.preventDefault();
            nudge(e.key === "ArrowUp" ? 1 : -1);
          }
        }}
        className="w-full min-w-0 bg-transparent outline-none text-right font-mono-num"
      />
      {unit && <span className="shrink-0 text-[var(--text-muted)]">{unit}</span>}
      <span className="flex flex-col shrink-0 -my-0.5">
        <button type="button" tabIndex={-1} aria-label="加" onClick={() => nudge(1)} className="h-3 px-0.5 text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer">
          <ChevronUpIcon className="w-3 h-3" />
        </button>
        <button type="button" tabIndex={-1} aria-label="减" onClick={() => nudge(-1)} className="h-3 px-0.5 text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer">
          <ChevronDownIcon className="w-3 h-3" />
        </button>
      </span>
    </div>
  );
}
