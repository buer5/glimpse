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
import { useConversation, useRunning } from "../chat/live";
import { Part } from "../chat/Messages";
import type { LiveTurn } from "../chat/timeline";
import { goalFromTalk } from "./status";

const PAGE = 80;
/** What a bot answers with when it has nothing to add. Matches `PASS` in engine/team_group.rs. */
const PASS = "略过";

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

function Said({ message: m, who, onOpen, onAnswer }: { message: TeamMessage; who: Bot | undefined; onOpen?: () => void; onAnswer?: () => void }) {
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
          </span>
        </div>
        <div className="text-title leading-[1.75]">
          <MarkdownView content={m.content} />
        </div>
      </div>
    </div>
  );
}

/** What the one whose turn it is does and says right now. */
function Saying({ who, now }: { who: Bot; now: LiveTurn | null }) {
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
  const members = bots.filter((b) => team.members.includes(b.id));
  const talking = team.status === "talking";

  // Whoever has the word keeps it until what it said is here, so nothing blinks in between.
  const live = seats.find((s) => running.has(s.session_id));
  const [turn, setTurn] = useState<{ sid: string; bot: string; after: number } | null>(null);
  useEffect(() => {
    if (live) setTurn({ sid: live.session_id, bot: live.bot_id, after: messages.filter((m) => m.sender === live.bot_id).length });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [live?.session_id]);
  const speaking = talking && turn && messages.filter((m) => m.sender === turn.bot).length === turn.after ? turn : null;
  const { now, waiting } = useConversation(speaking?.sid ?? null);
  const last = useRef<{ turn: typeof turn; now: LiveTurn | null }>({ turn: null, now: null });
  if (now || last.current.turn !== speaking) last.current = { turn: speaking, now };
  const speaker = bots.find((b) => b.id === speaking?.bot);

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
      .startTeam(goalFromTalk(team, messages.map((m) => `${nameOf(m.sender)}：${m.content}`)), workers.map((b) => b.id), team.project_id)
      .then(onStarted, (e) => setError(String(e)));
  };
  const hidden = Math.max(0, messages.length - limit);
  const problem = error || team.note;

  return (
    <section aria-label={team.goal} className="ui-panel flex-1 flex flex-col">
      <PanelHead
        lead={
          <span className="flex -space-x-2.5">
            {members.slice(0, 4).map((b) => (
              <BotAvatar key={b.id} bot={b} state={b === speaker ? "working" : "idle"} size={32} frozen={b !== speaker} />
            ))}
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

      <div className="relative flex-1 min-h-0">
        <div ref={box} className="h-full overflow-y-auto glass-scroll">
          <div ref={content} className="chat-column py-5 flex flex-col gap-5">
            {hidden > 0 && (
              <button type="button" onClick={() => setLimit((n) => n + PAGE)} className="ui-btn ui-btn-sm mx-auto">
                更早的 {hidden} 条
              </button>
            )}
            {messages.slice(hidden).map((m) => {
              const seat = seats.find((s) => s.bot_id === m.sender);
              const who = members.find((b) => b.id === m.sender);
              return (
                <Said
                  key={m.id}
                  message={m}
                  who={bots.find((b) => b.id === m.sender)}
                  onOpen={seat && (() => openSession(seat.session_id))}
                  onAnswer={who && (() => composer.current?.fill(`@${who.handle} ${quoteOf(m.content)}`))}
                />
              );
            })}
            {speaker && <Saying key={`${speaking!.sid}|${speaking!.after}`} who={speaker} now={last.current.now} />}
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
          asking={waiting !== null}
          note={waiting && speaker && <WaitingNote card={waiting} who={speaker.handle} onRespond={(ok) => void attempt(api.respondAgentTool(waiting.id, ok))} />}
          onSend={({ text }) => {
            toEnd();
            return attempt(api.sayInGroup(team.id, text));
          }}
          onStop={() => void attempt(api.stopTeam(team.id))}
        />
      </div>
    </section>
  );
}
