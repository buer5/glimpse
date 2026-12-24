import { useEffect } from "react";

/** Dresses a small window of its own in the theme that is set; nothing set means the one of Windows. */
export function useTheme(theme: string | undefined) {
  useEffect(() => {
    const system = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => document.documentElement.classList.toggle("dark", theme === "dark" || (theme !== "light" && system.matches));
    apply();
    system.addEventListener("change", apply);
    return () => system.removeEventListener("change", apply);
  }, [theme]);
}
