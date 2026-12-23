import { useEffect, useState, type ReactNode } from "react";
import { confirm } from "@tauri-apps/plugin-dialog";
import { CheckIcon, ChevronRightIcon, GlobeIcon } from "../icons";
import { MarkdownView } from "../MarkdownView";
import { Collapse } from "../Motion";
import { api } from "../ipc";
import type { AgentComputerUseProgress, ChatWebStep, ControlAuditEntry, FileChange, TodoItem, ToolCard } from "../types";
import { activitySummary, todoItems, toolDoing, toolIcon, toolVerb, waitingFor } from "./tools";

/** One muted line that opens what is under it. */
function Fold({ line, children, className = "" }: { line: (open: boolean) => ReactNode; children: ReactNode; className?: string }) {
  const [open, setOpen] = useState(false);
  return (
    <div className={className}>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className="ui-link max-w-full flex items-center gap-1.5 text-left"
      >
        {line(open)}
        <ChevronRightIcon className={`w-3 h-3 shrink-0 transition-transform ${open ? "rotate-90" : ""}`} />
      </button>
      <Collapse open={open}>{children}</Collapse>
    </div>
  );
}

/** The spoken brief of a voice answer, folded above the full text. */
export function VoiceBriefFold({ brief }: { brief: string }) {
  return (
    <Fold
      className="mb-1 text-caption"
      line={(open) => (
        <>
          <span className="shrink-0">语音简答</span>
          {!open && <span className="min-w-0 truncate opacity-80">· {brief}</span>}
        </>
      )}
    >
      <div className="mt-1 text-ui leading-relaxed text-[var(--text-secondary)]">{brief}</div>
    </Fold>
  );
}

function lineStatus(card: ToolCard): { text: string; tone: keyof typeof TONE } | null {
  switch (card.status) {
    case "running":
      return { text: "执行中", tone: "muted" };
    case "pending":
      return { text: card.tool === "Ask" ? "等你回答" : card.confirm != null ? "待确认" : "待审批", tone: "accent" };
    case "error":
      return { text: "错误", tone: "danger" };
    case "denied":
      return { text: "已拒绝", tone: "danger" };
    case "undone":
      return { text: "已撤销", tone: "muted" };
    case "done":
      return card.note === "你批准了" ? { text: "已同意", tone: "muted" } : null;
  }
}

const TONE = {
  muted: "text-[var(--text-muted)]",
  danger: "text-[var(--danger)]",
  accent: "text-[var(--accent-text)]",
};

/** What the desktop control did, step by step, with what was typed masked. */
export function ControlLog({ rows }: { rows: ControlAuditEntry[] }) {
  return (
    <ul className="space-y-0.5 text-micro font-code">
      {rows.map((row) => (
        <li key={row.id} className="flex items-baseline justify-between gap-3">
          <span className="min-w-0 truncate text-[var(--text-secondary)]">
            {[`#${row.step} ${row.action_kind}`, row.target_window || row.target_label || "桌面", row.redacted_input].filter(Boolean).join(" · ")}
          </span>
          <span className="shrink-0 text-[var(--text-muted)]">
            {row.router_tier} · {row.outcome} · {row.duration_ms}ms
          </span>
        </li>
      ))}
    </ul>
  );
}

const CONTROL_FAILED = new Set(["failed", "blocked_privacy", "aborted_kill_switch"]);

/** A desktop control call: the step it is on, a way to stop it, and its log. */
function ControlTrace({ card, open }: { card: ToolCard; open: boolean }) {
  const [steps, setSteps] = useState<AgentComputerUseProgress[]>([]);
  const [log, setLog] = useState<ControlAuditEntry[]>([]);

  useEffect(() => {
    const un = api.onAgentComputerUse((ev) => {
      setSteps((prev) => {
        if (ev.run_id && prev.length > 0 && prev[0].run_id !== ev.run_id) return [ev];
        const known = prev.some((s) => s.step === ev.step && s.status === ev.status && s.action === ev.action);
        return known ? prev : [...prev, ev];
      });
    });
    return () => {
      void un.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    if (!open) return;
    let active = true;
    api
      .listControlAuditLogs(steps[0]?.run_id, undefined, 16)
      .then((rows) => active && setLog(rows))
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [open, card.status, steps]);

  const latest = steps[steps.length - 1];
  return (
    <div className="ml-[18px] mt-1 mb-1.5 space-y-1.5">
      {card.status === "running" && latest && (
        <div className="ui-inset px-2.5 py-1.5">
          <div className="flex items-center justify-between gap-2 text-caption">
            <span className="min-w-0 truncate text-[var(--text-primary)]">
              第 {latest.step} 步 · {latest.action}
            </span>
            <button
              type="button"
              title="连按两次 Esc 也能停下"
              onClick={() => void api.abortComputerUseTask().catch(() => {})}
              className="ui-pill shrink-0"
              data-tone="danger"
            >
              停下
            </button>
          </div>
          {latest.outcome && (
            <div className={`mt-0.5 text-micro truncate ${CONTROL_FAILED.has(latest.status) ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
              {latest.outcome}
            </div>
          )}
        </div>
      )}
      <Collapse open={open}>
        <div className="ui-inset px-2.5 py-1.5 space-y-1.5 max-h-56 overflow-auto glass-scroll">
          {steps.length > 0 && (
            <ul className="space-y-0.5 text-micro font-code">
              {steps.map((s, i) => (
                <li key={`${s.run_id}-${s.step}-${i}`} className="truncate text-[var(--text-secondary)]">
                  #{s.step} {s.action} · {s.outcome || s.status}
                </li>
              ))}
            </ul>
          )}
          {log.length > 0 && <ControlLog rows={log} />}
          {card.output && (
            <pre className="text-micro leading-relaxed font-code whitespace-pre-wrap break-all text-[var(--text-muted)]">{card.output}</pre>
          )}
        </div>
      </Collapse>
    </div>
  );
}

/** One tool call inside an expanded activity group: a line of small text, its output below. */
function ToolLine({ card }: { card: ToolCard }) {
  const [open, setOpen] = useState(false);
  const todos = todoItems(card);
  // Edits show what changed; the tool's own one-line result follows.
  const diff = (card.tool === "Edit" || card.tool === "Write") && card.detail ? card.detail : null;
  const isControl = card.tool === "ComputerUse";
  const body = todos || isControl ? null : card.output;
  const status = lineStatus(card);
  const expandable = Boolean(body || todos || diff || isControl);
  return (
    <div>
      <button
        type="button"
        disabled={!expandable}
        aria-expanded={expandable ? open : undefined}
        onClick={() => setOpen((v) => !v)}
        className="w-full py-0.5 flex items-center gap-1.5 text-left text-caption text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer disabled:cursor-default disabled:hover:text-[var(--text-secondary)]"
      >
        <span className="text-[var(--text-muted)]">{toolIcon(card.tool, "w-3 h-3 shrink-0")}</span>
        <span className="shrink-0">{toolVerb(card.tool)}</span>
        <span className={todos ? "shrink-0 text-[var(--text-muted)]" : "min-w-0 truncate font-code text-[var(--text-muted)]"}>{card.summary}</span>
        {status && <span className={`shrink-0 ${TONE[status.tone]}`}>· {status.text}</span>}
        {expandable && (
          <ChevronRightIcon className={`w-3 h-3 shrink-0 text-[var(--text-muted)] transition-transform ${open ? "rotate-90" : ""}`} />
        )}
      </button>
      {isControl && <ControlTrace card={card} open={open} />}
      {diff && (
        <Collapse open={open}>
          <DiffView text={diff} allAdded={card.tool === "Write"} className="ml-[18px] mt-0.5 mb-1" />
        </Collapse>
      )}
      {body && (
        <Collapse open={open}>
          <pre className="ml-[18px] mt-0.5 mb-1 max-h-48 overflow-auto glass-scroll text-micro leading-relaxed font-code whitespace-pre-wrap break-all text-[var(--text-muted)]">
            {body}
          </pre>
        </Collapse>
      )}
      {todos && (
        <Collapse open={open}>
          <div className="ml-[18px] mt-0.5 mb-1">
            <TodoList items={todos} />
          </div>
        </Collapse>
      )}
    </div>
  );
}

/** An edit as removed (red) and added (green) lines; a Write is all additions. */
export function DiffView({ text, allAdded, className = "" }: { text: string; allAdded: boolean; className?: string }) {
  return (
    <div className={`ui-inset max-h-56 overflow-auto glass-scroll font-code text-micro leading-relaxed ${className}`}>
      {text.split("\n").map((l, i) => {
        const removed = !allAdded && l.startsWith("- ");
        const added = allAdded || l.startsWith("+ ");
        return (
          <div
            key={i}
            className={`px-2.5 whitespace-pre-wrap break-all ${
              removed
                ? "bg-[var(--danger-soft)] text-[var(--danger)]"
                : added
                  ? "bg-[var(--success-soft)] text-[var(--success)]"
                  : "text-[var(--text-muted)]"
            }`}
          >
            <span className="select-none opacity-60 mr-1.5">{removed ? "-" : added ? "+" : " "}</span>
            {allAdded ? l : l.slice(2)}
          </div>
        );
      })}
    </div>
  );
}

/** "1 分 5 秒" since `startedAt`, ticking; empty while that is unknown. */
export function useElapsed(startedAt: number | null): string {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, []);
  if (startedAt === null) return "";
  const secs = Math.max(0, Math.floor((now - startedAt) / 1000));
  return secs >= 60 ? `${Math.floor(secs / 60)} 分 ${secs % 60} 秒` : `${secs} 秒`;
}

/** Under an agent's answer: the files that run changed, and a way to put them back. */
export function ChangesCard({ changes, onUndo }: { changes: FileChange[]; onUndo: () => Promise<string[]> }) {
  const [undone, setUndone] = useState<string[] | null>(null);
  const [busy, setBusy] = useState(false);
  const undo = async () => {
    const ok = await confirm(`确定撤销这一轮对 ${changes.length} 个文件的改动吗？此操作会覆盖当前文件内容。`, {
      title: "确认撤销改动",
      kind: "warning",
    });
    if (!ok) return;
    setBusy(true);
    try {
      setUndone(await onUndo());
    } catch (e) {
      setUndone([String(e)]);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="ui-inset text-ui" data-size="lg">
      <div className="pt-2 pl-3 pr-2 flex items-center justify-between gap-3">
        <span className="text-[var(--text-secondary)]">
          {undone ? "已撤销这一轮的改动" : `这一轮改动了 ${changes.length} 个文件`}
        </span>
        {!undone && (
          <button type="button" disabled={busy} onClick={() => void undo()} className="ui-pill">
            撤销
          </button>
        )}
      </div>
      <div className="pt-1 pb-2">
        {undone && undone.length > 0
          ? undone.map((line, i) => (
              <div key={i} className="px-3 py-0.5 text-caption text-[var(--text-muted)] truncate" title={line}>
                {line}
              </div>
            ))
          : changes.map((c) => (
              <div key={c.path} className="px-3 py-0.5 flex items-center gap-2" title={c.path}>
                <span className="shrink-0 text-caption text-[var(--text-muted)]">{c.kind}</span>
                <span className="min-w-0 flex-1 truncate font-code text-caption">{c.path.split(/[\\/]/).pop() ?? c.path}</span>
                <span className="shrink-0 font-mono-num text-caption">
                  {c.added > 0 && <span className="text-[var(--success)]">+{c.added}</span>}
                  {c.added > 0 && c.removed > 0 && " "}
                  {c.removed > 0 && <span className="text-[var(--danger)]">-{c.removed}</span>}
                </span>
              </div>
            ))}
      </div>
    </div>
  );
}

/** The web pages a chat reply looked up. */
export function ChatWebTrace({ steps, live }: { steps: ChatWebStep[]; live?: boolean }) {
  const searches = steps.filter((s) => s.kind === "search").length;
  const fetches = steps.length - searches;
  const last = steps[steps.length - 1];
  const headline =
    live && last
      ? `${last.kind === "fetch" ? "正在读取网页" : "正在联网检索"} · ${last.target}`
      : [searches > 0 && `联网检索 ${searches} 次`, fetches > 0 && `读取 ${fetches} 个网页`].filter(Boolean).join(" · ") || "联网查阅";
  return (
    <Fold
      className="mb-1 text-caption"
      line={() => (
        <>
          <GlobeIcon className={`w-3 h-3 shrink-0 ${live ? "text-[var(--accent-text)]" : ""}`} />
          <span className="min-w-0 truncate">{headline}</span>
        </>
      )}
    >
      <ul className="mt-1 ml-[18px] space-y-1 text-caption">
        {steps.map((s, i) => (
          <li key={`${s.kind}-${i}`}>
            <div className="flex items-baseline gap-1.5 min-w-0">
              <span className="shrink-0 text-[var(--text-muted)]">{s.kind === "search" ? "检索" : "读取"}</span>
              {s.url ? (
                <a href={s.url} target="_blank" rel="noreferrer" className="min-w-0 truncate text-[var(--accent-text)] hover:underline">
                  {s.title || s.url}
                </a>
              ) : (
                <span className="min-w-0 truncate text-[var(--text-primary)]">{s.title || s.target}</span>
              )}
            </div>
            {s.snippet && <p className="text-[var(--text-muted)] leading-snug">{s.snippet}</p>}
          </li>
        ))}
      </ul>
    </Fold>
  );
}

/** What a chat card added, in plain words; the card's summary says what exactly. */
const RECEIPT: Record<string, string> = {
  Calendar: "加进日程",
  Todo: "记了待办",
  Remind: "设了提醒",
  Memory: "记进记忆本",
  Life: "记下了",
};

/** A chat addition the user can take back, kept in view instead of folded away. */
function ReceiptLine({ card, onUndo }: { card: ToolCard; onUndo?: (card: ToolCard) => void }) {
  const undone = card.status === "undone";
  return (
    <div className="flex items-center gap-1.5 text-ui text-[var(--text-secondary)]">
      <span className="text-[var(--text-muted)]">{toolIcon(card.tool, "w-3 h-3 shrink-0")}</span>
      <span className={`min-w-0 truncate ${undone ? "line-through text-[var(--text-muted)]" : ""}`}>
        {RECEIPT[card.tool] ?? toolVerb(card.tool)}
        <span className="text-[var(--text-muted)]"> · {card.summary}</span>
      </span>
      {undone ? (
        <span className="shrink-0 text-caption text-[var(--text-muted)]">· 已撤销</span>
      ) : (
        onUndo && (
          <button type="button" onClick={() => onUndo(card)} className="ui-link shrink-0 text-caption">
            撤销
          </button>
        )
      )}
    </div>
  );
}

/** A run of consecutive tool calls: additions the user can take back stay in view, the rest
 * fold into one line of small text. */
export function ToolActivity({ cards, onUndo }: { cards: ToolCard[]; onUndo?: (card: ToolCard) => void }) {
  const receipts = cards.filter((c) => (c.status === "done" && c.undo != null) || c.status === "undone");
  const rest = cards.filter((c) => !receipts.includes(c));
  return (
    <div className="space-y-1">
      {rest.length > 0 && <FoldedActivity cards={rest} />}
      {receipts.map((c) => (
        <ReceiptLine key={c.id} card={c} onUndo={onUndo} />
      ))}
    </div>
  );
}

function FoldedActivity({ cards }: { cards: ToolCard[] }) {
  const running = cards.find((c) => c.status === "running");
  const waiting = cards.find((c) => c.status === "pending");
  const failed = cards.filter((c) => c.status === "error").length;
  const denied = cards.filter((c) => c.status === "denied").length;
  return (
    <Fold
      className="text-ui"
      line={() => (
        <>
          <span className={`min-w-0 truncate ${waiting ? "text-[var(--accent-text)]" : ""}`}>
            {waiting ? (
              waitingFor(waiting)
            ) : running ? (
              <>
                {toolDoing(running.tool)}
                <span className="font-code text-caption"> {running.summary}</span>
              </>
            ) : (
              activitySummary(cards) || `调用了 ${cards.length} 个工具`
            )}
          </span>
          {failed > 0 && <span className="shrink-0 text-[var(--danger)]">{failed} 个出错</span>}
          {denied > 0 && <span className="shrink-0 text-[var(--danger)]">{denied} 个已拒绝</span>}
        </>
      )}
    >
      <div className="pt-1 space-y-0.5">
        {cards.map((c) => (
          <ToolLine key={c.id} card={c} />
        ))}
      </div>
    </Fold>
  );
}

export function TodoList({ items }: { items: TodoItem[] }) {
  return (
    <ul className="space-y-1 text-ui leading-snug">
      {items.map((t, i) => (
        <li key={i} className="flex items-start gap-1.5">
          <span
            className={`mt-[3px] w-3 h-3 shrink-0 rounded-full border flex items-center justify-center ${
              t.status === "done"
                ? "bg-[var(--accent)] border-[var(--accent)] text-white"
                : t.status === "in_progress"
                  ? "border-[var(--accent)]"
                  : "border-[var(--text-muted)]"
            }`}
          >
            {t.status === "done" && <CheckIcon className="w-2 h-2" strokeWidth={3} />}
            {t.status === "in_progress" && <span className="w-1.5 h-1.5 rounded-full bg-[var(--accent)]" />}
          </span>
          <span
            className={
              t.status === "done"
                ? "line-through text-[var(--text-muted)]"
                : t.status === "in_progress"
                  ? "text-[var(--text-primary)]"
                  : "text-[var(--text-secondary)]"
            }
          >
            {t.content}
          </span>
        </li>
      ))}
    </ul>
  );
}

/** Where the earlier part of the conversation was folded into a summary. */
export function SummaryDivider({ text }: { text: string }) {
  const [open, setOpen] = useState(false);
  return (
    <div>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className="w-full flex items-center gap-2 text-caption text-[var(--text-muted)] hover:text-[var(--text-secondary)] cursor-pointer"
      >
        <span className="flex-1 h-px bg-[var(--border-hairline)]" />
        <span>前文已压缩 · {open ? "收起摘要" : "查看摘要"}</span>
        <span className="flex-1 h-px bg-[var(--border-hairline)]" />
      </button>
      <Collapse open={open}>
        <div className="pt-2 text-ui leading-relaxed text-[var(--text-secondary)]">
          <MarkdownView content={text} />
        </div>
      </Collapse>
    </div>
  );
}
