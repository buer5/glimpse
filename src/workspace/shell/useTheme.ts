import { useCallback, useEffect, useState } from "react";
import { api } from "../../shared/ipc";

export const THEMES = [
  { id: "system", label: "跟随系统" },
  { id: "light", label: "浅色" },
  { id: "dark", label: "深色" },
] as const;
export type Theme = (typeof THEMES)[number]["id"];

/** The theme chosen in Settings, which the small window follows too. */
export function useTheme() {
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
  const pick = useCallback((next: Theme) => {
    setTheme(next);
    void api
      .getConfig()
      .then((cfg) => api.saveConfig({ ...cfg, theme: next, api_key: null }))
      .catch(() => {});
  }, []);
  return [theme, pick] as const;
}
