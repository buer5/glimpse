import { useEffect, useRef, useState, type ReactNode } from "react";
import { SearchIcon } from "./icons";

export interface Command {
  id: string;
  group: string;
  label: string;
  /** A second line: where the words were found. */
  detail?: string;
  /** Matched too, not shown. */
  keywords?: string;
  /** On offer before anything is typed. */
  quick?: boolean;
  hint?: string;
  icon?: ReactNode;
  run: () => void;
}

/** A line to search or ask in, and under it what was found, worked with the arrow keys and Enter. */
export function CommandList({
  label,
  placeholder,
  query,
  onQuery,
  commands,
  onRun,
  onTab,
  className = "",
  children,
}: {
  label: string;
  placeholder: string;
  query: string;
  onQuery: (query: string) => void;
  /** Those of one group stand together. */
  commands: Command[];
  onRun: (command: Command) => void;
  onTab?: (back: boolean) => void;
  /** The height of the list. */
  className?: string;
  /** Stands at the end of the line. */
  children?: ReactNode;
}) {
  const [index, setIndex] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => setIndex(0), [query]);
  useEffect(() => {
    list.current?.querySelector(`[data-index="${index}"]`)?.scrollIntoView({ block: "nearest" });
  }, [index]);
  return (
    <>
      <div className="p-[7px] pb-0">
        <label className="side-search !h-11 !rounded-xl !text-title">
          <SearchIcon className="w-4 h-4 shrink-0" />
          <input
            autoFocus
            aria-label={label}
            value={query}
            onChange={(e) => onQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing) return;
              if (e.key === "ArrowDown") setIndex((i) => Math.min(i + 1, commands.length - 1));
              else if (e.key === "ArrowUp") setIndex((i) => Math.max(i - 1, 0));
              else if (e.key === "Enter") {
                if (commands[index]) onRun(commands[index]);
              } else if (e.key === "Tab" && onTab) onTab(e.shiftKey);
              else return;
              e.preventDefault();
            }}
            placeholder={placeholder}
          />
          {children}
        </label>
      </div>
      <div ref={list} className={`pick-list overflow-y-auto glass-scroll p-[7px] ${className}`}>
        {commands.length === 0 && <p className="px-row py-2 text-[var(--text-muted)]">没有找到</p>}
        {commands.map((c, i) => (
          <div key={c.id}>
            {(i === 0 || commands[i - 1].group !== c.group) && <div className={`side-title ${i === 0 ? "" : "!mt-2"}`}>{c.group}</div>}
            <button type="button" data-index={i} data-active={i === index} onMouseMove={() => setIndex(i)} onClick={() => onRun(c)} className="side-item">
              <span className="w-5 shrink-0 flex justify-center text-[var(--text-muted)]">{c.icon}</span>
              <span className="min-w-0 flex-1">
                <span className="block truncate">{c.label}</span>
                {c.detail && <span className="block truncate text-ui text-[var(--text-muted)]">{c.detail}</span>}
              </span>
              {c.hint && <span className="shrink-0 text-ui text-[var(--text-muted)]">{c.hint}</span>}
            </button>
          </div>
        ))}
      </div>
    </>
  );
}
