import { useState, type ReactNode } from "react";
import { ChevronRightIcon } from "../icons";
import { Collapse } from "../Motion";
import { DiffView } from "./activity";

const looksLikeDiff = (detail: string) => detail.split("\n").some((l) => l.startsWith("- ") || l.startsWith("+ "));

/** The one decision the agent is waiting on, at the top of the composer. */
export function ApprovalBar({
  icon,
  title,
  summary,
  detail,
  reason,
  onRespond,
  onAlways,
}: {
  icon: ReactNode;
  title: string;
  summary: string;
  detail?: string | null;
  /** Why this one needs a yes, e.g. the command-review hit "递归删除 build". */
  reason?: string | null;
  onRespond: (approve: boolean) => void;
  /** Agrees now and from here on, for calls that can be let through for good. */
  onAlways?: () => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <div className="agent-ask ui-pop">
      <div className="flex items-center gap-2">
        <span className="shrink-0 text-[var(--accent-text)]">{icon}</span>
        <span className="min-w-0 flex-1 truncate text-ui text-[var(--text-primary)]">{title}</span>
        <button type="button" onClick={() => onRespond(false)} className="ui-pill">
          拒绝
        </button>
        <button type="button" onClick={() => onRespond(true)} data-tone="primary" className="ui-pill">
          同意
        </button>
      </div>
      {reason && <div className="mt-0.5 text-caption text-[var(--warning)]">{reason}</div>}
      <div className="mt-1 flex items-start gap-2">
        <button
          type="button"
          disabled={!detail}
          aria-expanded={detail ? open : undefined}
          onClick={() => setOpen((v) => !v)}
          className="min-w-0 flex-1 flex items-start gap-1 text-left text-caption font-code text-[var(--text-secondary)] cursor-pointer disabled:cursor-default"
        >
          <span className={`min-w-0 break-all ${open ? "" : "line-clamp-2"}`}>{summary}</span>
          {detail && (
            <ChevronRightIcon className={`mt-0.5 w-3 h-3 shrink-0 text-[var(--text-muted)] transition-transform ${open ? "rotate-90" : ""}`} />
          )}
        </button>
        {onAlways && (
          <button
            type="button"
            title="同意这一次，以后这个工具都不再询问；可以在 MCP 页改回来"
            onClick={onAlways}
            className="ui-link shrink-0 text-caption"
          >
            以后直接执行
          </button>
        )}
      </div>
      {detail && (
        <Collapse open={open}>
          {looksLikeDiff(detail) ? (
            <DiffView text={detail} allAdded={false} className="mt-1.5" />
          ) : (
            <pre className="mt-1.5 max-h-36 overflow-auto glass-scroll text-micro leading-relaxed font-code whitespace-pre-wrap break-all text-[var(--text-muted)]">
              {detail}
            </pre>
          )}
        </Collapse>
      )}
    </div>
  );
}
