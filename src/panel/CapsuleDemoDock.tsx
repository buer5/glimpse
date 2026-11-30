import { useEffect, useState } from "react";
import { MorphOrb } from "../shared/AgentCloud";
import { CloseIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import {
  ASR_MODELS,
  KWS_MODELS,
  getVoiceLiveState,
  getVoiceState,
  subscribeVoiceLiveState,
  subscribeVoiceState,
  type VoiceDemoState,
  type VoiceLiveState,
} from "../shared/voiceCatalog";
import { usePanelStore } from "./store";

export function CapsuleDemoDock({
  onTriggerWake,
  onTriggerDictation,
}: {
  onTriggerWake: () => void;
  onTriggerDictation: () => void;
}) {
  const { snap, isDark, agentEnabled } = usePanelStore();
  const [live, setLive] = useState<VoiceLiveState>(getVoiceLiveState);
  const [voice, setVoice] = useState<VoiceDemoState>(getVoiceState);

  useEffect(() => subscribeVoiceLiveState(() => setLive(getVoiceLiveState())), []);
  useEffect(() => subscribeVoiceState(() => setVoice(getVoiceState())), []);

  const isVoiceWave = live.phase === "listening" || live.phase === "sending" || live.phase === "dictating";
  const isTranscribing = live.phase === "transcribing";

  const visual = snap?.visual_state ?? "Idle";
  const mood = isVoiceWave
    ? "listen"
    : isTranscribing
      ? "transcribe"
      : visual === "Scanning"
        ? "scan"
        : visual === "UnreadResult"
          ? "unread"
          : visual === "Chatting"
            ? "chat"
            : visual === "PrivacyClosed"
              ? "closed"
              : visual === "Sleep"
                ? "sleep"
                : "idle";

  const agentState =
    !agentEnabled && snap?.agent_status === "Off"
      ? null
      : snap?.agent_status === "Running"
        ? "run"
        : snap?.agent_status === "WaitingApproval"
          ? "wait"
          : agentEnabled
            ? "idle"
            : null;

  const primaryPhrase = voice.wakePhrases.split(/[,，]/)[0]?.trim() || "嗨闪念";
  const activeKws = KWS_MODELS.find((m) => m.id === voice.activeKwsId) ?? KWS_MODELS[1];
  const activeAsr = ASR_MODELS.find((m) => m.id === voice.activeAsrId) ?? ASR_MODELS[1];

  let sideCaption = snap?.hook_phrase ?? "";
  if (live.phase === "listening" || live.phase === "sending") {
    sideCaption = live.transcript || `正在聆听「${primaryPhrase}」…`;
  } else if (live.phase === "transcribing") {
    sideCaption = "本地 ASR 解码中…";
  } else if (live.phase === "dictating") {
    sideCaption = live.transcript ? `听写：${live.transcript}` : "正在听写到输入框…";
  } else if (voice.meetingPausedSim && voice.autoPauseInMeeting) {
    sideCaption = "会议检测 · 已暂停";
  } else if (voice.wakeEnabled) {
    sideCaption = `待命 · 「${primaryPhrase}」`;
  }

  return (
    <div className="w-[420px] xl:w-[268px] flex flex-col">
      <div className="h-[27px] pb-1.5 flex items-center justify-between gap-2 text-[11px] text-[var(--text-muted)]">
        <span className="font-mono-num truncate">悬浮球窗口</span>
        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={() => api.previewCapsuleState("Idle", null)}
            className={`hover:text-[var(--text-primary)] cursor-pointer ${
              !isVoiceWave && visual === "Idle" ? "text-[var(--accent)] font-medium" : ""
            }`}
          >
            待机
          </button>
          <button
            type="button"
            onClick={() => api.previewCapsuleState("Scanning", "分析当前屏幕")}
            className={`hover:text-[var(--text-primary)] cursor-pointer ${
              !isVoiceWave && visual === "Scanning" ? "text-[var(--accent)] font-medium" : ""
            }`}
          >
            扫屏
          </button>
          <button
            type="button"
            onClick={() => api.previewCapsuleState("PrivacyClosed", null)}
            className={`hover:text-[var(--text-primary)] cursor-pointer ${
              !isVoiceWave && visual === "PrivacyClosed" ? "text-[var(--accent)] font-medium" : ""
            }`}
          >
            闭眼
          </button>
          <button
            type="button"
            onClick={onTriggerWake}
            className={`hover:text-[var(--text-primary)] cursor-pointer ${
              isVoiceWave && live.source !== "composer" ? "text-[var(--accent)] font-medium" : ""
            }`}
          >
            唤醒
          </button>
        </div>
      </div>

      <div
        className={`relative w-[420px] xl:w-[268px] h-[136px] xl:h-[620px] rounded-[12px] border border-[var(--border-hairline)] overflow-hidden ${
          isDark ? "bg-[#121215]" : "bg-[#dcdcd9]"
        }`}
      >
        <div className="hidden xl:flex flex-col gap-3 p-3.5 text-[11px]">
          <div className="flex items-center justify-between text-[var(--text-muted)]">
            <span className="font-mono-num">Windows 左下角实机态</span>
            <span className="font-mono-num text-[var(--accent)]">
              {isVoiceWave ? "拾音中" : isTranscribing ? "解码中" : mood}
            </span>
          </div>
          <div className="p-2.5 rounded-[8px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] space-y-1.5">
            <div className="text-[11px] font-medium text-[var(--text-primary)]">本地语音管线</div>
            <div className="font-mono-num text-[10.5px] text-[var(--text-secondary)] truncate">
              {activeKws.name}
            </div>
            <div className="font-mono-num text-[10.5px] text-[var(--text-muted)] truncate">
              → {activeAsr.name}
            </div>
          </div>
          <div className="flex gap-1.5">
            <button
              type="button"
              onClick={onTriggerWake}
              className="flex-1 h-7 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[11px] text-[var(--text-primary)] hover:border-[var(--accent)] hover:text-[var(--accent)] cursor-pointer"
            >
              模拟唤醒直发
            </button>
            <button
              type="button"
              onClick={onTriggerDictation}
              className="flex-1 h-7 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[11px] text-[var(--text-primary)] hover:border-[var(--accent)] hover:text-[var(--accent)] cursor-pointer"
            >
              试框内听写
            </button>
          </div>
        </div>

        {/* Anchored bottom-left 34×34 orb */}
        <button
          type="button"
          aria-label="左下角悬浮球"
          onClick={() => {
            if (isVoiceWave || isTranscribing) {
              window.dispatchEvent(new CustomEvent("glimpse:cancel-voice"));
            } else {
              onTriggerWake();
            }
          }}
          style={{ left: 14, bottom: 16, width: 34, height: 34 }}
          className="absolute rounded-full cursor-pointer"
        >
          <MorphOrb
            agent={isVoiceWave ? null : agentState}
            mood={mood}
            eyesClosed={mood === "closed" || mood === "sleep"}
            eyesLook={mood === "scan"}
            voiceWave={isVoiceWave}
            before={
              (mood === "scan" || isTranscribing) &&
              !isVoiceWave && (
                <svg className="orb-ring" viewBox="0 0 46 46" aria-hidden="true">
                  <circle cx="23" cy="23" r="21" />
                </svg>
              )
            }
          />
        </button>

        {/* Side live caption pill */}
        {sideCaption && (
          <div
            style={{ left: 58, right: 12, bottom: 16 }}
            className="orb-surface orb-pop absolute h-[34px] flex items-center gap-1.5 rounded-[12px] pl-2.5 pr-2 text-[11.5px] text-zinc-100"
          >
            <span className="truncate flex-1">{sideCaption}</span>
            {live.phase === "sending" && (
              <span className="font-mono-num text-[10px] text-blue-300 shrink-0">
                {live.autoSendPct}%
              </span>
            )}
            {(isVoiceWave || isTranscribing) && live.source !== "composer" && (
              <button
                type="button"
                title="取消本次语音"
                onClick={() => window.dispatchEvent(new CustomEvent("glimpse:cancel-voice"))}
                className="w-5 h-5 rounded-full bg-white/10 hover:bg-white/20 text-zinc-200 flex items-center justify-center shrink-0 cursor-pointer"
              >
                <CloseIcon className="w-3 h-3" />
              </button>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
