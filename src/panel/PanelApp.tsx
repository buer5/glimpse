import { useCallback, useEffect, useState, type ReactNode } from "react";
import { AssistantAvatar } from "../shared/AgentCloud";
import { api } from "../shared/ipc";
import {
  isTauriRuntime,
  patchPreviewState,
  simulateScanCare,
  togglePreviewUpdate,
} from "../shared/lifePreview";
import {
  ArrowUpIcon,
  ClockIcon,
  AgentIcon,
  BookIcon,
  ChatIcon,
  ChevronLeftIcon,
  CloseIcon,
  HistoryIcon,
  MenuIcon,
  MoonIcon,
  NoteIcon,
  PinIcon,
  PlusIcon,
  SettingsIcon,
  SunIcon,
  TodayIcon,
} from "../shared/icons";
import type { PanelTab } from "../shared/types";
import { MODE_LABEL, NEXT_MODE, perceptionLabel } from "./status";
import { PanelProvider, usePanelStore } from "./store";
import { ChatTab } from "./tabs/ChatTab";
import { HistoryTab } from "./tabs/HistoryTab";
import { LifeTab } from "./tabs/LifeTab";
import { MemoryTab } from "./tabs/MemoryTab";
import { RemindersTab } from "./tabs/RemindersTab";
import { SettingsTab, type SettingsSection } from "./tabs/SettingsTab";
import { TodayView } from "./TodayView";

const NAV: { id: PanelTab; label: string; icon: ReactNode }[] = [
  { id: "chat", label: "对话", icon: <ChatIcon className="w-4 h-4" /> },
  { id: "life", label: "随手记", icon: <NoteIcon className="w-4 h-4" /> },
  { id: "reminders", label: "提醒", icon: <ClockIcon className="w-4 h-4" /> },
  { id: "memory", label: "记忆本", icon: <BookIcon className="w-4 h-4" /> },
  { id: "settings", label: "设置", icon: <SettingsIcon className="w-4 h-4" /> },
];

const VIEW_TITLE: Record<PanelTab, string> = {
  chat: "Glimpse",
  life: "随手记",
  history: "历史会话",
  reminders: "提醒",
  memory: "记忆本",
  settings: "设置",
};

function PanelShell() {
  const { snap, isDark, tab, setTab, startNewChat, agentEnabled, setAgentEnabled, streaming, updateInfo } =
    usePanelStore();
  const [animKey, setAnimKey] = useState(0);
  const [closing, setClosing] = useState(false);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [todayOpen, setTodayOpen] = useState(false);
  const [settingsSection, setSettingsSection] = useState<SettingsSection>("model");
  const inTauri = isTauriRuntime();

  useEffect(() => {
    const unAnim = api.onPanelAnim(() => {
      setClosing(false);
      setDrawerOpen(false);
      setAnimKey((k) => k + 1);
      // The first opening of each day starts on Today.
      api.todayShouldOpen().then((open) => open && setTodayOpen(true)).catch(() => {});
    });
    const openToday = () => setTodayOpen(true);
    window.addEventListener("glimpse:open-today", openToday);
    return () => {
      unAnim.then((fn) => fn());
      window.removeEventListener("glimpse:open-today", openToday);
    };
  }, []);

  const closeToday = useCallback(() => setTodayOpen(false), []);
  const todaySettings = useCallback(() => {
    setTodayOpen(false);
    setSettingsSection("privacy");
    setTab("settings");
  }, [setTab]);

  const handleClose = useCallback(() => {
    setClosing(true);
    window.setTimeout(() => {
      setClosing(false);
      api.closePanel().catch(() => {});
    }, 120);
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (drawerOpen) {
        setDrawerOpen(false);
      } else if (!snap?.panel_pinned) {
        handleClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [handleClose, drawerOpen, snap?.panel_pinned]);

  const toggleTheme = async () => {
    const cfg = await api.getConfig();
    await api.saveConfig({
      ...cfg,
      api_key: null,
      theme: isDark ? "light" : "dark",
    });
  };

  const go = (t: PanelTab) => {
    if (t === "settings") setSettingsSection("model");
    setTab(t);
    setDrawerOpen(false);
  };

  const pinned = snap?.panel_pinned ?? false;

  const panelBody = (
    <div
      key={animKey}
      className={`relative ${inTauri ? "w-screen h-screen" : "w-full h-full"} flex flex-col win-acrylic-shell text-[var(--text-primary)] overflow-hidden ${
        closing ? "win-flyout-close" : "win-flyout-open"
      }`}
    >
      <header data-tauri-drag-region className="h-12 shrink-0 px-2 flex items-center justify-between gap-2 select-none">
        <div data-tauri-drag-region className="flex items-center gap-0.5 min-w-0">
          {tab === "chat" ? (
            <>
              <button type="button" title="菜单" onClick={() => setDrawerOpen(true)} className="ui-icon-btn !w-8 !h-8">
                <MenuIcon className="w-4 h-4" />
              </button>
              <button
                type="button"
                title="历史会话"
                onClick={() => setTab("history")}
                className="ui-icon-btn !w-8 !h-8"
              >
                <HistoryIcon className="w-4 h-4" />
              </button>
              {updateInfo?.newer && (
                <button
                  type="button"
                  title={`发现新版本 ${updateInfo.latest}，点击前往更新`}
                  onClick={() => {
                    setSettingsSection("lab");
                    setTab("settings");
                  }}
                  className="ui-icon-btn !w-8 !h-8 !text-[var(--accent)]"
                >
                  <ArrowUpIcon className="w-4 h-4" />
                </button>
              )}
            </>
          ) : (
            <button type="button" title="返回对话" onClick={() => setTab("chat")} className="ui-icon-btn !w-8 !h-8">
              <ChevronLeftIcon className="w-4 h-4" />
            </button>
          )}
          <span data-tauri-drag-region className="ml-0.5 text-[14px] font-semibold tracking-tight truncate">
            {VIEW_TITLE[tab]}
          </span>
        </div>

        <div className="flex items-center gap-0.5 shrink-0">
          {tab === "chat" && (
            <button
              type="button"
              aria-pressed={agentEnabled}
              disabled={streaming}
              title={agentEnabled ? "退出 Agents 模式" : "Agents 模式：让 Glimpse 读写文件、执行命令"}
              onClick={() => setAgentEnabled(!agentEnabled)}
              className={`h-7 px-2.5 mr-1 rounded-full flex items-center gap-1.5 text-[12px] transition-colors cursor-pointer disabled:opacity-50 disabled:cursor-default ${
                agentEnabled
                  ? "bg-[var(--accent)] text-white font-medium"
                  : "text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
              }`}
            >
              <AgentIcon className="w-3.5 h-3.5" />
              <span>Agents</span>
            </button>
          )}
          {tab === "chat" && (
            <button type="button" title="Today" onClick={() => setTodayOpen(true)} className="ui-icon-btn !w-8 !h-8">
              <TodayIcon className="w-4 h-4" />
            </button>
          )}
          {tab === "chat" && (
            <button type="button" title="新对话" onClick={startNewChat} className="ui-icon-btn !w-8 !h-8">
              <PlusIcon className="w-4 h-4" />
            </button>
          )}
          <button
            type="button"
            title={pinned ? "取消固定" : "固定面板，保持展开"}
            data-active={pinned}
            onClick={() => api.setPanelPinned(!pinned)}
            className={`ui-icon-btn !w-8 !h-8 ${pinned ? "bg-[var(--accent-soft)]" : ""}`}
          >
            <PinIcon className="w-4 h-4" />
          </button>
          <button type="button" title="收起 (Esc)" onClick={handleClose} className="ui-icon-btn !w-8 !h-8">
            <CloseIcon className="w-4 h-4" />
          </button>
        </div>
      </header>

      <main className="flex-1 min-h-0 overflow-hidden">
        {tab === "chat" && <ChatTab />}
        {tab === "life" && <LifeTab />}
        {tab === "history" && <HistoryTab />}
        {tab === "reminders" && <RemindersTab />}
        {tab === "memory" && <MemoryTab />}
        {tab === "settings" && <SettingsTab key={settingsSection} initialSection={settingsSection} />}
      </main>

      {todayOpen && (
        <TodayView
          onClose={closeToday}
          onOpenSettings={todaySettings}
          onOpenLife={() => {
            setTodayOpen(false);
            setTab("life");
          }}
        />
      )}

      {drawerOpen && (
        <div className="absolute inset-0 z-30 flex">
          <nav className="drawer-panel w-[236px] h-full flex flex-col border-r border-[var(--border-hairline)]">
            <div className="h-12 px-3 flex items-center justify-between shrink-0">
              <div className="flex items-center gap-2 min-w-0">
                <AssistantAvatar size={20} agent={agentEnabled ? "idle" : null} />
                <span className="text-[14px] font-semibold tracking-tight">Glimpse</span>
              </div>
              <button type="button" title="关闭菜单" onClick={() => setDrawerOpen(false)} className="ui-icon-btn">
                <CloseIcon className="w-3.5 h-3.5" />
              </button>
            </div>

            <div className="px-3 pb-3">
              <button
                type="button"
                onClick={() => {
                  startNewChat();
                  go("chat");
                }}
                className="ui-btn-primary w-full !h-8 flex items-center justify-center gap-1.5"
              >
                <PlusIcon className="w-3.5 h-3.5" />
                <span>新对话</span>
              </button>
            </div>

            <div className="flex-1 px-2 space-y-0.5">
              {NAV.map((n) => (
                <button
                  key={n.id}
                  type="button"
                  data-active={tab === n.id}
                  onClick={() => go(n.id)}
                  className="drawer-item"
                >
                  <span className="shrink-0">{n.icon}</span>
                  <span>{n.label}</span>
                </button>
              ))}
            </div>

            {snap && (
              <div className="px-2 py-2 border-t border-[var(--border-hairline)] space-y-0.5 text-[12px]">
                <button type="button" onClick={() => api.setMode(NEXT_MODE[snap.mode])} className="drawer-item justify-between">
                  <span className="text-[var(--text-secondary)]">运行模式</span>
                  <span className="text-[var(--text-primary)]">{MODE_LABEL[snap.mode]}</span>
                </button>
                <button
                  type="button"
                  onClick={() => api.setModelTier(snap.model_tier === "Light" ? "Deep" : "Light")}
                  className="drawer-item justify-between"
                >
                  <span className="text-[var(--text-secondary)]">模型档位</span>
                  <span className="text-[var(--text-primary)]">{snap.model_tier === "Light" ? "轻量" : "深度"}</span>
                </button>
                <button type="button" onClick={toggleTheme} className="drawer-item justify-between">
                  <span className="text-[var(--text-secondary)]">外观</span>
                  <span className="flex items-center gap-1.5 text-[var(--text-primary)]">
                    {isDark ? <MoonIcon className="w-3.5 h-3.5" /> : <SunIcon className="w-3.5 h-3.5" />}
                    {isDark ? "深色" : "浅色"}
                  </span>
                </button>
                <div className="px-2.5 pt-1.5 text-[10.5px] text-[var(--text-muted)]">
                  {perceptionLabel(snap)}
                  {snap.unread_async_count > 0 && ` · ${snap.unread_async_count} 个后台任务已完成`}
                </div>
              </div>
            )}
          </nav>
          <button
            type="button"
            aria-label="关闭菜单"
            onClick={() => setDrawerOpen(false)}
            className="drawer-scrim flex-1 h-full cursor-default"
          />
        </div>
      )}
    </div>
  );

  if (inTauri) return panelBody;

  return (
    <div
      className={`min-h-screen w-full flex flex-col items-center justify-center px-4 py-6 ${
        isDark ? "bg-[#09090b] text-[#f4f4f5]" : "bg-[#e9e9e7] text-[#18181b]"
      }`}
    >
      <div className="w-[420px] mb-2.5 flex items-center justify-between gap-2 text-[11px] text-[var(--text-muted)]">
        <span className="font-mono-num">420 × 620 面板预览</span>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => {
              setTodayOpen(false);
              setTab("chat");
            }}
            className={`hover:text-[var(--text-primary)] cursor-pointer ${!todayOpen && tab === "chat" ? "text-[var(--accent)] font-medium" : ""}`}
          >
            对话首页
          </button>
          <button
            type="button"
            onClick={() => {
              setTodayOpen(false);
              setTab("life");
            }}
            className={`hover:text-[var(--text-primary)] cursor-pointer ${!todayOpen && tab === "life" ? "text-[var(--accent)] font-medium" : ""}`}
          >
            随手记
          </button>
          <button
            type="button"
            onClick={() => setTodayOpen(true)}
            className={`hover:text-[var(--text-primary)] cursor-pointer ${todayOpen ? "text-[var(--accent)] font-medium" : ""}`}
          >
            Today
          </button>
          <button
            type="button"
            onClick={() => {
              simulateScanCare();
              setTodayOpen(false);
              setTab("life");
            }}
            className="hover:text-[var(--text-primary)] cursor-pointer"
          >
            + 模拟扫屏代办
          </button>
          <button
            type="button"
            onClick={() => togglePreviewUpdate()}
            className={`hover:text-[var(--text-primary)] cursor-pointer ${updateInfo?.newer ? "text-[var(--accent)]" : ""}`}
          >
            {updateInfo?.newer ? "关闭模拟更新" : "模拟更新"}
          </button>
          <button
            type="button"
            onClick={() => patchPreviewState({ theme: isDark ? "light" : "dark" })}
            className="hover:text-[var(--text-primary)] cursor-pointer"
          >
            {isDark ? "浅色" : "深色"}
          </button>
        </div>
      </div>
      <div className="relative w-[420px] h-[620px] rounded-[12px] border border-[var(--border-hairline)] shadow-[0_24px_64px_rgba(0,0,0,0.48)] overflow-hidden">
        {panelBody}
      </div>
    </div>
  );
}

export function PanelApp() {
  return (
    <PanelProvider>
      <PanelShell />
    </PanelProvider>
  );
}
