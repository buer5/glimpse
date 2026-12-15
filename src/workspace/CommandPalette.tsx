import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { BotAvatar } from "../shared/BotAvatar";
import { formatWhen } from "../shared/format";
import { ChatIcon, FolderIcon, PlusIcon, SearchIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { Bot, Project, SessionItem } from "../shared/types";

export interface Command {
  id: string;
  group: string;
  label: string;
  /** Matched too, not shown. */
  keywords?: string;
  hint?: string;
  icon?: ReactNode;
  run: () => void;
}

const GROUP_ORDER = ["操作", "前往", "Bots", "项目", "对话"];

/** Ctrl+K: every page, action, Bot, project and conversation of the big window by typing. */
export function CommandPalette({
  base,
  onClose,
  onAsk,
  onOpenSession,
  onOpenBot,
  onOpenProject,
}: {
  /** Actions and pages, always on offer. */
  base: Command[];
  onClose: () => void;
  /** Sends what was typed to Glimpse as a new conversation. */
  onAsk: (text: string) => void;
  onOpenSession: (sid: string) => void;
  onOpenBot: (id: string) => void;
  onOpenProject: (id: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [sessions, setSessions] = useState<SessionItem[]>([]);
  const [bots, setBots] = useState<Bot[]>([]);
  const [projects, setProjects] = useState<Project[]>([]);
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    api.listBots().then(setBots).catch(() => {});
    api.listProjects().then(setProjects).catch(() => {});
  }, []);
  // Conversations are searched by their text too, so the list follows the query.
  useEffect(() => {
    const q = query.trim();
    const timer = window.setTimeout(() => {
      api
        .listSessions(undefined, q || undefined)
        .then(setSessions)
        .catch(() => {});
    }, 120);
    return () => window.clearTimeout(timer);
  }, [query]);

  const commands = useMemo(() => {
    const q = query.trim().toLowerCase();
    const hit = (c: Command) => !q || `${c.label} ${c.keywords ?? ""} ${c.group}`.toLowerCase().includes(q);
    const all: Command[] = [
      ...base,
      ...bots.map((b) => ({
        id: `bot:${b.id}`,
        group: "Bots",
        label: `@${b.handle}`,
        keywords: `${b.name} ${b.rules}`,
        hint: b.name,
        icon: <BotAvatar bot={b} state="idle" size={18} frozen />,
        run: () => onOpenBot(b.id),
      })),
      ...projects
        .filter((p) => !p.archived)
        .map((p) => ({
          id: `project:${p.id}`,
          group: "项目",
          label: p.name,
          keywords: p.workspace ?? "",
          hint: `${p.sessions} 段对话`,
          icon: <FolderIcon className="w-4 h-4" />,
          run: () => onOpenProject(p.id),
        })),
    ].filter(hit);
    const convos: Command[] = [...sessions]
      .sort((a, b) => b.updated_at - a.updated_at)
      .slice(0, q ? 8 : 5)
      .map((s) => ({
        id: `session:${s.id}`,
        group: "对话",
        label: s.title,
        hint: formatWhen(s.updated_at),
        icon: <ChatIcon className="w-4 h-4" />,
        run: () => onOpenSession(s.id),
      }));
    const ask: Command[] = q
      ? [{ id: "ask", group: "操作", label: `问 Glimpse：${query.trim()}`, icon: <PlusIcon className="w-4 h-4" />, run: () => onAsk(query.trim()) }]
      : [];
    const sorted = [...ask, ...all, ...convos];
    return GROUP_ORDER.flatMap((g) => sorted.filter((c) => c.group === g));
  }, [query, base, bots, projects, sessions, onAsk, onOpenBot, onOpenProject, onOpenSession]);

  useEffect(() => setIndex(0), [query]);
  useEffect(() => {
    listRef.current?.querySelector(`[data-index="${index}"]`)?.scrollIntoView({ block: "nearest" });
  }, [index]);

  const run = (c: Command | undefined) => {
    if (!c) return;
    onClose();
    c.run();
  };

  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center pt-[14vh] bg-black/20" onMouseDown={onClose}>
      <div
        role="dialog"
        aria-label="命令面板"
        onMouseDown={(e) => e.stopPropagation()}
        className="w-[600px] max-w-[calc(100vw-48px)] rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_16px_48px_rgba(0,0,0,0.18)] overflow-hidden ui-pop"
      >
        <div className="h-12 px-4 flex items-center gap-2.5 border-b border-[var(--border-hairline)]">
          <SearchIcon className="w-4 h-4 text-[var(--text-muted)]" />
          <input
            autoFocus
            aria-label="搜索命令、对话、Bot 和项目"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing) return;
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setIndex((i) => Math.min(i + 1, commands.length - 1));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setIndex((i) => Math.max(i - 1, 0));
              } else if (e.key === "Enter") {
                e.preventDefault();
                run(commands[index]);
              } else if (e.key === "Escape") {
                e.preventDefault();
                onClose();
              }
            }}
            placeholder="搜索或输入要做的事"
            className="flex-1 min-w-0 bg-transparent outline-none text-[14px] placeholder:text-[var(--text-muted)]"
          />
          <kbd className="font-mono-num text-[10.5px] text-[var(--text-muted)]">Esc</kbd>
        </div>
        <div ref={listRef} className="max-h-[420px] overflow-y-auto glass-scroll py-1.5">
          {commands.length === 0 && <p className="px-4 py-3 text-[12.5px] text-[var(--text-muted)]">没有匹配的结果</p>}
          {commands.map((c, i) => (
            <div key={c.id}>
              {(i === 0 || commands[i - 1].group !== c.group) && (
                <div className="px-4 pt-2 pb-1 text-[11px] text-[var(--text-muted)]">{c.group}</div>
              )}
              <button
                type="button"
                data-index={i}
                onMouseMove={() => setIndex(i)}
                onClick={() => run(c)}
                className={`w-full h-9 px-4 flex items-center gap-3 text-left cursor-pointer ${i === index ? "bg-[var(--bg-subtle)]" : ""}`}
              >
                <span className="w-5 shrink-0 flex items-center justify-center text-[var(--text-muted)]">{c.icon}</span>
                <span className="min-w-0 flex-1 truncate text-[13px]">{c.label}</span>
                {c.hint && <span className="shrink-0 font-mono-num text-[11px] text-[var(--text-muted)]">{c.hint}</span>}
              </button>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
