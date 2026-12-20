import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { AssistantAvatar } from "../shared/AgentCloud";
import { api } from "../shared/ipc";
import { isTauriRuntime } from "../shared/lifePreview";
import {
  ArrowUpIcon,
  ClockIcon,
  BookIcon,
  CaptionsIcon,
  ChatIcon,
  ChevronLeftIcon,
  CloseIcon,
  ExpandIcon,
  HistoryIcon,
  MenuIcon,
  MicIcon,
  MoonIcon,
  NoteIcon,
  PinIcon,
  PlusIcon,
  SearchIcon,
  SettingsIcon,
  SunIcon,
  TodayIcon,
  VoiceWaveIcon,
  WeatherIcon,
} from "../shared/icons";
import type { FocusTimerState, PanelTab } from "../shared/types";
import { PreviewShowcase } from "./PreviewShowcase";
import { QuickPalette } from "./QuickPalette";
import { MODE_LABEL, NEXT_MODE, perceptionLabel } from "./status";
import { PanelProvider, usePanelStore } from "./store";
import { ChatTab } from "./tabs/ChatTab";
import { HistoryTab } from "./tabs/HistoryTab";
import { LifeTab } from "./tabs/LifeTab";
import { MemoryTab } from "./tabs/MemoryTab";
import { ScheduleTab } from "./tabs/ScheduleTab";
import { LiveTranscriptView } from "./LiveTranscriptView";
import { TodayView } from "./TodayView";
import { displayText } from "./tabs/agentUi";
import { speechText, useVoice } from "../shared/useVoice";
import { getV180State, patchV180State, subscribeV180State } from "../shared/v180Preview";

const NAV: { id: PanelTab; label: string; icon: ReactNode }[] = [
  { id: "chat", label: "对话", icon: <ChatIcon className="w-4 h-4" /> },
  { id: "life", label: "随手记", icon: <NoteIcon className="w-4 h-4" /> },
  { id: "schedule", label: "日程", icon: <TodayIcon className="w-4 h-4" /> },
  { id: "memory", label: "记忆本", icon: <BookIcon className="w-4 h-4" /> },
];

const VIEW_TITLE: Record<PanelTab, string> = {
  chat: "Glimpse",
  life: "随手记",
  history: "历史会话",
  schedule: "日程",
  memory: "记忆本",
  settings: "设置",
};

function FocusBadge({
  timer,
  onExtend,
  onStop,
}: {
  timer: FocusTimerState;
  onExtend: (minutes: number) => void;
  onStop: () => void;
}) {
  const [now, setNow] = useState(() => Date.now());
  const [open, setOpen] = useState(false);
  const wrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setNow(Date.now());
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [timer.ends_at]);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (!wrapRef.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [open]);

  const secs = Math.max(0, Math.ceil((timer.ends_at - now) / 1000));
  const totalSecs = Math.max(secs, timer.total_secs ?? 25 * 60);
  const pct = Math.min(100, Math.max(0, Math.round(((totalSecs - secs) / totalSecs) * 100)));
  const mm = String(Math.floor(secs / 60)).padStart(2, "0");
  const ss = String(secs % 60).padStart(2, "0");

  return (
    <div ref={wrapRef} className="relative shrink-0">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        title={`${timer.label} · 专注免打扰中（点击管理）`}
        className="h-7 px-2 mr-0.5 rounded-full border border-[var(--border-hairline)] text-[11px] font-mono-num text-[var(--accent)] hover:bg-[var(--bg-subtle)] flex items-center gap-1 cursor-pointer"
      >
        <ClockIcon className="w-3 h-3" />
        <span>
          {mm}:{ss}
        </span>
      </button>
      {open && (
        <div className="menu-pop absolute right-0 top-full mt-1.5 w-48 p-2.5 rounded-[8px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_8px_24px_rgba(0,0,0,0.22)] z-30 space-y-2">
          <div className="flex items-center justify-between gap-2 text-[11.5px]">
            <span className="font-medium text-[var(--text-primary)] truncate">{timer.label}</span>
            <span className="font-mono-num text-[var(--accent)] shrink-0">
              {mm}:{ss}
            </span>
          </div>
          <div className="ui-meter">
            <span style={{ width: `${pct}%` }} />
          </div>
          <div className="flex items-center justify-between gap-1.5 pt-0.5">
            <button
              type="button"
              onClick={() => {
                onExtend(5);
                setOpen(false);
              }}
              className="flex-1 h-6 rounded-[5px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[11px] text-[var(--text-primary)] hover:border-[var(--accent)] hover:text-[var(--accent)] cursor-pointer"
            >
              +5 分钟
            </button>
            <button
              type="button"
              onClick={() => {
                setOpen(false);
                onStop();
              }}
              className="flex-1 h-6 rounded-[5px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[11px] text-[var(--text-secondary)] hover:text-[var(--danger)] cursor-pointer"
            >
              结束专注
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

function PanelShell() {
  const {
    snap,
    isDark,
    tab,
    setTab,
    messages,
    streaming,
    streamError,
    startNewChat,
    sendMessage,
    agentEnabled,
    updateInfo,
    todayOpen,
    setTodayOpen,
    todayBriefCache,
    focusTimer,
    extendFocus,
    stopFocus,
    paletteOpen,
    setPaletteOpen,
    openSchedule,
    openSettings,
    activeSessionId,
  } = usePanelStore();
  const [animKey, setAnimKey] = useState(0);
  const [closing, setClosing] = useState(false);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [v180, setV180] = useState(getV180State);
  const [liveTranscriptOpen, setLiveTranscriptOpen] = useState(false);
  const [liveDuplexActive, setLiveDuplexActive] = useState(false);
  const [voiceMenuOpen, setVoiceMenuOpen] = useState(false);
  const voiceMenuRef = useRef<HTMLDivElement>(null);
  const inTauri = isTauriRuntime();

  useEffect(() => {
    if (!voiceMenuOpen) return;
    const onDown = (e: MouseEvent) => {
      if (!voiceMenuRef.current?.contains(e.target as Node)) setVoiceMenuOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [voiceMenuOpen]);

  useEffect(() => subscribeV180State(() => setV180(getV180State())), []);

  const transcriptShown = inTauri ? liveTranscriptOpen : v180.transcriptOpen;
  const duplexShown = inTauri ? liveDuplexActive : v180.duplexActive;

  // A question spoken while the panel is open lands in the conversation on screen, whatever tab
  // was showing, and its answer is read aloud.
  const voice = useVoice();
  const speakRef = useRef<"idle" | "sent" | "streaming">("idle");
  useEffect(() => {
    if (voice.phase !== "final" || voice.target !== "assistant" || voice.deliver !== "panel" || !voice.text) return;
    setTodayOpen(false);
    setTab("chat");
    speakRef.current = "sent";
    void sendMessage(voice.text, undefined, true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [voice.seq]);
  useEffect(() => {
    if (streamError) {
      speakRef.current = "idle";
      return;
    }
    if (streaming && speakRef.current === "sent") {
      speakRef.current = "streaming";
      return;
    }
    if (!streaming && speakRef.current === "streaming") {
      speakRef.current = "idle";
      const last = [...messages].reverse().find((m) => m.role === "assistant" && displayText(m.content));
      if (last) {
        api
          .voiceSpeak(speechText(displayText(last.content), 68))
          .then(() => {
            if (!duplexShown) return;
            const poll = window.setInterval(() => {
              api
                .voiceIsSpeaking()
                .then((on) => {
                  if (!on) {
                    window.clearInterval(poll);
                    api.voiceContinueDuplex().catch(() => {});
                  }
                })
                .catch(() => window.clearInterval(poll));
            }, 300);
          })
          .catch(() => {});
      } else if (duplexShown) {
        api.voiceContinueDuplex().catch(() => {});
      }
      return;
    }
    if (!streaming && speakRef.current === "sent") {
      const t = window.setTimeout(() => {
        if (speakRef.current === "sent") speakRef.current = "idle";
      }, 2500);
      return () => window.clearTimeout(t);
    }
  }, [streaming, messages, streamError]);

  useEffect(() => {
    const unAnim = api.onPanelAnim(() => {
      setClosing(false);
      setDrawerOpen(false);
      setAnimKey((k) => k + 1);
      // The first opening of each day starts on Today.
      api.todayShouldOpen().then((open) => open && setTodayOpen(true)).catch(() => {});
    });
    const openToday = () => setTodayOpen(true);
    const openPalette = () => setPaletteOpen(true);
    // The panel is open, so the request lands in this conversation (ChatTab sends it).
    const openVoice = () => {
      setTodayOpen(false);
      api.voiceStart("assistant").catch(() => {});
    };
    const cancelVoice = () => {
      api.voiceCancel().catch(() => {});
    };
    const openVoiceSettings = () => {
      setTodayOpen(false);
      openSettings("voice");
    };
    const openTranscript = () => {
      setTodayOpen(false);
      if (inTauri) setLiveTranscriptOpen(true);
      else patchV180State({ transcriptOpen: true });
    };
    const toggleDuplex = (e: Event) => {
      const detail = (e as CustomEvent<{ active?: boolean }>).detail;
      setTodayOpen(false);
      setTab("chat");
      if (inTauri) {
        const next = detail?.active ?? !liveDuplexActive;
        api.setVoiceDuplex(next).then(setLiveDuplexActive).catch(() => {});
      } else {
        const next = detail?.active ?? !getV180State().duplexActive;
        patchV180State({ duplexActive: next, duplexPhase: "listening" });
      }
    };
    const unOpenTranscript = api.onOpenTranscript(() => {
      setTodayOpen(false);
      setLiveTranscriptOpen(true);
    });
    const unNewChat = api.onNewChat(() => {
      setTodayOpen(false);
      setDrawerOpen(false);
      startNewChat();
      setTab("chat");
    });
    const unDuplex = api.onVoiceDuplex((ev) => setLiveDuplexActive(ev.active));
    window.addEventListener("glimpse:open-today", openToday);
    window.addEventListener("glimpse:open-palette", openPalette);
    window.addEventListener("glimpse:trigger-voice", openVoice);
    window.addEventListener("glimpse:cancel-voice", cancelVoice);
    window.addEventListener("glimpse:open-voice-settings", openVoiceSettings);
    window.addEventListener("glimpse:open-transcript", openTranscript);
    window.addEventListener("glimpse:toggle-duplex", toggleDuplex);
    return () => {
      unAnim.then((fn) => fn());
      unOpenTranscript.then((fn) => fn());
      unNewChat.then((fn) => fn());
      unDuplex.then((fn) => fn());
      window.removeEventListener("glimpse:open-today", openToday);
      window.removeEventListener("glimpse:open-palette", openPalette);
      window.removeEventListener("glimpse:trigger-voice", openVoice);
      window.removeEventListener("glimpse:cancel-voice", cancelVoice);
      window.removeEventListener("glimpse:open-voice-settings", openVoiceSettings);
      window.removeEventListener("glimpse:open-transcript", openTranscript);
      window.removeEventListener("glimpse:toggle-duplex", toggleDuplex);
    };
  }, [inTauri, liveDuplexActive, openSettings, setPaletteOpen, setTab, setTodayOpen, startNewChat]);

  const closeToday = useCallback(() => setTodayOpen(false), [setTodayOpen]);
  const todaySettings = useCallback(() => {
    setTodayOpen(false);
    openSettings("privacy");
  }, [openSettings, setTodayOpen]);

  const handleClose = useCallback(() => {
    setClosing(true);
    window.setTimeout(() => {
      setClosing(false);
      api.closePanel().catch(() => {});
    }, 120);
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "n") {
        e.preventDefault();
        setPaletteOpen(false);
        setDrawerOpen(false);
        setTodayOpen(false);
        startNewChat();
        setTab("chat");
        return;
      }
      if (e.key !== "Escape") return;
      if (paletteOpen) {
        setPaletteOpen(false);
      } else if (drawerOpen) {
        setDrawerOpen(false);
      } else if (tab !== "chat") {
        setTab("chat");
      } else if (!snap?.panel_pinned) {
        handleClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [handleClose, drawerOpen, paletteOpen, setPaletteOpen, setTab, setTodayOpen, snap?.panel_pinned, startNewChat, tab]);

  const toggleTheme = async () => {
    const cfg = await api.getConfig();
    await api.saveConfig({
      ...cfg,
      api_key: null,
      theme: isDark ? "light" : "dark",
    });
  };

  const go = (t: PanelTab) => {
    if (t === "settings") openSettings("model");
    else setTab(t);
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
      <header data-tauri-drag-region="deep" className="h-12 shrink-0 px-2 flex items-center justify-between gap-2 select-none">
        <div className="flex items-center gap-0.5 min-w-0 flex-1">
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
                  onClick={() => openSettings("lab")}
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
          {tab !== "chat" && (
            <span className="ml-0.5 text-[14px] font-semibold tracking-tight truncate">
              {VIEW_TITLE[tab]}
            </span>
          )}
        </div>

        <div className="flex items-center gap-0.5 shrink-0">
          {tab === "chat" && (
            <div ref={voiceMenuRef} className="relative shrink-0">
              <button
                type="button"
                title={duplexShown ? "语音工具 · 自由对讲进行中" : "语音工具（对讲 / 转录 / 设置）"}
                data-active={duplexShown || voiceMenuOpen}
                onClick={() => setVoiceMenuOpen((v) => !v)}
                className={`ui-icon-btn !w-8 !h-8 ${duplexShown ? "bg-[var(--accent-soft)] !text-[var(--accent)]" : ""}`}
              >
                <VoiceWaveIcon className="w-4 h-4" />
              </button>
              {voiceMenuOpen && (
                <div className="menu-pop absolute right-0 top-full mt-1.5 w-48 p-1 rounded-[8px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_8px_24px_rgba(0,0,0,0.22)] z-30 text-[12px]">
                  <button
                    type="button"
                    onClick={() => {
                      setVoiceMenuOpen(false);
                      if (inTauri) {
                        api.setVoiceDuplex(!liveDuplexActive).then(setLiveDuplexActive).catch(() => {});
                      } else {
                        patchV180State({ duplexActive: !v180.duplexActive, duplexPhase: "listening" });
                      }
                    }}
                    className="w-full h-8 px-2.5 rounded-[6px] hover:bg-[var(--bg-subtle)] flex items-center justify-between gap-2 cursor-pointer text-left"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <MicIcon className="w-3.5 h-3.5 text-[var(--accent)] shrink-0" />
                      <span className="truncate">{duplexShown ? "挂断自由对讲" : "自由语音对讲"}</span>
                    </span>
                    <span className="font-mono-num text-[10px] text-[var(--text-muted)] shrink-0">Alt+C</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setVoiceMenuOpen(false);
                      if (inTauri) setLiveTranscriptOpen(true);
                      else patchV180State({ transcriptOpen: true });
                    }}
                    className="w-full h-8 px-2.5 rounded-[6px] hover:bg-[var(--bg-subtle)] flex items-center justify-between gap-2 cursor-pointer text-left"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <CaptionsIcon className="w-3.5 h-3.5 text-[var(--text-secondary)] shrink-0" />
                      <span className="truncate">实时语音转录</span>
                    </span>
                    <span className="font-mono-num text-[10px] text-[var(--text-muted)] shrink-0">Alt+M</span>
                  </button>
                  <div className="my-1 mx-1.5 border-t border-[var(--border-hairline)]" />
                  <button
                    type="button"
                    onClick={() => {
                      setVoiceMenuOpen(false);
                      openSettings("voice");
                    }}
                    className="w-full h-8 px-2.5 rounded-[6px] hover:bg-[var(--bg-subtle)] flex items-center gap-2 cursor-pointer text-left"
                  >
                    <SettingsIcon className="w-3.5 h-3.5 text-[var(--text-secondary)] shrink-0" />
                    <span>语音设置</span>
                  </button>
                </div>
              )}
            </div>
          )}
          {tab === "chat" && focusTimer && (
            <FocusBadge timer={focusTimer} onExtend={extendFocus} onStop={stopFocus} />
          )}
          {tab === "chat" &&
            (todayBriefCache?.weather ? (
              <button
                type="button"
                title={`Today · ${todayBriefCache.weather.text} ${Math.round(todayBriefCache.weather.temp)}°`}
                onClick={() => setTodayOpen(true)}
                className="h-7 px-2 rounded-full flex items-center gap-1 text-[12px] font-mono-num text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] transition-colors cursor-pointer"
              >
                <WeatherIcon
                  code={todayBriefCache.weather.code}
                  day={todayBriefCache.weather.is_day}
                  className="w-3.5 h-3.5 text-[var(--accent)]"
                />
                <span>{Math.round(todayBriefCache.weather.temp)}°</span>
              </button>
            ) : (
              <button type="button" title="Today" onClick={() => setTodayOpen(true)} className="ui-icon-btn !w-8 !h-8">
                <TodayIcon className="w-4 h-4" />
              </button>
            ))}
          {tab === "chat" && messages.length > 0 && (
            <button type="button" title="新对话" onClick={startNewChat} className="ui-icon-btn !w-8 !h-8">
              <PlusIcon className="w-4 h-4" />
            </button>
          )}
          <button
            type="button"
            title="展开到大窗口"
            onClick={() => {
              api.openWorkspace(activeSessionId).catch(() => {});
              if (!pinned) handleClose();
            }}
            className="ui-icon-btn !w-8 !h-8"
          >
            <ExpandIcon className="w-4 h-4" />
          </button>
          <button
            type="button"
            title="打开大窗口设置"
            onClick={() => openSettings("model")}
            className="ui-icon-btn !w-8 !h-8"
          >
            <SettingsIcon className="w-4 h-4" />
          </button>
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

      <main className="flex-1 min-h-0 flex flex-col overflow-hidden">
        {tab === "chat" && <ChatTab />}
        {tab === "life" && <LifeTab />}
        {tab === "history" && <HistoryTab />}
        {tab === "schedule" && <ScheduleTab />}
        {tab === "memory" && <MemoryTab />}
      </main>

      {todayOpen && (
        <TodayView
          onClose={closeToday}
          onOpenSettings={todaySettings}
          onOpenLife={() => {
            setTodayOpen(false);
            setTab("life");
          }}
          onOpenSchedule={(view) => {
            setTodayOpen(false);
            openSchedule(view);
          }}
          onAskNews={(headline) => {
            setTodayOpen(false);
            setTab("chat");
            void sendMessage(`帮我联网查一下这条新闻的来龙去脉与重点：「${headline}」`, false);
          }}
          onAskTodayPlan={(summary) => {
            setTodayOpen(false);
            setTab("chat");
            void sendMessage(`结合今天安排（${summary}），帮我排个省心的先后顺序`, false);
          }}
        />
      )}

      {transcriptShown && (
        <LiveTranscriptView
          onClose={() => (inTauri ? setLiveTranscriptOpen(false) : patchV180State({ transcriptOpen: false }))}
        />
      )}

      {paletteOpen && <QuickPalette onClose={() => setPaletteOpen(false)} />}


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

            <div className="px-3 pb-2 space-y-1.5">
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
              <button
                type="button"
                onClick={() => {
                  setDrawerOpen(false);
                  setPaletteOpen(true);
                }}
                className="drawer-item justify-between border border-[var(--border-hairline)]"
              >
                <span className="flex items-center gap-2">
                  <SearchIcon className="w-3.5 h-3.5" />
                  <span>快速跳转</span>
                </span>
                <span className="font-mono-num text-[10px] text-[var(--text-muted)]">Ctrl+K</span>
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
              <button
                type="button"
                onClick={() => {
                  setDrawerOpen(false);
                  openSettings("model");
                }}
                className="drawer-item"
              >
                <span className="shrink-0"><SettingsIcon className="w-4 h-4" /></span>
                <span>设置（大窗口）</span>
              </button>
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
    <PreviewShowcase
      onOpenSettingsLab={() => {
        setTodayOpen(false);
        openSettings("lab");
      }}
      onOpenSettingsVoice={() => {
        setTodayOpen(false);
        openSettings("voice");
      }}
      onTriggerVoice={() => {
        setTodayOpen(false);
        api.voiceStart("assistant").catch(() => {});
      }}
    >
      {panelBody}
    </PreviewShowcase>
  );
}

export function PanelApp() {
  return (
    <PanelProvider>
      <PanelShell />
    </PanelProvider>
  );
}
