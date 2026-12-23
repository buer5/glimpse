import { useEffect, useMemo, useState } from "react";
import { BotAvatar } from "../shared/BotAvatar";
import { CommandList, type Command } from "../shared/CommandList";
import { formatWhen } from "../shared/format";
import { ChatIcon, FolderIcon, PlusIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { Bot, Project, SessionItem } from "../shared/types";
import { Dialog } from "./shell/Dialog";

const GROUP_ORDER = ["操作", "前往", "Bots", "项目", "提问", "对话"];

/** Ctrl+K: every page, action, Bot, project and conversation of the big window by typing; until then the few that are
 *  wanted most. */
export function CommandPalette({
  base,
  onClose,
  onAsk,
  onOpenSession,
  onOpenBot,
  onOpenProject,
}: {
  /** Actions and pages. */
  base: Command[];
  onClose: () => void;
  /** Sends what was typed to Glimpse as a new conversation. */
  onAsk: (text: string) => void;
  onOpenSession: (sid: string) => void;
  onOpenBot: (id: string) => void;
  onOpenProject: (id: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [sessions, setSessions] = useState<SessionItem[]>([]);
  const [bots, setBots] = useState<Bot[]>([]);
  const [projects, setProjects] = useState<Project[]>([]);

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
    const hit = (c: Command) => (q ? `${c.label} ${c.keywords ?? ""} ${c.group}`.toLowerCase().includes(q) : c.quick);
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
      ? [{ id: "ask", group: "提问", label: `问 Glimpse：${query.trim()}`, icon: <PlusIcon className="w-4 h-4" />, run: () => onAsk(query.trim()) }]
      : [];
    const found = [...all, ...ask, ...convos];
    return GROUP_ORDER.flatMap((g) => found.filter((c) => c.group === g));
  }, [query, base, bots, projects, sessions, onAsk, onOpenBot, onOpenProject, onOpenSession]);

  return (
    <Dialog label="命令面板" width={620} top onClose={onClose}>
      <CommandList
        label="搜索对话、页面、Bot 和设置"
        placeholder="找对话、页面、Bot、设置，或者直接提问"
        query={query}
        onQuery={setQuery}
        commands={commands}
        onRun={(c) => {
          onClose();
          c.run();
        }}
        className="max-h-[440px]"
      />
    </Dialog>
  );
}
