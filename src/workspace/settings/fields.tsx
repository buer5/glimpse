import { useEffect, useRef, useState, type ReactNode } from "react";
import { ChevronDownIcon } from "../../shared/icons";
import { MenuButton } from "../../shared/menu";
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

/** A number that is often picked, and what it is called. */
export interface Preset {
  value: number;
  label: string;
}

/** `[5, 10]` in minutes as `5 分钟`, `10 分钟`. */
export const inUnit = (unit: string, values: readonly number[]): Preset[] => values.map((value) => ({ value, label: `${value} ${unit}` }));

/** A number saved shortly after it stops changing. With `presets` the usual ones are picked from a list, and 自定义
 *  brings the box to type another one in. */
export function NumberField({
  label,
  value,
  onCommit,
  min,
  max,
  step,
  unit,
  none,
  noneAt = 0,
  presets,
}: {
  label: string;
  value: number;
  onCommit: (next: number) => void;
  min: number;
  max?: number;
  step?: number;
  unit?: string;
  /** What `noneAt` stands for. */
  none?: string;
  noneAt?: number;
  presets?: readonly Preset[];
}) {
  const nothing = none !== undefined && value === noneAt;
  const due = useRef<{ timer: number; save: () => void } | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const settle = () => {
    if (!due.current) return;
    window.clearTimeout(due.current.timer);
    const { save } = due.current;
    due.current = null;
    save();
  };
  useEffect(() => settle, []);
  const [typing, setTyping] = useState(false);
  const usual = typing ? undefined : presets?.find((p) => p.value === value);
  const pick = (next: number) => {
    setTyping(false);
    if (due.current) window.clearTimeout(due.current.timer);
    due.current = null;
    if (next !== value) onCommit(next);
  };
  const type = () => {
    setTyping(true);
    // Once the menu has closed and given the focus back.
    window.setTimeout(() => {
      const input = box.current?.querySelector("input");
      input?.focus();
      input?.select();
    });
  };
  return (
    <div
      ref={box}
      onBlur={(e) => {
        settle();
        if (e.target instanceof HTMLInputElement && !box.current?.contains(e.relatedTarget)) setTyping(false);
      }}
      className={presets && "num-pick"}
    >
      {!usual && (
        <NumberInput
          ariaLabel={label}
          min={min}
          max={max}
          step={step}
          unit={nothing ? undefined : unit}
          placeholder={none}
          value={nothing ? "" : value}
          onChange={(text) => {
            const typed = text === "" && none !== undefined ? noneAt : Number(text) || 0;
            const next = Math.min(max ?? Infinity, Math.max(min, typed));
            if (due.current) window.clearTimeout(due.current.timer);
            due.current = { save: () => next !== value && onCommit(next), timer: window.setTimeout(settle, 700) };
          }}
          className="!w-[116px]"
        />
      )}
      {presets && (
        <MenuButton
          label={label}
          className="ui-trigger ui-choice shrink-0"
          items={[
            ...presets.map((p) => ({ label: p.label, checked: p.value === value, onPick: () => pick(p.value) })),
            { label: "自定义", checked: !usual, apart: true, onPick: type },
          ]}
        >
          {usual?.label ?? "自定义"}
          <ChevronDownIcon className="w-3.5 h-3.5" />
        </MenuButton>
      )}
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
