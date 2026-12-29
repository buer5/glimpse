import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { entryText, HostProvider, type Host } from "../shared/host";
import { api } from "../shared/ipc";
import type { ScheduleView } from "../shared/types";
import { Tabs } from "../shared/ui";
import { BotsPage, inRoom, type BotsView } from "./bots/BotsPage";
import { BrowserPanel } from "./browser/BrowserPanel";
import { ChatPage, type ChatView } from "./chat/ChatPage";
import { followTurns, runAtBrowser } from "./chat/live";
import { CommandPalette } from "./CommandPalette";
import { HomeView } from "./HomeView";
import { KnowledgePage } from "./ecosystem/KnowledgePage";
import { McpPage } from "./ecosystem/mcp/McpPage";
import { MemoryPage } from "./ecosystem/MemoryPage";
import { LessonsPage } from "./ecosystem/LessonsPage";
import { NodePage } from "./ecosystem/NodePage";
import { SkillsPage } from "./ecosystem/SkillsPage";
import { UsagePage } from "./ecosystem/UsagePage";
import { ArtifactsPage } from "./planning/ArtifactsPage";
import { CalendarPage } from "./planning/CalendarPage";
import { RemindersPage } from "./planning/RemindersPage";
import { RoutinesPage } from "./planning/RoutinesPage";
import { TodoPage } from "./planning/TodoPage";
import { ProjectsPage } from "./projects/ProjectsPage";
import { settingsSection, type SettingsSection } from "./settings/sections";
import { SettingsPage } from "./settings/SettingsPage";
import { baseCommands } from "./shell/commands";
import { DuplexBar, useDuplex } from "./shell/DuplexBar";
import { PageActionsSlot } from "./shell/Page";
import type { MenuItems } from "../shared/menu";
import { sectionOf, type PageId } from "./shell/routes";
import { TopBar } from "./shell/TopBar";
import { Tour, tourDue, TOURS } from "./Tour";
import { useBrowserPanel } from "./shell/useBrowserPanel";
import { THEMES, useTheme } from "./shell/useTheme";

/** What a page was asked to show; `n` tells two identical requests apart. */
export type Request<T> = T & { n: number };

const SCHEDULE_PAGE: Record<ScheduleView, PageId> = {
  events: "calendar",
  reminders: "reminders",
  routines: "routines",
  made: "artifacts",
};

/** Glimpse Studio, the big window. */
export function WorkspaceApp() {
  const [theme, setTheme] = useTheme();
  const [page, setPage] = useState<PageId>("home");
  const [chat, setChat] = useState<ChatView>({ panes: [null], focus: 0, draft: null });
  const [bots, setBots] = useState<BotsView>({ picked: null, seed: {} });
  const [project, setProject] = useState<Request<{ id: string }> | null>(null);
  const [settings, setSettings] = useState<Request<{ section: SettingsSection }> | null>(null);
  const [packs, setPacks] = useState(0);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [touring, setTouring] = useState(tourDue);
  const [actions, setActions] = useState<HTMLElement | null>(null);
  const { duplex, toggle: toggleDuplex } = useDuplex();
  const open = useMemo(() => {
    const n = () => Date.now();
    /** Opens a conversation, or a new one, in the pane that is in use. */
    const conversation = (sid: string | null, draft?: string) => {
      setPage("chat");
      setChat((cur) => ({
        ...cur,
        panes: cur.panes.map((p, i) => (i === cur.focus ? sid : p)),
        draft: draft ? { text: draft, n: n() } : null,
      }));
    };
    return {
      session: (sid: string) => conversation(sid),
      newChat: (draft?: string) => conversation(null, draft),
      bot: (id: string) => {
        setPage("bots");
        setBots({ picked: { kind: "bot", id }, seed: {} });
      },
      /** An empty id starts a new team, for `projectId` if there is one. */
      team: (id: string, projectId?: string | null) => {
        setPage("bots");
        setBots({ picked: { kind: "team", id }, seed: { projectId } });
      },
      /** An empty id starts a new project. */
      project: (id: string) => {
        setPage("projects");
        setProject({ id, n: n() });
      },
      settings: (section?: SettingsSection) => {
        setPage("settings");
        if (section) setSettings({ section, n: n() });
      },
      packs: () => {
        setPage("skills");
        setPacks(n());
      },
    };
  }, []);

  // The browser lies beside a conversation: one of the chats, or a bot's.
  const beside = useRef(false);
  beside.current = page === "chat" || (page === "bots" && inRoom(bots));
  const browser = useBrowserPanel(
    useCallback(
      async (byAgent) => {
        if (beside.current) return;
        // What an agent does with a page, and what it asks you, is in its conversation.
        const [run, threads] = byAgent ? await Promise.all([runAtBrowser(), api.listBotThreads()]) : [undefined, []];
        const bot = threads.find((t) => t.session_id === run);
        if (bot) open.bot(bot.bot_id);
        else if (run) open.session(run);
        else setPage("chat");
      },
      [open]
    )
  );

  const send = useCallback(
    async (text: string, projectId?: string) => {
      const sid = await api.sendChatMessage({
        session_id: null,
        project_id: projectId,
        text,
        attach_screen: false,
        allow_web: true,
        image_base64: null,
        image_mime: null,
        window: "workspace",
      });
      open.session(sid);
    },
    [open]
  );

  const host = useMemo<Host>(
    () => ({
      openSession: open.session,
      submitAssistantEntry: async (req) => {
        await send(entryText(req));
        return true;
      },
      chatAbout: (text, now) => {
        if (now) void send(text);
        else open.newChat(text);
      },
      runAgentTask: (task) => {
        api.sendAgentMessage(null, task, "Default", null).then(open.session).catch(() => {});
      },
      openConnections: () => open.settings("calendar"),
      scheduleView: "events",
      setScheduleView: (view) => setPage(SCHEDULE_PAGE[view]),
    }),
    [open, send]
  );

  const commands = useMemo(
    () =>
      baseCommands({
        go: setPage,
        newChat: () => open.newChat(),
        newTeam: () => open.team(""),
        newProject: () => open.project(""),
        useMode: (mode) => {
          setPage("chat");
          void api.setInteractionMode(mode).catch(() => {});
        },
        toggleDuplex,
        duplexActive: duplex.active,
        openPacks: open.packs,
        openSettings: open.settings,
        openGuide: setTouring,
      }),
    [open, duplex.active, toggleDuplex]
  );

  useEffect(followTurns, []);

  // What the small window handed over with 在大窗口里打开, or a notification that was clicked.
  useEffect(() => {
    const show = (key: string) => {
      // It can wait: you came for something.
      setTouring(null);
      const [kind, id] = key.split(":");
      if (id && kind === "team") open.team(id);
      else if (id && kind === "bot") open.bot(id);
      else open.session(key);
    };
    api.takeWorkspaceSession().then((key) => key && show(key)).catch(() => {});
    const un = api.onWorkspaceSession((key) => {
      void api.takeWorkspaceSession();
      show(key);
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [open]);

  // The small window can delete a conversation that is open here.
  useEffect(() => {
    const un = api.onSessionsDeleted((ids) =>
      setChat((cur) => ({ ...cur, panes: cur.panes.map((p) => (p && ids.includes(p) ? null : p)) }))
    );
    return () => {
      un.then((fn) => fn());
    };
  }, []);

  // Settings another window asked for.
  useEffect(() => {
    const show = (name: string) => {
      setTouring(null);
      open.settings(settingsSection(name));
    };
    api.takeWorkspaceSettings().then((name) => name && show(name)).catch(() => {});
    const un = api.onWorkspaceSettings((name) => {
      void api.takeWorkspaceSettings();
      show(name);
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [open]);

  useEffect(() => {
    const keys: Record<string, () => void> = {
      k: () => setPaletteOpen((v) => !v),
      n: () => open.newChat(),
      ",": () => open.settings(),
    };
    const onKey = (e: KeyboardEvent) => {
      const run = (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && keys[e.key.toLowerCase()];
      if (!run) return;
      e.preventDefault();
      run();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open]);

  const menu: MenuItems = [
    { label: "设置", hint: "Ctrl ,", onPick: () => open.settings() },
    {
      label: "外观",
      hint: THEMES.find((t) => t.id === theme)?.label,
      choices: THEMES.map((t) => ({ label: t.label, checked: t.id === theme, onPick: () => setTheme(t.id) })),
    },
    { label: duplex.active ? "结束实时语音对话" : "实时语音对话", apart: true, onPick: toggleDuplex },
    { label: "打开或收起小窗", onPick: () => void api.togglePanel().catch(() => {}) },
    { label: "导入或导出", apart: true, onPick: open.packs },
    ...TOURS.map((t, i) => ({ label: t.label, apart: i === 0, onPick: () => setTouring(t.id) })),
  ];

  const browserPanel = browser.open && (
    <BrowserPanel
      state={browser.state}
      onClose={browser.close}
      onSendToChat={(text) => {
        const draft = { text, n: Date.now() };
        if (page === "bots") setBots((cur) => ({ ...cur, draft }));
        else setChat((cur) => ({ ...cur, draft }));
      }}
    />
  );
  const pages: Record<PageId, () => ReactNode> = {
    home: () => <HomeView onGo={setPage} onOpenBot={open.bot} onOpenTeam={open.team} />,
    chat: () => (
      <ChatPage
        view={chat}
        onView={setChat}
        onOpenBot={open.bot}
        browser={browserPanel}
        onToggleBrowser={browser.toggle}
      />
    ),
    calendar: () => <CalendarPage />,
    todo: () => <TodoPage />,
    reminders: () => <RemindersPage />,
    routines: () => <RoutinesPage />,
    artifacts: () => <ArtifactsPage />,
    projects: () => <ProjectsPage request={project} onAsk={(id, text) => send(text, id)} onStartTeam={(id) => open.team("", id)} />,
    bots: () => <BotsPage view={bots} onView={setBots} browser={browserPanel} onToggleBrowser={browser.toggle} />,
    skills: () => <SkillsPage packRequest={packs} />,
    lessons: () => <LessonsPage />,
    mcp: () => <McpPage />,
    memory: () => <MemoryPage />,
    knowledge: () => <KnowledgePage />,
    node: () => <NodePage onOpenChat={() => setPage("chat")} />,
    usage: () => <UsagePage />,
    settings: () => <SettingsPage request={settings} onGo={setPage} onTour={setTouring} />,
  };
  const section = sectionOf(page);

  return (
    <HostProvider value={host}>
      <PageActionsSlot.Provider value={actions}>
        <div className="h-full flex flex-col" inert={touring !== null}>
          <TopBar
            page={page}
            menu={menu}
            onGo={setPage}
            onSearch={() => setPaletteOpen(true)}
            onSettings={() => open.settings()}
            onNewChat={() => open.newChat()}
          />
          {duplex.active && <DuplexBar duplex={duplex} />}
          {section && section.pages.length > 1 && (
            <Tabs items={section.pages} active={page} onChange={setPage} label={section.label}>
              <div ref={setActions} className="flex items-center gap-1.5" />
            </Tabs>
          )}
          <div key={page} className="page-in flex-1 min-h-0">
            {pages[page]()}
          </div>
        </div>
        {paletteOpen && (
          <CommandPalette
            base={commands}
            onClose={() => setPaletteOpen(false)}
            onAsk={(text) => void send(text)}
            onOpenSession={open.session}
            onOpenBot={open.bot}
            onOpenProject={open.project}
          />
        )}
        {touring && <Tour key={touring} tour={touring} page={page} onGo={setPage} onSettings={open.settings} onClose={() => setTouring(null)} />}
      </PageActionsSlot.Provider>
    </HostProvider>
  );
}
