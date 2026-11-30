import { useEffect, useRef, useState } from "react";
import { startMicRecorder, type MicRecorderHandle } from "../shared/audioCapture";
import { CloseIcon, MicIcon, SettingsIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import { isTauriRuntime } from "../shared/lifePreview";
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
  const inTauri = isTauriRuntime();
  const [voice, setVoice] = useState<VoiceDemoState>(getVoiceState);
  const [presetIdx, setPresetIdx] = useState(initialPreset);
  const [streamLen, setStreamLen] = useState(0);
  const [phase, setPhase] = useState<"listening" | "transcribing" | "sending" | "error">("listening");
  const [sendPct, setSendPct] = useState(0);
  const [runNonce, setRunNonce] = useState(0);
  const [liveBars, setLiveBars] = useState<number[]>([0.25, 0.4, 0.3, 0.5, 0.35, 0.45, 0.25, 0.3]);
  const [errMsg, setErrMsg] = useState("");
  const [decodedText, setDecodedText] = useState("");

  const recorderRef = useRef<MicRecorderHandle | null>(null);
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
      recorderRef.current?.cancel();
      recorderRef.current = null;
      api.setVoiceVisualState("idle", null).catch(() => {});
      resetVoiceLiveState();
      onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onClose]);

  const kws = KWS_MODELS.find((m) => m.id === voice.activeKwsId) ?? KWS_MODELS[1];
  const asr = ASR_MODELS.find((m) => m.id === voice.activeAsrId) ?? ASR_MODELS[1];
  const primaryPhrase = voice.wakePhrases.split(/[,，]/)[0]?.trim() || "嗨闪念";

  const handleWavCaptured = async (wavBase64: string, cancelledFlag: () => boolean) => {
    if (cancelledFlag()) return;
    setPhase("transcribing");
    api.setVoiceVisualState("transcribing", "正在转写语音…").catch(() => {});
    setVoiceLiveState({
      phase: "transcribing",
      source: trigger,
      transcript: "",
      routeLabel: "本地 / 模型转写中",
      autoSendPct: 0,
    });
    try {
      const text = (await api.transcribeVoiceWav(wavBase64)).trim();
      if (cancelledFlag()) return;
      if (!text) {
        setErrMsg("未检测到有效语音内容，请重试");
        setPhase("error");
        api.setVoiceVisualState("idle", null).catch(() => {});
        resetVoiceLiveState();
        return;
      }
      setDecodedText(text);
      api.setVoiceVisualState("idle", null).catch(() => {});
      resetVoiceLiveState();
      onAutoSendRef.current(text, classifyVoiceUtterance(text));
    } catch (e) {
      if (cancelledFlag()) return;
      setErrMsg(String(e));
      setPhase("error");
      api.setVoiceVisualState("idle", null).catch(() => {});
      resetVoiceLiveState();
    }
  };

  // Real Tauri microphone capture + automatic silence cutoff
  useEffect(() => {
    if (!inTauri) return;
    let cancelled = false;
    setErrMsg("");
    setDecodedText("");
    setPhase("listening");
    api.setVoiceVisualState("listening", trigger === "wake" ? `正在聆听「${primaryPhrase}」…` : "按住说话 · 聆听中…").catch(() => {});
    setVoiceLiveState({
      phase: "listening",
      source: trigger,
      transcript: "",
      routeLabel: "说完静音后自动发送",
      autoSendPct: 0,
    });

    startMicRecorder({
      autoStopOnSilence: true,
      silenceMs: 1200,
      maxDurationMs: 25000,
      onLevels: (bars) => {
        if (!cancelled) setLiveBars(bars);
      },
      onAutoStop: (wav) => {
        recorderRef.current = null;
        void handleWavCaptured(wav, () => cancelled);
      },
    })
      .then((handle) => {
        if (cancelled) {
          handle.cancel();
          return;
        }
        recorderRef.current = handle;
      })
      .catch((e) => {
        if (cancelled) return;
        setErrMsg(String(e));
        setPhase("error");
        api.setVoiceVisualState("idle", null).catch(() => {});
        resetVoiceLiveState();
      });

    return () => {
      cancelled = true;
      recorderRef.current?.cancel();
      recorderRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [inTauri, trigger, runNonce]);

  // Browser preview showcase simulation (isolated from Tauri runtime)
  const targetText = VOICE_UTTERANCE_PRESETS[presetIdx]?.text ?? VOICE_UTTERANCE_PRESETS[0].text;
  const routeInfo = classifyVoiceUtterance(inTauri ? decodedText : targetText);

  useEffect(() => {
    if (inTauri) return;
    let cancelled = false;
    let sendTimer: number | null = null;
    let decodeTimer: number | null = null;

    setStreamLen(0);
    setPhase("listening");
    setSendPct(0);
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
  }, [inTauri, targetText, trigger, runNonce, routeInfo.label]);

  const handleCancel = () => {
    recorderRef.current?.cancel();
    recorderRef.current = null;
    api.setVoiceVisualState("idle", null).catch(() => {});
    resetVoiceLiveState();
    onClose();
  };

  const handleSendNow = async () => {
    const rec = recorderRef.current;
    if (!rec) return;
    recorderRef.current = null;
    const wav = await rec.stop();
    await handleWavCaptured(wav, () => false);
  };

  const shownText = inTauri ? decodedText : targetText.slice(0, streamLen);
  const demoBars = [0.35, 0.72, 0.95, 0.56, 0.84, 0.42, 0.68, 0.3];
  const bars = inTauri ? liveBars : demoBars;

  return (
    <div className="absolute inset-0 z-40 flex flex-col justify-end">
      <button
        type="button"
        aria-label="取消语音输入"
        onClick={handleCancel}
        className="drawer-scrim flex-1 w-full cursor-default"
      />
      <div
        role="dialog"
        aria-label="语音输入"
        className="today-drawer max-h-[82%] flex flex-col border-t border-[var(--border-hairline)] shadow-[0_-12px_36px_rgba(0,0,0,0.28)]"
      >
        <div className="h-11 px-3.5 shrink-0 border-b border-[var(--border-hairline)] flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <span className="w-6 h-6 rounded-[6px] bg-[var(--accent-soft)] text-[var(--accent)] flex items-center justify-center shrink-0">
              <MicIcon className="w-3.5 h-3.5" />
            </span>
            <div className="min-w-0">
              <div className="text-[12.5px] font-semibold text-[var(--text-primary)] truncate">
                {trigger === "wake" ? `离线唤醒 · 「${primaryPhrase}」` : `全局语音 · ${voice.pttHotkey}`}
              </div>
            </div>
          </div>
          <div className="flex items-center gap-1 shrink-0">
            <button
              type="button"
              onClick={() => {
                recorderRef.current?.cancel();
                recorderRef.current = null;
                api.setVoiceVisualState("idle", null).catch(() => {});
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
            <span className="font-mono-num shrink-0">说完静音自动发送</span>
          </div>

          <div className="p-3 rounded-[8px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] space-y-2.5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-end gap-1 h-4" aria-hidden="true">
                {bars.map((h, i) => (
                  <span
                    key={i}
                    className="w-1 rounded-full bg-[var(--accent)] transition-all duration-100"
                    style={{
                      height:
                        phase !== "listening"
                          ? "4px"
                          : inTauri
                            ? `${Math.max(4, Math.round(h * 16))}px`
                            : `${Math.max(4, Math.round(h * 16 * (((streamLen + i) % 3) * 0.25 + 0.55)))}px`,
                    }}
                  />
                ))}
              </div>
              <span className="font-mono-num text-[10.5px] text-[var(--text-muted)]">
                {phase === "listening"
                  ? "正在聆听 · 说完静音 1.2s 自动发送"
                  : phase === "transcribing"
                    ? "正在转写语音…"
                    : phase === "error"
                      ? "语音识别未完成"
                      : "静音已检测 · 即将自动发送"}
              </span>
            </div>

            {phase === "error" ? (
              <div className="text-[12.5px] leading-relaxed text-[var(--danger)]">{errMsg}</div>
            ) : (
              <div className="min-h-[38px] text-[13px] leading-relaxed text-[var(--text-primary)]">
                {shownText || (phase === "transcribing" ? "正在解码本地音频…" : "请开始说话…")}
              </div>
            )}

            {phase === "sending" && (
              <div className="ui-meter">
                <span style={{ width: `${sendPct}%` }} />
              </div>
            )}

            <div className="pt-2 border-t border-[var(--border-hairline)] flex items-center justify-between gap-2 text-[11px]">
              <span className="text-[var(--accent)] truncate">
                {inTauri ? "识别完成后将自动发送执行" : routeInfo.label}
              </span>
              <span className="font-mono-num text-[var(--text-muted)] shrink-0">
                {voice.voiceSafeGuard ? "护栏审批" : "静音自动发送"}
              </span>
            </div>
          </div>

          {!inTauri && (
            <div className="space-y-1.5">
              <div className="text-[11px] text-[var(--text-muted)]">切换口述语句（预览）</div>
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
          )}

          <div className="pt-1 flex items-center justify-between gap-2">
            <span className="text-[11px] text-[var(--text-muted)] truncate">
              如需先修改再发，请使用输入框麦克风键
            </span>
            <div className="flex items-center gap-1.5 shrink-0">
              {inTauri && phase === "error" && (
                <>
                  <button
                    type="button"
                    onClick={() => setRunNonce((n) => n + 1)}
                    className="ui-btn h-8 px-3 text-[12px]"
                  >
                    重试
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      handleCancel();
                      onOpenVoiceSettings();
                    }}
                    className="ui-btn-primary h-8 px-3 text-[12px]"
                  >
                    语音设置
                  </button>
                </>
              )}
              {inTauri && phase === "listening" && (
                <button type="button" onClick={() => void handleSendNow()} className="ui-btn-primary h-8 px-3 text-[12px]">
                  立刻发送
                </button>
              )}
              <button type="button" onClick={handleCancel} className="ui-btn h-8 px-3 text-[12px]">
                取消
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
