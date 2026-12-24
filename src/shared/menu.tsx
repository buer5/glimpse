import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { CheckIcon, ChevronDownIcon, ChevronLeftIcon, ChevronRightIcon, MoreIcon, TrashIcon } from "./icons";

export interface MenuItem {
  label: string;
  /** Muted, at the end: the value it has now, or its keys. */
  hint?: string;
  /** Set for one of a few choices, or something that is on or off. */
  checked?: boolean;
  tone?: "danger";
  disabled?: boolean;
  /** Set apart from what comes before it. */
  apart?: boolean;
  onPick?: () => void;
  /** Choices that take the place of the list, with a way back. */
  choices?: MenuItem[];
  /** What these choices say while there are none. */
  none?: string;
  /** Asked once more before `onPick`. */
  ask?: { note?: string; confirm: string };
}

export type MenuItems = (MenuItem | false | null | undefined)[];

/** Where a popup opens: under a button, or at the pointer. */
type Origin = HTMLElement | { x: number; y: number };

const EDGE = 8;
const GAP = 4;

const boxOf = (from: Origin) =>
  from instanceof HTMLElement ? from.getBoundingClientRect() : { left: from.x, right: from.x, top: from.y, bottom: from.y };

/** A panel that opens under `from`, or over it when there is no room, and keeps to it. A click elsewhere, Escape, or
 *  `from` scrolling out of sight closes it. */
export function Popup({
  from,
  align = "end",
  label,
  role = "dialog",
  className = "",
  onClose,
  onKeyDown,
  children,
}: {
  from: Origin;
  /** Which edge of `from` it lines up with. */
  align?: "start" | "end";
  label: string;
  role?: "dialog" | "menu";
  className?: string;
  onClose: () => void;
  onKeyDown?: (e: KeyboardEvent<HTMLDivElement>) => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [spot, setSpot] = useState<{ left: number; top: number; up: boolean } | null>(null);
  const close = useRef(onClose);
  close.current = onClose;

  const put = useCallback(() => {
    const at = boxOf(from);
    const { offsetWidth: w, offsetHeight: h } = ref.current!;
    const below = window.innerHeight - at.bottom - GAP - EDGE;
    const up = h > below && at.top - GAP - EDGE > below;
    const left = align === "end" && from instanceof HTMLElement ? at.right - w : at.left;
    setSpot({
      left: Math.max(EDGE, Math.min(left, window.innerWidth - w - EDGE)),
      top: Math.max(EDGE, up ? at.top - GAP - h : Math.min(at.bottom + GAP, window.innerHeight - h - EDGE)),
      up,
    });
  }, [from, align]);
  useLayoutEffect(() => {
    put();
    const ro = new ResizeObserver(put);
    ro.observe(ref.current!);
    return () => ro.disconnect();
  }, [put]);

  useEffect(() => {
    ref.current!.focus({ preventScroll: true });
    const inside = (t: EventTarget | null) =>
      t instanceof Node && (ref.current?.contains(t) || (from instanceof HTMLElement && from.contains(t)));
    const down = (e: MouseEvent) => !inside(e.target) && close.current();
    const key = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      if (from instanceof HTMLElement) from.focus();
      close.current();
    };
    const place = from instanceof HTMLElement ? from : document.elementsFromPoint(from.x, from.y).find((el) => !ref.current!.contains(el));
    const moved = ({ target: area }: Event) => {
      // Other parts scroll by themselves, such as an answer being written.
      if (!place || !(area instanceof Element) || !area.contains(place)) return;
      const [at, seen] = [place.getBoundingClientRect(), area.getBoundingClientRect()];
      if (place === from && at.bottom > seen.top && at.top < seen.bottom) put();
      else close.current();
    };
    const gone = () => close.current();
    window.addEventListener("mousedown", down, true);
    window.addEventListener("keydown", key, true);
    window.addEventListener("scroll", moved, true);
    window.addEventListener("resize", gone);
    window.addEventListener("blur", gone);
    return () => {
      window.removeEventListener("mousedown", down, true);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("scroll", moved, true);
      window.removeEventListener("resize", gone);
      window.removeEventListener("blur", gone);
    };
  }, [from, put]);

  return createPortal(
    <div
      ref={ref}
      role={role}
      aria-label={label}
      tabIndex={-1}
      data-up={spot?.up}
      onClick={(e) => e.stopPropagation()}
      onKeyDown={onKeyDown}
      style={{ left: spot?.left ?? 0, top: spot?.top ?? 0, visibility: spot ? undefined : "hidden" }}
      className={`ui-popup ui-menu ${className}`}
    >
      {children}
    </div>,
    document.body
  );
}

/** Moves between the entries of a menu with the keys. */
function steer(e: KeyboardEvent<HTMLDivElement>) {
  const all = [...e.currentTarget.querySelectorAll<HTMLElement>(".ui-menu-item:not(:disabled)")];
  const at = all.indexOf(document.activeElement as HTMLElement);
  const next =
    e.key === "ArrowDown" ? all[(at + 1) % all.length]
    : e.key === "ArrowUp" ? all[(Math.max(at, 0) - 1 + all.length) % all.length]
    : e.key === "Home" ? all[0]
    : e.key === "End" ? all[all.length - 1]
    : undefined;
  if (!next) return;
  e.preventDefault();
  next.focus();
}

/** The entries of a menu and the keys that move between them, for whatever holds them. `onDone` comes before an entry
 *  does its work, which may put the focus somewhere of its own. */
export function useMenuList(items: MenuItems, onDone: () => void, note?: string) {
  /** The entry whose choices, or whose question, take the place of the list. */
  const [inner, setInner] = useState<MenuItem | null>(null);
  const list: MenuItems = !inner
    ? items
    : (inner.choices ?? [
        { label: inner.ask!.confirm, tone: "danger", onPick: inner.onPick },
        { label: "取消" },
      ]);
  const shown = list.filter((i): i is MenuItem => Boolean(i));
  const says = inner ? (inner.choices?.length === 0 ? inner.none : inner.ask?.note) : note;
  const pick = (item: MenuItem) => {
    if (item.choices || item.ask) {
      setInner(item);
      return;
    }
    onDone();
    item.onPick?.();
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "ArrowLeft" && inner) setInner(null);
    else steer(e);
  };
  const entries = (
    <>
      {inner?.choices && (
        <button type="button" onClick={() => setInner(null)} className="ui-menu-item !text-[var(--text-muted)]">
          <ChevronLeftIcon className="-ml-1 w-4 h-4 shrink-0" />
          {inner.label}
        </button>
      )}
      {says && <p className="px-2.5 pt-1.5 pb-2 text-ui text-[var(--text-secondary)]">{says}</p>}
      {shown.map((item) => (
        <button
          key={item.label}
          type="button"
          role={item.checked === undefined ? "menuitem" : "menuitemradio"}
          aria-checked={item.checked}
          data-tone={item.tone}
          data-apart={item.apart}
          disabled={item.disabled}
          onClick={() => pick(item)}
          className="ui-menu-item"
        >
          <span className="min-w-0 flex-1 truncate">{item.label}</span>
          {item.hint && <span className="shrink-0 max-w-[140px] truncate text-caption text-[var(--text-muted)]">{item.hint}</span>}
          {item.checked && <CheckIcon className="w-4 h-4 shrink-0 text-[var(--accent-text)]" />}
          {item.choices && <ChevronRightIcon className="-mr-1 w-4 h-4 shrink-0 text-[var(--text-muted)]" />}
        </button>
      ))}
    </>
  );
  return { entries, onKeyDown };
}

/** A list of things to do. `note` stands above it. */
export function Menu({
  from,
  align,
  label,
  items,
  note,
  onClose,
}: {
  from: Origin;
  align?: "start" | "end";
  label: string;
  items: MenuItems;
  note?: string;
  onClose: () => void;
}) {
  const done = () => {
    if (from instanceof HTMLElement) from.focus();
    onClose();
  };
  const { entries, onKeyDown } = useMenuList(items, done, note);
  return (
    <Popup from={from} align={align} label={label} role="menu" onClose={onClose} onKeyDown={onKeyDown}>
      {entries}
    </Popup>
  );
}

/** A button that opens a menu. Inside a `[data-row]`, a right click anywhere on the row opens it too. */
export function MenuButton({
  label,
  items,
  note,
  align,
  disabled,
  size = "md",
  tone,
  className = "ui-icon-btn shrink-0",
  children,
}: {
  /** Its tooltip and its name. */
  label: string;
  items: MenuItems;
  note?: string;
  align?: "start" | "end";
  disabled?: boolean;
  size?: "md" | "sm" | "xs";
  tone?: "danger";
  className?: string;
  children: ReactNode;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const [from, setFrom] = useState<Origin | null>(null);
  useEffect(() => {
    const row = button.current!.closest<HTMLElement>("[data-row]");
    if (!row) return;
    const open = (e: MouseEvent) => {
      if ((e.target as Element).closest("input, textarea")) return;
      e.preventDefault();
      setFrom({ x: e.clientX, y: e.clientY });
    };
    row.addEventListener("contextmenu", open);
    return () => row.removeEventListener("contextmenu", open);
  }, []);
  return (
    <>
      <button
        ref={button}
        type="button"
        title={label}
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={from !== null}
        data-size={size}
        data-tone={tone}
        disabled={disabled}
        onClick={() => setFrom(from ? null : button.current)}
        className={className}
      >
        {children}
      </button>
      {from && <Menu from={from} align={align} label={label} items={items} note={note} onClose={() => setFrom(null)} />}
    </>
  );
}

/** 「⋯」: everything else that can be done with something. */
export function MoreButton({
  label = "更多",
  items,
  size = "sm",
  className = "",
}: {
  label?: string;
  items: MenuItems;
  size?: "md" | "sm" | "xs";
  className?: string;
}) {
  return (
    <MenuButton label={label} items={items} size={size} className={`ui-icon-btn shrink-0 ${className}`}>
      <MoreIcon />
    </MenuButton>
  );
}

/** Which one of a few holds now: a quiet word that opens the others. `children` stand in for its name. */
export function Choice<T extends string>({
  label,
  value,
  options,
  onChange,
  children,
}: {
  label: string;
  value: T | null;
  options: readonly { id: T; label: string; hint?: string }[];
  onChange: (id: T) => void;
  children?: ReactNode;
}) {
  return (
    <MenuButton
      label={label}
      className="ui-trigger ui-choice shrink-0"
      items={options.map((o) => ({ label: o.label, hint: o.hint, checked: o.id === value, onPick: () => onChange(o.id) }))}
    >
      {children ?? options.find((o) => o.id === value)?.label}
      <ChevronDownIcon className="w-3.5 h-3.5" />
    </MenuButton>
  );
}

/** A delete button that says what goes with it and asks once more. */
export function ConfirmDelete({
  label,
  note,
  confirm = "确认删除",
  size = "md",
  disabled,
  onConfirm,
}: {
  label: string;
  note?: string;
  confirm?: string;
  size?: "md" | "sm" | "xs";
  disabled?: boolean;
  onConfirm: () => void;
}) {
  return (
    <MenuButton label={label} note={note} size={size} tone="danger" disabled={disabled} items={[{ label: confirm, tone: "danger", onPick: onConfirm }, { label: "取消" }]}>
      <TrashIcon />
    </MenuButton>
  );
}
