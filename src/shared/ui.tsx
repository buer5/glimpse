import { useEffect, useLayoutEffect, useRef, type ReactNode } from "react";
import { CheckIcon, CloseIcon, CopyIcon, SearchIcon } from "./icons";
import { useCopyFeedback } from "./useCopyFeedback";

/** Marks the chosen one of a row and glides to the next. Stands first in the row, whose place in the page it takes. */
function Glide({ on, className }: { on: string; className: string }) {
  const mark = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const el = mark.current!;
    const row = el.parentElement!;
    const place = () => {
      const at = row.querySelector<HTMLElement>(on);
      el.style.opacity = at ? "1" : "0";
      if (!at) return;
      el.style.width = `${at.offsetWidth}px`;
      el.style.transform = `translateX(${at.offsetLeft}px)`;
    };
    place();
    const watch = new ResizeObserver(place);
    watch.observe(row);
    return () => watch.disconnect();
  });
  return <span ref={mark} aria-hidden="true" className={className} />;
}

/** One of a few choices, side by side. */
export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
  fill = false,
}: {
  value: T;
  options: readonly { id: T; label: string }[];
  onChange: (id: T) => void;
  label: string;
  /** Shares the full width between the choices. */
  fill?: boolean;
}) {
  return (
    <div role="group" aria-label={label} className={`ui-seg shrink-0 ${fill ? "ui-seg-fill" : ""}`}>
      <Glide on='[data-active="true"]' className="seg-thumb" />
      {options.map((o) => (
        <button key={o.id} type="button" aria-pressed={value === o.id} data-active={value === o.id} onClick={() => onChange(o.id)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** The one row of tabs a page may have; `children` are the page's own actions, on the right. */
export function Tabs<T extends string>({
  items,
  active,
  onChange,
  label,
  children,
}: {
  items: readonly { id: T; label: string }[];
  active: T;
  onChange: (id: T) => void;
  label: string;
  children?: ReactNode;
}) {
  return (
    <div className="page-tabs">
      <div role="tablist" aria-label={label} className="relative">
        <Glide on='[aria-selected="true"]' className="tab-line" />
        {items.map((t) => (
          <button key={t.id} type="button" role="tab" data-label={t.label} aria-selected={active === t.id} onClick={() => onChange(t.id)}>
            {t.label}
          </button>
        ))}
      </div>
      {children}
    </div>
  );
}

/** A few lists that share one place, one of them shown. */
export function Pivot<T extends string>({
  items,
  active,
  onChange,
  label,
}: {
  items: readonly { id: T; label: string }[];
  active: T;
  onChange: (id: T) => void;
  label: string;
}) {
  return (
    <div role="tablist" aria-label={label} className="ui-pivot">
      {items.map((t) => (
        <button key={t.id} type="button" role="tab" data-label={t.label} aria-selected={active === t.id} onClick={() => onChange(t.id)}>
          {t.label}
        </button>
      ))}
    </div>
  );
}

/** A button that is only a glyph; `label` is its tooltip and its name. */
export function IconButton({
  label,
  size = "md",
  tone,
  active,
  disabled,
  onClick,
  children,
  className = "",
}: {
  label: string;
  size?: "md" | "sm" | "xs";
  tone?: "danger";
  active?: boolean;
  disabled?: boolean;
  onClick: () => void;
  children: ReactNode;
  className?: string;
}) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      data-size={size}
      data-tone={tone}
      data-active={active}
      disabled={disabled}
      onClick={onClick}
      className={`ui-icon-btn shrink-0 ${className}`}
    >
      {children}
    </button>
  );
}

/** Narrows what is listed below it; the cross or Escape brings everything back. */
export function SearchField({
  value,
  label,
  placeholder = label,
  onChange,
  className = "",
  children,
}: {
  value: string;
  label: string;
  placeholder?: string;
  onChange: (value: string) => void;
  className?: string;
  /** Stands at the end of the field. */
  children?: ReactNode;
}) {
  const field = useRef<HTMLInputElement>(null);
  const clear = () => {
    onChange("");
    field.current?.focus();
  };
  return (
    <label className={`side-search ${className}`}>
      <SearchIcon className="w-4 h-4 shrink-0" />
      <input
        ref={field}
        aria-label={label}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key !== "Escape" || !value || e.nativeEvent.isComposing) return;
          e.stopPropagation();
          clear();
        }}
        placeholder={placeholder}
      />
      {value && (
        <IconButton label="清除" size="sm" onClick={clear} className={children ? "" : "-mr-[8px]"}>
          <CloseIcon />
        </IconButton>
      )}
      {children}
    </label>
  );
}

/** A tick box; `label` names the thing it ticks off. */
export function Checkbox({
  checked,
  label,
  onChange,
  className = "",
}: {
  checked: boolean;
  label: string;
  onChange: () => void;
  className?: string;
}) {
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={checked}
      aria-label={label}
      data-checked={checked}
      onClick={onChange}
      className={`ui-check ${className}`}
    >
      <CheckIcon strokeWidth={2.75} />
    </button>
  );
}

/** A setting that is on or off. */
export function Switch({ checked, onChange, label }: { checked: boolean; onChange: (next: boolean) => void; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-label={label}
      aria-checked={checked}
      data-checked={checked}
      onClick={() => onChange(!checked)}
      className="win-switch"
    >
      <span className="win-switch-thumb" />
    </button>
  );
}

/** What a page or list says while there is nothing in it, and what to do about it. */
export function EmptyState({ children, action }: { children: ReactNode; action?: ReactNode }) {
  return (
    <div className="ui-empty">
      <p className="max-w-[44ch]">{children}</p>
      {action}
    </div>
  );
}

/** Closes a popover on a click outside `ref` or on Escape. */
export function useDismiss<T extends HTMLElement = HTMLDivElement>(open: boolean, close: () => void) {
  const ref = useRef<T>(null);
  const latest = useRef(close);
  latest.current = close;
  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) latest.current();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      latest.current();
    };
    window.addEventListener("mousedown", down);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("mousedown", down);
      window.removeEventListener("keydown", key, true);
    };
  }, [open]);
  return ref;
}

/** Copies `text`, and shows a tick for a moment. */
export function CopyButton({ text, label = "复制", size = "sm", className }: { text: string; label?: string; size?: "md" | "sm" | "xs"; className?: string }) {
  const [copied, markCopied] = useCopyFeedback();
  return (
    <IconButton label={copied ? "已复制" : label} size={size} className={className} onClick={() => void navigator.clipboard.writeText(text).then(() => markCopied(true))}>
      {copied ? <CheckIcon /> : <CopyIcon />}
    </IconButton>
  );
}

/** A text field that edits in place: Enter or leaving it saves, Escape puts it back. */
export function InlineEdit({
  value,
  label,
  onSave,
  onCancel,
}: {
  value: string;
  label: string;
  onSave: (next: string) => void;
  onCancel: () => void;
}) {
  const cancelled = useRef(false);
  const commit = (text: string) => {
    if (cancelled.current) return;
    cancelled.current = true;
    const next = text.trim();
    if (!next || next === value) onCancel();
    else onSave(next);
  };
  return (
    <input
      autoFocus
      aria-label={label}
      defaultValue={value}
      onClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing) return;
        if (e.key === "Enter") {
          e.preventDefault();
          commit(e.currentTarget.value);
        } else if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          cancelled.current = true;
          onCancel();
        }
      }}
      onBlur={(e) => commit(e.currentTarget.value)}
      className="ui-input w-full min-w-0"
    />
  );
}
