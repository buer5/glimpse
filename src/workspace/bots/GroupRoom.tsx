import { Fragment, useEffect, useRef, useState } from "react";
import { BotAvatar } from "../../shared/BotAvatar";
import { quoteOf } from "../../shared/agent/AnswerBar";
import { WaitingNote } from "../../shared/agent/notes";
import { ToolActivity } from "../../shared/agent/activity";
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
import { useAsked, useParts, useRunning, useTurn, useTurns, type Turn } from "../chat/live";
import { PrivateLine, PrivateTalk, roomOf, roomOfMessage, useRead } from "./PrivateTalk";
import { goalFromTalk } from "./status";

const PAGE = 80;
/** What a bot answers with when it has nothing to add. Matches `PASS` in engine/team_group.rs. */
const PASS = "略过";
/** A pass can have a few words of excuse. */
const PASS_CHARS = 18;

const passes = (text: string) => PASS.startsWith(text.slice(0, PASS.length)) && text.length <= PASS_CHARS;

/** The words of a turn the way they stay in the group, as `worth_saying` in engine/team_group.rs puts them together. */
function wordsOf(texts: string[]): string {
  const said: string[] = [];
  for (const text of texts.map((t) => t.trim().replace(/\n\s*「?略过」?。?$/, "").trim())) {
    if (!passes(text) && !said.some((s) => s.includes(text))) said.push(text);
  }
  return said.join("\n\n");
}

/** Whether a turn has nothing to show yet. */
const silent = (turn: Turn | undefined) => !turn || (turn.cards.length === 0 && wordsOf(Object.values(turn.text)) === "");

/** What the group shows in order: what was said to everyone, and a line for each stretch some spent among themselves. */
type Entry = { kind: "said"; message: TeamMessage } | { kind: "private"; room: string; messages: TeamMessage[] };

function entriesOf(messages: TeamMessage[]): Entry[] {
  const out: Entry[] = [];
  // The private stretches since the last thing everyone heard.
  let open = new Map<string, TeamMessage[]>();
  for (const m of messages) {
    const room = roomOfMessage(m);
    if (room === null) {
      out.push({ kind: "said", message: m });
      open = new Map();
      continue;
    }
    const here = open.get(room);
    if (here) here.push(m);
    else {
      const list = [m];
      open.set(room, list);
      out.push({ kind: "private", room, messages: list });
    }
  }
  return out;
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
  onOpen,
  onAnswer,
  onPrivate,
}: {
  message: TeamMessage;
  who: Bot | undefined;
  onOpen?: () => void;
  onAnswer?: () => void;
  onPrivate?: () => void;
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
          <span>{formatWhen(m.created_at)}</span>
          <span className="flex opacity-0 group-hover:opacity-100 focus-within:opacity-100 transition-opacity">
            <CopyButton text={m.content} size="xs" />
            {onAnswer && (
              <button type="button" onClick={onAnswer} className="ui-link px-1.5">
                回它
              </button>
            )}
            {onPrivate && (
              <button type="button" onClick={onPrivate} className="ui-link px-1.5">
                私聊
              </button>
            )}
          </span>
        </div>
        {m.did > 0 && (
          <button type="button" disabled={!onOpen} title="看它是怎么做的" onClick={onOpen} className="flex items-center h-5 mb-1 text-ui text-[var(--text-muted)] enabled:cursor-pointer enabled:hover:text-[var(--text-primary)]">
            做了 {m.did} 步
          </button>
        )}
        <div className="text-title leading-[1.75]">
          <MarkdownView content={m.content} />
        </div>
      </div>
    </div>
  );
}

/** What someone who is speaking does and says right now, laid out the way it stays. Nothing until there is something. */
function Saying({ who, sessionId }: { who: Bot; sessionId: string }) {
  const current = useTurn(sessionId);
  // Kept until the message is here.
  const last = useRef(current);
  if (current) last.current = current;
  const parts = useParts(last.current);
  const cards = parts.flatMap((p) => (p.kind === "tools" ? p.cards : p.kind === "ask" ? [p.card] : []));
  const words = wordsOf(parts.flatMap((p) => (p.kind === "text" ? [p.text] : [])));
  if (cards.length === 0 && !words) return null;
  return (
    <div className="msg-in group-row">
      <BotAvatar bot={who} state={parts[parts.length - 1]?.kind === "tools" ? "working" : "thinking"} size={32} />
      <div className="min-w-0">
        <div className="flex items-center h-6 text-ui font-semibold">{who.handle}</div>
        {cards.length > 0 && (
          <div className="mb-1">
            <ToolActivity cards={cards} />
          </div>
        )}
        {words && (
          <div className="text-title leading-[1.75]">
            <MarkdownView content={words} />
          </div>
        )}
      </div>
    </div>
  );
}

/** One line for everyone who has not begun to speak yet. */
function Pondering({ by, waiting }: { by: { sid: string; who: Bot }[]; waiting: boolean }) {
  const turns = useTurns();
  const names = by.filter((t) => !turns[t.sid]?.done && silent(turns[t.sid])).map((t) => t.who.handle);
  if (names.length === 0 && !waiting) return null;
  return (
    <p role="status" className="pl-[44px] text-ui text-[var(--text-muted)]">
      <Ripple text={names.length > 0 ? `${names.join("、")}\u00a0在想` : "在想"} />
    </p>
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

  const { readUpTo, mark } = useRead(team.id);
  // The private talk beside the group, by who is in it.
  const [aside, setAside] = useState<string[] | null>(null);
  const room = aside && roomOf(aside);
  const inRoom = (r: string) => messages.filter((m) => roomOfMessage(m) === r);
  const asideMessages = room ? inRoom(room) : [];
  const latest = asideMessages[asideMessages.length - 1]?.id;
  useEffect(() => {
    if (room && latest && readUpTo(room) !== latest) mark(room, latest);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [room, latest]);
  /** Whether something was said to you there that you have not looked at. */
  const news = (r: string) => {
    const last = inRoom(r).filter((m) => m.sender !== "user").pop();
    if (r === room || !r.split(",").includes("user") || !last) return false;
    const all = inRoom(r);
    return all.findIndex((m) => m.id === last.id) > all.findIndex((m) => m.id === readUpTo(r));
  };
  const entries = entriesOf(messages);

  // Several can speak at once. Each stays until what it said is here, so nothing blinks in between.
  const [turns, setTurns] = useState<{ sid: string; bot: string; to: string | null; after: number }[]>([]);
  const live = talking ? seats.filter((s) => running.has(s.session_id)) : [];
  const said = (bot: string, to: string | null) => messages.filter((m) => m.sender === bot && roomOfMessage(m) === to).length;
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
  const inGroup = speaking.filter((t) => t.to === null);
  const inAside = speaking.filter((t) => t.to !== null && t.to === room);
  /** You said something, and nobody has begun yet. */
  const unanswered = (said: TeamMessage[], by: unknown[]) => talking && by.length === 0 && said[said.length - 1]?.sender === "user";
  const open = messages.filter((m) => m.recipient === null);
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
  const nameOf = (id: string) => (id === "user" ? "你" : (bots.find((b) => b.id === id)?.handle ?? "已删除的 Bot"));
  const split = () => {
    const workers = members.length > 1 ? members.filter((b) => b.handle.toLowerCase() !== "lead") : members;
    void api
      .startTeam(goalFromTalk(team, open.map((m) => `${m.sender === "user" ? "用户" : nameOf(m.sender)}：${m.content}`)), workers.map((b) => b.id), team.project_id)
      .then(onStarted, (e) => setError(String(e)));
  };
  const hidden = Math.max(0, entries.length - limit);
  const problem = error || team.note;
  const saidRow = (m: TeamMessage, answer?: () => void, whisper?: () => void) => {
    const seat = seats.find((s) => s.bot_id === m.sender);
    return (
      <Said key={m.id} message={m} who={bots.find((b) => b.id === m.sender)} onOpen={seat && (() => openSession(seat.session_id))} onAnswer={answer} onPrivate={whisper} />
    );
  };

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
        <button type="button" aria-pressed={aside !== null} onClick={() => setAside(aside ? null : ["user"])} className="ui-btn ui-btn-sm">
          私聊
        </button>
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
      <div className="relative flex-1 min-h-0 flex">
        <div className="flex-1 min-w-0 flex flex-col">
          <div className="relative flex-1 min-h-0">
            <div ref={box} className="h-full overflow-y-auto glass-scroll">
              <div ref={content} className="chat-column py-5 flex flex-col gap-5">
                {hidden > 0 && (
                  <button type="button" onClick={() => setLimit((n) => n + PAGE)} className="ui-btn ui-btn-sm mx-auto">
                    更早的 {hidden} 条
                  </button>
                )}
                {entries.slice(hidden).map((e) => {
                  if (e.kind === "private") {
                    return (
                      <PrivateLine
                        key={e.messages[0].id}
                        messages={e.messages}
                        nameOf={nameOf}
                        unread={news(e.room)}
                        active={e.room === room}
                        onOpen={() => setAside(e.room === room ? null : e.room.split(","))}
                      />
                    );
                  }
                  const m = e.message;
                  const who = members.find((b) => b.id === m.sender);
                  const row = saidRow(m, who && (() => composer.current?.fill(`@${who.handle} ${quoteOf(m.content)}`)), who && (() => setAside(["user", who.id])));
                  return m.opens ? (
                    <Fragment key={m.id}>
                      <p className="group-line">{nameOf(m.sender)} 主动开了口</p>
                      {row}
                    </Fragment>
                  ) : (
                    row
                  );
                })}
                {inGroup.map((t) => (
                  <Saying key={`${t.sid}|${t.after}`} who={t.who} sessionId={t.sid} />
                ))}
                <Pondering by={inGroup} waiting={unanswered(open, inGroup)} />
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
              label="在群里说的话"
              placeholder={talking ? "随时插话，大家接着就能看到" : "说给大家听，或者用 @ 点名"}
              bots={members}
              running={talking}
              asking={waiting.length > 0}
              note={
                waiting.length > 0 &&
                waiting.map(({ card, who }) => <WaitingNote key={card.id} card={card} who={who} onRespond={(ok) => void attempt(api.respondAgentTool(card.id, ok))} />)
              }
              onSend={({ text }) => {
                toEnd();
                return attempt(api.sayInGroup(team.id, text, []));
              }}
              onStop={() => void attempt(api.stopTeam(team.id))}
            />
          </div>
        </div>
        {aside && (
          <PrivateTalk
            who={aside}
            members={members}
            nameOf={nameOf}
            count={asideMessages.length + inAside.length}
            waiting={<Pondering by={inAside} waiting={unanswered(asideMessages, inAside)} />}
            busy={talking}
            onWho={setAside}
            onSend={(text, to) => attempt(api.sayInGroup(team.id, text, to))}
            onStop={() => void attempt(api.stopTeam(team.id))}
            onClose={() => setAside(null)}
          >
            {asideMessages.map((m) => saidRow(m))}
            {inAside.map((t) => (
              <Saying key={`${t.sid}|${t.to}|${t.after}`} who={t.who} sessionId={t.sid} />
            ))}
          </PrivateTalk>
        )}
      </div>
    </section>
  );
}
