import { useEffect, useMemo, useState } from "react";
import { entryText, HostProvider, type Host } from "../shared/host";
import { api } from "../shared/ipc";
import { TeamGroup } from "../panel/tabs/TeamSettings";
import { DuetView } from "./DuetView";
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
  { id: "projects", label: "项目" },
  { id: "duet", label: "Better24*7" },
  { id: "team", label: "同事" },
  { id: "token", label: "Token" },
] as const;
type ModuleId = (typeof MODULES)[number]["id"];

/** Glimpse Studio, the big window. */
export function WorkspaceApp() {
  useTheme();
  const [active, setActive] = useState<ModuleId>("projects");
  // Conversations open in the small window, where they can be continued.
  const host = useMemo<Host>(
    () => ({
      openSession: (sid) => void api.openSessionInPanel(sid),
      submitAssistantEntry: async (req) => {
        const sid = await api.sendChatMessage({ session_id: null, text: entryText(req), attach_screen: false, allow_web: true, image_base64: null, image_mime: null });
        await api.openSessionInPanel(sid);
        return true;
      },
    }),
    []
  );
  return (
    <HostProvider value={host}>
      <div className="h-full flex text-[var(--text-primary)]">
        <aside className="w-[200px] shrink-0 border-r border-[var(--border-hairline)] flex flex-col gap-1 px-3 py-4">
          <div className="px-2 pb-3 text-[14px] font-semibold tracking-tight">Glimpse Studio</div>
          <nav className="flex flex-col gap-0.5">
            {MODULES.map((m) => (
              <button
                key={m.id}
                type="button"
                onClick={() => setActive(m.id)}
                className={`h-8 px-2 rounded-md text-left text-[13px] cursor-pointer ${
                  active === m.id
                    ? "bg-[var(--bg-subtle)] text-[var(--text-primary)] font-medium"
                    : "text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                }`}
              >
                {m.label}
              </button>
            ))}
          </nav>
        </aside>
        <main className="flex-1 min-w-0 overflow-y-auto glass-scroll">
          {active === "projects" && <ProjectsView />}
          {active === "duet" && <DuetView />}
          {active === "team" && (
            <div className="max-w-[640px] mx-auto px-8 py-6">
              <TeamGroup />
            </div>
          )}
          {active === "token" && <TokenView />}
        </main>
      </div>
    </HostProvider>
  );
}
