import { memo, useState, type ReactNode } from "react";
import { AnswerBar, Followups } from "../../shared/agent/AnswerBar";
import { askAnswer } from "../../shared/agent/AskBar";
import { SummaryDivider, ToolActivity } from "../../shared/agent/activity";
import { displayText } from "../../shared/agent/protocol";
import { Thinking } from "../../shared/agent/Thinking";
import { ArrowUpIcon, EditIcon } from "../../shared/icons";
import { MarkdownView } from "../../shared/MarkdownView";
import type { ToolCard } from "../../shared/types";
import { IconButton } from "../../shared/ui";
import type { AnswerActions, KeptAnswers } from "./useAnswers";
import type { LiveTurn, TimelineItem, TurnPart } from "./timeline";
import { useFollow } from "../../shared/useFollow";

const PAGE = 80;

export function Part({ part, onUndo }: { part: TurnPart; onUndo?: (card: ToolCard) => void }) {
  if (part.kind === "tools") return <ToolActivity cards={part.cards} onUndo={onUndo} />;
  if (part.kind === "ask") {
    return (
      <div className="ui-inset px-4 py-2.5">
        <div className="text-ui text-[var(--text-muted)]">{part.card.summary}</div>
        <div>{askAnswer(part.card)}</div>
      </div>
    );
  }
  return (
    <div className="text-title leading-[1.75]">
      <MarkdownView content={part.text} />
    </div>
  );
}

/** An answer that is complete, with what can be done with it under its last words. */
function Answer({
  item,
  last,
  next,
  kept,
  act,
  onUndo,
}: {
  item: Extract<TimelineItem, { kind: "turn" }>;
  last: boolean;
  next?: string[];
  kept: KeptAnswers;
  act: AnswerActions;
  onUndo?: (card: ToolCard) => void;
}) {
  const words = [...item.parts].reverse().find((p) => p.kind === "text");
  return (
    <div data-row data-msg={words?.id} className="msg-cv space-y-3">
      {item.parts.map((p) => (
        <Part key={p.id} part={p} onUndo={onUndo} />
      ))}
      {words && (
        <AnswerBar
          text={words.text}
          last={last}
          kept={kept[words.id] ?? NOTHING}
          onAgain={act.again}
          onQuote={() => act.quote(words.text)}
          onRead={() => act.readAloud(words.text)}
          onStar={() => act.star(words.id)}
          onMemory={() => act.toMemory(words.id, words.text)}
          onNote={() => act.toNote(words.id, words.text)}
          onNotUseful={() => act.notUseful(words.id, words.text)}
        />
      )}
      {next && next.length > 0 && <Followups list={next} onAsk={act.ask} />}
    </div>
  );
}

const NOTHING = {};

/** What is already said. Drawn again only when it changes, not with every token of the reply below it. */
const Past = memo(function Past({
  items,
  next,
  still,
  kept,
  act,
  onEdit,
  onUndo,
}: {
  items: TimelineItem[];
  next?: string[];
  /** Nothing is being answered. */
  still: boolean;
  kept: KeptAnswers;
  act: AnswerActions;
  onEdit?: (index: number, text: string) => void;
  onUndo?: (card: ToolCard) => void;
}) {
  const [limit, setLimit] = useState(PAGE);
  const hidden = Math.max(0, items.length - limit);
  return (
    <>
      {hidden > 0 && (
        <button type="button" onClick={() => setLimit((n) => n + PAGE)} className="ui-btn ui-btn-sm mx-auto">
          更早的 {hidden} 条
        </button>
      )}
      {items.slice(hidden).map((item) => {
        if (item.kind === "summary") return <SummaryDivider key={item.id} text={item.text} />;
        if (item.kind === "turn") {
          const last = still && item === items[items.length - 1];
          return <Answer key={item.id} item={item} last={last} next={last ? next : undefined} kept={kept} act={act} onUndo={onUndo} />;
        }
        const text = displayText(item.text);
        return (
          <div key={item.id} className="msg-cv group flex items-start justify-end gap-1">
            {onEdit && (
              <IconButton
                label="改一改再发"
                size="sm"
                onClick={() => onEdit(item.index, text)}
                className="mt-2 opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
              >
                <EditIcon />
              </IconButton>
            )}
            <div className="msg-you msg-in">{text}</div>
          </div>
        );
      })}
    </>
  );
});

function Now({ turn, onUndo }: { turn: LiveTurn; onUndo?: (card: ToolCard) => void }) {
  return (
    <div className="space-y-3">
      {turn.parts.map((p) => (
        <Part key={p.id} part={p} onUndo={onUndo} />
      ))}
      {turn.thinking && <Thinking {...turn.thinking} beat={turn} patient={turn.parts[turn.parts.length - 1]?.kind === "text"} />}
    </div>
  );
}

/** A conversation in its scrolling column. Mount one per conversation, so each opens at its end. */
export function Messages({
  items,
  live,
  next,
  kept,
  act,
  onEdit,
  onUndo,
  children,
}: {
  items: TimelineItem[];
  live?: LiveTurn | null;
  /** What could be asked after the last answer. */
  next?: string[];
  /** What was done with the answers, and what can be done with them. */
  kept: KeptAnswers;
  act: AnswerActions;
  /** Offers to change a message of yours and go on from there. */
  onEdit?: (index: number, text: string) => void;
  /** Takes back something the assistant added. */
  onUndo?: (card: ToolCard) => void;
  /** What follows the last message: changed files, notes, errors. */
  children?: ReactNode;
}) {
  const { box, content, away, toEnd } = useFollow();
  return (
    <div className="relative flex-1 min-h-0">
      <div ref={box} className="h-full overflow-y-auto glass-scroll">
        <div ref={content} className="chat-column py-5 flex flex-col gap-6">
          <Past items={items} next={next} still={!live} kept={kept} act={act} onEdit={onEdit} onUndo={onUndo} />
          {live && <Now turn={live} onUndo={onUndo} />}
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
}
