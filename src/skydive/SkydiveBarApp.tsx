import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "../shared/ipc";
import { isTauriRuntime } from "../shared/lifePreview";
import { CloseIcon, MicIcon } from "../shared/icons";
import type { ControlRunSnapshot, ControlSafetyTier } from "../shared/types";
import { SkydiveDemo } from "./SkydiveDemo";
import { SkydiveOrbCanvas } from "./SkydiveOrbCanvas";

function SendArrowIcon({ className = "w-[13px] h-[13px]" }: { className?: string }) {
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
        const h = 2.8 + simWave * 8.5 * weights[i] * (0.35 + 0.65 * osc);
        el.style.height = `${Math.max(2.6, Math.min(10.5, h)).toFixed(1)}px`;
      }
      rafId = requestAnimationFrame(tick);
    };
    rafId = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(rafId);
  }, []);

  return (
    <span className="flex items-center gap-[3px] h-[14px] shrink-0 mr-1" aria-hidden="true">
      {[0, 1, 2, 3].map((i) => (
        <span
          key={i}
          ref={(el) => {
            barsRef.current[i] = el;
          }}
          className="w-[2.2px] h-[2.6px] rounded-full bg-[#e4e4e7]"
        />
      ))}
    </span>
  );
}

function StopCircleButton({
  title,
  onClick,
}: {
  title: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      title={title}
      onMouseDown={(e) => e.stopPropagation()}
      onClick={onClick}
      className="w-[21px] h-[21px] rounded-full bg-[#f4f4f5] hover:bg-white text-[#1c1c1e] flex items-center justify-center cursor-pointer shrink-0 transition-transform active:scale-90"
    >
      <span className="w-[7.5px] h-[7.5px] rounded-[1.8px] bg-[#1c1c1e]" />
    </button>
  );
}

export function SkydiveBarCanvas({
  snap,
  goalInput,
  recognizedText,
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
  recognizedText?: string;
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
        <div className="relative pt-1 pr-2 flex flex-col items-center">
          <button
            type="button"
            title="关闭 Skydive"
            onMouseDown={(e) => e.stopPropagation()}
            onClick={onClose}
            className="absolute top-1 right-1 z-20 w-[18px] h-[18px] rounded-full bg-[#3C3C3C] hover:bg-[#4E4E4E] border border-white/[0.1] text-[#E6E6E6] flex items-center justify-center cursor-pointer shadow-[0_2px_6px_rgba(0,0,0,0.45)] transition-transform active:scale-90"
          >
            <CloseIcon className="w-2.5 h-2.5" />
          </button>
          <div className="-mb-[19px] z-10 pointer-events-none">
            <SkydiveOrbCanvas size={92} detached={false} speaking={false} />
          </div>
          <div className="h-[34px] min-w-[104px] pl-[13px] pr-[6px] rounded-full bg-[#2e2e32] border border-white/[0.08] shadow-[0_10px_30px_rgba(0,0,0,0.34),inset_0_1px_0_rgba(255,255,255,0.06)] flex items-center justify-between gap-2 transition-all duration-200">
            <span className="text-[13px] font-medium tracking-[-0.01em] text-[#f4f4f5] whitespace-nowrap">Listening</span>
            <StopCircleButton title="停止监听" onClick={onStop} />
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
              className="w-[272px] h-[34px] pl-[15px] pr-[6px] rounded-full bg-[#2e2e32] hover:bg-[#35353a] border border-white/[0.08] shadow-[0_10px_30px_rgba(0,0,0,0.34),inset_0_1px_0_rgba(255,255,255,0.06)] flex items-center gap-2 transition-all duration-200"
            >
              <input
                aria-label="Talk or type"
                value={goalInput}
                onChange={(e) => onGoalInputChange(e.target.value)}
                placeholder={snap?.step ? "Working…" : "Talk or type"}
                className="flex-1 min-w-0 bg-transparent text-[13px] text-[#e4e4e7] placeholder:text-white/50 focus:outline-none"
              />
              {hasTypedText ? (
                <button
                  type="submit"
                  title="并行发送新指令"
                  onMouseDown={(e) => e.stopPropagation()}
                  onClick={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    onSubmit();
                  }}
                  className="w-[21px] h-[21px] rounded-full bg-[#f4f4f5] hover:bg-white text-[#1c1c1e] flex items-center justify-center cursor-pointer shrink-0 transition-transform active:scale-90"
                >
                  <SendArrowIcon className="w-[12px] h-[12px]" />
                </button>
              ) : (
                <LiveWaveform />
              )}
              <StopCircleButton title="停止运行 (Esc+Esc)" onClick={onStop} />
            </form>
            <button
              type="button"
              title="关闭 Skydive"
              onMouseDown={(e) => e.stopPropagation()}
              onClick={onClose}
              className="absolute -top-1.5 -right-1.5 w-[18px] h-[18px] rounded-full bg-[#3C3C3C] hover:bg-[#4E4E4E] border border-white/[0.1] text-[#E6E6E6] flex items-center justify-center cursor-pointer shadow-[0_2px_6px_rgba(0,0,0,0.45)] transition-transform active:scale-90"
            >
              <CloseIcon className="w-2.5 h-2.5" />
            </button>
          </div>
        </div>
      ) : (
        <div className="pt-2 pr-2 w-full flex justify-center">
          <div className="relative">
            <form
              onSubmit={(e) => {
                e.preventDefault();
                onSubmit();
              }}
              className="w-[264px] h-[34px] pl-[15px] pr-[8px] rounded-full bg-[#2e2e32] hover:bg-[#35353a] border border-white/[0.08] shadow-[0_10px_30px_rgba(0,0,0,0.34),inset_0_1px_0_rgba(255,255,255,0.06)] flex items-center gap-1.5 transition-all duration-200"
            >
              <input
                aria-label="Control computer"
                value={goalInput}
                onChange={(e) => onGoalInputChange(e.target.value)}
                placeholder={err || "Control computer"}
                className="flex-1 min-w-0 bg-transparent text-[13px] text-[#e4e4e7] placeholder:text-white/50 focus:outline-none"
              />
              {onToggleTier && (
                <button
                  type="button"
                  title={isGuide ? "Guide 模式：仅标注不操作（点击切换 Drive）" : "Drive 模式：护栏内自动接管（点击切换 Guide）"}
                  onMouseDown={(e) => e.stopPropagation()}
                  onClick={onToggleTier}
                  className={`h-[18px] px-1.5 rounded-full text-[10px] font-medium shrink-0 cursor-pointer transition-colors ${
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
                  onClick={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    onSubmit();
                  }}
                  className="w-[21px] h-[21px] rounded-full bg-[#f4f4f5] hover:bg-white text-[#1c1c1e] flex items-center justify-center cursor-pointer shrink-0 transition-transform active:scale-90"
                >
                  <SendArrowIcon className="w-[12px] h-[12px]" />
                </button>
              ) : (
                <button
                  type="button"
                  title="语音操控"
                  onMouseDown={(e) => e.stopPropagation()}
                  onClick={onToggleVoice}
                  className="w-6 h-6 rounded-full text-[#f4f4f5]/85 hover:text-white flex items-center justify-center cursor-pointer shrink-0 transition-colors"
                >
                  <MicIcon className="w-[14px] h-[14px]" />
                </button>
              )}
            </form>
            <button
              type="button"
              title="关闭"
              onMouseDown={(e) => e.stopPropagation()}
              onClick={onClose}
              className="absolute -top-1.5 -right-1.5 w-[18px] h-[18px] rounded-full bg-[#3C3C3C] hover:bg-[#4E4E4E] border border-white/[0.1] text-[#E6E6E6] flex items-center justify-center cursor-pointer shadow-[0_2px_6px_rgba(0,0,0,0.45)] transition-transform active:scale-90"
            >
              <CloseIcon className="w-2.5 h-2.5" />
            </button>
          </div>
        </div>
      )}

      {(recognizedText || err) && (
        <div
          className={`mt-1.5 max-w-[276px] px-3 py-1 rounded-full border text-[11.5px] leading-snug truncate shadow-[0_6px_18px_rgba(0,0,0,0.4)] ${
            err
              ? "bg-[#3a1f22] border-[#f87171]/35 text-[#fecaca]"
              : "bg-[#2e2e32] border-white/[0.1] text-[#f4f4f5]"
          }`}
          title={err || recognizedText}
        >
          {err || recognizedText}
        </div>
      )}

      {hasApproval && snap?.pending_approval && (
        <div className="mt-1.5 w-[272px] h-[36px] px-3 rounded-full bg-[#2e2e32] border border-white/[0.12] shadow-[0_6px_20px_rgba(0,0,0,0.45)] flex items-center justify-between gap-2">
          <span className="min-w-0 flex-1 truncate text-[11.5px] text-white">
            {snap.pending_approval.action}
          </span>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              onMouseDown={(e) => e.stopPropagation()}
              onClick={() => onApproval(false)}
              className="h-5 px-2.5 rounded-full bg-[#4A4A4E] hover:bg-[#5A5A5E] text-[11px] text-[#ECECEE] cursor-pointer"
            >
              拒绝
            </button>
            <button
              type="button"
              onMouseDown={(e) => e.stopPropagation()}
              onClick={() => onApproval(true)}
              className="h-5 px-2.5 rounded-full bg-[#f4f4f5] hover:bg-white text-[11px] font-medium text-[#1c1c1e] cursor-pointer"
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
  const [recognizedText, setRecognizedText] = useState("");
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
    const unVoice = api.onSkydiveVoice((ev) => {
      if (ev.phase === "error") {
        setErr(ev.text);
        return;
      }
      if (ev.text.trim()) {
        setRecognizedText(ev.text.trim());
      }
    });
    return () => {
      un.then((f) => f());
      unVoice.then((f) => f());
    };
  }, [inTauri]);

  const isListeningOnly = Boolean(snap?.voice_listening) && snap?.status !== "running" && snap?.status !== "waiting_approval";
  const hasApproval = snap?.status === "waiting_approval" && Boolean(snap.pending_approval);
  const hasSubline = Boolean(recognizedText || err);

  useEffect(() => {
    if (!inTauri) return;
    const extraH = (hasApproval ? 44 : 0) + (hasSubline ? 34 : 0);
    if (isListeningOnly) {
      void api.resizeSkydiveBar(hasSubline ? 280 : 148, 120 + extraH);
    } else {
      void api.resizeSkydiveBar(300, 52 + extraH);
    }
  }, [inTauri, isListeningOnly, hasApproval, hasSubline]);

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
    setRecognizedText("");
    setErr("");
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
        recognizedText={recognizedText}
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
