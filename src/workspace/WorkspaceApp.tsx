import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { entryText, HostProvider, type Host } from "../shared/host";
import { api } from "../shared/ipc";
import { MorphOrb } from "../shared/AgentCloud";
import { AgentIcon, BrainIcon, ChartIcon, ChatIcon, FolderIcon, HomeIcon, ListIcon, PlugIcon, PlusIcon, SearchIcon, ServerIcon, SettingsIcon, TodayIcon } from "../shared/icons";
import type { BrowserState, ScheduleView } from "../shared/types";
import { KnowledgeGroup } from "../panel/tabs/ConnectionsSettings";
import { LifeTab } from "../panel/tabs/LifeTab";
import { MemoryTab } from "../panel/tabs/MemoryTab";
import { ScheduleTab } from "../panel/tabs/ScheduleTab";
import { SettingsTab, type SettingsSection } from "../panel/tabs/SettingsTab";
import { ChatModule, type ChatRequest } from "./ChatModule";
import { BotsView, type BotRequest } from "./BotsView";
import { BrowserPanel } from "./BrowserPanel";
import { CommandPalette, type Command } from "./CommandPalette";
import { HomeView } from "./HomeView";
import { KnowledgeDebugView } from "./KnowledgeDebugView";
import { McpDebugView } from "./McpDebugView";
import { NodeView } from "./NodeView";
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
  { id: "node", label: "节点", Icon: ServerIcon },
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
type ModuleId = (typeof MODULES)[number]["id"] | "settings";

/** Glimpse Studio, the big window. */
export function WorkspaceApp() {
  useTheme();
  const [active, setActive] = useState<ModuleId>("home");
  const [settingsRequest, setSettingsRequest] = useState<{ section: SettingsSection; n: number } | null>(null);
  const openSettings = useCallback((section?: SettingsSection) => {
    setActive("settings");
    if (section) setSettingsRequest({ section, n: Date.now() });
  }, []);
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
  const openTeam = useCallback((id: string, projectId?: string | null) => {
    setActive("bots");
    setBotRequest({ id, team: true, projectId: projectId ?? null, n: Date.now() });
  }, []);
  const [projectRequest, setProjectRequest] = useState<{ id: string; n: number } | null>(null);
  const openProject = useCallback((id: string) => {
    setActive("projects");
    setProjectRequest({ id, n: Date.now() });
  }, []);
  const [scheduleView, setScheduleView] = useState<ScheduleView>("events");
  const [memorySub, setMemorySub] = useState<"base" | "kb-debug" | "mcp-debug">("base");
  const [paletteOpen, setPaletteOpen] = useState(false);
  // The built-in browser: opening something in it brings up the chat page with the panel.
  const [browser, setBrowser] = useState<BrowserState | null>(null);
  const [browsing, setBrowsing] = useState(false);
  const browsingRef = useRef(false);
  browsingRef.current = browsing;
  useEffect(() => {
    const follow = (s: BrowserState) => {
      setBrowser(s);
      if (s.open && !browsingRef.current) {
        setBrowsing(true);
        setActive("chat");
      }
    };
    api.browserState().then(follow).catch(() => {});
    const un = api.onBrowser(follow);
    return () => {
      un.then((fn) => fn());
    };
  }, []);
  const closeBrowser = useCallback(() => {
    setBrowsing(false);
    void api.browserClosePanel();
  }, []);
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
      openConnections: () => openSettings("connections"),
      scheduleView,
      setScheduleView,
    }),
    [openSession, openSettings, send, scheduleView]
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
      {
        id: "go:kb-debug",
        group: "前往",
        label: "知识库检索调试台",
        keywords: "knowledge debug search 知识库 索引 命中 调试",
        icon: <SearchIcon className="w-4 h-4" />,
        run: () => {
          setActive("memory");
          setMemorySub("kb-debug");
        },
      },
      {
        id: "go:mcp-debug",
        group: "前往",
        label: "MCP 实时日志与工具试跑台",
        keywords: "mcp debug log tool 日志 试跑 调试",
        icon: <PlugIcon className="w-4 h-4" />,
        run: () => {
          setActive("memory");
          setMemorySub("mcp-debug");
        },
      },
      {
        id: "go:settings",
        group: "前往",
        label: "设置",
        keywords: "settings config 配置 模型 连接 快捷键 备份",
        icon: <SettingsIcon className="w-4 h-4" />,
        run: () => openSettings(),
      },
    ],
    [openTeam, openProject, openSettings]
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
            onClick={() => openSettings()}
            className={`mt-auto w-[56px] py-1.5 rounded-lg flex flex-col items-center gap-1 cursor-pointer ${
              active === "settings"
                ? "bg-[var(--bg-subtle)] text-[var(--text-primary)]"
                : "text-[var(--text-muted)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
            }`}
          >
            <SettingsIcon className="w-[18px] h-[18px]" />
            <span className={`text-[10.5px] ${active === "settings" ? "font-medium" : ""}`}>设置</span>
          </button>
        </aside>
        <main
          className={`flex-1 min-w-0 glass-scroll ${
            active === "chat" || active === "bots" || active === "home" || active === "projects" || active === "node" || active === "settings"
              ? "overflow-hidden"
              : "overflow-y-auto"
          }`}
        >
          {active === "home" && <HomeView onGo={setActive} onOpenBot={openBot} onOpenTeam={openTeam} />}
          {active === "chat" && (
            <ChatModule
              request={chatRequest}
              onOpenBot={openBot}
              browser={
                browsing ? (
                  <BrowserPanel
                    state={
                      browser ?? {
                        url: "",
                        title: "",
                        loading: false,
                        open: true,
                        agent: false,
                        paused: false,
                        active_tab: null,
                        agent_tab: null,
                        tabs: [],
                        last_download: null,
                      }
                    }
                    covered={paletteOpen}
                    onClose={closeBrowser}
                    onSendToChat={(draft) => setChatRequest({ draft, n: Date.now() })}
                  />
                ) : null
              }
              onToggleBrowser={() => (browsing ? closeBrowser() : setBrowsing(true))}
            />
          )}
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
            <div className="max-w-[1120px] mx-auto px-10 py-8 space-y-6">
              <header className="flex items-center justify-between gap-4 border-b border-[var(--border-hairline)] pb-4">
                <h1 className="text-[18px] font-semibold tracking-tight">记忆、知识库与工具调试</h1>
                <div className="inline-flex items-center rounded-lg bg-[var(--bg-subtle)] p-0.5 text-[12px]">
                  {[
                    { id: "base" as const, label: "记忆本与来源" },
                    { id: "kb-debug" as const, label: "知识库检索台" },
                    { id: "mcp-debug" as const, label: "MCP 调试台" },
                  ].map((tab) => (
                    <button
                      key={tab.id}
                      type="button"
                      onClick={() => setMemorySub(tab.id)}
                      className={`h-7 px-3 rounded-md cursor-pointer transition-colors ${
                        memorySub === tab.id
                          ? "bg-[var(--bg-surface)] text-[var(--text-primary)] font-medium shadow-2xs"
                          : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                      }`}
                    >
                      {tab.label}
                    </button>
                  ))}
                </div>
              </header>
              {memorySub === "base" && (
                <div className="grid grid-cols-[minmax(0,1fr)_340px] gap-8 items-start">
                  <MemoryTab />
                  <KnowledgeGroup />
                </div>
              )}
              {memorySub === "kb-debug" && <KnowledgeDebugView />}
              {memorySub === "mcp-debug" && <McpDebugView />}
            </div>
          )}
          {active === "projects" && <ProjectsView request={projectRequest} onStartTeam={(pid) => openTeam("", pid)} />}
          {active === "bots" && <BotsView request={botRequest} />}
          {active === "node" && <NodeView onOpenChat={() => setActive("chat")} />}
          {active === "token" && <TokenView />}
          {active === "settings" && <SettingsTab layout="studio" sectionRequest={settingsRequest} />}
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
