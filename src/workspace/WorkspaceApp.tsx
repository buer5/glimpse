import { useCallback, useEffect, useMemo, useState } from "react";
import { entryText, HostProvider, type Host } from "../shared/host";
import { api } from "../shared/ipc";
import { MorphOrb } from "../shared/AgentCloud";
import { AgentIcon, BrainIcon, ChartIcon, ChatIcon, FolderIcon, HomeIcon, ListIcon, PlusIcon, SettingsIcon, TodayIcon } from "../shared/icons";
import type { ScheduleView } from "../shared/types";
import { KnowledgeGroup } from "../panel/tabs/ConnectionsSettings";
import { LifeTab } from "../panel/tabs/LifeTab";
import { MemoryTab } from "../panel/tabs/MemoryTab";
import { ScheduleTab } from "../panel/tabs/ScheduleTab";
import { ChatModule, type ChatRequest } from "./ChatModule";
import { BotsView, type BotRequest } from "./BotsView";
import { CommandPalette, type Command } from "./CommandPalette";
import { HomeView } from "./HomeView";
import { ProjectsView } from "./ProjectsView";
import { TokenView } from "./TokenView";

/** Follows the theme chosen in Settings, as the small window does. */
function useTheme() {
  const [theme, setTheme] = useState("system");
  useEffect(() => {
    api.getState().then((s) => setTheme(s.theme)).catch(() => {});
    const un = api.onState((s) => setTheme(s.theme));
    return () => {
      un.then((fn) => fn());
    };
  }, []);
  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      document.documentElement.classList.toggle("dark", theme === "dark" || (theme === "system" && mq.matches));
    };
    apply();
    if (theme !== "system") return;
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, [theme]);
}

const MODULES = [
  { id: "home", label: "首页", Icon: HomeIcon },
  { id: "chat", label: "对话", Icon: ChatIcon },
  { id: "schedule", label: "日程", Icon: TodayIcon },
  { id: "life", label: "待办", Icon: ListIcon },
  { id: "memory", label: "记忆", Icon: BrainIcon },
  { id: "projects", label: "项目", Icon: FolderIcon },
  { id: "bots", label: "Bots", Icon: AgentIcon },
  { id: "token", label: "Token", Icon: ChartIcon },
] as const;

/** A small-window page shown in a column of the big window. */
function Column({ title, children, wide = false }: { title: string; children: React.ReactNode; wide?: boolean }) {
  return (
    <div className={`${wide ? "max-w-[1040px]" : "max-w-[760px]"} mx-auto px-10 py-8`}>
      <h1 className="mb-5 text-[18px] font-semibold tracking-tight">{title}</h1>
      {children}
    </div>
  );
}
type ModuleId = (typeof MODULES)[number]["id"];

/** Glimpse Studio, the big window. */
export function WorkspaceApp() {
  useTheme();
  const [active, setActive] = useState<ModuleId>("home");
  const [chatRequest, setChatRequest] = useState<ChatRequest | null>(null);
  const openSession = useCallback((sid: string) => {
    setActive("chat");
    setChatRequest({ sid, n: Date.now() });
  }, []);
  const [botRequest, setBotRequest] = useState<BotRequest | null>(null);
  const openBot = useCallback((id: string) => {
    setActive("bots");
    setBotRequest({ id, n: Date.now() });
  }, []);
  const openTeam = useCallback((id: string) => {
    setActive("bots");
    setBotRequest({ id, team: true, n: Date.now() });
  }, []);
  const [projectRequest, setProjectRequest] = useState<{ id: string; n: number } | null>(null);
  const openProject = useCallback((id: string) => {
    setActive("projects");
    setProjectRequest({ id, n: Date.now() });
  }, []);
  const [scheduleView, setScheduleView] = useState<ScheduleView>("events");
  const [paletteOpen, setPaletteOpen] = useState(false);
  const send = useCallback(
    async (text: string) => {
      const sid = await api.sendChatMessage({
        session_id: null,
        text,
        attach_screen: false,
        allow_web: true,
        image_base64: null,
        image_mime: null,
        window: "workspace",
      });
      openSession(sid);
    },
    [openSession]
  );
  const host = useMemo<Host>(
    () => ({
      openSession,
      submitAssistantEntry: async (req) => {
        await send(entryText(req));
        return true;
      },
      chatAbout: (text, now) => {
        if (now) {
          void send(text);
          return;
        }
        setActive("chat");
        setChatRequest({ sid: null, draft: text, n: Date.now() });
      },
      runAgentTask: (task) => {
        api.sendAgentMessage(null, task, "Default", null).then(openSession).catch(() => {});
      },
      openConnections: () => void api.openPanelSettings(),
      scheduleView,
      setScheduleView,
    }),
    [openSession, send, scheduleView]
  );
  const commands = useMemo<Command[]>(
    () => [
      {
        id: "new-chat",
        group: "操作",
        label: "新对话",
        icon: <PlusIcon className="w-4 h-4" />,
        run: () => {
          setActive("chat");
          setChatRequest({ sid: null, n: Date.now() });
        },
      },
      { id: "new-team", group: "操作", label: "新团队任务", keywords: "agent team 团队", icon: <AgentIcon className="w-4 h-4" />, run: () => openTeam("") },
      { id: "new-project", group: "操作", label: "新建项目", keywords: "project", icon: <FolderIcon className="w-4 h-4" />, run: () => openProject("") },
      ...MODULES.map(({ id, label, Icon }) => ({
        id: `go:${id}`,
        group: "前往",
        label,
        keywords: id,
        icon: <Icon className="w-4 h-4" />,
        run: () => setActive(id),
      })),
    ],
    [openTeam, openProject]
  );

  // A conversation handed over by the small window's 展开到大窗口.
  useEffect(() => {
    api.takeWorkspaceSession().then((sid) => sid && openSession(sid)).catch(() => {});
    const un = api.onWorkspaceSession((sid) => {
      void api.takeWorkspaceSession();
      openSession(sid);
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [openSession]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  return (
    <HostProvider value={host}>
      <div className="h-full flex text-[var(--text-primary)]">
        <aside className="w-[68px] shrink-0 border-r border-[var(--border-hairline)] flex flex-col items-center gap-1 py-3">
          <div title="Glimpse Studio" className="mb-4 mt-1 w-8 h-8 select-none">
            <MorphOrb agent={null} />
          </div>
          <nav className="flex flex-col items-center gap-1">
            {MODULES.map(({ id, label, Icon }) => (
              <button
                key={id}
                type="button"
                onClick={() => setActive(id)}
                className={`w-[56px] py-1.5 rounded-lg flex flex-col items-center gap-1 cursor-pointer ${
                  active === id
                    ? "bg-[var(--bg-subtle)] text-[var(--text-primary)]"
                    : "text-[var(--text-muted)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
                }`}
              >
                <Icon className="w-[18px] h-[18px]" />
                <span className={`text-[10.5px] ${active === id ? "font-medium" : ""}`}>{label}</span>
              </button>
            ))}
          </nav>
          <button
            type="button"
            title="设置"
            onClick={() => void api.openPanelSettings()}
            className="mt-auto w-[56px] py-1.5 rounded-lg flex flex-col items-center gap-1 text-[var(--text-muted)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            <SettingsIcon className="w-[18px] h-[18px]" />
            <span className="text-[10.5px]">设置</span>
          </button>
        </aside>
        <main
          className={`flex-1 min-w-0 glass-scroll ${active === "chat" || active === "bots" || active === "home" ? "overflow-hidden" : "overflow-y-auto"}`}
        >
          {active === "home" && <HomeView onGo={setActive} onOpenBot={openBot} onOpenTeam={openTeam} />}
          {active === "chat" && <ChatModule request={chatRequest} onOpenBot={openBot} />}
          {active === "schedule" && (
            <Column title="日程">
              <ScheduleTab />
            </Column>
          )}
          {active === "life" && (
            <Column title="待办与随手记">
              <LifeTab />
            </Column>
          )}
          {active === "memory" && (
            <Column title="记忆本与知识库" wide>
              <div className="grid grid-cols-[minmax(0,1fr)_340px] gap-8 items-start">
                <MemoryTab />
                <KnowledgeGroup />
              </div>
            </Column>
          )}
          {active === "projects" && <ProjectsView request={projectRequest} />}
          {active === "bots" && <BotsView request={botRequest} />}
          {active === "token" && <TokenView />}
        </main>
        {paletteOpen && (
          <CommandPalette
            base={commands}
            onClose={() => setPaletteOpen(false)}
            onAsk={(text) => void send(text)}
            onOpenSession={openSession}
            onOpenBot={openBot}
            onOpenProject={openProject}
          />
        )}
      </div>
    </HostProvider>
  );
}
