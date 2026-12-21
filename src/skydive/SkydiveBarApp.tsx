import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "../shared/ipc";
import { isTauriRuntime } from "../shared/lifePreview";
import { CloseIcon, MicIcon } from "../shared/icons";
import type { ControlRunSnapshot, ControlSafetyTier } from "../shared/types";
import { SkydiveDemo } from "./SkydiveDemo";
import { SkydiveOrbCanvas } from "./SkydiveOrbCanvas";

function SendArrowIcon({ className = "w-[15px] h-[15px]" }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" className={className} fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round">
      <path d="M8 12.5V3.5M4 7.5 8 3.5l4 4" />
    </svg>
  );
}

function LiveWaveform() {
  const barsRef = useRef<(HTMLSpanElement | null)[]>([]);
  useEffect(() => {
    let rafId = 0;
    const t0 = performance.now();
    const phases = [0.0, 1.3, 2.5, 3.7];
    const weights = [0.7, 1.0, 0.94, 0.68];
    const tick = (now: number) => {
      const t = (now - t0) / 1000;
      const simWave = 0.28 + 0.25 * Math.sin(t * 2.8) * Math.sin(t * 1.1 + 0.5);
      for (let i = 0; i < 4; i++) {
        const el = barsRef.current[i];
        if (!el) continue;
        const osc = 0.5 + 0.5 * Math.sin(t * (7.0 + i * 1.05) + phases[i]);
        const h = 3.5 + simWave * 12 * weights[i] * (0.35 + 0.65 * osc);
        el.style.height = `${Math.max(3.5, Math.min(15, h)).toFixed(1)}px`;
      }
      rafId = requestAnimationFrame(tick);
    };
    rafId = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(rafId);
  }, []);

  return (
    <span className="flex items-center gap-[3px] h-[18px] shrink-0 mr-0.5" aria-hidden="true">
      {[0, 1, 2, 3].map((i) => (
        <span
          key={i}
          ref={(el) => {
            barsRef.current[i] = el;
          }}
          className="w-[2.2px] h-[4px] rounded-full bg-[#ECECEE]"
        />
      ))}
    </span>
  );
}

function StopCircleButton({
  title,
  onClick,
  size = "md",
}: {
  title: string;
  onClick: () => void;
  size?: "sm" | "md";
}) {
  const dim = size === "sm" ? "w-[28px] h-[28px]" : "w-[28px] h-[28px]";
  const sq = size === "sm" ? "w-[9px] h-[9px]" : "w-[10px] h-[10px]";
  return (
    <button
      type="button"
      title={title}
      onMouseDown={(e) => e.stopPropagation()}
      onClick={onClick}
      className={`${dim} rounded-full bg-[#ECECEE] hover:bg-white text-[#202022] flex items-center justify-center cursor-pointer shrink-0 transition-transform active:scale-90`}
    >
      <span className={`${sq} rounded-[2.2px] bg-[#202022]`} />
    </button>
  );
}

export function SkydiveBarCanvas({
  snap,
  goalInput,
  err,
  tier = "guarded_auto",
  onGoalInputChange,
  onSubmit,
  onToggleVoice,
  onToggleTier,
  onStop,
  onClose,
  onApproval,
  onMouseDown,
}: {
  snap: ControlRunSnapshot | null;
  goalInput: string;
  err?: string;
  tier?: ControlSafetyTier;
  onGoalInputChange: (val: string) => void;
  onSubmit: () => void;
  onToggleVoice: () => void;
  onToggleTier?: () => void;
  onStop: () => void;
  onClose: () => void;
  onApproval: (approved: boolean) => void;
  onMouseDown?: (e: React.MouseEvent) => void;
}) {
  const isListeningOnly = Boolean(snap?.voice_listening) && snap?.status !== "running" && snap?.status !== "waiting_approval";
  const isRunning = snap?.status === "running" || snap?.status === "waiting_approval" || snap?.status === "paused_takeover";
  const hasApproval = snap?.status === "waiting_approval" && Boolean(snap.pending_approval);
  const isGuide = tier === "dry_run";
  const hasTypedText = goalInput.trim().length > 0;

  return (
    <div onMouseDown={onMouseDown} className="w-full flex flex-col items-center justify-start select-none cursor-grab">
      {isListeningOnly ? (
        <div className="relative pt-1.5 pr-2 flex flex-col items-center">
          <button
            type="button"
            title="关闭 Skydive"
            onMouseDown={(e) => e.stopPropagation()}
            onClick={onClose}
            className="absolute top-1 right-1 z-20 w-[20px] h-[20px] rounded-full bg-[#3C3C3C] hover:bg-[#4E4E4E] border border-white/[0.1] text-[#E6E6E6] flex items-center justify-center cursor-pointer shadow-[0_2px_6px_rgba(0,0,0,0.45)] transition-transform active:scale-90"
          >
            <CloseIcon className="w-2.5 h-2.5" />
          </button>
          <div className="-mb-9 z-10 pointer-events-none">
            <SkydiveOrbCanvas size={164} />
          </div>
          <div className="h-[40px] pl-4 pr-1.5 rounded-full bg-[#363636] border border-white/[0.075] shadow-[0_0_0_1px_rgba(0,0,0,0.28),0_6px_20px_rgba(0,0,0,0.28)] flex items-center gap-3 transition-all duration-200">
            <span className="text-[14.5px] font-medium tracking-[-0.01em] text-white">Listening</span>
            <StopCircleButton size="sm" title="停止监听" onClick={onStop} />
          </div>
        </div>
      ) : isRunning ? (
        <div className="pt-2 pr-2 w-full flex flex-col items-center gap-1.5">
          <div className="relative">
            <form
              onSubmit={(e) => {
                e.preventDefault();
                onSubmit();
              }}
              className="w-[288px] h-[44px] pl-4 pr-1.5 rounded-full bg-[#363636] hover:bg-[#3d3d40] border border-white/[0.075] shadow-[0_0_0_1px_rgba(0,0,0,0.28),0_6px_20px_rgba(0,0,0,0.28)] flex items-center gap-2.5 transition-all duration-200"
            >
              <input
                aria-label="Talk or type"
                value={goalInput}
                onChange={(e) => onGoalInputChange(e.target.value)}
                placeholder={snap?.step ? "Working…" : "Talk or type"}
                className="flex-1 min-w-0 bg-transparent text-[14.5px] text-white placeholder:text-[#D1D1D1] focus:outline-none"
              />
              {hasTypedText ? (
                <button
                  type="submit"
                  title="并行发送新指令"
                  onMouseDown={(e) => e.stopPropagation()}
                  className="w-7 h-7 rounded-full bg-[#ECECEE] hover:bg-white text-[#202022] flex items-center justify-center cursor-pointer shrink-0 transition-transform active:scale-90"
                >
                  <SendArrowIcon className="w-[14px] h-[14px]" />
                </button>
              ) : (
                <LiveWaveform />
              )}
              <StopCircleButton size="md" title="停止运行 (Esc+Esc)" onClick={onStop} />
            </form>
            <button
              type="button"
              title="关闭 Skydive"
              onMouseDown={(e) => e.stopPropagation()}
              onClick={onClose}
              className="absolute -top-1.5 -right-1.5 w-[20px] h-[20px] rounded-full bg-[#3C3C3C] hover:bg-[#4E4E4E] border border-white/[0.1] text-[#E6E6E6] flex items-center justify-center cursor-pointer shadow-[0_2px_6px_rgba(0,0,0,0.45)] transition-transform active:scale-90"
            >
              <CloseIcon className="w-2.5 h-2.5" />
            </button>
          </div>
        </div>
      ) : (
        <div className="pt-2.5 pr-2.5 w-full flex justify-center">
          <div className="relative">
            <form
              onSubmit={(e) => {
                e.preventDefault();
                onSubmit();
              }}
              className="w-[288px] h-[44px] pl-4 pr-2 rounded-full bg-[#363636] hover:bg-[#3d3d40] border border-white/[0.075] shadow-[0_0_0_1px_rgba(0,0,0,0.28),0_6px_20px_rgba(0,0,0,0.28)] flex items-center gap-1.5 transition-all duration-200"
            >
              <input
                aria-label="Control computer"
                value={goalInput}
                onChange={(e) => onGoalInputChange(e.target.value)}
                placeholder={err || "Control computer"}
                className="flex-1 min-w-0 bg-transparent text-[14.5px] text-white placeholder:text-[#D1D1D1] focus:outline-none"
              />
              {onToggleTier && (
                <button
                  type="button"
                  title={isGuide ? "Guide 模式：仅标注不操作（点击切换 Drive）" : "Drive 模式：护栏内自动接管（点击切换 Guide）"}
                  onMouseDown={(e) => e.stopPropagation()}
                  onClick={onToggleTier}
                  className={`h-5 px-1.5 rounded-full text-[10px] font-medium shrink-0 cursor-pointer transition-colors ${
                    isGuide
                      ? "bg-[#2563EB]/25 text-[#93C5FD]"
                      : "bg-white/10 text-[#D1D1D1] hover:text-white"
                  }`}
                >
                  {isGuide ? "Guide" : "Drive"}
                </button>
              )}
              {hasTypedText ? (
                <button
                  type="submit"
                  title="发送指令"
                  onMouseDown={(e) => e.stopPropagation()}
                  className="w-7 h-7 rounded-full bg-[#ECECEE] hover:bg-white text-[#202022] flex items-center justify-center cursor-pointer shrink-0 transition-transform active:scale-90"
                >
                  <SendArrowIcon className="w-[14px] h-[14px]" />
                </button>
              ) : (
                <button
                  type="button"
                  title="语音操控"
                  onMouseDown={(e) => e.stopPropagation()}
                  onClick={onToggleVoice}
                  className="w-7 h-7 rounded-full text-[#D1D1D1] hover:text-white flex items-center justify-center cursor-pointer shrink-0 transition-colors"
                >
                  <MicIcon className="w-[16px] h-[16px]" />
                </button>
              )}
            </form>
            <button
              type="button"
              title="关闭"
              onMouseDown={(e) => e.stopPropagation()}
              onClick={onClose}
              className="absolute -top-1.5 -right-1.5 w-[20px] h-[20px] rounded-full bg-[#3C3C3C] hover:bg-[#4E4E4E] border border-white/[0.1] text-[#E6E6E6] flex items-center justify-center cursor-pointer shadow-[0_2px_6px_rgba(0,0,0,0.45)] transition-transform active:scale-90"
            >
              <CloseIcon className="w-2.5 h-2.5" />
            </button>
          </div>
        </div>
      )}

      {hasApproval && snap?.pending_approval && (
        <div className="mt-1.5 w-[288px] h-[40px] px-3.5 rounded-full bg-[#363636] border border-white/[0.12] shadow-[0_6px_20px_rgba(0,0,0,0.45)] flex items-center justify-between gap-2">
          <span className="min-w-0 flex-1 truncate text-[11.5px] text-white">
            {snap.pending_approval.action}
          </span>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              onMouseDown={(e) => e.stopPropagation()}
              onClick={() => onApproval(false)}
              className="h-6 px-2.5 rounded-full bg-[#4A4A4E] hover:bg-[#5A5A5E] text-[11px] text-[#ECECEE] cursor-pointer"
            >
              拒绝
            </button>
            <button
              type="button"
              onMouseDown={(e) => e.stopPropagation()}
              onClick={() => onApproval(true)}
              className="h-6 px-2.5 rounded-full bg-[#ECECEE] hover:bg-white text-[11px] font-medium text-[#202022] cursor-pointer"
            >
              允许
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

export function SkydiveBarApp() {
  const inTauri = isTauriRuntime();
  const [snap, setSnap] = useState<ControlRunSnapshot | null>(null);
  const [tier, setTier] = useState<ControlSafetyTier>("guarded_auto");
  const [goalInput, setGoalInput] = useState("");
  const [err, setErr] = useState("");

  useEffect(() => {
    if (!inTauri) return;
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
  }, [inTauri]);

  const isListeningOnly = Boolean(snap?.voice_listening) && snap?.status !== "running" && snap?.status !== "waiting_approval";
  const hasApproval = snap?.status === "waiting_approval" && Boolean(snap.pending_approval);

  useEffect(() => {
    if (!inTauri) return;
    if (isListeningOnly) {
      void api.resizeSkydiveBar(220, hasApproval ? 256 : 206);
    } else if (hasApproval) {
      void api.resizeSkydiveBar(324, 118);
    } else {
      void api.resizeSkydiveBar(324, 62);
    }
  }, [inTauri, isListeningOnly, hasApproval]);

  if (!inTauri) {
    return <SkydiveDemo />;
  }

  const handleSubmit = async () => {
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

  const toggleTier = () => {
    const next: ControlSafetyTier = tier === "dry_run" ? "guarded_auto" : "dry_run";
    setTier(next);
    void api.setControlSafetyTier(next);
  };

  const handleStop = async () => {
    if (snap?.voice_listening) {
      try {
        await api.toggleControlVoice(false);
      } catch {
        // ignore
      }
    }
    if (snap?.status === "running" || snap?.status === "waiting_approval" || snap?.status === "paused_takeover") {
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
    <div className="w-full h-full">
      <SkydiveBarCanvas
        snap={snap}
        goalInput={goalInput}
        err={err}
        tier={tier}
        onGoalInputChange={setGoalInput}
        onSubmit={() => void handleSubmit()}
        onToggleVoice={() => void toggleVoice()}
        onToggleTier={toggleTier}
        onStop={() => void handleStop()}
        onClose={() => void api.closeSkydiveMode()}
        onApproval={(ok) => void api.respondComputerUseApproval(ok)}
        onMouseDown={startDrag}
      />
    </div>
  );
}
