import type { ReactNode } from "react";
import { BotAvatar } from "../../shared/BotAvatar";
import type { Bot } from "../../shared/types";

const STARTERS = ["把今天的待办排个先后", "解释一下我刚复制的报错", "帮我写一封请假邮件", "总结最近没做完的事"];

/** Before the first message: the box in the middle, a few ways to start, and who else could take it. */
export function NewChat({
  bots,
  onOpenBot,
  onDraft,
  children,
}: {
  bots: Bot[];
  onOpenBot: (botId: string) => void;
  onDraft: (text: string) => void;
  /** The composer. */
  children: ReactNode;
}) {
  return (
    <div className="flex-1 min-h-0 overflow-y-auto glass-scroll">
      <div className="min-h-full flex flex-col justify-center chat-column pb-24">
        <h2 className="mb-6 text-center text-display font-semibold tracking-tight">想做点什么？</h2>
        {children}
        <div className="mt-3 flex flex-wrap justify-center">
          {STARTERS.map((s) => (
            <button key={s} type="button" onClick={() => onDraft(s)} className="ui-chip">
              {s}
            </button>
          ))}
        </div>
        {bots.length > 0 && (
          <div className="mt-12 flex flex-wrap justify-center gap-x-1">
            {bots.map((b) => (
              <button key={b.id} type="button" title={`交给 ${b.handle}，${b.name}`} onClick={() => onOpenBot(b.id)} className="bot-tile">
                <BotAvatar bot={b} size={36} />
                {b.handle}
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
