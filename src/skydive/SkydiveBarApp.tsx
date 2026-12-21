import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "../shared/ipc";
import { CloseIcon, MicIcon } from "../shared/icons";
import type { ControlRunSnapshot, ControlSafetyTier } from "../shared/types";

function SkydiveCloudMascot() {
  return (
    <svg viewBox="0 0 64 52" className="w-12 h-10 drop-shadow-[0_4px_10px_rgba(0,0,0,0.32)]" aria-hidden="true">
      <path
        d="M32 4c3.9 0 7.3 2.3 8.8 5.6 3.5-1.1 7.4.3 9.4 3.4 2 3.1 1.7 7.1-.7 9.9 2.7 2.4 3.6 6.3 2.1 9.6-1.5 3.3-5 5.2-8.6 4.7-1.6 3.3-5 5.4-8.8 5.4-3.8 0-7.2-2.1-8.8-5.4-3.6.5-7.1-1.4-8.6-4.7-1.5-3.3-.6-7.2 2.1-9.6-2.4-2.8-2.7-6.8-.7-9.9 2-3.1 5.9-4.5 9.4-3.4C24.7 6.3 28.1 4 32 4Z"
        fill="#DCE8FA"
      />
      <path
        d="M32 9c2.9 0 5.5 1.7 6.7 4.2 2.7-.8 5.7.2 7.2 2.6 1.5 2.4 1.3 5.5-.5 7.6 2.1 1.9 2.8 4.8 1.6 7.4-1.2 2.6-3.9 4-6.7 3.6-1.2 2.5-3.9 4.1-6.8 4.1s-5.6-1.6-6.8-4.1c-2.8.4-5.5-1-6.7-3.6-1.2-2.6-.5-5.5 1.6-7.4-1.8-2.1-2-5.2-.5-7.6 1.5-2.4 4.5-3.4 7.2-2.6C26.5 10.7 29.1 9 32 9Z"
        fill="#B4CDF3"
      />
      <path
        d="M27.2 19.6 39.2 24.4c1 .4 1 1.8 0 2.2l-4.5 1.8-1.8 4.5c-.4 1-1.8 1-2.2 0l-4.8-12c-.4-1 .5-1.9 1.3-1.3Z"
        fill="#333942"
      />
    </svg>
  );
}

function StopCircleButton({ title, onClick }: { title: string; onClick: () => void }) {
  return (
    <button
      type="button"
      title={title}
      onClick={onClick}
      className="w-6 h-6 rounded-full bg-[#EAEAEA] hover:bg-white text-[#1E1E1E] flex items-center justify-center cursor-pointer shrink-0 transition-colors"
    >
      <span className="w-2.5 h-2.5 rounded-[2px] bg-[#1E1E1E]" />
    </button>
  );
}

export function SkydiveBarApp() {
  const [snap, setSnap] = useState<ControlRunSnapshot | null>(null);
  const [tier, setTier] = useState<ControlSafetyTier>("guarded_auto");
  const [goalInput, setGoalInput] = useState("");
  const [err, setErr] = useState("");

  useEffect(() => {
    api.getUseApiConfig().then((u) => setTier(u.safety_tier)).catch(() => {});
    api.getComputerUseStatus().then(setSnap).catch(() => {});
    const un = api.onComputerUse((s) => {
      setSnap(s);
      if (s.safety_tier) setTier(s.safety_tier);
      if (s.status === "completed" || s.status === "aborted_kill_switch" || s.status === "failed") {
        setGoalInput("");
      }
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  const isListeningOnly = Boolean(snap?.voice_listening) && snap?.status !== "running" && snap?.status !== "waiting_approval";
  const isRunning = snap?.status === "running" || snap?.status === "waiting_approval" || snap?.status === "paused_takeover";
  const hasApproval = snap?.status === "waiting_approval" && Boolean(snap.pending_approval);

  useEffect(() => {
    if (isListeningOnly) {
      void api.resizeSkydiveBar(200, hasApproval ? 142 : 94);
    } else if (hasApproval) {
      void api.resizeSkydiveBar(312, 108);
    } else {
      void api.resizeSkydiveBar(312, 54);
    }
  }, [isListeningOnly, hasApproval]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const g = goalInput.trim();
    if (!g) return;
    setErr("");
    try {
      const next = await api.startComputerUseWithTier(g, tier);
      setSnap(next);
      setGoalInput("");
    } catch (e2) {
      setErr(String(e2));
    }
  };

  const toggleVoice = async () => {
    setErr("");
    try {
      const active = await api.toggleControlVoice();
      setSnap((prev) => (prev ? { ...prev, voice_listening: active } : prev));
    } catch (e2) {
      setErr(String(e2));
    }
  };

  const handleStop = async () => {
    if (snap?.voice_listening) {
      try {
        await api.toggleControlVoice(false);
      } catch {
        // ignore
      }
    }
    if (isRunning) {
      await api.abortComputerUseTask().catch(() => {});
    }
    setSnap((prev) => (prev ? { ...prev, voice_listening: false } : prev));
  };

  const startDrag = (e: React.MouseEvent) => {
    const target = e.target as HTMLElement;
    if (target.closest("button, input")) return;
    void getCurrentWindow().startDragging();
  };

  return (
    <div onMouseDown={startDrag} className="w-full h-full flex flex-col items-center justify-start select-none cursor-grab">
      {isListeningOnly ? (
        <div className="flex flex-col items-center pt-1">
          <div className="-mb-1.5 z-10 pointer-events-none">
            <SkydiveCloudMascot />
          </div>
          <div className="h-[38px] px-3.5 rounded-full bg-[#2B2B2B] border border-white/10 shadow-[0_6px_18px_rgba(0,0,0,0.45)] flex items-center gap-3">
            <span className="text-[13px] font-medium tracking-tight text-[#ECECEC]">Listening</span>
            <StopCircleButton title="停止监听" onClick={() => void handleStop()} />
          </div>
        </div>
      ) : isRunning ? (
        <div className="pt-1.5 px-1.5 w-full flex flex-col items-center gap-1.5">
          <form
            onSubmit={(e) => void handleSubmit(e)}
            className="w-[296px] h-[42px] px-4 rounded-full bg-[#2B2B2B] border border-white/10 shadow-[0_6px_18px_rgba(0,0,0,0.45)] flex items-center gap-2.5"
          >
            <input
              aria-label="Talk or type"
              value={goalInput}
              onChange={(e) => setGoalInput(e.target.value)}
              placeholder="Talk or type"
              className="flex-1 min-w-0 bg-transparent text-[13px] text-[#ECECEC] placeholder:text-[#B4B4B4] focus:outline-none"
            />
            <span className="flex items-center gap-[3px] shrink-0" aria-hidden="true">
              <span className="w-[2.5px] h-1 rounded-full bg-[#D0D0D0] animate-pulse" />
              <span className="w-[2.5px] h-2 rounded-full bg-[#D0D0D0] animate-pulse" />
              <span className="w-[2.5px] h-1.5 rounded-full bg-[#D0D0D0] animate-pulse" />
              <span className="w-[2.5px] h-1 rounded-full bg-[#D0D0D0] animate-pulse" />
            </span>
            <StopCircleButton title="停止运行 (Esc+Esc)" onClick={() => void handleStop()} />
          </form>
        </div>
      ) : (
        <div className="pt-2 pr-2 w-full flex justify-center">
          <div className="relative">
            <form
              onSubmit={(e) => void handleSubmit(e)}
              className="w-[290px] h-[40px] pl-4 pr-3 rounded-full bg-[#2B2B2B] border border-white/10 shadow-[0_6px_18px_rgba(0,0,0,0.45)] flex items-center gap-2"
            >
              <input
                aria-label="Control computer"
                value={goalInput}
                onChange={(e) => setGoalInput(e.target.value)}
                placeholder={err ? err : "Control computer"}
                className="flex-1 min-w-0 bg-transparent text-[13px] text-[#ECECEC] placeholder:text-[#B4B4B4] focus:outline-none"
              />
              <button
                type="button"
                title="语音操控"
                onClick={() => void toggleVoice()}
                className="w-7 h-7 rounded-full text-[#B4B4B4] hover:text-white flex items-center justify-center cursor-pointer shrink-0 transition-colors"
              >
                <MicIcon className="w-4 h-4" />
              </button>
            </form>
            <button
              type="button"
              title="关闭"
              onClick={() => void api.closeSkydiveMode()}
              className="absolute -top-1.5 -right-1.5 w-5 h-5 rounded-full bg-[#3A3A3A] hover:bg-[#4C4C4C] border border-white/15 text-[#E5E5E5] flex items-center justify-center cursor-pointer shadow-sm"
            >
              <CloseIcon className="w-2.5 h-2.5" />
            </button>
          </div>
        </div>
      )}

      {hasApproval && snap?.pending_approval && (
        <div className="mt-1.5 w-[296px] h-[42px] px-3.5 rounded-full bg-[#2B2B2B] border border-white/15 shadow-[0_6px_18px_rgba(0,0,0,0.45)] flex items-center justify-between gap-2">
          <span className="min-w-0 flex-1 truncate text-[11.5px] text-[#ECECEC]">
            {snap.pending_approval.action}
          </span>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              onClick={() => void api.respondComputerUseApproval(false)}
              className="h-6 px-2.5 rounded-full bg-[#3A3A3A] hover:bg-[#4A4A4A] text-[11px] text-[#E5E5E5] cursor-pointer"
            >
              拒绝
            </button>
            <button
              type="button"
              onClick={() => void api.respondComputerUseApproval(true)}
              className="h-6 px-2.5 rounded-full bg-[#EAEAEA] hover:bg-white text-[11px] font-medium text-[#1E1E1E] cursor-pointer"
            >
              允许
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
