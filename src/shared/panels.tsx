import { useState, type ReactNode } from "react";
import { ChevronRightIcon } from "./icons";
import { MoreButton, type MenuItems } from "./menu";

export type Tone = "muted" | "accent" | "danger";

const TONE: Record<Tone, string> = {
  muted: "text-[var(--text-muted)]",
  accent: "text-[var(--accent-text)]",
  danger: "text-[var(--danger)]",
};

/** Opens and folds away in place. What is folded away is not on the page, unless it is to be `kept` as it was left. */
export function Unfold({ open, kept = false, children }: { open: boolean; kept?: boolean; children: ReactNode }) {
  const [there, setThere] = useState(open);
  if (open && !there) setThere(true);
  return (
    <div
      data-open={open}
      inert={!open}
      onTransitionEnd={(e) => e.propertyName === "grid-template-rows" && e.target === e.currentTarget && !open && !kept && setThere(false)}
      className="unfold"
    >
      <div>{there && children}</div>
    </div>
  );
}

/** A line that names what it holds, says how that stands now, and opens it in place. */
export function Fold({
  title,
  value,
  tone = "muted",
  start = false,
  kept,
  actions,
  children,
}: {
  title: ReactNode;
  value?: ReactNode;
  tone?: Tone;
  /** Open from the beginning. */
  start?: boolean;
  /** What was done inside stays while it is folded away. */
  kept?: boolean;
  /** Its own buttons, there while it is open. */
  actions?: ReactNode;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(start);
  return (
    <section>
      <div className="relative">
        <button type="button" aria-expanded={open} onClick={() => setOpen((v) => !v)} className="fold-line">
          <span className="shrink-0 font-semibold">{title}</span>
          <span className={`fold-value min-w-0 flex-1 truncate text-ui ${TONE[tone]}`}>{value}</span>
          <ChevronRightIcon className="fold-arrow" />
        </button>
        {open && actions && <div className="fold-actions">{actions}</div>}
      </div>
      <Unfold open={open} kept={kept}>
        {children}
      </Unfold>
    </section>
  );
}

/** The end of a row: what it says at rest, and in the same place its 「⋯」 once the row is pointed at. Where it says more
 *  than one thing it is `long`, which moves it under the text (`.row-body`) in the small window. */
export function RowEnd({ items, label, long = false, children }: { items: MenuItems; label?: string; long?: boolean; children?: ReactNode }) {
  return (
    <span className="row-end" data-long={long}>
      {children && <span className="row-rest">{children}</span>}
      <MoreButton items={items} label={label} size="xs" className="row-more" />
    </span>
  );
}

/** The heading of a list that lies on the canvas, with the list's own buttons. */
export function SideHeading({ children, actions }: { children: ReactNode; actions?: ReactNode }) {
  return (
    <div className="flex items-center min-h-[34px] shrink-0 pr-1">
      <h2 className="side-title flex-1 !pb-0">{children}</h2>
      {actions}
    </div>
  );
}

/** A part of such a list that stays folded away until it is asked for. */
export function SideFold({ title, count, shown = false, children }: { title: string; count: number; shown?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const on = open || shown;
  return (
    <section>
      <button
        type="button"
        aria-expanded={on}
        onClick={() => setOpen((v) => !v)}
        className="side-title w-full flex items-center gap-1 hover:text-[var(--text-primary)] cursor-pointer"
      >
        {title} {count}
        <ChevronRightIcon className={`w-3.5 h-3.5 transition-transform ${on ? "rotate-90" : ""}`} />
      </button>
      {on && children}
    </section>
  );
}

/** A line of such a list: `lead` is its picture, `meta` a second line, `count` a number at the end. */
export function SideRow({
  active,
  onClick,
  lead,
  title,
  meta,
  tone = "muted",
  count,
}: {
  active: boolean;
  onClick: () => void;
  lead?: ReactNode;
  title: ReactNode;
  meta?: string;
  tone?: Tone;
  count?: number;
}) {
  return (
    <button
      type="button"
      aria-current={active ? "true" : undefined}
      data-active={active}
      onClick={onClick}
      className={`side-item shrink-0 ${meta === undefined ? "" : "!py-2"}`}
    >
      {lead}
      <span className="min-w-0 flex-1">
        <span className={`block truncate ${meta === undefined ? "" : "text-[var(--text-primary)]"}`}>{title}</span>
        {meta !== undefined && <span className={`block truncate text-caption font-normal ${TONE[tone]}`}>{meta}</span>}
      </span>
      {count !== undefined && <span className="shrink-0 font-normal font-mono-num text-ui text-[var(--text-muted)]">{count}</span>}
    </button>
  );
}

/** The top of a main panel: what it shows, how that is doing, and what can be done with it. */
export function PanelHead({
  lead,
  title,
  meta,
  tone = "muted",
  more,
  open = false,
  onMore,
  children,
}: {
  lead?: ReactNode;
  title: ReactNode;
  meta?: ReactNode;
  tone?: Tone;
  /** What a click on the name shows beside the panel. */
  more?: string;
  open?: boolean;
  onMore?: () => void;
  children?: ReactNode;
}) {
  return (
    <header className="panel-bar !min-h-[60px]">
      <div className="min-w-0 flex-1 flex">
        <div className={`relative min-w-0 max-w-full flex items-center rounded-[var(--r-row)] ${onMore ? "panel-name" : ""}`}>
          {lead}
          <div className={`min-w-0 ${lead ? "pl-2.5" : ""}`}>
            <h1 className="flex items-center gap-1 text-title font-semibold">
              {onMore ? (
                <>
                  <button
                    type="button"
                    title={more}
                    aria-expanded={open}
                    onClick={onMore}
                    className="min-w-0 truncate text-left cursor-pointer after:absolute after:inset-0 after:rounded-[inherit]"
                  >
                    {title}
                  </button>
                  <ChevronRightIcon className="panel-name-arrow" data-open={open} />
                </>
              ) : (
                <span className="min-w-0 truncate">{title}</span>
              )}
            </h1>
            {meta && <p className={`truncate text-ui ${TONE[tone]}`}>{meta}</p>}
          </div>
        </div>
      </div>
      {children}
    </header>
  );
}

/** A titled part of a page or of a panel. */
export function PanelSection({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  return (
    <section>
      <header className="flex items-center min-h-8 pl-row pr-[5px]">
        <h2 className="flex-1 font-semibold">{title}</h2>
        {action}
      </header>
      {children}
    </section>
  );
}

/** What such a part says while it is empty. */
export const PanelHint = ({ children }: { children: ReactNode }) => (
  <p className="px-row text-ui text-[var(--text-muted)]">{children}</p>
);
