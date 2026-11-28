import { useEffect, useRef, useState, type ComponentType, type ReactNode } from "react";
import type { LucideProps } from "lucide-react";
import {
  AutoModeIcon,
  BrainIcon,
  CheckIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  DefaultModeIcon,
  FileIcon,
  FolderIcon,
  GlobeIcon,
  ListIcon,
  PlanModeIcon,
  ReadOnlyModeIcon,
  SearchIcon,
  TerminalIcon,
  TurboModeIcon,
  EditIcon,
} from "../../shared/icons";
import { MarkdownView } from "../../shared/MarkdownView";
import { Collapse } from "../../shared/Motion";
import type { AgentMode, ThinkingLevel, TodoItem, ToolCard } from "../../shared/types";

export const AGENT_MODES: {
  v: AgentMode;
  label: string;
  desc: string;
  color: string;
  Icon: ComponentType<LucideProps>;
}[] = [
  { v: "Plan", label: "Plan", desc: "先调研出计划，每一步修改都问你", color: "#8b5cf6", Icon: PlanModeIcon },
  { v: "ReadOnly", label: "只读", desc: "只读取和查找，修改留给你来做", color: "#64748b", Icon: ReadOnlyModeIcon },
  { v: "Default", label: "默认", desc: "读取直接执行，修改和命令先问你", color: "#2563eb", Icon: DefaultModeIcon },
  { v: "Auto", label: "Auto", desc: "工作区内直接执行，危险命令先问你", color: "#10b981", Icon: AutoModeIcon },
  { v: "Turbo", label: "Turbo", desc: "所有操作直接执行", color: "#f97316", Icon: TurboModeIcon },
];

/** Hides the agent protocol from the reader: tool blocks (even half-streamed) and AGENT lines. */
export function displayText(content: string): string {
  return content
    .replace(/```tool[\s\S]*?```/g, "")
    .replace(/```tool[\s\S]*$/, "")
    // Native call formats some models fall back to (`<|…|>Tool<|…|>{…}`), parsed by the backend.
    .replace(/<\|[\s\S]*$/, "")
    .split("\n")
    .filter((l) => !/^(AGENT|REMIND):/.test(l.trim().replace(/^`+/, "")))
    .join("\n")
    .trim();
}

export function todoItems(card: ToolCard): TodoItem[] | null {
  return card.tool === "Todo" && card.detail ? (JSON.parse(card.detail) as TodoItem[]) : null;
}

const VERB: Record<string, string> = {
  Read: "读取",
  List: "查看目录",
  Glob: "查找文件",
  Search: "搜索",
  WebFetch: "抓取网页",
  Todo: "更新任务清单",
  Remind: "设提醒",
  Write: "写入",
  Edit: "修改",
  Command: "运行",
};

export function toolIcon(tool: string, cls = "w-3.5 h-3.5 shrink-0") {
  if (tool === "Command") return <TerminalIcon className={cls} />;
  if (tool === "List") return <FolderIcon className={cls} />;
  if (tool === "Search" || tool === "Glob") return <SearchIcon className={cls} />;
  if (tool === "WebFetch") return <GlobeIcon className={cls} />;
  if (tool === "Todo") return <ListIcon className={cls} />;
  if (tool === "Write" || tool === "Edit") return <EditIcon className={cls} />;
  return <FileIcon className={cls} />;
}

/** "读取了 3 个文件，运行了 2 个命令" for a run of consecutive tool calls. */
function activitySummary(cards: ToolCard[]): string {
  const n = (pred: (c: ToolCard) => boolean) => cards.filter(pred).length;
  const parts: string[] = [];
  const reads = n((c) => c.tool === "Read");
  const looks = n((c) => c.tool === "List" || c.tool === "Glob" || c.tool === "Search");
  const fetches = n((c) => c.tool === "WebFetch");
  const writes = n((c) => (c.tool === "Write" || c.tool === "Edit") && c.status === "done");
  const commands = n((c) => c.tool === "Command" && c.status === "done");
  if (reads) parts.push(`读取了 ${reads} 个文件`);
  if (looks) parts.push(`查找了 ${looks} 次`);
  if (fetches) parts.push(`抓取了 ${fetches} 个网页`);
  if (writes) parts.push(`写入了 ${writes} 个文件`);
  if (commands) parts.push(`运行了 ${commands} 个命令`);
  if (n((c) => c.tool === "Todo") && parts.length === 0) parts.push("更新了任务清单");
  return parts.join("，");
}

function lineStatus(card: ToolCard): { text: string; tone: "muted" | "danger" | "accent" } | null {
  switch (card.status) {
    case "running":
      return { text: "执行中", tone: "muted" };
    case "pending":
      return { text: "待审批", tone: "accent" };
    case "error":
      return { text: "错误", tone: "danger" };
    case "denied":
      return { text: "已拒绝", tone: "danger" };
    case "done":
      return card.note === "你批准了" ? { text: "已同意", tone: "muted" } : null;
  }
}

const TONE = {
  muted: "text-[var(--text-muted)]",
  danger: "text-[var(--danger)]",
  accent: "text-[var(--accent)]",
};

/** One tool call inside an expanded activity group: a line of small text, its output below. */
function ToolLine({ card }: { card: ToolCard }) {
  const [open, setOpen] = useState(false);
  const todos = todoItems(card);
  const body = todos ? null : card.output;
  const status = lineStatus(card);
  const expandable = Boolean(body || todos);
  return (
    <div>
      <button
        type="button"
        disabled={!expandable}
        onClick={() => setOpen((v) => !v)}
        className="w-full py-0.5 flex items-center gap-1.5 text-left text-[11.5px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer disabled:cursor-default disabled:hover:text-[var(--text-secondary)]"
      >
        <span className="text-[var(--text-muted)]">{toolIcon(card.tool, "w-3 h-3 shrink-0")}</span>
        <span className="shrink-0">{VERB[card.tool] ?? card.tool}</span>
        {!todos && <span className="min-w-0 truncate font-mono-num text-[11px] text-[var(--text-muted)]">{card.summary}</span>}
        {todos && <span className="shrink-0 text-[var(--text-muted)]">{card.summary}</span>}
        {status && <span className={`shrink-0 ${TONE[status.tone]}`}>· {status.text}</span>}
        {expandable && (
          <ChevronRightIcon className={`w-3 h-3 shrink-0 text-[var(--text-muted)] transition-transform ${open ? "rotate-90" : ""}`} />
        )}
      </button>
      {body && (
        <Collapse open={open}>
          <pre className="ml-[18px] mt-0.5 mb-1 max-h-48 overflow-auto glass-scroll text-[10.5px] leading-relaxed font-mono-num whitespace-pre-wrap break-all text-[var(--text-muted)]">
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

/** A run of consecutive tool calls, folded into one line of small text. */
export function ToolActivity({ cards }: { cards: ToolCard[] }) {
  const [open, setOpen] = useState(false);
  const running = cards.find((c) => c.status === "running");
  const waiting = cards.find((c) => c.status === "pending");
  const failed = cards.filter((c) => c.status === "error").length;
  const denied = cards.filter((c) => c.status === "denied").length;
  const summary = activitySummary(cards);
  return (
    <div>
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="max-w-full flex items-center gap-1 text-[12px] text-[var(--text-muted)] hover:text-[var(--text-secondary)] cursor-pointer"
      >
        {waiting ? (
          <span className="min-w-0 truncate text-[var(--accent)]">
            待你同意：{VERB[waiting.tool] ?? waiting.tool}
            <span className="font-mono-num text-[11px]"> {waiting.summary}</span>
          </span>
        ) : running ? (
          <span className="min-w-0 truncate">
            正在{VERB[running.tool] ?? running.tool}
            <span className="font-mono-num text-[11px]"> {running.summary}</span>
          </span>
        ) : (
          <span className="min-w-0 truncate">{summary || `调用了 ${cards.length} 个工具`}</span>
        )}
        {failed > 0 && <span className="shrink-0 text-[var(--danger)]">，{failed} 个出错</span>}
        {denied > 0 && <span className="shrink-0 text-[var(--danger)]">，{denied} 个已拒绝</span>}
        <ChevronRightIcon className={`w-3 h-3 shrink-0 transition-transform ${open ? "rotate-90" : ""}`} />
      </button>
      <Collapse open={open}>
        <div className="pt-1 space-y-0.5">
          {cards.map((c) => (
            <ToolLine key={c.id} card={c} />
          ))}
        </div>
      </Collapse>
    </div>
  );
}

export function TodoList({ items }: { items: TodoItem[] }) {
  return (
    <ul className="space-y-0.5 text-[11.5px] leading-snug">
      {items.map((t, i) => (
        <li key={i} className="flex items-start gap-1.5">
          <span
            className={`mt-[2px] w-3 h-3 shrink-0 rounded-full border flex items-center justify-center ${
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

/** While the agent works, its latest task list stays in view above the composer. */
export function TodoDock({ card }: { card: ToolCard }) {
  return (
    <div className="mb-2 px-1.5">
      <div className="mb-1 flex items-center gap-1 text-[11px] text-[var(--text-muted)]">
        <ListIcon className="w-3 h-3" />
        <span>任务清单 · {card.summary}</span>
      </div>
      <div className="max-h-28 overflow-y-auto glass-scroll">
        <TodoList items={todoItems(card) ?? []} />
      </div>
    </div>
  );
}

export function SummaryDivider({ text }: { text: string }) {
  const [open, setOpen] = useState(false);
  return (
    <div>
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="w-full flex items-center gap-2 text-[11px] text-[var(--text-muted)] hover:text-[var(--text-secondary)] cursor-pointer"
      >
        <span className="flex-1 h-px bg-[var(--border-hairline)]" />
        <span>前文已压缩 · {open ? "收起摘要" : "查看摘要"}</span>
        <span className="flex-1 h-px bg-[var(--border-hairline)]" />
      </button>
      <Collapse open={open}>
        <div className="pt-2 text-[12px] leading-relaxed text-[var(--text-secondary)]">
          <MarkdownView content={text} />
        </div>
      </Collapse>
    </div>
  );
}

/** The one decision the agent is waiting on: a light bar above the composer. */
export function ApprovalBar({
  icon,
  title,
  summary,
  detail,
  reason,
  embedded = false,
  onRespond,
}: {
  /** Drawn inside the composer frame instead of as a bar of its own. */
  embedded?: boolean;
  icon: ReactNode;
  title: string;
  summary: string;
  detail?: string | null;
  /** Why this one needs a yes, e.g. the command-review hit "递归删除 build". */
  reason?: string | null;
  onRespond: (approve: boolean) => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <div className={embedded ? "px-3.5 pt-3 pb-2.5 ui-pop" : "mb-2 px-3 py-2 rounded-[12px] bg-[var(--bg-subtle)] ui-pop"}>
      <div className="flex items-center gap-2">
        <span className="text-[var(--accent)]">{icon}</span>
        <span className="min-w-0 flex-1 truncate text-[12px] text-[var(--text-primary)]">{title}</span>
        <button
          type="button"
          onClick={() => onRespond(false)}
          className="h-6 px-2.5 rounded-full text-[11.5px] text-[var(--text-secondary)] hover:bg-[var(--bg-surface)] hover:text-[var(--text-primary)] cursor-pointer"
        >
          拒绝
        </button>
        <button
          type="button"
          onClick={() => onRespond(true)}
          className="h-6 px-3 rounded-full text-[11.5px] font-medium bg-[var(--accent)] text-white hover:opacity-90 cursor-pointer"
        >
          同意
        </button>
      </div>
      {reason && <div className="mt-0.5 text-[11px] text-[#f97316]">{reason}</div>}
      <button
        type="button"
        disabled={!detail}
        onClick={() => setOpen((v) => !v)}
        className="mt-1 w-full flex items-start gap-1 text-left text-[11px] font-mono-num text-[var(--text-secondary)] cursor-pointer disabled:cursor-default"
      >
        <span className={`min-w-0 break-all ${open ? "" : "line-clamp-2"}`}>{summary}</span>
        {detail && (
          <ChevronRightIcon className={`mt-0.5 w-3 h-3 shrink-0 text-[var(--text-muted)] transition-transform ${open ? "rotate-90" : ""}`} />
        )}
      </button>
      {detail && (
        <Collapse open={open}>
          <pre className="mt-1 max-h-36 overflow-auto glass-scroll text-[10.5px] leading-relaxed font-mono-num whitespace-pre-wrap break-all text-[var(--text-muted)]">
            {detail}
          </pre>
        </Collapse>
      )}
    </div>
  );
}

function useOutsideClose(open: boolean, close: () => void) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) close();
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [open, close]);
  return ref;
}

/** Permission-mode picker on the composer's right edge; opens upward. Turbo asks first. */
export function AgentModeMenu({
  mode,
  disabled,
  onChange,
}: {
  mode: AgentMode;
  disabled: boolean;
  onChange: (m: AgentMode) => void;
}) {
  const [open, setOpen] = useState(false);
  const [confirmTurbo, setConfirmTurbo] = useState(false);
  const close = () => {
    setOpen(false);
    setConfirmTurbo(false);
  };
  const ref = useOutsideClose(open, close);
  const current = AGENT_MODES.find((x) => x.v === mode) ?? AGENT_MODES[2];
  return (
    <div ref={ref} className="relative">
      <button
        type="button"
        disabled={disabled}
        aria-haspopup="menu"
        aria-expanded={open}
        title={current.desc}
        onClick={() => (open ? close() : setOpen(true))}
        className="h-7 pl-2 pr-1.5 rounded-full flex items-center gap-1 text-[11.5px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] cursor-pointer disabled:opacity-50 disabled:cursor-default"
      >
        <current.Icon className="w-3.5 h-3.5" style={{ color: current.color }} />
        <span>{current.label}</span>
        <ChevronDownIcon className={`w-3 h-3 transition-transform duration-200 ${open ? "rotate-180" : ""}`} />
      </button>
      {open && (
        <div
          role="menu"
          className="menu-pop absolute right-0 bottom-full mb-1.5 w-[236px] p-1 rounded-[12px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_8px_24px_rgba(0,0,0,0.18)] z-20"
        >
          {confirmTurbo ? (
            <div className="p-2">
              <div className="flex items-center gap-1.5 text-[12.5px] font-medium" style={{ color: "#f97316" }}>
                <TurboModeIcon className="w-4 h-4" />
                开启 Turbo？
              </div>
              <p className="mt-1.5 text-[11.5px] leading-relaxed text-[var(--text-secondary)]">
                Agent 会直接执行所有操作，包括改写、删除文件和运行任意命令，工作区内外都一样。适合你完全信任的任务。
              </p>
              <div className="mt-2.5 flex justify-end gap-1.5">
                <button
                  type="button"
                  onClick={() => setConfirmTurbo(false)}
                  className="h-7 px-3 rounded-full text-[12px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] cursor-pointer"
                >
                  取消
                </button>
                <button
                  type="button"
                  onClick={() => {
                    onChange("Turbo");
                    close();
                  }}
                  className="h-7 px-3 rounded-full text-[12px] font-medium text-white hover:opacity-90 cursor-pointer"
                  style={{ background: "#f97316" }}
                >
                  开启 Turbo
                </button>
              </div>
            </div>
          ) : (
            AGENT_MODES.map((o) => (
              <button
                key={o.v}
                type="button"
                role="menuitemradio"
                aria-checked={mode === o.v}
                onClick={() => {
                  if (o.v === "Turbo" && mode !== "Turbo") {
                    setConfirmTurbo(true);
                    return;
                  }
                  onChange(o.v);
                  close();
                }}
                className={`w-full px-2 py-1.5 rounded-[8px] flex items-center gap-2.5 text-left cursor-pointer transition-colors ${
                  mode === o.v ? "bg-[var(--bg-subtle)]" : "hover:bg-[var(--bg-subtle)]"
                }`}
              >
                <o.Icon className="w-4 h-4 shrink-0" style={{ color: o.color }} />
                <span className="min-w-0 flex-1">
                  <span className="block text-[12px] font-medium">{o.label}</span>
                  <span className="block text-[10.5px] leading-snug text-[var(--text-muted)]">{o.desc}</span>
                </span>
                {mode === o.v && <CheckIcon className="w-3.5 h-3.5 shrink-0 text-[var(--text-secondary)]" />}
              </button>
            ))
          )}
        </div>
      )}
    </div>
  );
}

const THINKING: { v: ThinkingLevel | null; label: string; desc: string }[] = [
  { v: null, label: "默认", desc: "按模型自己的设置" },
  { v: "low", label: "低", desc: "少想一点，回得快" },
  { v: "medium", label: "中", desc: "速度和深度平衡" },
  { v: "high", label: "高", desc: "想得最深，适合难题" },
];

/** Thinking depth for chat and agent replies; kept in the config so every window agrees. */
export function ThinkingMenu({
  level,
  disabled,
  onChange,
}: {
  level: ThinkingLevel | null;
  disabled: boolean;
  onChange: (l: ThinkingLevel | null) => void;
}) {
  const [open, setOpen] = useState(false);
  const close = () => setOpen(false);
  const ref = useOutsideClose(open, close);
  const current = THINKING.find((t) => t.v === level) ?? THINKING[0];
  return (
    <div ref={ref} className="relative">
      <button
        type="button"
        disabled={disabled}
        aria-haspopup="menu"
        aria-expanded={open}
        title="思考深度"
        onClick={() => setOpen((v) => !v)}
        className={`h-7 pl-2 pr-1.5 rounded-full flex items-center gap-1 text-[11.5px] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] cursor-pointer disabled:opacity-50 disabled:cursor-default ${
          level ? "text-[var(--accent)]" : "text-[var(--text-secondary)]"
        }`}
      >
        <BrainIcon className="w-3.5 h-3.5" />
        <span>{level ? `思考 ${current.label}` : "思考"}</span>
        <ChevronDownIcon className={`w-3 h-3 transition-transform duration-200 ${open ? "rotate-180" : ""}`} />
      </button>
      {open && (
        <div
          role="menu"
          className="menu-pop absolute right-0 bottom-full mb-1.5 w-[188px] p-1 rounded-[12px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_8px_24px_rgba(0,0,0,0.18)] z-20"
        >
          <div className="px-2 pt-1 pb-1.5 text-[10.5px] text-[var(--text-muted)]">思考深度 · 对话和 Agents 通用</div>
          {THINKING.map((t) => (
            <button
              key={t.label}
              type="button"
              role="menuitemradio"
              aria-checked={level === t.v}
              onClick={() => {
                onChange(t.v);
                close();
              }}
              className={`w-full px-2 py-1.5 rounded-[8px] flex items-center gap-2 text-left cursor-pointer transition-colors ${
                level === t.v ? "bg-[var(--bg-subtle)]" : "hover:bg-[var(--bg-subtle)]"
              }`}
            >
              <span className="min-w-0 flex-1">
                <span className="block text-[12px] font-medium">{t.label}</span>
                <span className="block text-[10.5px] leading-snug text-[var(--text-muted)]">{t.desc}</span>
              </span>
              {level === t.v && <CheckIcon className="w-3.5 h-3.5 shrink-0 text-[var(--text-secondary)]" />}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
