import { useEffect, useState } from "react";
import { SessionsDashboard } from "./token/SessionsDashboard";
import { hudTheme } from "./token/theme";
import { UsageDashboard } from "./token/UsageDashboard";

type TabId = "usage" | "sessions";

function useIsLightTheme(): boolean {
  const read = () => !document.documentElement.classList.contains("dark");
  const [light, setLight] = useState(read);
  useEffect(() => {
    const mo = new MutationObserver(() => setLight(read()));
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    return () => mo.disconnect();
  }, []);
  return light;
}

/** Token statistics page aligned with Glimpse design tokens and controls. */
export function TokenView() {
  const [tab, setTab] = useState<TabId>("usage");
  const light = useIsLightTheme();
  const theme = hudTheme(light);

  return (
    <div className="min-h-full px-6 py-5 bg-[var(--bg-canvas)] text-[var(--text-primary)]">
      <div className="max-w-[1320px] mx-auto space-y-4">
        <header className="flex items-center justify-between gap-3">
          <h1 className="text-[18px] font-semibold tracking-tight">Token 统计</h1>
          <div className="ui-seg">
            {(
              [
                ["usage", "用量"],
                ["sessions", "会话"],
              ] as const
            ).map(([id, label]) => (
              <button
                key={id}
                type="button"
                data-active={tab === id}
                onClick={() => setTab(id)}
              >
                {label}
              </button>
            ))}
          </div>
        </header>

        {tab === "usage" ? <UsageDashboard theme={theme} /> : <SessionsDashboard theme={theme} />}
      </div>
    </div>
  );
}
