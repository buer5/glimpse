import { useState, type ReactNode } from "react";
import { AssistantAvatar } from "../AgentCloud";
import { ChevronRightIcon } from "../icons";
import { Unfold } from "../panels";
import type { AgentCheckpoint, AgentEvent, AgentMode, ToolCard } from "../types";
import { TodoList, useElapsed } from "./activity";
import { ApprovalBar } from "./ApprovalBar";
import { AskBar } from "./AskBar";
import { approvalTitle, isConnectedTool, todoItems, toolIcon } from "./tools";

/** One message above the text of the composer, with what can be done about it. */
export function Note({ children, actions }: { children: ReactNode; actions?: ReactNode }) {
  return (
    <div className="composer-note flex items-center gap-3">
      <div className="min-w-0 flex-1">{children}</div>
      {actions && <div className="shrink-0 flex items-center gap-1.5">{actions}</div>}
    </div>
  );
}

const thousands = (n: number) => `${Math.round(n / 1000)}k`;
const dollars = (micros: number, digits: number) => `$${(micros / 1_000_000).toFixed(digits)}`;

/** An agent's run, as far as its note tells about it. */
export interface Run {
  /** `null` when it was already going before this window looked. */
  startedAt: number | null;
  cards: ToolCard[];
  budget?: Extract<AgentEvent, { kind: "budget" }>;
}

/** Which part of the work a run is at and how far it is, in one line; the conversation says what it does right now. Its
 *  task list and what it has used so far open from there. */
export function RunNote({ run }: { run: Run }) {
  const [open, setOpen] = useState(false);
  const elapsed = useElapsed(run.startedAt);
  const list = [...run.cards].reverse().find((c) => todoItems(c)?.length);
  const todos = (list && todoItems(list)) ?? [];
  const at = todos.find((t) => t.status === "in_progress")?.content ?? (run.cards.some((c) => c.status === "running") ? "正在做" : "在想下一步");
  const b = run.budget;
  const spent = [
    `${run.cards.length} 个操作`,
    ...(b
      ? [
          `第 ${b.step} 步`,
          `${thousands(b.tokens_used)}${b.max_tokens > 0 ? ` / ${thousands(b.max_tokens)}` : ""} token`,
          (b.cost_micros > 0 || b.max_cost_micros > 0) &&
            `${dollars(b.cost_micros, 3)}${b.max_cost_micros > 0 ? ` / ${dollars(b.max_cost_micros, 2)}` : ""}`,
          b.worktree_branch && `隔离分支 ${b.worktree_branch}`,
        ]
      : []),
  ];
  return (
    <div className="composer-note !p-0">
      <button type="button" aria-expanded={open} title="看做到哪了、用了多少" onClick={() => setOpen((v) => !v)} className="fold-line !min-h-[38px] !gap-2.5">
        <AssistantAvatar size={20} agent="run" />
        <span className="min-w-0 flex-1 truncate">{at}</span>
        <span className="shrink-0 font-mono-num text-[var(--text-muted)]">
          {[todos.length > 0 ? `${todos.filter((t) => t.status === "done").length}/${todos.length}` : `${run.cards.length} 个操作`, elapsed].filter(Boolean).join(" · ")}
        </span>
        <ChevronRightIcon className="fold-arrow -ml-1" />
      </button>
      <Unfold open={open}>
        <div className="px-row pb-2.5">
          {todos.length > 0 && (
            <div className="mb-2 max-h-40 overflow-y-auto glass-scroll">
              <TodoList items={todos} />
            </div>
          )}
          <p className="font-mono-num text-caption text-[var(--text-muted)]">{spent.filter(Boolean).join(" · ")}</p>
        </div>
      </Unfold>
    </div>
  );
}

/** The question or the approval that `who` waits on. */
export function WaitingNote({
  card,
  who,
  onRespond,
  onAlways,
}: {
  card: ToolCard;
  who: string;
  onRespond: (approve: boolean) => void;
  onAlways?: () => void;
}) {
  return (
    <div className="composer-note !p-0">
      {card.tool === "Ask" ? (
        <AskBar card={card} who={who} />
      ) : (
        <ApprovalBar
          icon={toolIcon(card.tool)}
          title={approvalTitle(card.tool, who)}
          summary={card.summary}
          detail={card.detail}
          reason={card.note}
          onRespond={onRespond}
          onAlways={isConnectedTool(card.tool) ? onAlways : undefined}
        />
      )}
    </div>
  );
}

/** A run that a restart or its budget stopped. */
export function CheckpointNote({
  checkpoint: cp,
  onResume,
  onDismiss,
}: {
  checkpoint: AgentCheckpoint;
  onResume: () => void;
  onDismiss: () => void;
}) {
  return (
    <Note
      actions={
        <>
          <button type="button" onClick={onDismiss} className="ui-pill">
            放弃
          </button>
          <button type="button" data-tone="primary" onClick={onResume} className="ui-pill">
            接着做
          </button>
        </>
      }
    >
      <div>{cp.status === "budget_paused" ? "到了预算上限，进度已经存好" : "上次没做完，进度已经存好"}</div>
      <div className="truncate font-mono-num text-caption text-[var(--text-muted)]">
        {[
          cp.step > 0 && `第 ${cp.step} 步`,
          cp.tokens_used > 0 && `${thousands(cp.tokens_used)} token`,
          cp.cost_micros > 0 && dollars(cp.cost_micros, 3),
          cp.worktree_branch && `隔离分支 ${cp.worktree_branch}`,
        ]
          .filter(Boolean)
          .join(" · ")}
      </div>
    </Note>
  );
}

/** A finished plan, waiting for a go. */
export function PlanNote({ onChange, onRun }: { onChange: () => void; onRun: (mode: AgentMode) => void }) {
  return (
    <Note
      actions={
        <>
          <button type="button" onClick={onChange} className="ui-pill">
            改计划
          </button>
          <button type="button" onClick={() => onRun("Auto")} className="ui-pill">
            直接执行
          </button>
          <button type="button" data-tone="primary" onClick={() => onRun("Default")} className="ui-pill">
            逐步审批执行
          </button>
        </>
      }
    >
      计划好了，看过没问题就开始
    </Note>
  );
}
