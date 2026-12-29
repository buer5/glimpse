import { useState, type ReactNode } from "react";
import { BotAvatar } from "../../shared/BotAvatar";
import { CloseIcon } from "../../shared/icons";
import type { Bot, TeamMessage } from "../../shared/types";
import { IconButton } from "../../shared/ui";
import { useFollow } from "../../shared/useFollow";
import { Composer } from "../chat/Composer";

const READ_KEY = "glimpse.group.private";

/** What a private talk goes by: everyone in it. Matches `room_of` in storage/team.rs. */
export const roomOf = (ids: string[]) => [...new Set(ids)].sort().join(",");
/** The private talk a message belongs to; `null` for what is said to everyone. */
export const roomOfMessage = (m: TeamMessage) => (m.recipient === null ? null : roomOf([m.sender, ...m.recipient.split(",")]));

/** The last private message you have read, by group and talk. */
export function useRead(teamId: string) {
  const [read, setRead] = useState<Record<string, string>>(() => JSON.parse(localStorage.getItem(READ_KEY) ?? "{}"));
  const mark = (room: string, message: string) =>
    setRead((cur) => {
      const next = { ...cur, [`${teamId}|${room}`]: message };
      localStorage.setItem(READ_KEY, JSON.stringify(next));
      return next;
    });
  return { readUpTo: (room: string) => read[`${teamId}|${room}`], mark };
}

/** 「你和 Scout、Builder」, with you first. */
const listed = (names: string[]) => (names[0] === "你" && names.length > 1 ? `你和 ${names.slice(1).join("、")}` : names.join("、"));

/** One grey line in the group for what some said among themselves there. */
export function PrivateLine({ messages, nameOf, unread, active, onOpen }: { messages: TeamMessage[]; nameOf: (id: string) => string; unread: boolean; active: boolean; onOpen: () => void }) {
  const { sender, recipient } = messages[0];
  const others = recipient!.split(",").map(nameOf);
  const whom = listed([...others].sort((a, b) => Number(b === "你") - Number(a === "你")));
  return (
    <button type="button" aria-pressed={active} onClick={onOpen} className="group-line">
      {nameOf(sender)}
      {sender === "user" ? "" : " "}私下找了{whom.startsWith("你") ? "" : " "}
      {whom} · {messages.length} 句
      {unread && <span role="img" aria-label="没看过" className="w-1.5 h-1.5 rounded-full bg-[var(--accent)]" />}
    </button>
  );
}

/** A talk some of the group have among themselves, beside the group. Yours can be with several of them. */
export function PrivateTalk({
  who,
  members,
  nameOf,
  count,
  waiting,
  busy,
  children,
  onWho,
  onSend,
  onStop,
  onClose,
}: {
  /** Everyone in it, you as `user`. */
  who: string[];
  members: Bot[];
  nameOf: (id: string) => string;
  /** How much was said so far. */
  count: number;
  /** Nobody has begun to answer you yet. */
  waiting: ReactNode;
  busy: boolean;
  children: ReactNode;
  onWho: (who: string[]) => void;
  onSend: (text: string, to: string[]) => Promise<boolean>;
  onStop: () => void;
  onClose: () => void;
}) {
  const { box, content, toEnd } = useFollow();
  const mine = who.includes("user");
  const chosen = who.filter((id) => id !== "user");
  const gone = chosen.some((id) => !members.some((b) => b.id === id));
  return (
    <aside aria-label="临时会话" className="private-talk">
      <header className="flex items-center gap-2 min-h-[52px] pl-5 pr-3">
        <h2 className="min-w-0 flex-1 truncate font-semibold">{mine ? "临时会话" : `${chosen.map(nameOf).join("、")} 的临时会话`}</h2>
        <IconButton label="关掉" onClick={onClose}>
          <CloseIcon />
        </IconButton>
      </header>
      {mine && (
        <div role="group" aria-label="跟谁说，可以选几个" className="flex flex-wrap gap-1.5 px-5 pb-3">
          {members.map((b) => {
            const on = chosen.includes(b.id);
            return (
              <button
                key={b.id}
                type="button"
                title={b.name}
                aria-pressed={on}
                data-active={on}
                onClick={() => {
                  onWho(on ? who.filter((id) => id !== b.id) : [...who, b.id]);
                  toEnd();
                }}
                className="ui-pick !pl-1.5"
              >
                <BotAvatar bot={b} state="idle" size={22} frozen />
                {b.handle}
              </button>
            );
          })}
        </div>
      )}
      <div ref={box} className="flex-1 min-h-0 overflow-y-auto glass-scroll">
        <div ref={content} className="px-5 py-3 flex flex-col gap-5">
          {count === 0 && (
            <p className="py-10 text-center text-ui text-[var(--text-muted)]">{chosen.length === 0 ? "选一个或几个 Bot，私下说几句" : `只有你和 ${chosen.map(nameOf).join("、")} 看得到`}</p>
          )}
          {children}
          {waiting}
        </div>
      </div>
      <div className="px-4 pb-5 pt-1">
        {!mine ? (
          <button type="button" onClick={() => onWho(["user", ...chosen])} disabled={gone} className="ui-btn w-full">
            跟他们一起聊
          </button>
        ) : gone ? (
          <p className="text-center text-ui text-[var(--text-muted)]">里面有 Bot 已经不在群里了</p>
        ) : (
          chosen.length > 0 && (
            <Composer
              label="临时会话里说的话"
              placeholder="私下说"
              bots={chosen.length > 1 ? members.filter((b) => chosen.includes(b.id)) : undefined}
              running={busy}
              onSend={({ text }) => {
                toEnd();
                return onSend(text, chosen);
              }}
              onStop={onStop}
            />
          )
        )}
      </div>
    </aside>
  );
}
