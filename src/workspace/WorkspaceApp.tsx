import { useEffect, useState } from "react";
import { api } from "../shared/ipc";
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

const MODULES = [{ id: "token", label: "Token" }] as const;
type ModuleId = (typeof MODULES)[number]["id"];

/** Glimpse Studio, the big window. */
export function WorkspaceApp() {
  useTheme();
  const [active, setActive] = useState<ModuleId>("token");
  return (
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
      <main className="flex-1 min-w-0 overflow-y-auto glass-scroll">{active === "token" && <TokenView />}</main>
    </div>
  );
}
