import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { entryText, HostProvider, type Host } from "../shared/host";
import { api } from "../shared/ipc";
import { MorphOrb } from "../shared/AgentCloud";
import { AgentIcon, BrainIcon, ChartIcon, ChatIcon, CloseIcon, FolderIcon, HomeIcon, ListIcon, MicIcon, PlugIcon, PlusIcon, SearchIcon, ServerIcon, SettingsIcon, TodayIcon } from "../shared/icons";
import type { BrowserState, ScheduleView, VoiceDuplexEvent } from "../shared/types";
import { KnowledgeGroup } from "../panel/tabs/ConnectionsSettings";
import { LifeTab } from "../panel/tabs/LifeTab";
import { MemoryTab } from "../panel/tabs/MemoryTab";
import { ScheduleTab } from "../panel/tabs/ScheduleTab";
import { SettingsTab, type SettingsSection } from "../panel/tabs/SettingsTab";
import { ChatModule, type ChatRequest } from "./ChatModule";
import { BotsView, type BotRequest } from "./BotsView";
import { BrowserPanel } from "./BrowserPanel";
import { CommandPalette, type Command } from "./CommandPalette";
import { EcosystemView, type EcosystemTab } from "./EcosystemView";
import { HomeView } from "./HomeView";
import { KnowledgeDebugView } from "./KnowledgeDebugView";
import { McpDebugView } from "./McpDebugView";
import { NodeView } from "./NodeView";
import { ONBOARDING_KEY, OnboardingOverlay } from "./OnboardingOverlay";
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

const NAV_ITEMS = [
  { id: "home", label: "首页", Icon: HomeIcon, matches: (m: ModuleId) => m === "home" },
  { id: "chat", label: "对话", Icon: ChatIcon, matches: (m: ModuleId) => m === "chat" },
  { id: "schedule", label: "规划", Icon: TodayIcon, matches: (m: ModuleId) => m === "schedule" || m === "life" },
  { id: "memory", label: "知识", Icon: BrainIcon, matches: (m: ModuleId) => m === "memory" || m === "projects" },
  { id: "bots", label: "Bots", Icon: AgentIcon, matches: (m: ModuleId) => m === "bots" },
  { id: "ecosystem", label: "生态", Icon: PlugIcon, matches: (m: ModuleId) => m === "ecosystem" || m === "node" || m === "token" },
] as const;

const MODULES = [
  { id: "home", label: "首页", Icon: HomeIcon },
  { id: "chat", label: "对话", Icon: ChatIcon },
  { id: "schedule", label: "日程", Icon: TodayIcon },
  { id: "life", label: "待办", Icon: ListIcon },
  { id: "memory", label: "记忆", Icon: BrainIcon },
  { id: "projects", label: "项目", Icon: FolderIcon },
  { id: "bots", label: "Bots", Icon: AgentIcon },
  { id: "ecosystem", label: "生态", Icon: PlugIcon },
  { id: "node", label: "节点", Icon: ServerIcon },
  { id: "token", label: "Token", Icon: ChartIcon },
] as const;

type ModuleId = (typeof MODULES)[number]["id"] | "settings";

function SubTabs<T extends string>({
  items,
  active,
  onChange,
}: {
  items: { id: T; label: string }[];
  active: T;
  onChange: (id: T) => void;
}) {
  return (
    <div className="shrink-0 h-11 px-8 border-b border-[var(--border-hairline)] flex items-end gap-6">
      {items.map((item) => {
        const on = active === item.id;
        return (
          <button
            key={item.id}
            type="button"
            onClick={() => onChange(item.id)}
            className={`relative pb-2.5 text-[13px] cursor-pointer transition-colors duration-150 ${
              on
                ? "text-[var(--text-primary)] font-medium"
                : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
            }`}
          >
            {item.label}
            <span
              className={`absolute left-0 right-0 bottom-0 h-[2px] rounded-full bg-[var(--accent)] transition-transform duration-200 origin-center ${
                on ? "scale-x-100 opacity-100" : "scale-x-0 opacity-0"
              }`}
            />
          </button>
        );
      })}
    </div>
  );
}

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
  const [ecosystemRequest, setEcosystemRequest] = useState<{ tab: EcosystemTab; openPack?: boolean; n: number } | null>(null);
  const openEcosystem = useCallback((tab: EcosystemTab, openPack = false) => {
    setActive("ecosystem");
    setEcosystemRequest({ tab, openPack, n: Date.now() });
  }, []);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [onboardingOpen, setOnboardingOpen] = useState(() => {
    try {
      return !window.localStorage.getItem(ONBOARDING_KEY);
    } catch {
      return false;
    }
  });
  const [duplex, setDuplex] = useState<VoiceDuplexEvent>({ active: false, phase: "idle", turns: 0 });
  const [duplexSecs, setDuplexSecs] = useState(0);
  useEffect(() => {
    const un = api.onVoiceDuplex((ev) => setDuplex(ev));
    return () => {
      un.then((fn) => fn());
    };
  }, []);
  useEffect(() => {
    if (!duplex.active) {
      setDuplexSecs(0);
      return;
    }
    const id = window.setInterval(() => setDuplexSecs((s) => s + 1), 1000);
    return () => window.clearInterval(id);
  }, [duplex.active]);
  const toggleDuplex = useCallback(() => {
    void api.setVoiceDuplex(!duplex.active).catch(() => {});
  }, [duplex.active]);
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
      { id: "toggle-duplex", group: "操作", label: duplex.active ? "结束实时语音对话" : "开启实时语音对话", keywords: "voice duplex 语音 对讲 实时 打断", icon: <MicIcon className="w-4 h-4" />, run: toggleDuplex },
      {
        id: "mode-fast",
        group: "操作",
        label: "切换为快速模式",
        keywords: "fast 快速 对话",
        icon: <ChatIcon className="w-4 h-4" />,
        run: () => {
          setActive("chat");
          void api.setInteractionMode("fast").catch(() => {});
        },
      },
      {
        id: "mode-deep",
        group: "操作",
        label: "切换为深度模式（Agents）",
        keywords: "deep agent 深度",
        icon: <AgentIcon className="w-4 h-4" />,
        run: () => {
          setActive("chat");
          void api.setInteractionMode("deep").catch(() => {});
        },
      },
      {
        id: "mode-control",
        group: "操作",
        label: "进入操控模式（Skydive 顶部控制栏）",
        keywords: "control skydive 操控 桌面",
        hint: "Alt+Shift+C",
        icon: <AgentIcon className="w-4 h-4" />,
        run: () => {
          void api.setInteractionMode("control").catch(() => {});
        },
      },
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
        id: "go:skills",
        group: "前往",
        label: "技能包管理（Agent / Bot）",
        keywords: "skill skills 技能 技能包 流程 模板",
        icon: <PlugIcon className="w-4 h-4" />,
        run: () => openEcosystem("skills"),
      },
      {
        id: "go:mcp-debug",
        group: "前往",
        label: "MCP 管理（浏览 / 安装 / 启停 / 调用记录）",
        keywords: "mcp debug log tool catalog install 日志 试跑 调试 安装",
        icon: <PlugIcon className="w-4 h-4" />,
        run: () => openEcosystem("mcp"),
      },
      {
        id: "go:template-pack",
        group: "操作",
        label: "导入 / 导出（技能包、Bot、项目模板）",
        keywords: "import export template pack 导入 导出 模板包 技能包",
        icon: <PlugIcon className="w-4 h-4" />,
        run: () => openEcosystem("skills", true),
      },
      {
        id: "go:settings",
        group: "前往",
        label: "设置",
        keywords: "settings config 配置 模型 连接 快捷键 备份",
        icon: <SettingsIcon className="w-4 h-4" />,
        run: () => openSettings(),
      },
      {
        id: "go:shortcuts",
        group: "前往",
        label: "快捷键设置",
        keywords: "shortcut hotkey 快捷键 热键",
        icon: <SettingsIcon className="w-4 h-4" />,
        run: () => openSettings("shortcuts"),
      },
      {
        id: "go:updates",
        group: "前往",
        label: "更新与预览版通道",
        keywords: "update beta prerelease 更新 预览版 ota",
        icon: <SettingsIcon className="w-4 h-4" />,
        run: () => openSettings("lab"),
      },
      {
        id: "open:onboarding",
        group: "操作",
        label: "使用引导",
        keywords: "onboarding guide tutorial 引导 新手",
        icon: <HomeIcon className="w-4 h-4" />,
        run: () => setOnboardingOpen(true),
      },
    ],
    [openTeam, openProject, openSettings, openEcosystem, duplex.active, toggleDuplex]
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

  // Settings requested from the small window's 设置 button.
  useEffect(() => {
    api.takeWorkspaceSettings().then((sec) => sec && openSettings(sec as SettingsSection)).catch(() => {});
    const un = api.onWorkspaceSettings((sec) => {
      void api.takeWorkspaceSettings();
      openSettings(sec as SettingsSection);
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [openSettings]);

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
        <aside className="w-[68px] shrink-0 border-r border-[var(--border-hairline)] flex flex-col items-center gap-1 pt-3 pb-4">
          <div title="Glimpse Studio" className="mb-4 mt-1 w-8 h-8 select-none">
            <MorphOrb agent={null} />
          </div>
          <nav aria-label="主导航" className="flex flex-col items-center gap-1">
            {NAV_ITEMS.map(({ id, label, Icon, matches }) => {
              const on = matches(active);
              return (
                <button
                  key={id}
                  type="button"
                  aria-label={label}
                  aria-current={on ? "page" : undefined}
                  onClick={() => setActive(id)}
                  className={`w-[56px] py-1.5 rounded-lg flex flex-col items-center gap-1 cursor-pointer ${
                    on
                      ? "bg-[var(--bg-subtle)] text-[var(--text-primary)]"
                      : "text-[var(--text-muted)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  <Icon className="w-[18px] h-[18px]" />
                  <span className={`text-[10.5px] ${on ? "font-medium" : ""}`}>{label}</span>
                </button>
              );
            })}
          </nav>
          <div className="mt-auto flex flex-col items-center gap-1">
            <button
              type="button"
              aria-label="设置"
              aria-current={active === "settings" ? "page" : undefined}
              title="设置"
              onClick={() => openSettings()}
              className={`w-[56px] py-1.5 rounded-lg flex flex-col items-center gap-1 cursor-pointer ${
                active === "settings"
                  ? "bg-[var(--bg-subtle)] text-[var(--text-primary)]"
                  : "text-[var(--text-muted)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
              }`}
            >
              <SettingsIcon className="w-[18px] h-[18px]" />
              <span className={`text-[10.5px] ${active === "settings" ? "font-medium" : ""}`}>设置</span>
            </button>
          </div>
        </aside>
        <div className="flex-1 min-w-0 flex flex-col">
          {duplex.active && (
            <div className="shrink-0 h-10 px-4 border-b border-[var(--border-hairline)] bg-[var(--bg-surface)] flex items-center justify-between gap-3">
              <div className="flex items-center gap-2.5 min-w-0 text-[12px]">
                <MicIcon className="w-3.5 h-3.5 text-[var(--accent)] shrink-0" />
                <span className="font-medium text-[var(--text-primary)] truncate">
                  {duplex.phase === "speaking"
                    ? "正在流式朗读 · 可直接说话打断"
                    : duplex.phase === "interrupted"
                      ? "已打断 · 切回聆听"
                      : "实时语音对话 · 免唤醒聆听中"}
                </span>
                <span className="font-mono-num text-[11px] text-[var(--text-muted)] shrink-0">
                  {String(Math.floor(duplexSecs / 60)).padStart(2, "0")}:{String(duplexSecs % 60).padStart(2, "0")} · 第 {duplex.turns} 轮
                </span>
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  onClick={() => {
                    api.voiceStopSpeaking().catch(() => {});
                    api.voiceStart("assistant").catch(() => {});
                  }}
                  className="h-6 px-2.5 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-subtle)] text-[11px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
                >
                  打断
                </button>
                <button
                  type="button"
                  title="结束实时语音对话"
                  onClick={() => api.setVoiceDuplex(false).catch(() => {})}
                  className="h-6 w-6 rounded-[6px] flex items-center justify-center text-[var(--text-muted)] hover:bg-[var(--bg-subtle)] hover:text-[var(--danger)] cursor-pointer"
                >
                  <CloseIcon className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>
          )}
          <main
            className={`flex-1 min-w-0 min-h-0 glass-scroll ${
              active === "chat" || active === "bots" || active === "ecosystem" || active === "home" || active === "projects" || active === "node" || active === "settings"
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
          {(active === "schedule" || active === "life") && (
            <div className="h-full flex flex-col min-h-0">
              <SubTabs
                items={[
                  { id: "schedule", label: "日程" },
                  { id: "life", label: "待办" },
                ]}
                active={active}
                onChange={setActive}
              />
              <div className="flex-1 min-h-0 overflow-y-auto glass-scroll">
                {active === "schedule" ? <ScheduleTab layout="studio" /> : <LifeTab layout="studio" />}
              </div>
            </div>
          )}
          {(active === "memory" || active === "projects") && (
            <div className="h-full flex flex-col min-h-0">
              <SubTabs
                items={[
                  { id: "memory", label: "记忆本与知识库" },
                  { id: "projects", label: "项目" },
                ]}
                active={active}
                onChange={setActive}
              />
              <div className={`flex-1 min-h-0 ${active === "projects" ? "overflow-hidden" : "overflow-y-auto glass-scroll"}`}>
                {active === "projects" ? (
                  <ProjectsView request={projectRequest} onStartTeam={(pid) => openTeam("", pid)} />
                ) : (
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
              </div>
            </div>
          )}
          {active === "bots" && <BotsView request={botRequest} />}
          {(active === "ecosystem" || active === "node" || active === "token") && (
            <div className="h-full flex flex-col min-h-0">
              <SubTabs
                items={[
                  { id: "ecosystem", label: "技能与 MCP" },
                  { id: "node", label: "常开节点" },
                  { id: "token", label: "Token 统计" },
                ]}
                active={active}
                onChange={setActive}
              />
              <div className={`flex-1 min-h-0 ${active === "token" ? "overflow-y-auto glass-scroll" : "overflow-hidden"}`}>
                {active === "ecosystem" && <EcosystemView tabRequest={ecosystemRequest} />}
                {active === "node" && <NodeView onOpenChat={() => setActive("chat")} />}
                {active === "token" && <TokenView />}
              </div>
            </div>
          )}
          {active === "settings" && <SettingsTab layout="studio" sectionRequest={settingsRequest} />}
          </main>
        </div>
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
        {onboardingOpen && (
          <OnboardingOverlay
            onClose={() => setOnboardingOpen(false)}
            onOpenSettings={() => openSettings("model")}
          />
        )}
      </div>
    </HostProvider>
  );
}
