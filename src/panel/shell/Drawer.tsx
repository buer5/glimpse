import { useEffect, useRef, useState } from "react";
import {
  BookIcon,
  ClockIcon,
  DownloadIcon,
  EyeIcon,
  EyeOffIcon,
  MoonIcon,
  NoteIcon,
  PlusIcon,
  SearchIcon,
  SettingsIcon,
  SunIcon,
  TodayIcon,
} from "../../shared/icons";
import { api } from "../../shared/ipc";
import { MenuButton } from "../../shared/menu";
import type { PanelTab, SessionItem } from "../../shared/types";
import { IconButton } from "../../shared/ui";
import { MODE_HINT, MODE_LABEL, MODES } from "../status";
import { usePanelStore } from "../store";
import { useLayer } from "./frame";

const RECENT = 4;

/** The menu: where to go, the conversations of late, and at its foot what holds for Glimpse as a whole. */
export function Drawer({ onClose }: { onClose: () => void }) {
  const {
    snap,
    isDark,
    toggleTheme,
    activeSessionId,
    setTab,
    startNewChat,
    openSession,
    openSettings,
    setTodayOpen,
    setPaletteOpen,
    todayBriefCache,
    updateInfo,
  } = usePanelStore();
  const [recent, setRecent] = useState<SessionItem[]>([]);
  const panel = useRef<HTMLElement>(null);
  useLayer(onClose);

  useEffect(() => {
    api.listSessions(undefined, undefined, "user").then((list) => setRecent(list.slice(0, RECENT))).catch(() => {});
  }, []);
  useEffect(() => {
    const before = document.activeElement;
    panel.current?.focus();
    return () => {
      if (before instanceof HTMLElement) before.focus();
    };
  }, []);

  const then = (go: () => void) => () => {
    onClose();
    go();
  };
  const page = (tab: PanelTab) => then(() => setTab(tab));
  const weather = todayBriefCache?.weather;
  const done = snap?.unread_async_count ?? 0;

  return (
    <>
      <div className="panel-scrim" onClick={onClose} />
      <nav ref={panel} aria-label="菜单" tabIndex={-1} className="panel-menu">
        <button type="button" onClick={then(() => setPaletteOpen(true))} className="side-search !cursor-pointer">
          <SearchIcon className="w-4 h-4 shrink-0" />
          <span className="flex-1 text-left">搜索，或者直接问</span>
          <span className="font-mono-num text-caption">Ctrl K</span>
        </button>

        <div className="mt-1.5">
          <button
            type="button"
            title="Ctrl N"
            onClick={then(() => {
              startNewChat();
              setTab("chat");
            })}
            className="side-item"
          >
            <PlusIcon />
            新对话
          </button>
          <button type="button" onClick={then(() => setTodayOpen(true))} className="side-item">
            <TodayIcon />
            <span className="flex-1">Today</span>
            {weather && (
              <span className="text-ui text-[var(--text-muted)]">
                {weather.text} {Math.round(weather.temp)}°
              </span>
            )}
          </button>
          <button type="button" onClick={page("life")} className="side-item">
            <NoteIcon />
            随手记
          </button>
          <button type="button" onClick={page("schedule")} className="side-item">
            <ClockIcon />
            日程
          </button>
          <button type="button" onClick={page("memory")} className="side-item">
            <BookIcon />
            记忆本
          </button>
        </div>

        <div className="flex-1 min-h-0 mt-3 overflow-y-auto glass-scroll">
          <div className="flex items-baseline justify-between pr-3">
            <h2 className="side-title">最近对话</h2>
            <button type="button" onClick={page("history")} className="ui-link text-ui">
              {done > 0 ? `全部，${done} 个后台任务做完了` : "全部"}
            </button>
          </div>
          {recent.map((s) => (
            <button
              key={s.id}
              type="button"
              data-active={s.id === activeSessionId}
              onClick={then(() => openSession(s.id))}
              className="side-item !min-h-[34px] !py-1"
            >
              <span className="min-w-0 truncate">{s.title}</span>
            </button>
          ))}
        </div>

        <div className="mt-1.5">
          {snap && (
            <MenuButton
              label="运行模式"
              align="start"
              className="side-item"
              items={MODES.map((m) => ({
                label: MODE_LABEL[m],
                hint: MODE_HINT[m],
                checked: m === snap.mode,
                onPick: () => void api.setMode(m).catch(() => {}),
              }))}
            >
              {snap.mode === "PrivacyClosed" ? <EyeOffIcon /> : <EyeIcon />}
              <span className="flex-1">运行模式</span>
              <span className="text-ui text-[var(--text-muted)]">{MODE_LABEL[snap.mode]}</span>
            </MenuButton>
          )}
          {updateInfo?.newer && (
            <button type="button" onClick={then(() => openSettings("general"))} className="side-item !text-[var(--accent-text)]">
              <DownloadIcon className="!text-current" />
              更新到 {updateInfo.latest}
            </button>
          )}
          <div className="relative">
            <button type="button" onClick={then(() => openSettings("model"))} className="side-item">
              <SettingsIcon />
              设置
            </button>
            <IconButton
              label={isDark ? "换成浅色" : "换成深色"}
              size="sm"
              onClick={toggleTheme}
              className="!absolute right-[6px] top-[6px]"
            >
              {isDark ? <SunIcon /> : <MoonIcon />}
            </IconButton>
          </div>
        </div>
      </nav>
    </>
  );
}
