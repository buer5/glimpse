import { useState } from "react";
import { BookmarkIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { Choice, MoreButton } from "../../shared/menu";
import { Fold } from "../../shared/panels";
import type { LiveTranscriptLine } from "../../shared/types";
import { InlineEdit } from "../../shared/ui";
import { useFollow } from "../../shared/useFollow";
import { PageHead } from "../shell/Header";
import type { SoundSource, Transcript } from "../shell/useTranscript";
import { usePanelStore } from "../store";

const ME = "我";
const SOURCES: { id: SoundSource; label: string }[] = [
  { id: "both", label: "所有声音" },
  { id: "system", label: "电脑里的声音" },
  { id: "mic", label: "我说的" },
];

const clock = (secs: number) =>
  [secs >= 3600 && Math.floor(secs / 3600), String(Math.floor(secs / 60) % 60).padStart(2, "0"), String(secs % 60).padStart(2, "0")]
    .filter((x) => x !== false)
    .join(":");

/** Lines one after another from the same speaker. */
function turnsOf(lines: LiveTranscriptLine[]): LiveTranscriptLine[][] {
  const turns: LiveTranscriptLine[][] = [];
  for (const line of lines) {
    const last = turns.at(-1);
    if (last && last[0].speaker === line.speaker) last.push(line);
    else turns.push([line]);
  }
  return turns;
}

/** What is said in a meeting or a video, written down as it is said, and what can be made of it. */
export function TranscriptPage({ heard, onClose }: { heard: Transcript; onClose: () => void }) {
  const { setTab, sendMessage, openSchedule, openSettings, addNotice } = usePanelStore();
  const { box, content, away, toEnd } = useFollow();
  const { lines, paused, status, source, marked, noted } = heard;
  const [picked, setPicked] = useState(false);
  const onlyMarked = picked && marked.length > 0;
  /** The first line of the turn whose speaker is being named. */
  const [naming, setNaming] = useState<string | null>(null);
  const [writing, setWriting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const shown = lines.filter((l) =>
    onlyMarked ? marked.includes(l.id) : source === "both" || (source === "mic") === (l.speaker === ME)
  );
  const todos = shown.filter((l) => l.action_item?.trim());
  const fresh = todos.filter((l) => !noted.includes(l.id));
  const text = () => shown.map((l) => `[${l.time}] ${heard.nameOf(l.speaker)}：${l.text}`).join("\n");

  const toNotes = async (from: LiveTranscriptLine[]) => {
    try {
      for (const l of from) await api.addLifeNote(`[转录] ${l.action_item?.trim() || l.text}`);
      heard.setNoted((cur) => [...cur, ...from.map((l) => l.id)]);
    } catch (e) {
      setProblem(`没记成：${e}`);
    }
  };
  const toChat = () => {
    const said = text();
    onClose();
    heard.clear();
    setTab("chat");
    void sendMessage(`请根据以下实时转录内容提炼会议纪要与下一步行动项：\n${said}`, false);
  };
  const toMinutes = async () => {
    setWriting(true);
    setProblem(null);
    try {
      const made = await api.saveMeetingMinutes(text());
      onClose();
      heard.clear();
      openSchedule("made");
      addNotice(
        [
          `「${made.title}」存进了成品`,
          made.speakers.length > 0 && `${made.speakers.length} 位说话人`,
          made.todos_added.length > 0 && `${made.todos_added.length} 条待办记到了随手记`,
        ]
          .filter(Boolean)
          .join(" · ")
      );
    } catch (e) {
      setProblem(`纪要没写成：${e}`);
      setWriting(false);
    }
  };

  return (
    <div className="panel-sheet">
      <PageHead
        title="实时转录"
        onBack={onClose}
        actions={
          <Choice
            label="听哪些声音"
            value={onlyMarked ? "marked" : source}
            options={marked.length > 0 ? [...SOURCES, { id: "marked" as const, label: `标星的 ${marked.length} 句` }] : SOURCES}
            onChange={(id: SoundSource | "marked") => {
              setPicked(id === "marked");
              if (id !== "marked") heard.listenTo(id);
            }}
          />
        }
      />
      <div className="relative flex-1 min-h-0 flex flex-col">
        <div ref={box} className="panel-page glass-scroll">
          <div ref={content} className="pt-[5px] space-y-3">
            {status && !status.failed && <p className="px-row text-ui text-[var(--text-muted)]">{status.text}</p>}
            {turnsOf(shown).map((turn) => {
              const { id, speaker, time } = turn[0];
              return (
                <section key={id}>
                  <header className="px-row h-7 flex items-center gap-2 text-ui">
                    {naming === id ? (
                      <span className="min-w-0 flex-1 -my-1 -ml-[10px]">
                        <InlineEdit
                          label="说话人的名字"
                          value={heard.nameOf(speaker)}
                          onSave={(name) => {
                            heard.rename(speaker, name);
                            setNaming(null);
                          }}
                          onCancel={() => setNaming(null)}
                        />
                      </span>
                    ) : (
                      <button
                        type="button"
                        title="改成说话人的名字"
                        onClick={() => setNaming(id)}
                        className="font-semibold hover:text-[var(--accent-text)] cursor-pointer"
                      >
                        {heard.nameOf(speaker)}
                      </button>
                    )}
                    <span className="shrink-0 font-mono-num text-[var(--text-muted)]">{time.slice(0, 5)}</span>
                  </header>
                  {turn.map((l) => {
                    const on = marked.includes(l.id);
                    return (
                      <button
                        key={l.id}
                        type="button"
                        data-row
                        aria-pressed={on}
                        title={on ? "取消标星" : "标星，回头好找"}
                        onClick={() => heard.mark(l.id)}
                        className="ui-line !py-1.5 w-full flex items-start gap-3 text-left leading-[1.7] cursor-pointer"
                      >
                        <span className="min-w-0 flex-1">{l.text}</span>
                        <BookmarkIcon
                          fill={on ? "currentColor" : "none"}
                          className={`w-4 h-4 mt-1 shrink-0 ${on ? "text-[var(--accent-text)]" : "on-point text-[var(--text-muted)]"}`}
                        />
                      </button>
                    );
                  })}
                </section>
              );
            })}
            {status?.failed ? (
              <p role="alert" className="px-row flex items-start gap-3 text-[var(--danger)]">
                <span className="min-w-0 flex-1">{status.text}</span>
                <button type="button" data-tone="accent" onClick={() => openSettings("voice")} className="ui-link shrink-0">
                  去语音设置
                </button>
              </p>
            ) : (
              shown.length === 0 && (
                <p className="px-row text-[var(--text-muted)]">{paused ? "停下了，按“继续”接着听" : "在听，有人说话就会写在这里"}</p>
              )
            )}
          </div>
        </div>
        {away && (
          <button type="button" onClick={toEnd} className="ui-pill absolute bottom-2 left-1/2 -translate-x-1/2">
            回到最新
          </button>
        )}
      </div>
      <div className="panel-foot">
        {problem && (
          <p role="alert" className="px-[20px] pb-2 text-ui text-[var(--danger)]">
            {problem}
          </p>
        )}
        <div className="panel-acts">
          {todos.length > 0 && (
            <div className="basis-full">
              <Fold
                title="听出的待办"
                value={fresh.length > 0 ? `${todos.length} 条` : `${todos.length} 条，都记到随手记了`}
                actions={
                  fresh.length > 0 && (
                    <button type="button" data-tone="accent" onClick={() => void toNotes(fresh)} className="ui-link text-ui">
                      记到随手记
                    </button>
                  )
                }
              >
                <ul className="max-h-[164px] overflow-y-auto glass-scroll px-row pb-2 space-y-1.5">
                  {todos.map((l) => (
                    <li key={l.id} className={noted.includes(l.id) ? "text-[var(--text-muted)]" : ""}>
                      {l.action_item}
                    </li>
                  ))}
                </ul>
              </Fold>
            </div>
          )}
          <button type="button" onClick={heard.togglePaused} className="ui-btn">
            {paused ? "继续" : "暂停"}
            <span className="font-mono-num text-[var(--text-muted)]">{clock(heard.secs)}</span>
          </button>
          <button
            type="button"
            title="让 Glimpse 在对话里理出要点和下一步"
            disabled={shown.length === 0 || writing}
            onClick={toChat}
            className="ui-btn"
          >
            发到对话
          </button>
          <button
            type="button"
            title="写成纪要存进成品，里面的待办记到随手记"
            disabled={shown.length === 0 || writing}
            onClick={() => void toMinutes()}
            className="ui-btn-primary"
          >
            {writing ? "正在写" : "整理成纪要"}
          </button>
          <MoreButton
            size="md"
            items={[
              { label: "复制全文", disabled: shown.length === 0, onPick: () => void navigator.clipboard.writeText(text()) },
              {
                label: "记到随手记",
                hint: fresh.length > 0 ? `${fresh.length} 条待办` : "最后两句",
                disabled: shown.length === 0,
                onPick: () => void toNotes(fresh.length > 0 ? fresh : shown.slice(-2)),
              },
              { label: "清空，从头开始", apart: true, disabled: lines.length === 0, onPick: heard.clear },
            ]}
          />
        </div>
      </div>
    </div>
  );
}
