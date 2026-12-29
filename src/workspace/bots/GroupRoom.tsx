import { useEffect, useRef, useState } from "react";
import { BotAvatar } from "../../shared/BotAvatar";
import { quoteOf } from "../../shared/agent/AnswerBar";
import { WaitingNote } from "../../shared/agent/notes";
import { Ripple } from "../../shared/agent/Thinking";
import { formatWhen } from "../../shared/format";
import { useHost } from "../../shared/host";
import { ArrowUpIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { MarkdownView } from "../../shared/MarkdownView";
import { ConfirmDelete, MoreButton } from "../../shared/menu";
import { PanelHead, Unfold } from "../../shared/panels";
import type { Bot, TeamBoard, TeamMessage } from "../../shared/types";
import { CopyButton } from "../../shared/ui";
import { useFollow } from "../../shared/useFollow";
import { Composer, type ComposerHandle } from "../chat/Composer";
import { useAsked, useConversation, useRunning } from "../chat/live";
import { Part } from "../chat/Messages";
import type { LiveTurn } from "../chat/timeline";
import { goalFromTalk } from "./status";

const PAGE = 80;
/** What a bot answers with when it has nothing to add. Matches `PASS` in engine/team_group.rs. */
const PASS = "略过";
const PRIVATE_KEY = "glimpse.group.private";

/** What was said between `bot` and one other, you or another bot. */
const privately = (messages: TeamMessage[], bot: string) => messages.filter((m) => m.recipient !== null && (m.sender === bot || m.recipient === bot));

/** The last private message you have read, by group and bot. */
function useRead(teamId: string) {
  const [read, setRead] = useState<Record<string, string>>(() => JSON.parse(localStorage.getItem(PRIVATE_KEY) ?? "{}"));
  const mark = (bot: string, message: string) =>
    setRead((cur) => {
      const next = { ...cur, [`${teamId}|${bot}`]: message };
      localStorage.setItem(PRIVATE_KEY, JSON.stringify(next));
      return next;
    });
  return { readUpTo: (bot: string) => read[`${teamId}|${bot}`], mark };
}

/** Whom you talk to here: everyone, or one of them alone. */
function Rooms({ members, peer, news, onPick }: { members: Bot[]; peer: string | null; news: (bot: string) => boolean; onPick: (bot: string | null) => void }) {
  return (
    <div role="group" aria-label="跟谁说" className="chat-column pb-2 flex flex-wrap items-center gap-1.5">
      <button type="button" aria-pressed={peer === null} data-active={peer === null} onClick={() => onPick(null)} className="ui-pick">
        群聊
      </button>
      <span className="ml-2.5 mr-0.5 text-ui text-[var(--text-muted)]">私聊</span>
      {members.map((b) => (
        <button
          key={b.id}
          type="button"
          title={`只跟 ${b.handle} 说`}
          aria-label={`私聊 ${b.handle}${news(b.id) ? "，有新的话" : ""}`}
          aria-pressed={peer === b.id}
          data-active={peer === b.id}
          onClick={() => onPick(b.id)}
          className="ui-pick !pl-1.5"
        >
          <BotAvatar bot={b} state="idle" size={22} frozen />
          {b.handle}
          {news(b.id) && <span aria-hidden="true" className="w-1.5 h-1.5 rounded-full bg-[var(--accent)]" />}
        </button>
      ))}
    </div>
  );
}

/** Its name and who is in it. */
function About({ name, members, bots, onSave }: { name: string; members: string[]; bots: Bot[]; onSave: (name: string, members: string[]) => void }) {
  const [text, setText] = useState(name);
  const [inside, setInside] = useState(members);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (text.trim() && inside.length > 0) onSave(text.trim(), inside);
      }}
      className="chat-column pt-1 pb-4 space-y-3"
    >
      <div className="flex gap-2">
        <input aria-label="群聊的名字" value={text} onChange={(e) => setText(e.target.value)} className="ui-input flex-1 min-w-0" />
        <button type="submit" disabled={!text.trim() || inside.length === 0} className="ui-btn ui-btn-primary">
          好了
        </button>
      </div>
      <div role="group" aria-label="群里有谁" className="flex flex-wrap gap-1.5">
        {bots.map((b) => {
          const on = inside.includes(b.id);
          return (
            <button
              key={b.id}
              type="button"
              title={b.name}
              aria-pressed={on}
              data-active={on}
              onClick={() => setInside((cur) => (on ? cur.filter((x) => x !== b.id) : [...cur, b.id]))}
              className="ui-pick !h-10 !pl-2"
            >
              <BotAvatar bot={b} state="idle" size={24} frozen={!on} />
              {b.handle}
            </button>
          );
        })}
      </div>
    </form>
  );
}

function Said({
  message: m,
  who,
  to,
  onOpen,
  onAnswer,
}: {
  message: TeamMessage;
  who: Bot | undefined;
  /** The other bot it was said to alone. */
  to?: string;
  onOpen?: () => void;
  onAnswer?: () => void;
}) {
  if (m.sender === "user") {
    return (
      <div className="msg-cv msg-in flex justify-end">
        <div className="msg-you" title={formatWhen(m.created_at)}>
          {m.content}
        </div>
      </div>
    );
  }
  return (
    <div className="msg-cv group group-row">
      {who ? <BotAvatar bot={who} state="idle" size={32} frozen /> : <span className="w-8" />}
      <div className="min-w-0">
        <div className="flex items-center gap-2 h-6 text-ui text-[var(--text-muted)]">
          <button type="button" disabled={!onOpen} title="看它是怎么做的" onClick={onOpen} className="font-semibold text-[var(--text-primary)] enabled:cursor-pointer enabled:hover:underline">
            {who?.handle ?? "已删除的 Bot"}
          </button>
          {to && <span>对 {to} 说</span>}
          <span>{formatWhen(m.created_at)}</span>
          <span className="flex opacity-0 group-hover:opacity-100 focus-within:opacity-100 transition-opacity">
            <CopyButton text={m.content} size="xs" />
            {onAnswer && (
              <button type="button" onClick={onAnswer} className="ui-link px-1.5">
                回它
              </button>
            )}
          </span>
        </div>
        <div className="text-title leading-[1.75]">
          <MarkdownView content={m.content} />
        </div>
      </div>
    </div>
  );
}

/** What someone who is speaking does and says right now. */
function Saying({ who, sessionId }: { who: Bot; sessionId: string }) {
  const { now: current } = useConversation(sessionId);
  const last = useRef<LiveTurn | null>(null);
  if (current) last.current = current;
  const now = last.current;
  const parts = (now?.parts ?? []).filter((p) => p.kind !== "text" || !PASS.startsWith(p.text.trim().slice(0, PASS.length)));
  const calling = parts[parts.length - 1]?.kind === "tools";
  return (
    <div className="msg-in group-row">
      <BotAvatar bot={who} state={calling ? "working" : "thinking"} size={32} />
      <div className="min-w-0 space-y-3">
        <div className="flex items-center h-6 text-ui font-semibold">{who.handle}</div>
        {parts.map((p) => (
          <Part key={p.id} part={p} />
        ))}
        {parts.length === 0 && (
          <p className="text-[var(--text-muted)]">
            <Ripple text="在想怎么说" />
          </p>
        )}
      </div>
    </div>
  );
}

/** A group: you and some bots, talking for as long as anyone likes. */
export function GroupRoom({
  board: { team, messages, seats },
  bots,
  onChanged,
  onStarted,
  onDeleted,
}: {
  board: TeamBoard;
  bots: Bot[];
  onChanged: () => void;
  onStarted: (teamId: string) => void;
  onDeleted: () => void;
}) {
  const { openSession } = useHost();
  const composer = useRef<ComposerHandle>(null);
  const { box, content, away, toEnd } = useFollow();
  const [limit, setLimit] = useState(PAGE);
  const [about, setAbout] = useState(false);
  const [error, setError] = useState("");
  const running = useRunning();
  const asked = useAsked();
  const members = bots.filter((b) => team.members.includes(b.id));
  const talking = team.status === "talking";

  const [picked, setPicked] = useState<string | null>(null);
  const peer = members.find((b) => b.id === picked) ?? null;
  const { readUpTo, mark } = useRead(team.id);
  const lastOf = (bot: string) => privately(messages, bot).filter((m) => m.sender !== "user").pop()?.id;
  const shown = peer ? privately(messages, peer.id) : messages.filter((m) => m.recipient === null);
  const latest = peer && lastOf(peer.id);
  useEffect(() => {
    if (peer && latest && readUpTo(peer.id) !== latest) mark(peer.id, latest);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [peer?.id, latest]);

  // Several can speak at once. Each stays until what it said is here, so nothing blinks in between.
  const [turns, setTurns] = useState<{ sid: string; bot: string; to: string | null; after: number }[]>([]);
  const live = talking ? seats.filter((s) => running.has(s.session_id)) : [];
  const said = (bot: string, to: string | null) => messages.filter((m) => m.sender === bot && m.recipient === to).length;
  const liveIds = live.map((s) => `${s.session_id}${s.to ?? ""}`).join();
  useEffect(() => {
    const on = (sid: string) => live.some((s) => s.session_id === sid);
    setTurns((cur) => [
      ...cur.filter((t) => said(t.bot, t.to) === t.after && !live.some((s) => s.session_id === t.sid && s.to !== t.to)),
      ...live
        .filter((s) => !cur.some((t) => t.sid === s.session_id && t.to === s.to && said(t.bot, t.to) === t.after))
        .map((s) => ({ sid: s.session_id, bot: s.bot_id, to: s.to, after: said(s.bot_id, s.to) })),
    ]);
    // One that let it pass leaves nothing behind.
    const wait = window.setTimeout(() => setTurns((cur) => (cur.every((t) => on(t.sid)) ? cur : cur.filter((t) => on(t.sid)))), 1500);
    return () => window.clearTimeout(wait);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [liveIds, messages.length]);
  const speaking = turns.flatMap((t) => {
    const who = bots.find((b) => b.id === t.bot);
    return talking && who && said(t.bot, t.to) === t.after ? [{ ...t, who }] : [];
  });
  const speakingHere = speaking.filter((t) => (peer ? t.to !== null && (t.bot === peer.id || t.to === peer.id) : t.to === null));
  // Until someone begins, it is being decided whom the last words concern.
  const unanswered = talking && speakingHere.length === 0 && shown[shown.length - 1]?.sender === "user";
  const waiting = speaking.flatMap(({ sid, who }) => (asked[sid] ? [{ card: asked[sid], who: who.handle }] : []));

  const attempt = (work: Promise<unknown>): Promise<boolean> => {
    setError("");
    return work.then(
      () => {
        onChanged();
        return true;
      },
      (e) => {
        setError(String(e));
        return false;
      }
    );
  };
  const nameOf = (id: string) => (id === "user" ? "用户" : (bots.find((b) => b.id === id)?.handle ?? "已删除的 Bot"));
  const split = () => {
    const workers = members.length > 1 ? members.filter((b) => b.handle.toLowerCase() !== "lead") : members;
    void api
      .startTeam(goalFromTalk(team, messages.filter((m) => m.recipient === null).map((m) => `${nameOf(m.sender)}：${m.content}`)), workers.map((b) => b.id), team.project_id)
      .then(onStarted, (e) => setError(String(e)));
  };
  const hidden = Math.max(0, shown.length - limit);
  const problem = error || team.note;

  return (
    <section aria-label={team.goal} className="ui-panel flex-1 flex flex-col">
      <PanelHead
        lead={
          <span className="flex -space-x-2.5">
            {members.slice(0, 4).map((b) => {
              const on = speaking.some((t) => t.bot === b.id);
              return <BotAvatar key={b.id} bot={b} state={on ? "working" : "idle"} size={32} frozen={!on} />;
            })}
          </span>
        }
        title={team.goal}
        meta={["你", ...members.map((b) => b.handle)].join("、")}
        more="改名字和群里的人"
        open={about}
        onMore={() => setAbout((v) => !v)}
      >
        <MoreButton
          size="md"
          items={[
            { label: "照商量好的分工去做", onPick: split },
            { label: "改名字和群里的人", onPick: () => setAbout(true) },
          ]}
        />
        <ConfirmDelete label="删除群聊" note="聊天记录会一起删掉" onConfirm={() => void api.deleteTeam(team.id).then(onDeleted, (e) => setError(String(e)))} />
      </PanelHead>
      <Unfold open={about}>
        <About
          name={team.goal}
          members={team.members}
          bots={bots}
          onSave={(name, ids) => void attempt(api.changeGroup(team.id, name, ids)).then((ok) => ok && setAbout(false))}
        />
      </Unfold>
      <Rooms
        members={members}
        peer={peer?.id ?? null}
        news={(bot) => bot !== peer?.id && lastOf(bot) !== undefined && lastOf(bot) !== readUpTo(bot)}
        onPick={(bot) => {
          setPicked(bot);
          setLimit(PAGE);
          toEnd();
        }}
      />

      <div className="relative flex-1 min-h-0">
        <div ref={box} className="h-full overflow-y-auto glass-scroll">
          <div ref={content} className="chat-column py-5 flex flex-col gap-5">
            {hidden > 0 && (
              <button type="button" onClick={() => setLimit((n) => n + PAGE)} className="ui-btn ui-btn-sm mx-auto">
                更早的 {hidden} 条
              </button>
            )}
            {shown.length === 0 && peer && (
              <p className="py-10 text-center text-ui text-[var(--text-muted)]">这里说的话只有你和 {peer.handle} 看得到</p>
            )}
            {shown.slice(hidden).map((m) => {
              const seat = seats.find((s) => s.bot_id === m.sender);
              const who = members.find((b) => b.id === m.sender);
              return (
                <Said
                  key={m.id}
                  message={m}
                  who={bots.find((b) => b.id === m.sender)}
                  to={m.recipient && m.recipient !== "user" ? nameOf(m.recipient) : undefined}
                  onOpen={seat && (() => openSession(seat.session_id))}
                  onAnswer={who && (!peer || who.id === peer.id) ? () => composer.current?.fill(`${peer ? "" : `@${who.handle} `}${quoteOf(m.content)}`) : undefined}
                />
              );
            })}
            {speakingHere.map((t) => (
              <Saying key={`${t.sid}|${t.to ?? ""}|${t.after}`} who={t.who} sessionId={t.sid} />
            ))}
            {unanswered && (
              <p className="text-ui text-[var(--text-muted)]">
                <Ripple text={peer ? `等 ${peer.handle} 回` : "看看谁来答"} />
              </p>
            )}
            {problem && (
              <p role="alert" className="text-ui text-[var(--danger)]">
                {problem}
              </p>
            )}
          </div>
        </div>
        {away && (
          <button type="button" aria-label="回到底部" title="回到底部" onClick={toEnd} className="chat-to-end">
            <ArrowUpIcon className="w-4 h-4 rotate-180" />
          </button>
        )}
      </div>

      <div className="chat-foot">
        <Composer
          ref={composer}
          label={peer ? `只跟 ${peer.handle} 说的话` : "在群里说的话"}
          placeholder={peer ? `只有你和 ${peer.handle} 看得到` : talking ? "随时插话，大家接着就能看到" : "说给大家听，或者用 @ 点名"}
          bots={peer ? undefined : members}
          running={talking}
          asking={waiting.length > 0}
          note={
            waiting.length > 0 &&
            waiting.map(({ card, who }) => <WaitingNote key={card.id} card={card} who={who} onRespond={(ok) => void attempt(api.respondAgentTool(card.id, ok))} />)
          }
          onSend={({ text }) => {
            toEnd();
            return attempt(api.sayInGroup(team.id, text, peer?.id ?? null));
          }}
          onStop={() => void attempt(api.stopTeam(team.id))}
        />
      </div>
    </section>
  );
}
