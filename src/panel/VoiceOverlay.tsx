import { useEffect, useRef, useState } from "react";
import { CloseIcon, MicIcon, SettingsIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import {
  ASR_MODELS,
  KWS_MODELS,
  VOICE_UTTERANCE_PRESETS,
  classifyVoiceUtterance,
  getVoiceState,
  resetVoiceLiveState,
  setVoiceLiveState,
  subscribeVoiceState,
  type VoiceDemoState,
} from "../shared/voiceCatalog";

export function VoiceOverlay({
  trigger,
  initialPreset = 0,
  onClose,
  onAutoSend,
  onOpenVoiceSettings,
}: {
  trigger: "wake" | "ptt";
  initialPreset?: number;
  onClose: () => void;
  onAutoSend: (text: string, routeInfo: ReturnType<typeof classifyVoiceUtterance>) => void;
  onOpenVoiceSettings: () => void;
}) {
  const [voice, setVoice] = useState<VoiceDemoState>(getVoiceState);
  const [presetIdx, setPresetIdx] = useState(initialPreset);
  const [streamLen, setStreamLen] = useState(0);
  const [phase, setPhase] = useState<"listening" | "transcribing" | "sending">("listening");
  const [sendPct, setSendPct] = useState(0);
  const [runNonce, setRunNonce] = useState(0);

  const onAutoSendRef = useRef(onAutoSend);
  onAutoSendRef.current = onAutoSend;

  useEffect(() => subscribeVoiceState(() => setVoice(getVoiceState())), []);

  useEffect(() => {
    setPresetIdx(initialPreset);
    setRunNonce((n) => n + 1);
  }, [initialPreset, trigger]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      resetVoiceLiveState();
      onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onClose]);

  const targetText = VOICE_UTTERANCE_PRESETS[presetIdx]?.text ?? VOICE_UTTERANCE_PRESETS[0].text;
  const routeInfo = classifyVoiceUtterance(targetText);
  const kws = KWS_MODELS.find((m) => m.id === voice.activeKwsId) ?? KWS_MODELS[1];
  const asr = ASR_MODELS.find((m) => m.id === voice.activeAsrId) ?? ASR_MODELS[1];
  const primaryPhrase = voice.wakePhrases.split(/[,，]/)[0]?.trim() || "嗨闪念";

  useEffect(() => {
    let cancelled = false;
    let sendTimer: number | null = null;
    let decodeTimer: number | null = null;

    setStreamLen(0);
    setPhase("listening");
    setSendPct(0);
    api.setVoiceVisualState("listening", `正在聆听「${primaryPhrase}」…`).catch(() => {});
    setVoiceLiveState({
      phase: "listening",
      source: trigger,
      transcript: "",
      routeLabel: routeInfo.label,
      autoSendPct: 0,
    });

    const streamTimer = window.setInterval(() => {
      if (cancelled) return;
      setStreamLen((prev) => {
        const next = Math.min(targetText.length, prev + 4);
        const slice = targetText.slice(0, next);
        setVoiceLiveState({
          phase: "listening",
          source: trigger,
          transcript: slice,
          routeLabel: routeInfo.label,
          autoSendPct: 0,
        });

        if (next >= targetText.length) {
          window.clearInterval(streamTimer);
          setPhase("transcribing");
          api.setVoiceVisualState("transcribing", "本地 ASR 解码中…").catch(() => {});
          setVoiceLiveState({
            phase: "transcribing",
            source: trigger,
            transcript: targetText,
            routeLabel: routeInfo.label,
            autoSendPct: 0,
          });

          decodeTimer = window.setTimeout(() => {
            if (cancelled) return;
            setPhase("sending");
            let pct = 10;
            setSendPct(pct);
            setVoiceLiveState({
              phase: "sending",
              source: trigger,
              transcript: targetText,
              routeLabel: routeInfo.label,
              autoSendPct: pct,
            });

            sendTimer = window.setInterval(() => {
              if (cancelled) return;
              pct = Math.min(100, pct + 18);
              setSendPct(pct);
              setVoiceLiveState({
                phase: "sending",
                source: trigger,
                transcript: targetText,
                routeLabel: routeInfo.label,
                autoSendPct: pct,
              });
              if (pct >= 100) {
                if (sendTimer) window.clearInterval(sendTimer);
                api.setVoiceVisualState("idle", null).catch(() => {});
                resetVoiceLiveState();
                onAutoSendRef.current(targetText, routeInfo);
              }
            }, 140);
          }, 320);
        }
        return next;
      });
    }, 34);

    return () => {
      cancelled = true;
      window.clearInterval(streamTimer);
      if (decodeTimer) window.clearTimeout(decodeTimer);
      if (sendTimer) window.clearInterval(sendTimer);
    };
  }, [targetText, trigger, runNonce, routeInfo.label]);

  const shownText = targetText.slice(0, streamLen);
  const bars = [0.35, 0.72, 0.95, 0.56, 0.84, 0.42, 0.68, 0.3];

  const handleCancel = () => {
    api.setVoiceVisualState("idle", null).catch(() => {});
    resetVoiceLiveState();
    onClose();
  };

  return (
    <div className="absolute inset-0 z-40 flex flex-col justify-end">
      <button
        type="button"
        aria-label="取消语音唤醒"
        onClick={handleCancel}
        className="drawer-scrim flex-1 w-full cursor-default"
      />
      <div
        role="dialog"
        aria-label="语音唤醒免手直发"
        className="today-drawer max-h-[82%] flex flex-col border-t border-[var(--border-hairline)] shadow-[0_-12px_36px_rgba(0,0,0,0.28)]"
      >
        <div className="h-11 px-3.5 shrink-0 border-b border-[var(--border-hairline)] flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <span className="w-6 h-6 rounded-[6px] bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center shrink-0">
              <MicIcon className="w-3.5 h-3.5" />
            </span>
            <div className="min-w-0">
              <div className="text-[12.5px] font-semibold text-[var(--text-primary)] truncate">
                {trigger === "wake" ? `离线唤醒 · 「${primaryPhrase}」` : `全局按住说话 · ${voice.pttHotkey}`}
              </div>
            </div>
          </div>
          <div className="flex items-center gap-1 shrink-0">
            <button
              type="button"
              onClick={() => {
                resetVoiceLiveState();
                onOpenVoiceSettings();
              }}
              title="语音与模型设置"
              className="ui-icon-btn !w-7 !h-7"
            >
              <SettingsIcon className="w-3.5 h-3.5" />
            </button>
            <button type="button" onClick={handleCancel} title="取消 (Esc)" className="ui-icon-btn !w-7 !h-7">
              <CloseIcon className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>

        <div className="p-3.5 space-y-3 overflow-y-auto glass-scroll">
          <div className="flex items-center justify-between gap-2 text-[11px] text-[var(--text-muted)]">
            <span className="truncate">
              {kws.name} → {asr.name}
            </span>
            <span className="font-mono-num shrink-0">免手直发 · 0 B 上传</span>
          </div>

          <div className="p-3 rounded-[8px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] space-y-2.5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-end gap-1 h-4" aria-hidden="true">
                {bars.map((h, i) => (
                  <span
                    key={i}
                    className="w-1 rounded-full bg-[var(--accent)] transition-all duration-150"
                    style={{
                      height:
                        phase !== "listening"
                          ? "4px"
                          : `${Math.max(4, Math.round(h * 16 * (((streamLen + i) % 3) * 0.25 + 0.55)))}px`,
                    }}
                  />
                ))}
              </div>
              <span className="font-mono-num text-[10.5px] text-[var(--text-muted)]">
                {phase === "listening"
                  ? "Silero VAD 拾音中…"
                  : phase === "transcribing"
                    ? `本地解码 ${asr.latency5sMs} ms…`
                    : "静音已检测 · 即将自动发送"}
              </span>
            </div>

            <div className="min-h-[42px] text-[13px] leading-relaxed text-[var(--text-primary)]">
              {shownText}
              {phase === "listening" && (
                <span className="inline-block w-1.5 h-3.5 ml-0.5 align-middle bg-[var(--accent)] animate-pulse" />
              )}
            </div>

            {phase === "sending" && (
              <div className="ui-meter">
                <span style={{ width: `${sendPct}%` }} />
              </div>
            )}

            <div className="pt-2 border-t border-[var(--border-hairline)] flex items-center justify-between gap-2 text-[11px]">
              <span className="text-[var(--accent)] truncate">{routeInfo.label}</span>
              <span className="font-mono-num text-[var(--text-muted)] shrink-0">
                {voice.voiceSafeGuard && routeInfo.requiresConfirm ? "护栏审批" : "静音自动发送"}
              </span>
            </div>
          </div>

          <div className="space-y-1.5">
            <div className="text-[11px] text-[var(--text-muted)]">切换模拟口述语句（切换后自动计时直发）</div>
            <div className="flex flex-wrap gap-1.5">
              {VOICE_UTTERANCE_PRESETS.map((p, idx) => (
                <button
                  key={p.label}
                  type="button"
                  data-active={presetIdx === idx}
                  onClick={() => {
                    setPresetIdx(idx);
                    setRunNonce((n) => n + 1);
                  }}
                  className="ui-chip text-[11px] h-6 px-2.5"
                >
                  {p.label}
                </button>
              ))}
            </div>
          </div>

          <div className="pt-1 flex items-center justify-between gap-2">
            <span className="text-[11px] text-[var(--text-muted)]">
              如需先修改再发，请使用输入框麦克风键
            </span>
            <button type="button" onClick={handleCancel} className="ui-btn h-8 px-3.5 text-[12px] shrink-0">
              取消 (Esc)
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
