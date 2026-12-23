import { AgentIcon, CloseIcon, GlobeIcon, RefreshIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { BrowserState } from "../../shared/types";
import { IconButton } from "../../shared/ui";
import { hostOf } from "./pages";

const ICON = "w-3.5 h-3.5 shrink-0";

/** The open pages: the user's, and the ones an agent opened for itself. */
export function TabStrip({ state, onSwitch }: { state: BrowserState; onSwitch: () => void }) {
  const tabs = state.tabs.length > 0 ? state.tabs : [{ id: "", url: "", title: "", loading: false, owner: "user" }];
  return (
    <div className="min-w-0 flex items-center gap-1 overflow-x-auto no-scrollbar">
      {tabs.map((t) => {
        const label = t.title.trim() || (t.url ? hostOf(t.url) : "新标签页");
        const active = t.id === (state.active_tab ?? "");
        return (
          <div
            key={t.id}
            onMouseDown={(e) => {
              if (e.button !== 1 || !t.id) return;
              e.preventDefault();
              void api.browserCloseTab(t.id);
            }}
            className={`h-[34px] max-w-[190px] shrink-0 flex items-center rounded-xl text-ui transition-colors ${
              active ? "bg-[var(--bg-subtle)] font-semibold" : "text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
            }`}
          >
            <button
              type="button"
              aria-current={active ? "page" : undefined}
              title={t.owner === "agent" ? `Agent 打开的 · ${t.url || label}` : t.url || label}
              onClick={() => {
                onSwitch();
                if (t.id) void api.browserSwitchTab(t.id);
              }}
              className={`min-w-0 h-full flex items-center gap-2 pl-3 cursor-pointer ${t.id ? "" : "pr-3"}`}
            >
              {t.loading ? (
                <RefreshIcon className={`${ICON} animate-spin`} />
              ) : t.owner === "agent" ? (
                <AgentIcon className={`${ICON} text-[var(--accent-text)]`} />
              ) : (
                <GlobeIcon className={ICON} />
              )}
              <span className="truncate">{label}</span>
            </button>
            {t.id && (
              <IconButton label="关闭标签页" size="xs" onClick={() => void api.browserCloseTab(t.id)} className="mr-[3px]">
                <CloseIcon />
              </IconButton>
            )}
          </div>
        );
      })}
    </div>
  );
}
