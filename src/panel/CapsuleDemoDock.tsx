import { useEffect, useState } from "react";
import { MorphOrb } from "../shared/AgentCloud";
import { CheckIcon, CloseIcon, CopyIcon, RefreshIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import {
  ASR_MODELS,
  KWS_MODELS,
  getVoiceLiveState,
  getVoiceState,
  setVoiceLiveState,
  subscribeVoiceLiveState,
  subscribeVoiceState,
  type VoiceDemoState,
  type VoiceLiveState,
} from "../shared/voiceCatalog";
import {
  getV180State,
  patchV180State,
  subscribeV180State,
  type V180DemoState,
} from "../shared/v180Preview";
import { usePanelStore } from "./store";

export function CapsuleDemoDock({
  onTriggerWake,
  onTriggerDictation,
}: {
  onTriggerWake: () => void;
  onTriggerDictation: () => void;
}) {
  const { snap, isDark, agentEnabled, setTab, setTodayOpen, setDraft, extendFocus, addNotice, submitAssistantEntry } =
    usePanelStore();
  const [live, setLive] = useState<VoiceLiveState>(getVoiceLiveState);
  const [voice, setVoice] = useState<VoiceDemoState>(getVoiceState);
  const [v180, setV180] = useState<V180DemoState>(getV180State);
  const [copiedCard, setCopiedCard] = useState(false);

  useEffect(() => subscribeVoiceLiveState(() => setLive(getVoiceLiveState())), []);
  useEffect(() => subscribeVoiceState(() => setVoice(getVoiceState())), []);
  useEffect(() => subscribeV180State(() => setV180(getV180State())), []);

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

  const orbPosStyle =
    v180.orbAnchor === "bottom-right"
      ? { right: 14, bottom: 16, width: 34, height: 34 }
      : v180.orbAnchor === "mid-left"
        ? { left: 14, bottom: 112, width: 34, height: 34 }
        : { left: 14, bottom: 16, width: 34, height: 34 };

  const anchorLabel =
    v180.orbAnchor === "bottom-right" ? "右下角" : v180.orbAnchor === "mid-left" ? "左侧居中" : "左下角";

  const card = v180.islandCard;

  return (
    <div className="w-[420px] xl:w-[268px] flex flex-col">
      <div className="h-[27px] pb-1.5 flex items-center justify-between gap-2 text-[11px] text-[var(--text-muted)]">
        <span className="font-mono-num truncate">悬浮球 · {anchorLabel}</span>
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
            <span className="font-mono-num">Windows 角落实机态</span>
            <span className="font-mono-num text-[var(--accent)]">
              {isVoiceWave ? "拾音中" : isTranscribing ? "解码中" : mood}
            </span>
          </div>
          <div className="p-2.5 rounded-[8px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] space-y-1.5">
            <div className="flex items-center justify-between gap-2">
              <span className="text-[11px] font-medium text-[var(--text-primary)]">本地语音管线</span>
              <span className="font-mono-num text-[10px] text-[var(--text-muted)]">
                {v180.ttsSpeed.toFixed(2).replace(/0$/, "")}×
              </span>
            </div>
            <div className="font-mono-num text-[10.5px] text-[var(--text-secondary)] truncate">
              {activeKws.name}
            </div>
            <div className="font-mono-num text-[10.5px] text-[var(--text-muted)] truncate">
              → {activeAsr.name}
            </div>
            <div className="text-[10px] text-[var(--text-muted)] truncate">
              {v180.silentSubtitle ? "静默字幕模式 · 只出字不出声" : `音色 ${v180.kokoroSpeaker}`}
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

        {/* 1.8.0 Interactive VoiceIsland cards */}
        {card && (
          <div
            style={{
              left: 12,
              right: 12,
              bottom: v180.orbAnchor === "mid-left" ? 156 : 58,
            }}
            className="orb-surface orb-pop absolute rounded-[14px] p-3 text-zinc-100 space-y-2 border border-white/10 z-10"
          >
            <div className="flex items-start justify-between gap-2">
              <div className="min-w-0">
                <div className="flex items-center gap-1.5 text-[11px] text-zinc-400">
                  <span className="font-medium text-zinc-200 truncate">{card.title}</span>
                  {v180.silentSubtitle && (
                    <span className="font-mono-num text-[10px] text-zinc-400">· 静默</span>
                  )}
                </div>
                {"body" in card && card.body && (
                  <p className="mt-1 text-[12px] leading-relaxed text-zinc-100">{card.body}</p>
                )}
                {card.meta && (
                  <p className="mt-0.5 text-[10.5px] font-mono-num text-zinc-400">{card.meta}</p>
                )}
              </div>
              <button
                type="button"
                title="收起"
                onClick={() => patchV180State({ islandCard: null, followUpLeft: 0, bargeInSpeaking: false })}
                className="w-5 h-5 rounded-full hover:bg-white/10 text-zinc-400 hover:text-zinc-100 flex items-center justify-center shrink-0 cursor-pointer"
              >
                <CloseIcon className="w-3 h-3" />
              </button>
            </div>

            {card.kind === "followup" && (
              <div className="flex items-center justify-between gap-2 pt-1 border-t border-white/10 text-[11px]">
                <span className="font-mono-num text-sky-300">
                  免唤醒追问 · {v180.followUpLeft}s
                </span>
                <button
                  type="button"
                  onClick={() => patchV180State({ islandCard: null, followUpLeft: 0 })}
                  className="px-2 py-0.5 rounded-[5px] bg-white/10 hover:bg-white/15 text-zinc-200 cursor-pointer"
                >
                  结束
                </button>
              </div>
            )}

            {card.kind === "barge-in" && (
              <div className="flex items-center justify-between gap-2 pt-1 border-t border-white/10 text-[11px]">
                <span className="text-zinc-400">
                  {v180.bargeInSpeaking ? "正在朗读回答…" : "已打断并进入聆听"}
                </span>
                <button
                  type="button"
                  onClick={() => {
                    patchV180State({
                      bargeInSpeaking: false,
                      islandCard: {
                        kind: "followup",
                        title: "已立即打断朗读",
                        body: "正在聆听你的新指令，无需再次说唤醒词。",
                        meta: "中断延迟 < 40 ms",
                      },
                      followUpLeft: v180.followUpSecs,
                    });
                    setVoiceLiveState({ phase: "listening", source: "wake", transcript: "那帮我改成明天早上九点" });
                  }}
                  className="px-2 py-0.5 rounded-[5px] bg-sky-500/20 hover:bg-sky-500/30 text-sky-200 cursor-pointer"
                >
                  开口打断
                </button>
              </div>
            )}

            {card.kind === "reply-card" && (
              <div className="flex items-center justify-between gap-1 pt-1 border-t border-white/10 text-[10.5px]">
                <button
                  type="button"
                  onClick={() => {
                    addNotice(v180.silentSubtitle ? "当前为静默字幕模式，已切换为朗读重播。" : "已触发胶囊语音重播。");
                    patchV180State({ silentSubtitle: false });
                  }}
                  className="px-1.5 py-0.5 rounded-[5px] hover:bg-white/10 text-zinc-200 cursor-pointer"
                >
                  重播
                </button>
                <button
                  type="button"
                  onClick={() => {
                    if (card.body) navigator.clipboard?.writeText(card.body).catch(() => {});
                    setCopiedCard(true);
                    window.setTimeout(() => setCopiedCard(false), 1200);
                  }}
                  className="px-1.5 py-0.5 rounded-[5px] hover:bg-white/10 text-zinc-200 inline-flex items-center gap-1 cursor-pointer"
                >
                  {copiedCard ? <CheckIcon className="w-2.5 h-2.5 text-sky-300" /> : <CopyIcon className="w-2.5 h-2.5" />}
                  <span>{copiedCard ? "已复制" : "复制"}</span>
                </button>
                <button
                  type="button"
                  onClick={() => {
                    patchV180State({ followUpLeft: v180.followUpSecs, islandCard: { kind: "followup", title: "连续追问中", body: "请直接继续提问…" } });
                  }}
                  className="px-1.5 py-0.5 rounded-[5px] hover:bg-white/10 text-zinc-200 cursor-pointer"
                >
                  追问
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setTodayOpen(false);
                    setTab("chat");
                  }}
                  className="px-1.5 py-0.5 rounded-[5px] hover:bg-white/10 text-sky-300 cursor-pointer"
                >
                  看完整对话
                </button>
              </div>
            )}

            {card.kind === "receipt" && (
              <div className="flex items-center justify-between gap-2 pt-1 border-t border-white/10 text-[11px]">
                <span className="text-zinc-400">免弹窗静默落盘</span>
                <button
                  type="button"
                  onClick={() => {
                    patchV180State({ islandCard: null });
                    addNotice("已撤销刚才通过语音写入的提醒/随手记条目。");
                  }}
                  className="px-2 py-0.5 rounded-[5px] bg-white/10 hover:bg-white/15 text-zinc-200 cursor-pointer"
                >
                  撤销
                </button>
              </div>
            )}

            {card.kind === "retry" && (
              <div className="flex items-center justify-between gap-2 pt-1 border-t border-white/10 text-[11px]">
                <span className="font-mono-num text-zinc-400">内存暂存 · 28s</span>
                <button
                  type="button"
                  onClick={() => {
                    patchV180State({ islandCard: null });
                    setTodayOpen(false);
                    setTab("chat");
                    setDraft("帮我总结刚才终端里的编译报错原因");
                    void submitAssistantEntry({
                      source: "life",
                      target: "note",
                      rawText: "帮我记一条：重译后已成功识别并入随手记",
                    });
                    addNotice("已使用 30 秒内存音频缓存重译，无需重新开口。");
                  }}
                  className="px-2 py-0.5 rounded-[5px] bg-sky-500/20 hover:bg-sky-500/30 text-sky-200 inline-flex items-center gap-1 cursor-pointer"
                >
                  <RefreshIcon className="w-3 h-3" />
                  <span>一键重译</span>
                </button>
              </div>
            )}

            {card.kind === "focus-done" && (
              <div className="flex items-center justify-end gap-1.5 pt-1 border-t border-white/10 text-[11px]">
                <button
                  type="button"
                  onClick={() => {
                    extendFocus(5);
                    patchV180State({ islandCard: null });
                  }}
                  className="px-2 py-0.5 rounded-[5px] bg-white/10 hover:bg-white/15 text-zinc-200 cursor-pointer"
                >
                  +5 分钟
                </button>
                <button
                  type="button"
                  onClick={() => {
                    patchV180State({ islandCard: null });
                    addNotice("已进入 5 分钟休息提醒。");
                  }}
                  className="px-2 py-0.5 rounded-[5px] bg-sky-500/20 hover:bg-sky-500/30 text-sky-200 cursor-pointer"
                >
                  休息 5 分钟
                </button>
              </div>
            )}

            {card.kind === "rewrite" && (
              <div className="space-y-1.5 pt-1 border-t border-white/10 text-[11px]">
                <div className="text-[10px] font-mono-num text-zinc-400">来源：{card.appName}</div>
                <div className="text-[11px] text-zinc-400 line-through">{card.before}</div>
                <div className="text-[11.5px] text-zinc-100 leading-relaxed">{card.after}</div>
                <div className="flex items-center justify-end gap-1.5 pt-0.5">
                  <button
                    type="button"
                    onClick={() => {
                      navigator.clipboard?.writeText(card.after).catch(() => {});
                      patchV180State({ islandCard: null });
                      addNotice(`已将语音改写结果替换回「${card.appName}」。`);
                    }}
                    className="px-2 py-0.5 rounded-[5px] bg-sky-500/20 hover:bg-sky-500/30 text-sky-200 cursor-pointer"
                  >
                    替换回原窗口
                  </button>
                </div>
              </div>
            )}

            {card.kind === "agent-approval" && (
              <div className="space-y-1.5 pt-1 border-t border-white/10 text-[11px]">
                <div className="text-[10px] font-mono-num text-zinc-400 truncate">{card.file}</div>
                <pre className="p-1.5 rounded-[6px] bg-black/30 text-[10px] font-mono-num leading-relaxed overflow-x-auto">
                  {card.diff.map((line, i) => (
                    <div
                      key={i}
                      className={
                        line.startsWith("+")
                          ? "text-emerald-300"
                          : line.startsWith("-")
                            ? "text-rose-300"
                            : "text-zinc-300"
                      }
                    >
                      {line}
                    </div>
                  ))}
                </pre>
                <div className="flex items-center justify-end gap-1.5">
                  <button
                    type="button"
                    onClick={() => {
                      patchV180State({ islandCard: null });
                      addNotice(`已口头取消对 ${card.file} 的修改。`);
                    }}
                    className="px-2 py-0.5 rounded-[5px] bg-white/10 hover:bg-white/15 text-zinc-200 cursor-pointer"
                  >
                    说「取消」
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      patchV180State({ islandCard: null });
                      addNotice(`已通过语音口头批准并应用 ${card.file} 的改动。`);
                    }}
                    className="px-2 py-0.5 rounded-[5px] bg-sky-500/20 hover:bg-sky-500/30 text-sky-200 cursor-pointer"
                  >
                    说「同意执行」
                  </button>
                </div>
              </div>
            )}
          </div>
        )}

        {/* Anchored orb */}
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
          style={orbPosStyle}
          className="absolute rounded-full cursor-pointer transition-all duration-200"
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

        {/* Side live caption pill (only when no 1.8.0 card occupies the area) */}
        {sideCaption && !card && (
          <div
            style={
              v180.orbAnchor === "bottom-right"
                ? { left: 12, right: 58, bottom: 16 }
                : v180.orbAnchor === "mid-left"
                  ? { left: 58, right: 12, bottom: 112 }
                  : { left: 58, right: 12, bottom: 16 }
            }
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
