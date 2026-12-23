import { useEffect, useRef, useState, type ReactNode } from "react";
import { NumberInput } from "../../shared/Pickers";
import { Switch } from "../../shared/ui";
import { Fold, type Tone } from "../../shared/panels";

/** Lines that lie on one panel. */
export function Panel({ children }: { children: ReactNode }) {
  return <div className="ui-panel ui-panel-rows">{children}</div>;
}

/** Settings that are changed now and then: a line that says how they stand, which opens them in place. What was typed
 *  inside stays as it was left. */
export function Group({ title, value, tone, actions, children }: { title: string; value?: ReactNode; tone?: Tone; actions?: ReactNode; children: ReactNode }) {
  return (
    <Fold title={title} value={value} tone={tone} actions={actions} kept>
      <div className="pb-3">{children}</div>
    </Fold>
  );
}

/** One setting to a line: its name, and its control at the end. Beside the name stands how it is, and once the line is
 *  pointed at, what it means. */
export function Row({ title, desc, state, tone = "muted", children }: { title: ReactNode; desc?: string; state?: ReactNode; tone?: Tone; children?: ReactNode }) {
  return (
    <div data-point className="ui-row">
      <div className="min-w-0 flex-1 flex items-center gap-3">
        <span className="shrink-0 max-w-full truncate">{title}</span>
        {state && (
          <span data-tone={tone} title={typeof state === "string" ? state : undefined} className="ui-row-says">
            {state}
          </span>
        )}
        {desc && (
          <span title={desc} className="ui-row-says on-point !shrink-[99]">
            {desc}
          </span>
        )}
      </div>
      {children && <div className="ui-row-end">{children}</div>}
    </div>
  );
}

export function Toggle({ label, desc, state, tone, checked, onChange }: { label: string; desc?: string; state?: ReactNode; tone?: Tone; checked: boolean; onChange: (next: boolean) => void }) {
  return (
    <Row title={label} desc={desc} state={state} tone={tone}>
      <Switch label={label} checked={checked} onChange={onChange} />
    </Row>
  );
}

/** What the lines below it have in common. */
export function Heading({ children }: { children: ReactNode }) {
  return <p className="px-row pt-3 pb-1 text-ui text-[var(--text-muted)]">{children}</p>;
}

/** Something that has to be read in full: why it failed, what is missing. */
export function Note({ tone = "danger", children }: { tone?: Tone; children: ReactNode }) {
  return (
    <p role={tone === "danger" ? "alert" : undefined} data-tone={tone} className="ui-row-says px-row py-2 !whitespace-pre-wrap break-words">
      {children}
    </p>
  );
}

/** Text saved on Enter or when the field is left; Escape puts it back. */
export function TextField({
  label,
  value,
  onCommit,
  placeholder,
  code = false,
  className = "",
}: {
  label: string;
  value: string;
  onCommit: (next: string) => void;
  placeholder?: string;
  code?: boolean;
  className?: string;
}) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  return (
    <input
      aria-label={label}
      title={value || undefined}
      spellCheck={false}
      value={draft}
      placeholder={placeholder}
      onChange={(e) => setDraft(e.target.value)}
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing) return;
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") setDraft(value);
      }}
      onBlur={() => {
        const next = draft.trim();
        if (next !== value) onCommit(next);
        setDraft(next);
      }}
      className={`ui-input ${code ? "font-code" : ""} ${className}`}
    />
  );
}

/** A number saved shortly after it stops changing. */
export function NumberField({
  label,
  value,
  onCommit,
  min,
  max,
  step,
  unit,
  none,
}: {
  label: string;
  value: number;
  onCommit: (next: number) => void;
  min: number;
  max?: number;
  step?: number;
  unit?: string;
  /** What 0 stands for. */
  none?: string;
}) {
  const nothing = none !== undefined && value === 0;
  const due = useRef<{ timer: number; save: () => void } | null>(null);
  const settle = () => {
    if (!due.current) return;
    window.clearTimeout(due.current.timer);
    const { save } = due.current;
    due.current = null;
    save();
  };
  useEffect(() => settle, []);
  return (
    <div onBlur={settle}>
      <NumberInput
        ariaLabel={label}
        min={min}
        max={max}
        step={step}
        unit={nothing ? undefined : unit}
        placeholder={none}
        value={nothing ? "" : value}
        onChange={(text) => {
          const next = Math.min(max ?? Infinity, Math.max(min, Number(text) || 0));
          if (due.current) window.clearTimeout(due.current.timer);
          due.current = { save: () => next !== value && onCommit(next), timer: window.setTimeout(settle, 700) };
        }}
        className="!w-[116px]"
      />
    </div>
  );
}

/** A field of a form, under its name. */
export function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="min-w-0">
      <span className="ui-label block">{label}</span>
      {children}
    </div>
  );
}
