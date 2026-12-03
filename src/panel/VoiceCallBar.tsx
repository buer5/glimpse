import { useEffect, useState } from "react";
import { api } from "../shared/ipc";
import { isTauriRuntime } from "../shared/lifePreview";
import { CloseIcon, MicIcon } from "../shared/icons";
import type { VoiceDuplexEvent } from "../shared/types";
import { getV180State, patchV180State, subscribeV180State, type V180DemoState } from "../shared/v180Preview";
import { usePanelStore } from "./store";

const DUPLEX_TURNS = [
  "先帮我把今天剩下的日程按优先级排个顺序。",
  "那把第一个改成明天上午九点半，顺便附带提醒。",
  "顺便看下我刚才提到的那个报错原因是什么。",
];

export function VoiceCallBar() {
  const { sendMessage } = usePanelStore();
  const tauri = isTauriRuntime();
  const [v180, setV180] = useState<V180DemoState>(getV180State);
  const [liveDuplex, setLiveDuplex] = useState<VoiceDuplexEvent>({ active: false, phase: "idle", turns: 0 });
  const [secs, setSecs] = useState(0);

  useEffect(() => subscribeV180State(() => setV180(getV180State())), []);

  useEffect(() => {
    if (!tauri) return;
    const un = api.onVoiceDuplex((ev) => setLiveDuplex(ev));
    return () => {
      un.then((fn) => fn());
    };
  }, [tauri]);

  const active = tauri ? liveDuplex.active : v180.duplexActive;
  const phase = tauri ? liveDuplex.phase : v180.duplexPhase;
  const turns = tauri ? liveDuplex.turns : v180.duplexTurns;

  useEffect(() => {
    if (!active) return;
    setSecs(0);
    const id = window.setInterval(() => setSecs((s) => s + 1), 1000);
    return () => window.clearInterval(id);
  }, [active]);

  if (!active) return null;

  const mm = String(Math.floor(secs / 60)).padStart(2, "0");
  const ss = String(secs % 60).padStart(2, "0");

  const statusText =
    phase === "speaking"
      ? "正在流式朗读 · 可直接说话打断"
      : phase === "interrupted"
        ? "已打断 · 切回聆听"
        : "自由对讲 · 免唤醒聆听中";

  const triggerNextRound = () => {
    const idx = v180.duplexTurns % DUPLEX_TURNS.length;
    const nextTurn = v180.duplexTurns + 1;
    patchV180State({ duplexPhase: "speaking", duplexTurns: nextTurn });
    void sendMessage(DUPLEX_TURNS[idx], idx === 2);
  };

  return (
    <div className="mx-3 mt-2 px-3 py-1.5 rounded-[8px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] flex items-center justify-between gap-2 shrink-0">
      <div className="flex items-center gap-2 min-w-0">
        <MicIcon className="w-3.5 h-3.5 text-[var(--accent)] shrink-0" />
        <div className="min-w-0">
          <div className="text-[11.5px] font-medium text-[var(--text-primary)] truncate">{statusText}</div>
          <div className="text-[10.5px] font-mono-num text-[var(--text-muted)]">
            {mm}:{ss} · 第 {turns} 轮
          </div>
        </div>
      </div>

      <div className="flex items-center gap-1 shrink-0">
        {!tauri && (
          <button
            type="button"
            onClick={triggerNextRound}
            className="h-6 px-2 rounded-[5px] border border-[var(--border-hairline)] bg-[var(--bg-subtle)] text-[10.5px] text-[var(--text-primary)] hover:border-[var(--accent)] hover:text-[var(--accent)] cursor-pointer whitespace-nowrap"
          >
            模拟说话
          </button>
        )}
        <button
          type="button"
          onClick={() => {
            if (tauri) {
              api.voiceStopSpeaking().catch(() => {});
              api.voiceStart("assistant").catch(() => {});
            } else {
              patchV180State({ duplexPhase: "interrupted", bargeInSpeaking: false });
            }
          }}
          className="h-6 px-2 rounded-[5px] border border-[var(--border-hairline)] bg-[var(--bg-subtle)] text-[10.5px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer whitespace-nowrap"
        >
          打断
        </button>
        <button
          type="button"
          title="结束自由对讲"
          onClick={() => {
            if (tauri) {
              api.setVoiceDuplex(false).catch(() => {});
            } else {
              patchV180State({ duplexActive: false, duplexPhase: "listening" });
            }
          }}
          className="ui-icon-btn !w-6 !h-6 hover:!text-[var(--danger)]"
        >
          <CloseIcon className="w-3.5 h-3.5" />
        </button>
      </div>
    </div>
  );
}
