import { useEffect, useRef, useState, type ComponentType, type ReactNode } from "react";
import { confirm } from "@tauri-apps/plugin-dialog";
import type { LucideProps } from "lucide-react";
import {
  AgentIcon,
  AutoModeIcon,
  BookIcon,
  BrainIcon,
  ChatIcon,
  CheckIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  DefaultModeIcon,
  FileIcon,
  FolderIcon,
  GlobeIcon,
  ListIcon,
  NoteIcon,
  PlanModeIcon,
  PlugIcon,
  ReadOnlyModeIcon,
  SearchIcon,
  TerminalIcon,
  TodayIcon,
  TurboModeIcon,
  EditIcon,
  ClockIcon,
} from "../../shared/icons";
import { AGENT_SCOPE_SPEC } from "../../shared/agentScope";
import { MarkdownView } from "../../shared/MarkdownView";
import { Collapse } from "../../shared/Motion";
import { api } from "../../shared/ipc";
import type {
  AgentComputerUseProgress,
  AgentMode,
  ChatWebStep,
  ControlAuditEntry,
  FileChange,
  ThinkingLevel,
  TodoItem,
  ToolCard,
} from "../../shared/types";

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

const VOICE_BRIEF_START = "<!--voice-brief-->";
const VOICE_BRIEF_END = "<!--/voice-brief-->";
const VOICE_PENDING_TAG = "<!--voice-pending-->";

export function splitVoiceBrief(content: string): { brief: string | null; pending: boolean; body: string } {
  const start = content.indexOf(VOICE_BRIEF_START);
  if (start < 0) {
    return { brief: null, pending: false, body: content };
  }
  const afterStart = content.slice(start + VOICE_BRIEF_START.length);
  const end = afterStart.indexOf(VOICE_BRIEF_END);
  if (end < 0) {
    return { brief: null, pending: false, body: content };
  }
  const brief = afterStart.slice(0, end).trim() || null;
  const rawRest = afterStart.slice(end + VOICE_BRIEF_END.length);
  const pending = rawRest.includes(VOICE_PENDING_TAG);
  const body = rawRest.replace(VOICE_PENDING_TAG, "").trim();
  return { brief, pending, body };
}

function cleanProtocolText(content: string): string {
  return content
    .replace(/```tool[\s\S]*?```/g, "")
    .replace(/```tool[\s\S]*$/, "")
    .replace(/```json\s*\{[\s\S]*?"action"\s*:\s*"(?:add|edit)"[\s\S]*?```/g, "")
    .replace(/```json\s*\{[\s\S]*?"action"\s*:\s*"(?:add|edit)"[\s\S]*$/, "")
    // Native call formats some models fall back to (`<|…|>Tool<|…|>{…}`), parsed by the backend.
    .replace(/<\|[\s\S]*$/, "")
    .split("\n")
    .filter((l) => !/^(AGENT|REMIND|INFO|WEB|LIFE|FOLLOWUP):/.test(l.trim().replace(/^`+/, "")))
    .join("\n")
    .trim();
}

/** Hides the agent protocol from the reader: tool blocks, structured JSON entry plans, and inline protocol lines. */
export function displayText(content: string): string {
  const { brief, body } = splitVoiceBrief(content);
  const cleanedBody = cleanProtocolText(body);
  if (cleanedBody) return cleanedBody;
  return brief ? cleanProtocolText(brief) : "";
}

/** Default-collapsed spoken brief shown above the full answer in voice-originated turns. */
export function VoiceBriefFold({ brief }: { brief: string }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="mb-1">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="w-full flex items-center gap-1.5 text-left text-[11.5px] text-[var(--text-muted)] hover:text-[var(--text-secondary)] cursor-pointer transition-colors"
      >
        <ChevronRightIcon className={`w-3 h-3 shrink-0 transition-transform ${open ? "rotate-90" : ""}`} />
        <span className="shrink-0">语音简答</span>
        {!open && <span className="min-w-0 truncate opacity-80">· {brief}</span>}
      </button>
      <Collapse open={open}>
        <div className="ml-[18px] mt-1 pl-2.5 border-l border-[var(--border-hairline)] text-[12px] leading-relaxed text-[var(--text-secondary)]">
          {brief}
        </div>
      </Collapse>
    </div>
  );
}

/** Extracts silent follow-up suggestion chips from `FOLLOWUP: a | b` lines. */
export function extractFollowups(content: string): string[] {
  const out: string[] = [];
  for (const raw of content.split("\n")) {
    const clean = raw.trim().replace(/^`+|`+$/g, "");
    if (!clean.startsWith("FOLLOWUP:")) continue;
    const parts = clean
      .slice("FOLLOWUP:".length)
      .split(/[|｜]/)
      .map((s) => s.trim())
      .filter((s) => s.length > 0 && s.length <= 24);
    for (const p of parts) {
      if (!out.includes(p)) out.push(p);
    }
  }
  return out.slice(0, 3);
}

/** The agent's step list on a `Checklist` card (called `Todo` in older runs). */
export function todoItems(card: ToolCard): TodoItem[] | null {
  return (card.tool === "Checklist" || card.tool === "Todo") && card.detail
    ? (JSON.parse(card.detail) as TodoItem[])
    : null;
}

const VERB: Record<string, string> = {
  Read: "读取",
  List: "查看目录",
  Glob: "查找文件",
  Search: "搜索",
  WebSearch: "检索网页",
  WebFetch: "抓取网页",
  Info: "查资料",
  Life: "记录生活",
  Task: "子代理调研",
  Checklist: "更新任务清单",
  Agenda: "查日程",
  Calendar: "处理日程",
  Todo: "处理待办",
  Remind: "处理提醒",
  Memory: "翻记忆本",
  Project: "处理项目",
  Knowledge: "查知识库",
  Agent: "申请 Agents 模式",
  Ask: "问你",
  Write: "写入",
  Edit: "修改",
  Command: "运行",
  ComputerUse: "桌面操控",
};

/** Tools of the MCP servers the user connected are called `mcp__{server}__{tool}`. */
export const isConnectedTool = (tool: string) => tool.startsWith("mcp__");

const toolVerb = (tool: string) => (isConnectedTool(tool) ? "外部工具" : (VERB[tool] ?? tool));

export const toolDoing = (tool: string) => `正在${isConnectedTool(tool) ? "调用" : ""}${toolVerb(tool)}`;

export function toolIcon(tool: string, cls = "w-3.5 h-3.5 shrink-0") {
  if (tool === "Command") return <TerminalIcon className={cls} />;
  if (tool === "ComputerUse") return <AgentIcon className={cls} />;
  if (tool === "List") return <FolderIcon className={cls} />;
  if (tool === "Search" || tool === "Glob") return <SearchIcon className={cls} />;
  if (tool === "WebSearch" || tool === "WebFetch" || tool === "Info") return <GlobeIcon className={cls} />;
  if (tool === "Life") return <NoteIcon className={cls} />;
  if (tool === "Task" || tool === "Agent") return <AgentIcon className={cls} />;
  if (tool === "Ask") return <ChatIcon className={cls} />;
  if (tool === "Project") return <FolderIcon className={cls} />;
  if (tool === "Todo" || tool === "Checklist") return <ListIcon className={cls} />;
  if (tool === "Agenda" || tool === "Calendar") return <TodayIcon className={cls} />;
  if (tool === "Remind") return <ClockIcon className={cls} />;
  if (tool === "Memory") return <BrainIcon className={cls} />;
  if (tool === "Knowledge") return <BookIcon className={cls} />;
  if (tool === "Write" || tool === "Edit") return <EditIcon className={cls} />;
  if (isConnectedTool(tool)) return <PlugIcon className={cls} />;
  return <FileIcon className={cls} />;
}

/** "读取了 3 个文件，运行了 2 个命令" for a run of consecutive tool calls. */
function activitySummary(cards: ToolCard[]): string {
  const n = (pred: (c: ToolCard) => boolean) => cards.filter(pred).length;
  const parts: string[] = [];
  const reads = n((c) => c.tool === "Read");
  const looks = n((c) => c.tool === "List" || c.tool === "Glob" || c.tool === "Search");
  const searches = n((c) => c.tool === "WebSearch");
  const fetches = n((c) => c.tool === "WebFetch");
  const writes = n((c) => (c.tool === "Write" || c.tool === "Edit") && c.status === "done");
  const commands = n((c) => c.tool === "Command" && c.status === "done");
  const lives = n((c) => c.tool === "Life" && c.status === "done");
  const tasks = n((c) => c.tool === "Task");
  const agendas = n((c) => c.tool === "Agenda");
  const infos = n((c) => c.tool === "Info");
  const events = n((c) => c.tool === "Calendar" && c.status === "done");
  const todos = n((c) => c.tool === "Todo" && !c.detail && c.status === "done");
  const reminds = n((c) => c.tool === "Remind" && c.status === "done");
  const memories = n((c) => c.tool === "Memory" && c.status === "done");
  const lookups = n((c) => c.tool === "Knowledge");
  const connected = n((c) => isConnectedTool(c.tool) && c.status === "done");
  const controlRuns = n((c) => c.tool === "ComputerUse");
  const asks = n((c) => c.tool === "Ask" && c.status === "done");
  if (reads) parts.push(`读取了 ${reads} 个文件`);
  if (looks) parts.push(`查找了 ${looks} 次`);
  if (searches) parts.push(`检索了 ${searches} 次网页`);
  if (fetches) parts.push(`抓取了 ${fetches} 个网页`);
  if (tasks) parts.push(`派发了 ${tasks} 个子代理`);
  if (controlRuns) parts.push(`执行了 ${controlRuns} 次桌面操控`);
  if (writes) parts.push(`写入了 ${writes} 个文件`);
  if (commands) parts.push(`运行了 ${commands} 个命令`);
  if (lives) parts.push(`记录了 ${lives} 条生活安排`);
  if (agendas) parts.push("查了日程");
  if (events) parts.push(`处理了 ${events} 次日程`);
  if (infos) parts.push(`查了 ${infos} 次资料`);
  if (todos) parts.push(`处理了 ${todos} 条待办`);
  if (reminds) parts.push(`处理了 ${reminds} 个提醒`);
  if (memories) parts.push(`翻了 ${memories} 次记忆本`);
  if (lookups) parts.push(`查了 ${lookups} 次知识库`);
  if (connected) parts.push(`调用了 ${connected} 次外部工具`);
  if (asks) parts.push(`问了你 ${asks} 个问题`);
  if (n((c) => todoItems(c) !== null) && parts.length === 0) parts.push("更新了任务清单");
  return parts.join("，");
}

function lineStatus(card: ToolCard): { text: string; tone: "muted" | "danger" | "accent" } | null {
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
  accent: "text-[var(--accent)]",
};

/** Live collapsible step progress + desensitized audit trail for built-in ComputerUse calls. */
function ComputerUseTrace({ card, open }: { card: ToolCard; open: boolean }) {
  const [steps, setSteps] = useState<AgentComputerUseProgress[]>([]);
  const [auditRows, setAuditRows] = useState<ControlAuditEntry[]>([]);

  useEffect(() => {
    if (card.tool !== "ComputerUse") return;
    const unlisten = api.onAgentComputerUse((ev) => {
      setSteps((prev) => {
        if (ev.run_id && prev.length > 0 && prev[0].run_id !== ev.run_id) {
          return [ev];
        }
        const exists = prev.some((s) => s.step === ev.step && s.status === ev.status && s.action === ev.action);
        return exists ? prev : [...prev, ev];
      });
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, [card.tool]);

  useEffect(() => {
    if (!open || card.tool !== "ComputerUse") return;
    let active = true;
    api
      .listControlAuditLogs(steps[0]?.run_id, undefined, 16)
      .then((rows) => {
        if (active) setAuditRows(rows);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [open, card.tool, card.status, steps]);

  const latest = steps[steps.length - 1];

  return (
    <div className="ml-[18px] mt-1 mb-1.5 space-y-1.5">
      {card.status === "running" && latest && (
        <div className="rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-subtle)] px-2.5 py-1.5 space-y-1">
          <div className="flex items-center justify-between gap-2 text-[10.5px]">
            <span className="text-[var(--text-primary)] truncate">
              第 {latest.step} 步 · {latest.action}
            </span>
            <div className="flex items-center gap-2 shrink-0">
              <span className="font-mono-num text-[var(--text-muted)]">
                {latest.router_tier}
              </span>
              <button
                type="button"
                onClick={() => void api.abortComputerUseTask().catch(() => {})}
                className="px-1.5 py-0.5 rounded text-[10px] border border-[var(--danger)] text-[var(--danger)] hover:bg-[var(--danger-soft)] cursor-pointer"
              >
                急停 (Esc×2)
              </button>
            </div>
          </div>
          {latest.outcome && (
            <div className={`text-[10.5px] font-mono-num truncate ${latest.status === "failed" || latest.status === "blocked_privacy" || latest.status === "aborted_kill_switch" ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
              {latest.outcome}
            </div>
          )}
        </div>
      )}
      <Collapse open={open}>
        <div className="rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-2.5 py-1.5 space-y-1 max-h-56 overflow-auto glass-scroll">
          {steps.length > 0 && (
            <div className="space-y-0.5">
              {steps.map((s, idx) => (
                <div key={`${s.run_id}-${s.step}-${idx}`} className="flex items-center justify-between gap-2 text-[10.5px] font-mono-num">
                  <span className="text-[var(--text-secondary)] truncate">
                    #{s.step} [{s.action}] {s.outcome || s.status}
                  </span>
                  <span className="text-[var(--text-muted)] shrink-0">
                    {s.router_tier}
                  </span>
                </div>
              ))}
            </div>
          )}
          {auditRows.length > 0 && (
            <div className="pt-1 border-t border-[var(--border-hairline)] space-y-0.5">
              <div className="text-[10px] text-[var(--text-muted)]">脱敏审计记录（{auditRows.length}）</div>
              {auditRows.map((row) => (
                <div key={row.id} className="flex items-center justify-between gap-2 text-[10.5px] font-mono-num">
                  <span className="text-[var(--text-secondary)] truncate">
                    #{row.step} {row.action_kind} · {row.target_window || "桌面"}
                    {row.redacted_input ? ` · ${row.redacted_input}` : ""}
                  </span>
                  <span className="text-[var(--text-muted)] shrink-0">
                    {row.router_tier} · {row.duration_ms}ms
                  </span>
                </div>
              ))}
            </div>
          )}
          {card.output && (
            <pre className="pt-1 border-t border-[var(--border-hairline)] text-[10.5px] leading-relaxed font-mono-num whitespace-pre-wrap break-all text-[var(--text-muted)]">
              {card.output}
            </pre>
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
        onClick={() => setOpen((v) => !v)}
        className="w-full py-0.5 flex items-center gap-1.5 text-left text-[11.5px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer disabled:cursor-default disabled:hover:text-[var(--text-secondary)]"
      >
        <span className="text-[var(--text-muted)]">{toolIcon(card.tool, "w-3 h-3 shrink-0")}</span>
        <span className="shrink-0">{toolVerb(card.tool)}</span>
        {!todos && <span className="min-w-0 truncate font-mono-num text-[11px] text-[var(--text-muted)]">{card.summary}</span>}
        {todos && <span className="shrink-0 text-[var(--text-muted)]">{card.summary}</span>}
        {status && <span className={`shrink-0 ${TONE[status.tone]}`}>· {status.text}</span>}
        {expandable && (
          <ChevronRightIcon className={`w-3 h-3 shrink-0 text-[var(--text-muted)] transition-transform ${open ? "rotate-90" : ""}`} />
        )}
      </button>
      {isControl && <ComputerUseTrace card={card} open={open} />}
      {diff && (
        <Collapse open={open}>
          <DiffView text={diff} allAdded={card.tool === "Write"} />
        </Collapse>
      )}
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

/** An edit as removed (red) and added (green) lines; a Write is all additions. */
function DiffView({ text, allAdded }: { text: string; allAdded: boolean }) {
  const lines = text.split("\n");
  return (
    <div className="ml-[18px] mt-0.5 mb-1 max-h-56 overflow-auto glass-scroll rounded-[6px] border border-[var(--border-hairline)] font-mono-num text-[10.5px] leading-relaxed">
      {lines.map((l, i) => {
        const removed = !allAdded && l.startsWith("- ");
        const added = allAdded || l.startsWith("+ ");
        const body = allAdded ? l : l.slice(2);
        return (
          <div
            key={i}
            className={`px-2 whitespace-pre-wrap break-all ${
              removed
                ? "bg-[var(--danger-soft)] text-[var(--danger)]"
                : added
                  ? "bg-[var(--success-soft)] text-[var(--success)]"
                  : "text-[var(--text-muted)]"
            }`}
          >
            <span className="select-none opacity-60 mr-1.5">{removed ? "-" : added ? "+" : " "}</span>
            {body}
          </div>
        );
      })}
    </div>
  );
}

/** Above the composer while the agent works: what it is doing, how many steps, how long. */
export function RunBar({ cards, startedAt, waiting }: { cards: ToolCard[]; startedAt: number; waiting: boolean }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, []);
  const running = cards.find((c) => c.status === "running");
  const secs = Math.max(0, Math.floor((now - startedAt) / 1000));
  const elapsed = secs >= 60 ? `${Math.floor(secs / 60)} 分 ${secs % 60} 秒` : `${secs} 秒`;
  const doing = waiting
    ? "等你同意"
    : running
      ? `${toolDoing(running.tool)} ${running.summary}`
      : "在想下一步";
  return (
    <div className="mb-1.5 px-2 h-6 flex items-center gap-2 text-[11.5px] text-[var(--text-muted)]">
      <span className="w-1.5 h-1.5 shrink-0 rounded-full bg-[var(--accent)] animate-pulse" />
      <span className="min-w-0 flex-1 truncate text-[var(--text-secondary)]">{doing}</span>
      <span className="shrink-0 font-mono-num">
        {cards.length} 个操作 · {elapsed}
      </span>
    </div>
  );
}

/** Under an agent's answer: the files that run changed, and a way to put them back. */
export function ChangesCard({ changes, onUndo }: { changes: FileChange[]; onUndo: () => Promise<string[]> }) {
  const [undone, setUndone] = useState<string[] | null>(null);
  const [busy, setBusy] = useState(false);
  const name = (p: string) => p.split(/[\\/]/).pop() ?? p;
  return (
    <div className="ml-[30px] rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[12px]">
      <div className="px-3 h-8 flex items-center justify-between border-b border-[var(--border-hairline)]">
        <span className="text-[var(--text-secondary)]">
          {undone ? "已撤销这一轮的改动" : `这一轮改动了 ${changes.length} 个文件`}
        </span>
        {!undone && (
          <button
            type="button"
            disabled={busy}
            onClick={async () => {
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
            }}
            className="h-6 px-2 rounded-[6px] text-[11.5px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] cursor-pointer disabled:opacity-60"
          >
            撤销
          </button>
        )}
      </div>
      <div className="py-1">
        {(undone ?? []).length > 0
          ? undone!.map((line, i) => (
              <div key={i} className="px-3 py-0.5 text-[11.5px] text-[var(--text-muted)] truncate" title={line}>
                {line}
              </div>
            ))
          : changes.map((c) => (
              <div key={c.path} className="px-3 py-0.5 flex items-center gap-2" title={c.path}>
                <span className="shrink-0 text-[11px] text-[var(--text-muted)]">{c.kind}</span>
                <span className="min-w-0 flex-1 truncate font-mono-num text-[11.5px]">{name(c.path)}</span>
                <span className="shrink-0 font-mono-num text-[11px]">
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

/** Collapsible live web retrieval trace for normal Chat turns (`WebSearch` / `WebFetch`). */
export function ChatWebTrace({ steps, live }: { steps: ChatWebStep[]; live?: boolean }) {
  const [open, setOpen] = useState(false);
  const searches = steps.filter((s) => s.kind === "search").length;
  const fetches = steps.filter((s) => s.kind === "fetch").length;
  const parts: string[] = [];
  if (searches > 0) parts.push(`联网检索 ${searches} 次`);
  if (fetches > 0) parts.push(`读取 ${fetches} 个网页`);
  const headline = live
    ? steps[steps.length - 1]?.kind === "fetch"
      ? `正在读取网页 · ${steps[steps.length - 1]?.target}`
      : `正在联网检索 · ${steps[steps.length - 1]?.target}`
    : parts.join(" · ") || "联网查阅";

  return (
    <div className="mb-1">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="max-w-full flex items-center gap-1.5 text-[11.5px] text-[var(--text-muted)] hover:text-[var(--text-secondary)] cursor-pointer"
      >
        <GlobeIcon className={`w-3 h-3 shrink-0 ${live ? "text-[var(--accent)] animate-pulse" : ""}`} />
        <span className="min-w-0 truncate">{headline}</span>
        <ChevronRightIcon className={`w-3 h-3 shrink-0 transition-transform ${open ? "rotate-90" : ""}`} />
      </button>
      <Collapse open={open}>
        <div className="mt-1 ml-4 space-y-1 border-l border-[var(--border-hairline)] pl-2.5 text-[11px]">
          {steps.map((s, idx) => (
            <div key={`${s.kind}-${idx}`} className="space-y-0.5">
              <div className="flex items-baseline gap-1.5 min-w-0">
                <span className="shrink-0 text-[10px] font-mono-num text-[var(--text-muted)]">
                  {s.kind === "search" ? "SEARCH" : "FETCH"}
                </span>
                {s.url ? (
                  <a
                    href={s.url}
                    target="_blank"
                    rel="noreferrer"
                    className="min-w-0 truncate text-[var(--accent)] hover:underline"
                  >
                    {s.title || s.url}
                  </a>
                ) : (
                  <span className="min-w-0 truncate text-[var(--text-primary)]">{s.title || s.target}</span>
                )}
              </div>
              {s.snippet && <p className="text-[var(--text-muted)] leading-snug">{s.snippet}</p>}
            </div>
          ))}
        </div>
      </Collapse>
    </div>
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
    <div className="flex items-center gap-1.5 text-[12px] text-[var(--text-secondary)]">
      <span className="text-[var(--text-muted)]">{toolIcon(card.tool, "w-3 h-3 shrink-0")}</span>
      <span className={`min-w-0 truncate ${undone ? "line-through text-[var(--text-muted)]" : ""}`}>
        {RECEIPT[card.tool] ?? toolVerb(card.tool)}
        <span className="text-[var(--text-muted)]"> · {card.summary}</span>
      </span>
      {undone ? (
        <span className="shrink-0 text-[11.5px] text-[var(--text-muted)]">· 已撤销</span>
      ) : (
        onUndo && (
          <button
            type="button"
            onClick={() => onUndo(card)}
            className="shrink-0 h-5 px-1.5 rounded-[5px] text-[11.5px] text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] cursor-pointer"
          >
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
            {waiting.tool === "Ask" ? "等你回答：" : `待你同意：${toolVerb(waiting.tool)}`}
            <span className="font-mono-num text-[11px]"> {waiting.summary}</span>
          </span>
        ) : running ? (
          <span className="min-w-0 truncate">
            {toolDoing(running.tool)}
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
  onAlways,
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
  /** Agrees now and from here on, for calls that can be let through for good. */
  onAlways?: () => void;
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
      <div className="mt-1 flex items-start gap-2">
        <button
          type="button"
          disabled={!detail}
          onClick={() => setOpen((v) => !v)}
          className="min-w-0 flex-1 flex items-start gap-1 text-left text-[11px] font-mono-num text-[var(--text-secondary)] cursor-pointer disabled:cursor-default"
        >
          <span className={`min-w-0 break-all ${open ? "" : "line-clamp-2"}`}>{summary}</span>
          {detail && (
            <ChevronRightIcon className={`mt-0.5 w-3 h-3 shrink-0 text-[var(--text-muted)] transition-transform ${open ? "rotate-90" : ""}`} />
          )}
        </button>
        {onAlways && (
          <button
            type="button"
            title="同意这一次，以后这个工具都不再询问；可以在 设置 → 连接 里改回来"
            onClick={onAlways}
            className="shrink-0 h-5 px-1.5 rounded-[5px] text-[11.5px] text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] cursor-pointer"
          >
            以后直接执行
          </button>
        )}
      </div>
      {detail && (
        <Collapse open={open}>
          {detail.split("\n").some((l) => l.startsWith("- ") || l.startsWith("+ ")) ? (
            <div className="mt-1">
              <DiffView text={detail} allAdded={false} />
            </div>
          ) : (
            <pre className="mt-1 max-h-36 overflow-auto glass-scroll text-[10.5px] leading-relaxed font-mono-num whitespace-pre-wrap break-all text-[var(--text-muted)]">
              {detail}
            </pre>
          )}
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
          className="menu-pop absolute right-0 bottom-full mb-1.5 w-[264px] p-1 rounded-[12px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_8px_24px_rgba(0,0,0,0.18)] z-20"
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
                  <span className="block text-[10.5px] leading-snug text-[var(--text-muted)]">
                    {AGENT_SCOPE_SPEC[o.v].shortAuto} · {AGENT_SCOPE_SPEC[o.v].shortGate}
                  </span>
                </span>
                {mode === o.v && <CheckIcon className="w-3.5 h-3.5 shrink-0 text-[var(--text-secondary)]" />}
              </button>
            ))
          )}
          {!confirmTurbo && (
            <div className="mt-1 px-2 pt-1.5 pb-1 border-t border-[var(--border-hairline)] text-[10px] text-[var(--text-muted)]">
              已同步当前模式能力边界，避免无效调用
            </div>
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

/** Thinking depth and model tier selector shared by Chat and Agents. */
export function ThinkingMenu({
  level,
  tier,
  disabled,
  onChange,
  onChangeTier,
}: {
  level: ThinkingLevel | null;
  tier?: "Light" | "Deep";
  disabled: boolean;
  onChange: (l: ThinkingLevel | null) => void;
  onChangeTier?: (t: "Light" | "Deep") => void;
}) {
  const [open, setOpen] = useState(false);
  const close = () => setOpen(false);
  const ref = useOutsideClose(open, close);
  const current = THINKING.find((t) => t.v === level) ?? THINKING[0];
  const tierLabel = tier === "Deep" ? "深度" : "快速";
  return (
    <div ref={ref} className="relative">
      <button
        type="button"
        disabled={disabled}
        aria-haspopup="menu"
        aria-expanded={open}
        title="模型档位与思考深度"
        onClick={() => setOpen((v) => !v)}
        className={`h-7 pl-2 pr-1.5 rounded-full flex items-center gap-1 text-[11.5px] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] cursor-pointer disabled:opacity-50 disabled:cursor-default ${
          level || tier === "Deep" ? "text-[var(--accent)]" : "text-[var(--text-secondary)]"
        }`}
      >
        <BrainIcon className="w-3.5 h-3.5" />
        <span>
          {tier ? tierLabel : "思考"}
          {level ? ` · ${current.label}` : ""}
        </span>
        <ChevronDownIcon className={`w-3 h-3 transition-transform duration-200 ${open ? "rotate-180" : ""}`} />
      </button>
      {open && (
        <div
          role="menu"
          className="menu-pop absolute right-0 bottom-full mb-1.5 w-[204px] p-1 rounded-[12px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_8px_24px_rgba(0,0,0,0.18)] z-20"
        >
          {onChangeTier && (
            <div className="px-1.5 pt-1 pb-2 mb-1 border-b border-[var(--border-hairline)]">
              <div className="px-0.5 pb-1 text-[10.5px] text-[var(--text-muted)]">模型档位</div>
              <div className="ui-seg ui-seg-fill w-full">
                {(
                  [
                    ["Light", "快速"],
                    ["Deep", "深度"],
                  ] as const
                ).map(([t, lbl]) => (
                  <button
                    key={t}
                    type="button"
                    data-active={(tier ?? "Light") === t}
                    onClick={() => onChangeTier(t)}
                  >
                    {lbl}
                  </button>
                ))}
              </div>
            </div>
          )}
          <div className="px-2 pt-0.5 pb-1 text-[10.5px] text-[var(--text-muted)]">思考深度</div>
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
