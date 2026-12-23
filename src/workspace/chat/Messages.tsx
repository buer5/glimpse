import { memo, useState, type ReactNode } from "react";
import { askAnswer } from "../../shared/agent/AskBar";
import { SummaryDivider, ToolActivity } from "../../shared/agent/activity";
import { displayText } from "../../shared/agent/protocol";
import { ArrowUpIcon, EditIcon } from "../../shared/icons";
import { MarkdownView } from "../../shared/MarkdownView";
import type { ToolCard } from "../../shared/types";
import { IconButton } from "../../shared/ui";
import type { LiveTurn, TimelineItem, TurnPart } from "./timeline";
import { useFollow } from "../../shared/useFollow";

const PAGE = 80;

function Part({ part, onUndo }: { part: TurnPart; onUndo?: (card: ToolCard) => void }) {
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

/** What is already said. Drawn again only when it changes, not with every token of the reply below it. */
const Past = memo(function Past({
  items,
  onEdit,
  onUndo,
}: {
  items: TimelineItem[];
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
          return (
            <div key={item.id} className="msg-cv space-y-3">
              {item.parts.map((p) => (
                <Part key={p.id} part={p} onUndo={onUndo} />
              ))}
            </div>
          );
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
            <div className="msg-you">{text}</div>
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
      {turn.parts.length === 0 && (
        <div className="flex items-center gap-2.5 text-[var(--text-muted)]">
          <span className="typing-dots">
            <i />
            <i />
            <i />
          </span>
          {turn.placeholder}
        </div>
      )}
    </div>
  );
}

/** A conversation in its scrolling column. Mount one per conversation, so each opens at its end. */
export function Messages({
  items,
  live,
  onEdit,
  onUndo,
  children,
}: {
  items: TimelineItem[];
  live?: LiveTurn | null;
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
          <Past items={items} onEdit={onEdit} onUndo={onUndo} />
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
