import { useEffect, useMemo, useRef, useState } from "react";
import { BotAvatar } from "../../shared/BotAvatar";
import { api } from "../../shared/ipc";
import type { Bot, BotThread } from "../../shared/types";
import { Composer, type ComposerHandle, type Outgoing } from "../chat/Composer";
import { UNKNOWN_RUN, useConversation } from "../chat/live";
import { Messages } from "../chat/Messages";
import { useAnswers } from "../chat/useAnswers";
import { quoteOf } from "../../shared/agent/AnswerBar";
import { RunNote, WaitingNote } from "../../shared/agent/notes";
import { MoreButton } from "../../shared/menu";
import { PanelHead } from "../../shared/panels";
import { toneOf, withoutCall, type BotStatus } from "./status";

/** First jobs for the bots Glimpse comes with; the others get the general ones. */
const SUGGESTIONS: Record<string, string[]> = {
  lead: ["把我这周要做的事拆成计划", "看看工作区里有什么值得接手的", "每天早上 9 点汇总一下进展"],
  scout: ["查一下 Tauri 2 托盘图标的最新写法", "对比三个开源的 Markdown 编辑器", "总结这个仓库的目录结构"],
  builder: ["修一下最近一次构建的报错", "给改动最多的函数补上测试", "把重复的代码抽成一个函数"],
  critic: ["审查一下最近的改动", "找出这个模块漏掉的边界情况", "检查有没有没验证过的地方"],
};
const GENERAL = ["介绍一下你能帮我做什么", "先看看我手头的工作", "每个工作日下午 6 点给我一份小结"];

/** A bot's own conversation: what it was given, what it did, and the box to give it more. */
export function BotRoom({
  bot,
  thread,
  status,
  draft,
  onDraftTaken,
  sideOpen,
  onToggleSide,
  browsing,
  onToggleBrowser,
  onEdit,
  onTeam,
  onStarted,
}: {
  bot: Bot;
  thread: BotThread | undefined;
  status: BotStatus;
  /** Text another part of the window wants in the box. */
  draft: { text: string; n: number } | null;
  /** `draft` is in the box now. */
  onDraftTaken: () => void;
  sideOpen: boolean;
  onToggleSide: () => void;
  browsing: boolean;
  onToggleBrowser: () => void;
  onEdit: () => void;
  /** Starts something it does together with others. */
  onTeam: () => void;
  onStarted: (sessionId: string) => void;
}) {
  const sessionId = thread?.session_id ?? null;
  const { items: all, now, turn, running, busy, waiting, load, error: turnError } = useConversation(sessionId);
  const [error, setError] = useState("");
  const composer = useRef<ComposerHandle>(null);

  useEffect(() => {
    if (!draft) return;
    composer.current?.fill(draft.text);
    onDraftTaken();
  }, [draft, onDraftTaken]);
  // Downloads of the built-in browser go to the project of the conversation in use.
  useEffect(() => {
    void api.browserSetContext(sessionId);
  }, [sessionId]);

  const items = useMemo(
    () => all.map((i) => (i.kind === "user" ? { ...i, text: withoutCall(i.text, bot.handle) } : i)),
    [all, bot.handle]
  );

  const fail = (e: unknown) => {
    setError(String(e));
    return false;
  };
  const give = (text: string): Promise<boolean> => {
    setError("");
    const sent = running && sessionId ? api.steerAgent(sessionId, text) : api.sendToBot(bot.id, text).then(onStarted).then(load);
    return sent.then(() => true, fail);
  };
  const send = ({ text }: Outgoing) => give(text);
  /** Gives it the last thing once more, from the same words. */
  const again = async () => {
    const asked = [...items].reverse().find((i) => i.kind === "user");
    if (busy || !sessionId || !asked) return;
    try {
      await api.truncateSessionFrom(sessionId, asked.index);
    } catch (e) {
      fail(e);
      return;
    }
    await give(asked.text);
  };
  const { kept, act } = useAnswers({
    ask: (text) => void give(text),
    quote: (text) => composer.current?.fill(quoteOf(text)),
    again: () => void again(),
    fail,
  });
  const problem = error || turnError;

  return (
    <section aria-label={`${bot.handle} 的对话`} className="ui-panel flex-1 flex flex-col">
      <PanelHead
        lead={<BotAvatar bot={bot} state={status.state} size={42} />}
        title={
          <>
            {bot.handle}
            <span className="ml-2 font-normal text-[var(--text-secondary)]">{bot.name}</span>
          </>
        }
        meta={status.state === "blocked" ? status.line : undefined}
        tone={toneOf(status.state)}
        more="看它的例行、成品和技能"
        open={sideOpen}
        onMore={onToggleSide}
      >
        <MoreButton
          size="md"
          items={[
            { label: "和别的 Bot 组 Team", onPick: onTeam },
            sessionId !== null && { label: "在小窗里继续", onPick: () => void api.openSessionInPanel(sessionId) },
            { label: browsing ? "收起浏览器" : "打开浏览器", onPick: onToggleBrowser },
            { label: "改设定", apart: true, onPick: onEdit },
          ]}
        />
      </PanelHead>

      {items.length === 0 && !now ? (
        <div className="flex-1 min-h-0 overflow-y-auto glass-scroll">
          <div className="min-h-full chat-column py-8 flex flex-col items-center justify-center text-center">
            <BotAvatar bot={bot} state="idle" size={84} />
            <div className="mt-6 flex flex-col items-center">
              {(SUGGESTIONS[bot.handle.toLowerCase()] ?? GENERAL).map((s) => (
                <button key={s} type="button" onClick={() => composer.current?.fill(s)} className="ui-chip">
                  {s}
                </button>
              ))}
            </div>
            {problem && <p className="mt-4 text-ui text-[var(--danger)]">{problem}</p>}
          </div>
        </div>
      ) : (
        <Messages key={sessionId} items={items} live={now} kept={kept} act={act}>
          {problem && (
            <p role="alert" className="text-ui text-[var(--danger)]">
              {problem}
            </p>
          )}
        </Messages>
      )}

      <div className="chat-foot">
        <Composer
          ref={composer}
          label={`给 ${bot.handle} 的话`}
          placeholder={running ? "想到什么就补充，它会边做边看" : `给 ${bot.handle} 派个活`}
          running={running}
          asking={running && waiting !== null}
          note={
            running &&
            (waiting ? (
              <WaitingNote card={waiting} who={bot.handle} onRespond={(ok) => void api.respondAgentTool(waiting.id, ok).catch(fail)} />
            ) : (
              <RunNote run={turn ?? UNKNOWN_RUN} />
            ))
          }
          onSend={send}
          onStop={() => sessionId && void api.stopSideStream(sessionId).catch(fail)}
        />
      </div>
    </section>
  );
}
