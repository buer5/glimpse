import { useCallback, useEffect, useMemo, useState } from "react";
import { entryText, HostProvider, type Host } from "../shared/host";
import { api } from "../shared/ipc";
import { MorphOrb } from "../shared/AgentCloud";
import { AgentIcon, ChartIcon, ChatIcon, FolderIcon, SettingsIcon } from "../shared/icons";
import { ChatModule } from "./ChatModule";
import { BotsView } from "./BotsView";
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
  { id: "chat", label: "对话", Icon: ChatIcon },
  { id: "projects", label: "项目", Icon: FolderIcon },
  { id: "bots", label: "Bots", Icon: AgentIcon },
  { id: "token", label: "Token", Icon: ChartIcon },
] as const;
type ModuleId = (typeof MODULES)[number]["id"];

/** Glimpse Studio, the big window. */
export function WorkspaceApp() {
  useTheme();
  const [active, setActive] = useState<ModuleId>("chat");
  const [chatRequest, setChatRequest] = useState<{ sid: string; n: number } | null>(null);
  const openSession = useCallback((sid: string) => {
    setActive("chat");
    setChatRequest({ sid, n: Date.now() });
  }, []);
  const [botRequest, setBotRequest] = useState<{ id: string; n: number } | null>(null);
  const openBot = useCallback((id: string) => {
    setActive("bots");
    setBotRequest({ id, n: Date.now() });
  }, []);
  const host = useMemo<Host>(
    () => ({
      openSession,
      submitAssistantEntry: async (req) => {
        const sid = await api.sendChatMessage({
          session_id: null,
          text: entryText(req),
          attach_screen: false,
          allow_web: true,
          image_base64: null,
          image_mime: null,
          window: "workspace",
        });
        openSession(sid);
        return true;
      },
    }),
    [openSession]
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
        setActive("chat");
        window.setTimeout(() => window.dispatchEvent(new Event("studio:search")), 0);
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
        <main className={`flex-1 min-w-0 glass-scroll ${active === "chat" || active === "bots" ? "overflow-hidden" : "overflow-y-auto"}`}>
          {active === "chat" && <ChatModule request={chatRequest} onOpenBot={openBot} />}
          {active === "projects" && <ProjectsView />}
          {active === "bots" && <BotsView request={botRequest} />}
          {active === "token" && <TokenView />}
        </main>
      </div>
    </HostProvider>
  );
}
