import { RefreshIcon } from "../icons";
import { MoreButton } from "../menu";
import { CopyButton, IconButton } from "../ui";

/** What has been done with an answer. */
export interface Kept {
  starred?: boolean;
  memory?: boolean;
  note?: boolean;
  downvoted?: boolean;
}

/** What can be done with an answer: under its last words, once it is complete. Lies in a `data-row`. */
export function AnswerBar({
  text,
  last,
  kept,
  onAgain,
  onQuote,
  onRead,
  onStar,
  onMemory,
  onNote,
  onNotUseful,
}: {
  text: string;
  /** The latest one keeps its buttons in view, and can be asked for once more. */
  last: boolean;
  kept: Kept;
  onAgain: () => void;
  onQuote: () => void;
  onRead: () => void;
  onStar: () => void;
  onMemory: () => void;
  onNote: () => void;
  onNotUseful: () => void;
}) {
  const says = [
    kept.starred && "已标星",
    kept.memory && "已存入记忆本",
    kept.note && "已存入随手记",
    kept.downvoted && "以后少提这类",
  ].filter(Boolean).join(" · ");
  return (
    <div className="-ml-1.5 -mb-2 flex items-center gap-0.5">
      <span className={`flex items-center gap-0.5 ${last ? "" : "on-point"}`}>
        <CopyButton text={text} />
        {last && (
          <IconButton label="重新回答" size="sm" onClick={onAgain}>
            <RefreshIcon />
          </IconButton>
        )}
        <MoreButton
          items={[
            { label: "接着这段问", onPick: onQuote },
            { label: "读出来", onPick: onRead },
            { label: kept.starred ? "取消标星" : "标星", onPick: onStar },
            { label: kept.memory ? "从记忆本移除" : "存入记忆本", apart: true, onPick: onMemory },
            { label: kept.note ? "从随手记移除" : "存入随手记", onPick: onNote },
            { label: "没帮助，以后少提这类", apart: true, disabled: kept.downvoted, onPick: onNotUseful },
          ]}
        />
      </span>
      {says && <span className="pl-1 text-caption text-[var(--text-muted)]">{says}</span>}
    </div>
  );
}

/** Questions that could come next. */
export function Followups({ list, onAsk }: { list: string[]; onAsk: (text: string) => void }) {
  return (
    <div className="-ml-[10px] pt-1 flex flex-wrap">
      {list.map((q) => (
        <button key={q} type="button" onClick={() => onAsk(q)} className="ui-chip text-left">
          {q}
        </button>
      ))}
    </div>
  );
}

/** Of an answer, this much is read out. */
export const READ_ALOUD_MAX = 90;
const QUOTE_MAX = 80;

/** The first line of an answer that says something, short enough to go on from. */
export const firstLine = (text: string) =>
  text
    .split("\n")
    .map((l) => l.trim())
    .find((l) => l && !l.startsWith("```")) ?? "";

/** An answer as a quote to write a question under. */
export const quoteOf = (text: string) => `> ${firstLine(text).slice(0, QUOTE_MAX)}\n\n`;
