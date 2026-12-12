import type { ReactNode } from "react";

/** A titled card of settings rows. */
export function Group({ title, aside, children }: { title: string; aside?: ReactNode; children: ReactNode }) {
  return (
    <section>
      <div className="ui-group-title flex items-center justify-between gap-2">
        <span>{title}</span>
        {aside}
      </div>
      <div className="ui-group">{children}</div>
    </section>
  );
}

export function Row({ title, desc, children }: { title: string; desc?: ReactNode; children: ReactNode }) {
  return (
    <div className="ui-row">
      <div className="min-w-0">
        <div className="ui-row-title">{title}</div>
        {desc && <div className="ui-row-desc">{desc}</div>}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

interface SwitchProps {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
}

export function Switch({ checked, onChange, label }: SwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-label={label}
      aria-checked={checked}
      data-checked={checked ? "true" : "false"}
      onClick={() => onChange(!checked)}
      className="win-switch"
    >
      <span className="win-switch-thumb" />
    </button>
  );
}

export function FluentToggle({ desc, ...control }: SwitchProps & { desc?: string }) {
  return (
    <Row title={control.label} desc={desc}>
      <Switch {...control} />
    </Row>
  );
}
