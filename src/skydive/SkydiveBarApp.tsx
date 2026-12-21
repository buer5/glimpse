import { useEffect, useId, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "../shared/ipc";
import { isTauriRuntime } from "../shared/lifePreview";
import { CloseIcon, MicIcon } from "../shared/icons";
import type { ControlRunSnapshot, ControlSafetyTier } from "../shared/types";
import { SkydiveDemo } from "./SkydiveDemo";

export function SkydiveCloudMascot({
  className = "w-[56px] h-[56px]",
  animate = true,
}: {
  className?: string;
  animate?: boolean;
}) {
  const uid = useId().replace(/:/g, "");
  const gradId = `skydive-body-${uid}`;
  const rimFilterId = `skydive-rim-${uid}`;
  const dropShadowId = `skydive-drop-${uid}`;

  return (
    <svg
      viewBox="0 0 100 100"
      className={`${className} overflow-visible`}
      aria-hidden="true"
    >
      <defs>
        <filter id={dropShadowId} x="-25%" y="-25%" width="150%" height="150%">
          <feDropShadow dx="0" dy="2.5" stdDeviation="3.2" floodColor="#000000" floodOpacity="0.34" />
        </filter>

        {/* Unified vertical sky-blue to periwinkle gradient across the entire cloud */}
        <linearGradient id={gradId} gradientUnits="userSpaceOnUse" x1="0" y1="8" x2="0" y2="92">
          <stop offset="0%" stopColor="#95C2DD" />
          <stop offset="52%" stopColor="#83AAD3" />
          <stop offset="100%" stopColor="#7190C6" />
        </linearGradient>

        {/* True inner-edge frosted milky-white glow computed from the union alpha of the 6 lobes */}
        <filter id={rimFilterId} x="-20%" y="-20%" width="140%" height="140%">
          <feColorMatrix
            in="SourceAlpha"
            type="matrix"
            values="0 0 0 0 1
                    0 0 0 0 1
                    0 0 0 0 1
                    0 0 0 -1 1"
            result="invAlpha"
          />
          <feGaussianBlur in="invAlpha" stdDeviation="5.6" result="blurredRim" />
          <feComponentTransfer in="blurredRim" result="boostedRim">
            <feFuncA type="gamma" amplitude="1.18" exponent="0.72" offset="0" />
          </feComponentTransfer>
          <feFlood floodColor="#EAF4FD" floodOpacity="1" result="rimColor" />
          <feComposite in="rimColor" in2="boostedRim" operator="in" result="coloredRim" />
          <feComposite in="coloredRim" in2="SourceAlpha" operator="in" result="innerRim" />
          <feMerge>
            <feMergeNode in="SourceGraphic" />
            <feMergeNode in="innerRim" />
          </feMerge>
        </filter>
      </defs>

      <g filter={`url(#${dropShadowId})`}>
        {/* 6 plump overlapping circular lobes with unified frosted rim */}
        <g
          filter={`url(#${rimFilterId})`}
          style={
            animate
              ? {
                  transformOrigin: "50px 50px",
                  animation: "skydive-cloud-breathe 3.4s ease-in-out infinite",
                }
              : undefined
          }
        >
          <circle cx="50" cy="50" r="30" fill={`url(#${gradId})`} />
          <circle cx="44.5" cy="26.0" r="20.4" fill={`url(#${gradId})`} />
          <circle cx="67.2" cy="32.0" r="19.2" fill={`url(#${gradId})`} />
          <circle cx="73.8" cy="54.0" r="18.8" fill={`url(#${gradId})`} />
          <circle cx="56.8" cy="73.2" r="19.6" fill={`url(#${gradId})`} />
          <circle cx="33.2" cy="67.8" r="19.6" fill={`url(#${gradId})`} />
          <circle cx="26.2" cy="45.8" r="19.2" fill={`url(#${gradId})`} />
        </g>

        {/* Chubby rounded boomerang cursor arrow pointing up-left */}
        <path
          d="M 37.6 44.8
             Q 35.2 35.8, 44.4 38.4
             L 60.4 43.5
             Q 68.4 46.2, 62.0 51.8
             Q 54.0 54.0, 53.8 61.2
             Q 51.2 69.8, 44.5 62.8
             Z"
          fill="#2F3A47"
        />
      </g>

      <style>{`
        @keyframes skydive-cloud-breathe {
          0%, 100% { transform: scale(1) rotate(0deg); }
          50% { transform: scale(1.03) rotate(2deg); }
        }
        @keyframes skydive-wave {
          0%, 100% { transform: scaleY(0.7); opacity: 0.72; }
          50% { transform: scaleY(1.35); opacity: 1; }
        }
      `}</style>
    </svg>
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
  const dim = size === "sm" ? "w-[24px] h-[24px]" : "w-[26px] h-[26px]";
  const sq = size === "sm" ? "w-[8.5px] h-[8.5px]" : "w-[9.5px] h-[9.5px]";
  return (
    <button
      type="button"
      title={title}
      onClick={onClick}
      className={`${dim} rounded-full bg-[#EBEBEB] hover:bg-white text-[#242424] flex items-center justify-center cursor-pointer shrink-0 transition-colors`}
    >
      <span className={`${sq} rounded-[2px] bg-[#242424]`} />
    </button>
  );
}

export function SkydiveBarCanvas({
  snap,
  goalInput,
  err,
  onGoalInputChange,
  onSubmit,
  onToggleVoice,
  onStop,
  onClose,
  onApproval,
  onMouseDown,
}: {
  snap: ControlRunSnapshot | null;
  goalInput: string;
  err?: string;
  onGoalInputChange: (val: string) => void;
  onSubmit: () => void;
  onToggleVoice: () => void;
  onStop: () => void;
  onClose: () => void;
  onApproval: (approved: boolean) => void;
  onMouseDown?: (e: React.MouseEvent) => void;
}) {
  const isListeningOnly = Boolean(snap?.voice_listening) && snap?.status !== "running" && snap?.status !== "waiting_approval";
  const isRunning = snap?.status === "running" || snap?.status === "waiting_approval" || snap?.status === "paused_takeover";
  const hasApproval = snap?.status === "waiting_approval" && Boolean(snap.pending_approval);

  return (
    <div onMouseDown={onMouseDown} className="w-full flex flex-col items-center justify-start select-none cursor-grab">
      {isListeningOnly ? (
        <div className="flex flex-col items-center pt-0.5">
          <div className="-mb-2.5 z-10 pointer-events-none">
            <SkydiveCloudMascot className="w-[56px] h-[56px]" />
          </div>
          <div className="h-[36px] pl-3.5 pr-1.5 rounded-full bg-[#363636] border border-white/[0.06] shadow-[0_6px_20px_rgba(0,0,0,0.45)] flex items-center gap-2.5">
            <span className="text-[13.5px] font-normal tracking-tight text-[#F2F2F2]">Listening</span>
            <StopCircleButton size="sm" title="停止监听" onClick={onStop} />
          </div>
        </div>
      ) : isRunning ? (
        <div className="pt-1.5 px-1.5 w-full flex flex-col items-center gap-1.5">
          <form
            onSubmit={(e) => {
              e.preventDefault();
              onSubmit();
            }}
            className="w-[252px] h-[38px] pl-4 pr-1.5 rounded-full bg-[#363636] border border-white/[0.06] shadow-[0_6px_20px_rgba(0,0,0,0.45)] flex items-center gap-2.5"
          >
            <input
              aria-label="Talk or type"
              value={goalInput}
              onChange={(e) => onGoalInputChange(e.target.value)}
              placeholder="Talk or type"
              className="flex-1 min-w-0 bg-transparent text-[13.5px] text-[#ECECEC] placeholder:text-[#CECECE] focus:outline-none"
            />
            <span className="flex items-center gap-[3px] shrink-0 mr-0.5" aria-hidden="true">
              <span
                className="w-[2px] h-[4px] rounded-full bg-[#E8E8E8]"
                style={{ animation: "skydive-wave 1.1s ease-in-out infinite 0s" }}
              />
              <span
                className="w-[2px] h-[6px] rounded-full bg-[#E8E8E8]"
                style={{ animation: "skydive-wave 1.1s ease-in-out infinite 0.16s" }}
              />
              <span
                className="w-[2px] h-[5px] rounded-full bg-[#E8E8E8]"
                style={{ animation: "skydive-wave 1.1s ease-in-out infinite 0.32s" }}
              />
              <span
                className="w-[2px] h-[4px] rounded-full bg-[#E8E8E8]"
                style={{ animation: "skydive-wave 1.1s ease-in-out infinite 0.48s" }}
              />
            </span>
            <StopCircleButton size="md" title="停止运行 (Esc+Esc)" onClick={onStop} />
          </form>
        </div>
      ) : (
        <div className="pt-2 pr-2 w-full flex justify-center">
          <div className="relative">
            <form
              onSubmit={(e) => {
                e.preventDefault();
                onSubmit();
              }}
              className="w-[252px] h-[38px] pl-4 pr-2.5 rounded-full bg-[#363636] border border-white/[0.06] shadow-[0_6px_20px_rgba(0,0,0,0.45)] flex items-center gap-2"
            >
              <input
                aria-label="Control computer"
                value={goalInput}
                onChange={(e) => onGoalInputChange(e.target.value)}
                placeholder={err || "Control computer"}
                className="flex-1 min-w-0 bg-transparent text-[13.5px] text-[#ECECEC] placeholder:text-[#CECECE] focus:outline-none"
              />
              <button
                type="button"
                title="语音操控"
                onClick={onToggleVoice}
                className="w-7 h-7 rounded-full text-[#C2C2C2] hover:text-white flex items-center justify-center cursor-pointer shrink-0 transition-colors"
              >
                <MicIcon className="w-[15px] h-[15px]" />
              </button>
            </form>
            <button
              type="button"
              title="关闭"
              onMouseDown={(e) => e.stopPropagation()}
              onClick={onClose}
              className="absolute -top-1.5 -right-1.5 w-[20px] h-[20px] rounded-full bg-[#3C3C3C] hover:bg-[#4E4E4E] border border-white/[0.08] text-[#E6E6E6] flex items-center justify-center cursor-pointer shadow-[0_2px_6px_rgba(0,0,0,0.45)]"
            >
              <CloseIcon className="w-2.5 h-2.5" />
            </button>
          </div>
        </div>
      )}

      {hasApproval && snap?.pending_approval && (
        <div className="mt-1.5 w-[252px] h-[38px] px-3.5 rounded-full bg-[#363636] border border-white/[0.08] shadow-[0_6px_20px_rgba(0,0,0,0.45)] flex items-center justify-between gap-2">
          <span className="min-w-0 flex-1 truncate text-[11.5px] text-[#ECECEC]">
            {snap.pending_approval.action}
          </span>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              onClick={() => onApproval(false)}
              className="h-6 px-2.5 rounded-full bg-[#3A3A3A] hover:bg-[#4A4A4A] text-[11px] text-[#E5E5E5] cursor-pointer"
            >
              拒绝
            </button>
            <button
              type="button"
              onClick={() => onApproval(true)}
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
      void api.resizeSkydiveBar(200, hasApproval ? 148 : 98);
    } else if (hasApproval) {
      void api.resizeSkydiveBar(312, 108);
    } else {
      void api.resizeSkydiveBar(312, 54);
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
        onGoalInputChange={setGoalInput}
        onSubmit={() => void handleSubmit()}
        onToggleVoice={() => void toggleVoice()}
        onStop={() => void handleStop()}
        onClose={() => void api.closeSkydiveMode()}
        onApproval={(ok) => void api.respondComputerUseApproval(ok)}
        onMouseDown={startDrag}
      />
    </div>
  );
}
