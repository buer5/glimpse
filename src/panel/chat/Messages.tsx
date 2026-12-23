import { memo, useEffect, useMemo, useState, type ReactNode } from "react";
import { ChangesCard, ChatWebTrace, SummaryDivider, ToolActivity, VoiceBriefFold } from "../../shared/agent/activity";
import { askAnswer } from "../../shared/agent/AskBar";
import { displayText, splitVoiceBrief } from "../../shared/agent/protocol";
import { AssistantAvatar } from "../../shared/AgentCloud";
import { ArrowUpIcon, EditIcon, FileIcon, RefreshIcon } from "../../shared/icons";
import { MarkdownView } from "../../shared/MarkdownView";
import { MoreButton } from "../../shared/menu";
import type { PanelTab, ToolCard } from "../../shared/types";
import { CopyButton, IconButton } from "../../shared/ui";
import { useFollow } from "../../shared/useFollow";
import type { UiMessage } from "../store";
import { fileName, groupTurns, lastWords, splitFileRefs, type AnswerPart } from "./turns";

/** What can be done with the messages. The same functions all along, so the list is drawn again only for its own sake. */
export interface MessageActions extends Record<string, (...args: never[]) => unknown> {
  ask: (text: string) => void;
  edit: (message: UiMessage) => void;
  quote: (text: string) => void;
  again: () => void;
  readAloud: (text: string) => void;
  star: (id: string) => void;
  toMemory: (message: UiMessage) => void;
  toNote: (message: UiMessage) => void;
  notUseful: (message: UiMessage) => void;
  undoCard: (card: ToolCard) => void;
  undoRun: () => Promise<string[]>;
  go: (tab: PanelTab) => void;
}

/** A message of yours, with the files and the picture of the screen that went along. */
const Yours = memo(function Yours({ message, act, still }: { message: UiMessage; act: MessageActions; still: boolean }) {
  const [shown, setShown] = useState(false);
  const { text, files } = splitFileRefs(message.content);
  const shot = message.captureMeta;
  return (
    <div className="flex flex-col items-end gap-1.5">
      {text && (
        <div className="group max-w-[90%] flex items-start gap-1">
          {still && (
            <IconButton
              label="改一改再发"
              size="sm"
              onClick={() => act.edit(message)}
              className="mt-1.5 opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
            >
              <EditIcon />
            </IconButton>
          )}
          <div className="msg-you min-w-0 !whitespace-normal">
            <MarkdownView content={text} />
          </div>
        </div>
      )}
      {files.length > 0 && (
        <div className="max-w-[90%] flex flex-wrap justify-end gap-1">
          {files.map((f) => (
            <span key={f} title={f} className="composer-along !pr-2.5 max-w-full">
              <FileIcon className="w-3.5 h-3.5 shrink-0 text-[var(--text-muted)]" />
              <span className="min-w-0 truncate">{fileName(f)}</span>
            </span>
          ))}
        </div>
      )}
      {shot && (
        <>
          <button type="button" aria-expanded={shown} onClick={() => setShown((v) => !v)} className="ui-link max-w-full truncate text-ui">
            带着屏幕画面 · {shot.app_name}
          </button>
          {shown && (
            <img
              src={shot.preview_data_url}
              alt="这次带上的屏幕画面"
              title={`${shot.width}×${shot.height}`}
              className="max-h-40 max-w-full rounded-xl border border-[var(--border-hairline)] object-contain"
            />
          )}
        </>
      )}
    </div>
  );
});

function Part({ part, live, act }: { part: AnswerPart; live: boolean; act: MessageActions }) {
  if (part.kind === "tools") return <ToolActivity cards={part.cards} onUndo={act.undoCard} />;
  if (part.kind === "ask") {
    return (
      <div className="ui-inset px-3.5 py-2.5">
        <div className="text-ui text-[var(--text-muted)]">{part.card.summary}</div>
        <div>{askAnswer(part.card)}</div>
      </div>
    );
  }
  const { content, webSteps } = part.message;
  const { brief, pending, body } = splitVoiceBrief(content);
  const text = displayText(body);
  return (
    <div>
      {webSteps && webSteps.length > 0 && <ChatWebTrace steps={webSteps} live={live && !displayText(content)} />}
      {brief && <VoiceBriefFold brief={brief} />}
      {text ? (
        <div className="leading-[1.75]">
          <MarkdownView content={text} />
        </div>
      ) : (
        pending && <p className="text-ui text-[var(--text-muted)]">正在补全完整回答</p>
      )}
    </div>
  );
}

/** Two answers with the same parts in them look the same, though the parts are gathered anew each time. */
const sameParts = (a: AnswerPart[], b: AnswerPart[]) =>
  a.length === b.length &&
  a.every((p, i) => {
    const q = b[i];
    if (p.kind === "text") return q.kind === "text" && q.message === p.message;
    if (p.kind === "ask") return q.kind === "ask" && q.card === p.card;
    return q.kind === "tools" && q.cards.length === p.cards.length && q.cards.every((c, j) => c === p.cards[j]);
  });

/** An answer. What can be done with it comes under its last words, once it is complete. */
const Answer = memo(
  function Answer({
    parts,
    last,
    live,
    starred,
    act,
  }: {
    parts: AnswerPart[];
    /** The latest one keeps its buttons in view. */
    last: boolean;
    live: boolean;
    starred: boolean;
    act: MessageActions;
  }) {
    const words = lastWords(parts);
    const text = words ? displayText(words.content) : "";
    const kept = words && [
      starred && "已标星",
      words.savedMemory && "已存入记忆本",
      words.savedNoteId && "已存入随手记",
      words.downvoted && "以后少提这类",
    ].filter(Boolean).join(" · ");
    return (
      <div data-row data-msg={words?.id} className="msg-cv space-y-2.5">
        {parts.map((p) => (
          <Part key={p.id} part={p} live={live} act={act} />
        ))}
        {words && !live && (
          <div className="-ml-1.5 -mb-2 flex items-center gap-0.5">
            <span className={`flex items-center gap-0.5 ${last ? "" : "on-point"}`}>
              <CopyButton text={text} />
              {last && (
                <IconButton label="重新回答" size="sm" onClick={act.again}>
                  <RefreshIcon />
                </IconButton>
              )}
              <MoreButton
                items={[
                  { label: "接着这段问", onPick: () => act.quote(text) },
                  { label: "读出来", onPick: () => act.readAloud(text) },
                  { label: starred ? "取消标星" : "标星", onPick: () => act.star(words.id) },
                  { label: words.savedMemory ? "从记忆本移除" : "存入记忆本", apart: true, onPick: () => act.toMemory(words) },
                  { label: words.savedNoteId ? "从随手记移除" : "存入随手记", onPick: () => act.toNote(words) },
                  { label: "没帮助，以后少提这类", apart: true, disabled: words.downvoted, onPick: () => act.notUseful(words) },
                ]}
              />
            </span>
            {kept && <span className="pl-1 text-caption text-[var(--text-muted)]">{kept}</span>}
          </div>
        )}
        {last && !live && words?.followups && words.followups.length > 0 && (
          <div className="-ml-[10px] pt-1 flex flex-wrap">
            {words.followups.map((q) => (
              <button key={q} type="button" onClick={() => act.ask(q)} className="ui-chip text-left">
                {q}
              </button>
            ))}
          </div>
        )}
      </div>
    );
  },
  (a, b) => a.last === b.last && a.live === b.live && a.starred === b.starred && a.act === b.act && sameParts(a.parts, b.parts)
);

/** Before the first word, or when nothing has come for a while. A slow model can take minutes: the seconds show that
 *  the request is still alive. */
function Pending({ messages, says, patient }: { messages: UiMessage[]; says: string; patient: boolean }) {
  const [secs, setSecs] = useState(0);
  useEffect(() => {
    setSecs(0);
    const since = Date.now();
    const id = window.setInterval(() => setSecs(Math.floor((Date.now() - since) / 1000)), 1000);
    return () => window.clearInterval(id);
  }, [messages]);
  if (patient && secs < 8) return null;
  return (
    <p className="flex items-center gap-2.5 text-[var(--text-muted)]">
      <AssistantAvatar size={20} agent={says.startsWith("Agent") ? "run" : null} />
      <span>
        {says}
        {secs >= 5 && <span className="font-mono-num"> · {secs} 秒</span>}
      </span>
    </p>
  );
}

/** The conversation in its scrolling column, held at its end while it grows. */
export const Messages = memo(function Messages({
  sessionId,
  messages,
  streaming,
  waiting,
  scanning,
  agent,
  starred,
  act,
  children,
}: {
  sessionId: string | null;
  messages: UiMessage[];
  streaming: boolean;
  /** The reply holds still for an answer of yours. */
  waiting: boolean;
  /** Glimpse is looking at the screen. */
  scanning: boolean;
  /** An agent is at work, not the chat. */
  agent: boolean;
  starred: string[];
  act: MessageActions;
  /** What follows the last message: an error. */
  children?: ReactNode;
}) {
  const { box, content, away, toEnd } = useFollow();
  const turns = useMemo(() => groupTurns(messages), [messages]);
  const latest = messages[messages.length - 1];
  const yours = latest?.role === "user";
  useEffect(() => {
    if (yours) toEnd();
  }, [messages.length, yours, toEnd]);
  useEffect(toEnd, [sessionId, toEnd]);

  // The answer to your last message; what the run changed may stand under it.
  const kinds = turns.map((t) => (t.kind === "line" ? t.message.role : t.kind));
  const lastAnswer = kinds.lastIndexOf("answer") > kinds.lastIndexOf("user") ? kinds.lastIndexOf("answer") : -1;
  const answer = turns[lastAnswer];
  const doing = answer?.kind === "answer" ? answer.parts[answer.parts.length - 1] : undefined;
  // A call that is running says so itself; after one the model has to read what came of it.
  const calling = doing?.kind === "tools" && doing.cards.some((c) => c.status === "running");
  return (
    <div className="relative flex-1 min-h-0">
      <div ref={box} className="h-full overflow-y-auto overflow-x-hidden glass-scroll">
        <div ref={content} className="chat-column pt-2 pb-5 flex flex-col gap-6">
          {turns.map((t, i) => {
            if (t.kind === "answer") {
              const words = lastWords(t.parts)?.id;
              return (
                <Answer
                  key={t.id}
                  parts={t.parts}
                  last={i === lastAnswer}
                  live={streaming && i === lastAnswer}
                  starred={words !== undefined && starred.includes(words)}
                  act={act}
                />
              );
            }
            const m = t.message;
            if (m.role === "user") return <Yours key={m.id} message={m} act={act} still={!streaming} />;
            if (m.role === "summary") return <SummaryDivider key={m.id} text={m.content} />;
            if (m.role === "changes") return <ChangesCard key={m.id} changes={m.changes ?? []} onUndo={act.undoRun} />;
            return (
              <div key={m.id} className="flex items-baseline gap-3 text-ui text-[var(--text-secondary)]">
                <div className="min-w-0 flex-1">
                  <MarkdownView content={m.content} />
                </div>
                {m.receiptTab && (
                  <button type="button" onClick={() => act.go(m.receiptTab!)} className="ui-link shrink-0">
                    去看看
                  </button>
                )}
              </div>
            );
          })}
          {scanning ? (
            <Pending messages={messages} says="正在看你的屏幕" patient={false} />
          ) : (
            streaming &&
            !waiting &&
            !calling && <Pending messages={messages} says={agent ? "Agent 在做了" : "在想了"} patient={doing?.kind === "text"} />
          )}
          {children}
        </div>
      </div>
      {away && (
        <button type="button" aria-label="回到底部" title="回到底部" onClick={toEnd} className="chat-to-end">
          <ArrowUpIcon className="w-4 h-4 rotate-180" />
        </button>
      )}
    </div>
  );
});
