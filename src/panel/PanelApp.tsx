import { useCallback, useEffect, useMemo, useState } from "react";
import { api } from "../shared/ipc";
import { isTauriRuntime } from "../shared/lifePreview";
import { ChatView } from "./chat/ChatView";
import { HistoryPage } from "./pages/HistoryPage";
import { LifePage } from "./pages/LifePage";
import { MemoryPage } from "./pages/MemoryPage";
import { SchedulePage } from "./pages/SchedulePage";
import { TodayPage } from "./pages/TodayPage";
import { TranscriptPage } from "./pages/TranscriptPage";
import { PreviewShowcase } from "./PreviewShowcase";
import { QuickPalette } from "./QuickPalette";
import { Drawer } from "./shell/Drawer";
import { closeLayer, FrameProvider, type Frame } from "./shell/frame";
import { useSpokenAnswers } from "./shell/useSpokenAnswers";
import { useTranscript } from "./shell/useTranscript";
import { useVoiceTools } from "./shell/useVoiceTools";
import { PanelProvider, usePanelStore } from "./store";

const CLOSING_MS = 120;
/** A browser window this narrow shows the small window alone. */
const ALONE_BELOW = 460;

function PanelShell() {
  const {
    snap,
    tab,
    setTab,
    startNewChat,
    sendMessage,
    todayOpen,
    setTodayOpen,
    paletteOpen,
    setPaletteOpen,
    openSchedule,
    openSettings,
    activeSessionId,
  } = usePanelStore();
  /** Goes up each time the window opens, which draws it anew. */
  const [opened, setOpened] = useState(0);
  const [closing, setClosing] = useState(false);
  const [menu, setMenu] = useState(false);
  const { call, setTalking, transcript, showTranscript } = useVoiceTools();
  const heard = useTranscript(transcript);
  useSpokenAnswers(call.active);
  const pinned = snap?.panel_pinned ?? false;

  const close = useCallback(() => {
    setClosing(true);
    void api.closePanel().catch(() => {});
    window.setTimeout(() => setClosing(false), CLOSING_MS);
  }, []);
  const frame = useMemo<Frame>(
    () => ({
      close,
      expand: () => {
        void api.openWorkspace(activeSessionId).catch(() => {});
        if (!pinned) close();
      },
      call,
    }),
    [close, activeSessionId, pinned, call]
  );

  /** The conversation, with nothing over it. */
  const toChat = useCallback(() => {
    setTodayOpen(false);
    setPaletteOpen(false);
    setMenu(false);
    setTab("chat");
  }, [setPaletteOpen, setTab, setTodayOpen]);
  const newChat = useCallback(() => {
    toChat();
    startNewChat();
  }, [startNewChat, toChat]);

  useEffect(() => {
    const un = [
      api.onPanelAnim(() => {
        setClosing(false);
        setMenu(false);
        setOpened((n) => n + 1);
        // The first time each day it opens on the day.
        api.todayShouldOpen().then((yes) => yes && setTodayOpen(true)).catch(() => {});
      }),
      api.onNewChat(newChat),
    ];
    return () => un.forEach((p) => void p.then((fn) => fn()));
  }, [newChat, setTodayOpen]);

  // What other parts, and the preview around the window, ask for.
  useEffect(() => {
    const asks: Record<string, (e: Event) => void> = {
      "glimpse:open-today": () => setTodayOpen(true),
      "glimpse:open-palette": () => setPaletteOpen(true),
      "glimpse:trigger-voice": () => {
        setTodayOpen(false);
        void api.voiceStart("assistant").catch(() => {});
      },
      "glimpse:cancel-voice": () => void api.voiceCancel().catch(() => {}),
      "glimpse:open-voice-settings": () => {
        setTodayOpen(false);
        openSettings("voice");
      },
      "glimpse:open-transcript": () => {
        setTodayOpen(false);
        showTranscript(true);
      },
      "glimpse:toggle-duplex": (e) => {
        toChat();
        setTalking((e as CustomEvent<{ active?: boolean }>).detail?.active);
      },
    };
    const all = Object.entries(asks);
    for (const [name, run] of all) window.addEventListener(name, run);
    return () => {
      for (const [name, run] of all) window.removeEventListener(name, run);
    };
  }, [openSettings, setPaletteOpen, setTalking, setTodayOpen, showTranscript, toChat]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const key = e.key.toLowerCase();
      if ((e.ctrlKey || e.metaKey) && (key === "k" || key === "n")) {
        e.preventDefault();
        if (key === "n") newChat();
        else setPaletteOpen((open) => !open);
        return;
      }
      if (e.key !== "Escape" || closeLayer()) return;
      if (tab !== "chat") setTab("chat");
      else if (!pinned) close();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [close, newChat, pinned, setPaletteOpen, setTab, tab]);

  const closeToday = useCallback(() => setTodayOpen(false), [setTodayOpen]);

  const panel = (
    <FrameProvider value={frame}>
      <div key={opened} data-closing={closing} className="panel-window">
        {tab === "chat" && <ChatView onMenu={() => setMenu(true)} />}
        {tab === "life" && <LifePage />}
        {tab === "history" && <HistoryPage />}
        {tab === "schedule" && <SchedulePage />}
        {tab === "memory" && <MemoryPage />}

        {todayOpen && (
          <TodayPage
            onClose={closeToday}
            onOpenSettings={() => {
              closeToday();
              openSettings("privacy");
            }}
            onOpenLife={() => {
              closeToday();
              setTab("life");
            }}
            onOpenSchedule={(view) => {
              closeToday();
              openSchedule(view);
            }}
            onAskNews={(headline) => {
              toChat();
              void sendMessage(`帮我联网查一下这条新闻的来龙去脉与重点：「${headline}」`, false);
            }}
            onAskTodayPlan={(summary) => {
              toChat();
              void sendMessage(`结合今天安排（${summary}），帮我排个省心的先后顺序`, false);
            }}
          />
        )}
        {transcript && <TranscriptPage heard={heard} onClose={() => showTranscript(false)} />}
        {menu && <Drawer onClose={() => setMenu(false)} />}
        {paletteOpen && <QuickPalette onClose={() => setPaletteOpen(false)} />}
      </div>
    </FrameProvider>
  );

  if (isTauriRuntime() || window.innerWidth <= ALONE_BELOW) return panel;

  return (
    <PreviewShowcase
      onOpenSettingsLab={() => {
        closeToday();
        openSettings("general");
      }}
      onOpenSettingsVoice={() => {
        closeToday();
        openSettings("voice");
      }}
      onTriggerVoice={() => {
        closeToday();
        void api.voiceStart("assistant").catch(() => {});
      }}
    >
      {panel}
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
