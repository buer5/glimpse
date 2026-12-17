import { useEffect, useMemo, useState } from "react";
import { api } from "../shared/ipc";
import { isTauriRuntime } from "../shared/lifePreview";
import { CheckIcon, CloseIcon, CopyIcon, MicIcon, NoteIcon } from "../shared/icons";
import type { LiveTranscriptLine } from "../shared/types";
import { useCopyFeedback } from "../shared/useCopyFeedback";
import { LIVE_TRANSCRIPT_SCRIPT } from "../shared/v180Preview";
import { usePanelStore } from "./store";

type SourceFilter = "both" | "system" | "mic" | "starred";

export function LiveTranscriptView({ onClose }: { onClose: () => void }) {
  const { setTab, sendMessage, addNotice } = usePanelStore();
  const tauri = isTauriRuntime();
  const [recording, setRecording] = useState(true);
  const [source, setSource] = useState<SourceFilter>("both");
  const [captureSource, setCaptureSource] = useState<"both" | "system" | "mic">("both");
  const [shownCount, setShownCount] = useState(4);
  const [liveLines, setLiveLines] = useState<LiveTranscriptLine[]>([]);
  const [statusNote, setStatusNote] = useState<string | null>(null);
  const [elapsed, setElapsed] = useState(tauri ? 0 : 42);
  const [starred, setStarred] = useState<number[]>(tauri ? [] : [1, 3]);
  const [minutes, setMinutes] = useState<"idle" | "saving">("idle");
  const [speakerNames, setSpeakerNames] = useState<Record<string, string>>({});
  const [editingSpeaker, setEditingSpeaker] = useState<string | null>(null);
  const [speakerDraft, setSpeakerDraft] = useState("");
  const [copied, markCopied] = useCopyFeedback();

  const displaySpeaker = (raw: string) => speakerNames[raw]?.trim() || raw;

  const commitSpeakerRename = () => {
    if (!editingSpeaker) return;
    const next = speakerDraft.trim();
    setSpeakerNames((cur) => {
      const updated = { ...cur };
      if (!next || next === editingSpeaker) {
        delete updated[editingSpeaker];
      } else {
        updated[editingSpeaker] = next;
      }
      return updated;
    });
    setEditingSpeaker(null);
    setSpeakerDraft("");
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onClose]);

  useEffect(() => {
    if (!tauri) return;
    const un = api.onLiveTranscript((ev) => {
      setLiveLines((cur) => [...cur, ev]);
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [tauri]);

  useEffect(() => {
    if (!tauri) return;
    if (!recording) {
      api.stopLiveTranscript().catch(() => {});
      return;
    }
    api
      .startLiveTranscript(captureSource)
      .then((msg) => setStatusNote(msg))
      .catch((e) => {
        setStatusNote(String(e));
        setRecording(false);
      });
    return () => {
      api.stopLiveTranscript().catch(() => {});
    };
  }, [tauri, recording, captureSource]);

  useEffect(() => {
    if (!recording) return;
    const t = window.setInterval(() => setElapsed((s) => s + 1), 1000);
    return () => window.clearInterval(t);
  }, [recording]);

  useEffect(() => {
    if (tauri || !recording || shownCount >= LIVE_TRANSCRIPT_SCRIPT.length) return;
    const t = window.setTimeout(() => setShownCount((c) => Math.min(LIVE_TRANSCRIPT_SCRIPT.length, c + 1)), 2200);
    return () => window.clearTimeout(t);
  }, [tauri, recording, shownCount]);

  const lines = useMemo(() => {
    const base: Array<{ time: string; speaker: string; text: string; action_item?: string | null; origIdx: number }> =
      (tauri ? liveLines : LIVE_TRANSCRIPT_SCRIPT.slice(0, shownCount)).map((item, origIdx) => ({
        ...item,
        origIdx,
      }));
    return base.filter((item) => {
      if (source === "starred") return starred.includes(item.origIdx);
      if (source === "system") return item.speaker !== "我";
      if (source === "mic") return item.speaker === "我";
      return true;
    });
  }, [tauri, liveLines, shownCount, source, starred]);

  const distinctSpeakers = useMemo(() => {
    const seen: string[] = [];
    for (const l of lines) {
      if (!seen.includes(l.speaker)) seen.push(l.speaker);
    }
    return seen;
  }, [lines]);

  const actionItems = useMemo(() => {
    if (tauri) {
      return lines
        .map((l) => l.action_item)
        .filter((x): x is string => Boolean(x && x.trim()));
    }
    return lines.filter((l) => l.text.startsWith("待办：")).map((l) => l.text.replace(/^待办：/, "").trim());
  }, [tauri, lines]);

  const mm = String(Math.floor(elapsed / 60)).padStart(2, "0");
  const ss = String(elapsed % 60).padStart(2, "0");

  const toggleStar = (idx: number) => {
    setStarred((cur) => (cur.includes(idx) ? cur.filter((x) => x !== idx) : [...cur, idx]));
  };

  const handleSaveNotes = async () => {
    const items = actionItems.length > 0 ? actionItems : lines.slice(-2).map((l) => l.text);
    for (const item of items) {
      await api.addLifeNote(`[转录] ${item}`).catch(() => {});
    }
    onClose();
    setTab("life");
    addNotice(`已将 ${items.length} 条转录待办写入「随手记」。`);
  };

  const handleSendSummary = () => {
    const transcriptText = lines.map((l) => `[${l.time}] ${displaySpeaker(l.speaker)}：${l.text}`).join("\n");
    onClose();
    setTab("chat");
    void sendMessage(`请根据以下双路实时转录内容提炼会议纪要与下一步行动项：\n${transcriptText}`, false);
  };

  const handleSaveMinutes = () => {
    const transcriptText = lines.map((l) => `[${l.time}] ${displaySpeaker(l.speaker)}：${l.text}`).join("\n");
    setMinutes("saving");
    api
      .saveMeetingMinutes(transcriptText)
      .then((res) => {
        onClose();
        const parts = [`「${res.title}」已存进 日程 → 成品`];
        if (res.speakers.length > 0) {
          parts.push(`识别 ${res.speakers.length} 位说话人`);
        }
        if (res.todos_added.length > 0) {
          parts.push(`已自动拆出 ${res.todos_added.length} 条待办写入待办清单`);
        }
        addNotice(`${parts.join(" · ")}。`);
      })
      .catch((e) => {
        setMinutes("idle");
        addNotice(`整理纪要失败：${e}`);
      });
  };

  const handleCopyAll = () => {
    const text = lines.map((l) => `[${l.time}] ${displaySpeaker(l.speaker)}：${l.text}`).join("\n");
    navigator.clipboard?.writeText(text).catch(() => {});
    markCopied(true);
  };

  return (
    <div className="today-sheet absolute inset-0 z-20 flex flex-col">
      <header data-tauri-drag-region="deep" className="h-12 shrink-0 pl-4 pr-2 border-b border-[var(--border-hairline)] flex items-center justify-between gap-2 select-none">
        <div className="flex items-center gap-2 min-w-0">
          <MicIcon className="w-4 h-4 text-[var(--accent)] shrink-0" />
          <span className="text-[13px] font-semibold tracking-tight truncate">实时转录</span>
          <span className="font-mono-num text-[11px] text-[var(--text-muted)]">
            {mm}:{ss} · {recording ? "采集中" : "已暂停"}
            {distinctSpeakers.length > 0 ? ` · ${distinctSpeakers.length} 位说话人` : ""}
          </span>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          <button
            type="button"
            onClick={() => setRecording((v) => !v)}
            className="h-7 px-2.5 win-btn text-[11px] text-[var(--text-primary)] cursor-pointer"
          >
            {recording ? "暂停" : "继续"}
          </button>
          <button type="button" title="收起 (Esc)" onClick={onClose} className="ui-icon-btn !w-8 !h-8">
            <CloseIcon className="w-4 h-4" />
          </button>
        </div>
      </header>

      <div className="px-4 py-2 border-b border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-2 shrink-0">
        <div className="ui-seg shrink-0">
          {(
            [
              { id: "both", label: "双路" },
              { id: "system", label: "仅系统" },
              { id: "mic", label: "仅麦克风" },
              ...(tauri ? [{ id: "starred" as const, label: `标星 (${starred.length})` }] : []),
            ] as { id: SourceFilter; label: string }[]
          ).map((s) => (
            <button
              key={s.id}
              type="button"
              data-active={source === s.id}
              onClick={() => {
                setSource(s.id);
                if (s.id !== "starred") {
                  setCaptureSource(s.id);
                }
              }}
              className="whitespace-nowrap"
            >
              {s.label}
            </button>
          ))}
        </div>
        {!tauri && shownCount < LIVE_TRANSCRIPT_SCRIPT.length && (
          <button
            type="button"
            onClick={() => setShownCount((c) => Math.min(LIVE_TRANSCRIPT_SCRIPT.length, c + 1))}
            className="text-[11px] text-[var(--accent)] hover:underline cursor-pointer shrink-0 whitespace-nowrap"
          >
            + 下一句
          </button>
        )}
        {tauri && (
          <span className="text-[10.5px] text-[var(--text-muted)] truncate min-w-0">
            {statusNote || "双路通道就绪"}
          </span>
        )}
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-4 py-2.5 space-y-2">
        {lines.length === 0 && (
          <div className="py-10 text-center text-[12px] text-[var(--text-muted)]">
            {source === "starred"
              ? "还没有标星的句子，点击任意转写卡片即可标星。"
              : recording
                ? "正在等待语音输入，开始说话后将实时转写…"
                : "已暂停采集，点击右上角「继续」恢复。"}
          </div>
        )}
        {lines.map((line) => {
          const isStar = starred.includes(line.origIdx);
          const isEditingThis = editingSpeaker === line.speaker;
          const label = displaySpeaker(line.speaker);
          return (
            <div
              key={`${line.time}-${line.origIdx}`}
              onClick={() => toggleStar(line.origIdx)}
              title="点击标星重点句子；点击说话人名称可重命名"
              className={`w-full text-left p-2.5 rounded-[8px] border transition-colors cursor-pointer ${
                isStar
                  ? "border-[var(--accent)] bg-[var(--accent-soft)]"
                  : "border-[var(--border-hairline)] bg-[var(--bg-surface)] hover:bg-[var(--bg-subtle)]"
              }`}
            >
              <div className="flex items-center justify-between gap-2 text-[10.5px] text-[var(--text-muted)]">
                {isEditingThis ? (
                  <input
                    type="text"
                    value={speakerDraft}
                    autoFocus
                    onClick={(e) => e.stopPropagation()}
                    onChange={(e) => setSpeakerDraft(e.target.value)}
                    onBlur={commitSpeakerRename}
                    onKeyDown={(e) => {
                      e.stopPropagation();
                      if (e.key === "Enter") commitSpeakerRename();
                      if (e.key === "Escape") {
                        setEditingSpeaker(null);
                        setSpeakerDraft("");
                      }
                    }}
                    className="h-5 px-1.5 w-28 rounded border border-[var(--accent)] bg-[var(--bg-canvas)] text-[11px] text-[var(--text-primary)] outline-none"
                  />
                ) : (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      setEditingSpeaker(line.speaker);
                      setSpeakerDraft(label);
                    }}
                    title="点击重命名该说话人"
                    className={`hover:underline cursor-pointer ${
                      line.speaker === "我" ? "text-[var(--accent)] font-medium" : "text-[var(--text-secondary)] font-medium"
                    }`}
                  >
                    {label}
                  </button>
                )}
                <span className="font-mono-num">
                  {line.time}
                  {isStar ? " · 已标星" : ""}
                </span>
              </div>
              <div className="mt-1 text-[12px] leading-relaxed text-[var(--text-primary)]">{line.text}</div>
            </div>
          );
        })}

        <div className="mt-2 p-2.5 rounded-[8px] border border-[var(--border-hairline)] bg-[var(--bg-subtle)] space-y-1">
          <div className="flex items-center justify-between text-[11px] font-medium text-[var(--text-primary)]">
            <span>AI 实时提炼 · 待办与重点</span>
            <span className="font-mono-num text-[var(--text-muted)]">
              {actionItems.length} 条待办 · {starred.length} 句标星
            </span>
          </div>
          {actionItems.length === 0 ? (
            <p className="text-[11px] text-[var(--text-muted)]">继续说话将自动识别待办与关键结论</p>
          ) : (
            <ul className="space-y-0.5 text-[11.5px] text-[var(--text-secondary)] list-disc pl-4">
              {actionItems.map((t, i) => (
                <li key={i}>{t}</li>
              ))}
            </ul>
          )}
        </div>
      </div>

      <footer className="px-4 py-2.5 border-t border-[var(--border-hairline)] bg-[var(--bg-surface)] flex items-center justify-between gap-2 shrink-0">
        <button
          type="button"
          onClick={handleCopyAll}
          className="h-7 px-2.5 win-btn text-[11.5px] text-[var(--text-secondary)] flex items-center gap-1 cursor-pointer whitespace-nowrap shrink-0"
        >
          {copied ? <CheckIcon className="w-3.5 h-3.5 text-[var(--accent)]" /> : <CopyIcon className="w-3.5 h-3.5" />}
          <span>{copied ? "已复制" : "复制全文"}</span>
        </button>
        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={() => void handleSaveNotes()}
            className="h-7 px-2.5 win-btn text-[11.5px] text-[var(--text-primary)] flex items-center gap-1 cursor-pointer whitespace-nowrap"
          >
            <NoteIcon className="w-3.5 h-3.5" />
            <span>存入随手记</span>
          </button>
          <button
            type="button"
            onClick={handleSaveMinutes}
            disabled={lines.length === 0 || minutes === "saving"}
            title="整理成纪要，存进 日程 → 成品"
            className="h-7 px-2.5 win-btn text-[11.5px] text-[var(--text-primary)] cursor-pointer whitespace-nowrap disabled:opacity-40"
          >
            {minutes === "saving" ? "整理中…" : "存为纪要"}
          </button>
          <button
            type="button"
            onClick={handleSendSummary}
            className="ui-btn-primary !h-7 !px-3 text-[11.5px] cursor-pointer whitespace-nowrap"
          >
            生成纪要进对话
          </button>
        </div>
      </footer>
    </div>
  );
}
