import { useEffect, useState } from "react";
import { MicIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { isTauriRuntime } from "../../shared/lifePreview";
import type { VoiceDuplexEvent } from "../../shared/types";
import { getV180State, patchV180State } from "../../shared/v180Preview";
import { usePanelStore } from "../store";

const PHASE: Partial<Record<VoiceDuplexEvent["phase"], string>> = {
  speaking: "在说，直接开口就能打断",
  interrupted: "已打断，继续听你说",
};

/** What is said in the preview, where there is no microphone. */
const LINES = ["先帮我把今天剩下的日程按优先级排个顺序。", "那把第一个改成明天上午九点半，顺便附带提醒。", "顺便看下我刚才提到的那个报错原因是什么。"];

/** The live voice conversation: how it stands, and the way out of it. */
export function CallNote({ call }: { call: VoiceDuplexEvent }) {
  const { sendMessage } = usePanelStore();
  const live = isTauriRuntime();
  const [secs, setSecs] = useState(0);
  useEffect(() => {
    const id = window.setInterval(() => setSecs((s) => s + 1), 1000);
    return () => window.clearInterval(id);
  }, []);
  const interrupt = () => {
    if (live) {
      void api.voiceStopSpeaking().catch(() => {});
      void api.voiceStart("assistant").catch(() => {});
    } else patchV180State({ duplexPhase: "interrupted", bargeInSpeaking: false });
  };
  const hangUp = () => {
    if (live) void api.setVoiceDuplex(false).catch(() => {});
    else patchV180State({ duplexActive: false, duplexPhase: "listening" });
  };
  const speak = () => {
    const { duplexTurns } = getV180State();
    patchV180State({ duplexPhase: "speaking", duplexTurns: duplexTurns + 1 });
    void sendMessage(LINES[duplexTurns % LINES.length], duplexTurns % LINES.length === 2);
  };
  return (
    <div className="panel-note">
      <MicIcon className="w-4 h-4 shrink-0 text-[var(--accent-text)]" />
      <span className="min-w-0 flex-1 truncate">
        {PHASE[call.phase] ?? "在听，直接说就行"}
        <span className="pl-2 font-mono-num text-[var(--text-muted)]">
          {String(Math.floor(secs / 60)).padStart(2, "0")}:{String(secs % 60).padStart(2, "0")}
        </span>
      </span>
      {!live && (
        <button type="button" onClick={speak} className="ui-pill">
          模拟说话
        </button>
      )}
      {call.phase === "speaking" && (
        <button type="button" onClick={interrupt} className="ui-pill">
          打断
        </button>
      )}
      <button type="button" title={`说了 ${call.turns} 轮`} onClick={hangUp} className="ui-pill">
        结束
      </button>
    </div>
  );
}
