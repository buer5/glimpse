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

/** Token statistics page ported from agent-hud-open (original visual style, solid surfaces). */
export function TokenView() {
  const [tab, setTab] = useState<TabId>("usage");
  const light = useIsLightTheme();
  const theme = hudTheme(light);

  return (
    <div
      className="min-h-full px-6 py-5"
      style={{
        background: theme.ground,
        color: theme.text,
      }}
    >
      <div className="max-w-[1320px] mx-auto space-y-4">
        <header className="flex items-center gap-3">
          <h1 className="text-[18px] font-semibold tracking-tight flex-1">Token 统计</h1>
          <div className="inline-flex p-0.5 rounded-md" style={{ background: theme.segment }}>
            {(
              [
                ["usage", "用量"],
                ["sessions", "会话"],
              ] as const
            ).map(([id, label]) => (
              <button
                key={id}
                type="button"
                onClick={() => setTab(id)}
                className="h-7 px-3.5 rounded text-[12.5px] cursor-pointer"
                style={{
                  background: tab === id ? theme.selected : "transparent",
                  color: tab === id ? theme.text : theme.secondary,
                  fontWeight: tab === id ? 600 : 400,
                  border: 0,
                }}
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
