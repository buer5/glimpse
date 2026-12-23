import { useCallback, useEffect, useState } from "react";
import { MicIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { VoiceDuplexEvent } from "../../shared/types";

const PHASE: Partial<Record<VoiceDuplexEvent["phase"], string>> = {
  speaking: "正在朗读，直接说话就能打断",
  interrupted: "已打断，继续听你说",
};

/** The live voice conversation: whether one is on, and a way to start or end it. */
export function useDuplex() {
  const [duplex, setDuplex] = useState<VoiceDuplexEvent>({ active: false, phase: "idle", turns: 0 });
  useEffect(() => {
    const un = api.onVoiceDuplex(setDuplex);
    return () => {
      un.then((fn) => fn());
    };
  }, []);
  const toggle = useCallback(() => {
    void api.setVoiceDuplex(!duplex.active).catch(() => {});
  }, [duplex.active]);
  return { duplex, toggle };
}

/** The strip under the top bar while a live voice conversation runs. */
export function DuplexBar({ duplex }: { duplex: VoiceDuplexEvent }) {
  const [secs, setSecs] = useState(0);
  useEffect(() => {
    const id = window.setInterval(() => setSecs((s) => s + 1), 1000);
    return () => window.clearInterval(id);
  }, []);
  return (
    <div className="ui-panel panel-bar mx-2 mb-2 gap-3 text-ui">
      <MicIcon className="w-4 h-4 shrink-0 text-[var(--accent-text)]" />
      <span className="min-w-0 truncate font-semibold">{PHASE[duplex.phase] ?? "在听，直接说就行"}</span>
      <span className="shrink-0 font-mono-num text-[var(--text-muted)]">
        {String(Math.floor(secs / 60)).padStart(2, "0")}:{String(secs % 60).padStart(2, "0")} · 第 {duplex.turns} 轮
      </span>
      <span className="flex-1" />
      <button
        type="button"
        onClick={() => {
          api.voiceStopSpeaking().catch(() => {});
          api.voiceStart("assistant").catch(() => {});
        }}
        className="ui-btn"
      >
        打断
      </button>
      <button type="button" onClick={() => void api.setVoiceDuplex(false).catch(() => {})} className="ui-btn">
        结束语音对话
      </button>
    </div>
  );
}
