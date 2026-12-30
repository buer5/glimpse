import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { extractFollowups, parseCard } from "../../shared/agent/protocol";
import { api } from "../../shared/ipc";
import type { AgentEvent, MessageItem, ToolCard } from "../../shared/types";
import { addCard, addText, beforeLive, buildTimeline, type LiveTurn, type TurnPart } from "./timeline";

/** An answer as it comes in: a chat reply, or an agent's run. */
export interface Turn {
  /** The chat message a reply answers; an agent's run has none. */
  request?: string;
  /** `null` when it was already going before this window looked. */
  startedAt: number | null;
  /** The ids of what it did and said, in order. */
  order: string[];
  cards: ToolCard[];
  text: Record<string, string>;
  budget?: Extract<AgentEvent, { kind: "budget" }>;
  done: boolean;
  /** You ended it before it was through. */
  stopped: boolean;
  error: string | null;
}

const newRun = (startedAt: number | null = Date.now()): Turn => ({
  startedAt,
  order: [],
  cards: [],
  text: {},
  done: false,
  stopped: false,
  error: null,
});

/** Stands in for a run that has not reported anything yet. */
export const UNKNOWN_RUN = newRun(null);

const inOrder = (turn: Turn, id: string) => (turn.order.includes(id) ? turn.order : [...turn.order, id]);

const said = (turn: Turn, id: string, text: string): Turn => ({
  ...turn,
  order: inOrder(turn, id),
  text: { ...turn.text, [id]: text },
});

const did = (turn: Turn, card: ToolCard): Turn => ({
  ...turn,
  order: inOrder(turn, card.id),
  cards: turn.cards.some((c) => c.id === card.id) ? turn.cards.map((c) => (c.id === card.id ? card : c)) : [...turn.cards, card],
});

/** The turn the way the history will show it. */
function partsOf(turn: Turn): TurnPart[] {
  const parts: TurnPart[] = [];
  const cards = new Map(turn.cards.map((c) => [c.id, c]));
  for (const id of turn.order) {
    const card = cards.get(id);
    if (card) addCard(parts, card);
    else addText(parts, id, turn.text[id]);
  }
  return parts;
}

function advance(prev: Turn | undefined, ev: AgentEvent): Turn | undefined {
  const run = prev && !prev.request && !prev.done ? prev : newRun();
  switch (ev.kind) {
    case "delta":
      return said(run, ev.step_id, (run.text[ev.step_id] ?? "") + ev.text);
    case "step_text":
      return said(run, ev.step_id, ev.text);
    case "tool":
      return did(run, ev.card);
    case "budget":
      return { ...run, budget: ev };
    case "done":
      return { ...run, done: true, stopped: ev.stopped, error: ev.error };
    case "compacted":
      return prev;
  }
}

/** What stays of a turn once it is in the history: why it failed, until the next one. */
const failure = (turn: Turn | undefined): Turn | undefined =>
  turn?.error ? { ...newRun(null), request: turn.request, done: true, error: turn.error } : undefined;

interface Live {
  /** The turn going on or just finished, by conversation. */
  turns: Record<string, Turn | undefined>;
  /** What could be asked after the last answer. The history does not keep it. */
  next: Readonly<Record<string, string[] | undefined>>;
  /** The conversations an agent works in. */
  running: ReadonlySet<string>;
  /** Those of them that hold still for you, with the call they ask about. */
  asked: Readonly<Record<string, ToolCard>>;
}

// Kept outside the pages: a turn goes on, and can wait for you, while another page is open.
let live: Live = { turns: {}, next: {}, running: new Set(), asked: {} };
const readers = new Set<() => void>();
/** How many places show a conversation. */
const shownIn = new Map<string, number>();

/** The same object for as long as nothing in it changes: a turn changes with every word. */
function askedIn({ turns, running, asked }: Live): Live["asked"] {
  const next = Object.fromEntries(
    [...running].flatMap((id) => {
      const card = turns[id]?.cards.find((c) => c.status === "pending");
      return card ? [[id, card] as const] : [];
    })
  );
  const ids = Object.keys(next);
  return ids.length === Object.keys(asked).length && ids.every((id) => next[id] === asked[id]) ? asked : next;
}

function update(change: Partial<Live>) {
  live = { ...live, ...change };
  live.asked = askedIn(live);
  readers.forEach((read) => read());
}

const subscribe = (read: () => void) => {
  readers.add(read);
  return () => void readers.delete(read);
};

function putTurn(sessionId: string, turn: Turn | undefined) {
  const turns = { ...live.turns, [sessionId]: turn };
  // Finished ones that no page has open are read from the history. An open page lets go of its own once it has read it.
  if (turn?.done) for (const id in turns) if (id !== sessionId && turns[id]?.done && !shownIn.has(id)) turns[id] = failure(turns[id]);
  update({ turns });
}

/** The call a stored conversation ends with, if that waits for you. */
function askedLast(messages: MessageItem[]): ToolCard | null {
  for (let i = messages.length - 1; i >= 0 && messages[i].role === "tool"; i--) {
    const card = parseCard(messages[i].content);
    if (card?.status === "pending") return card;
  }
  return null;
}

/** Follows every turn while the window is loaded. */
export function followTurns() {
  api
    .getState()
    .then(({ agent_running_sessions: ids }) => {
      update({ running: new Set(ids), turns: { ...Object.fromEntries(ids.map((id) => [id, UNKNOWN_RUN])), ...live.turns } });
      // A run that already holds still says nothing more until you answer.
      return Promise.all(
        ids.map(async (id) => {
          const card = askedLast(await api.getSessionMessages(id));
          if (card && live.turns[id] === UNKNOWN_RUN) putTurn(id, did(UNKNOWN_RUN, card));
        })
      );
    })
    .catch(() => {});
  const reply = (sessionId: string, request: string): Turn => {
    const turn = live.turns[sessionId];
    return turn?.request === request ? turn : { ...newRun(), request };
  };
  const subs = [
    api.onState(({ agent_running_sessions: ids }) => {
      if (ids.length === live.running.size && ids.every((id) => live.running.has(id))) return;
      // What a run did before is not what the next one does.
      const turns = { ...live.turns };
      for (const id of ids) if (!live.running.has(id) && turns[id]?.done) turns[id] = undefined;
      update({ running: new Set(ids), turns });
    }),
    api.onAgentEvent((ev) => {
      // A run that was stopped can still have a word on its way.
      if (ev.kind === "done" || live.running.has(ev.session_id)) putTurn(ev.session_id, advance(live.turns[ev.session_id], ev));
    }),
    api.onChatStream((ev) => {
      const turn = ev.reset ? { ...newRun(), request: ev.request_id } : reply(ev.session_id, ev.request_id);
      // What comes after a call is said below it.
      const last = turn.order[turn.order.length - 1];
      const id = last in turn.text ? last : `${ev.request_id}-${turn.order.length}`;
      const text = (turn.text[id] ?? "") + (ev.delta ?? "");
      if (ev.done || live.next[ev.session_id]) update({ next: { ...live.next, [ev.session_id]: ev.done ? extractFollowups(text) : undefined } });
      putTurn(ev.session_id, { ...said(turn, id, text), done: ev.done, error: ev.error });
    }),
    api.onChatTool((ev) => putTurn(ev.session_id, did(reply(ev.session_id, ev.request_id), ev.card))),
  ];
  return () => {
    subs.forEach((un) => un.then((fn) => fn()));
  };
}

/** Shows a run that was just asked for, before its first event. */
export function beginRun(sessionId: string) {
  update({
    turns: { ...live.turns, [sessionId]: newRun() },
    next: { ...live.next, [sessionId]: undefined },
    running: new Set(live.running).add(sessionId),
  });
}

/** Lets go of a turn that can be read from the history now. */
export const settleTurn = (sessionId: string) => putTurn(sessionId, failure(live.turns[sessionId]));

/** The run that uses the browser: the one with a call to it going, or the only one there is. */
export async function runAtBrowser(): Promise<string | undefined> {
  const { agent_running_sessions: ids } = await api.getState();
  const uses = (id: string) => live.turns[id]?.cards.some((c) => c.tool === "Browser" && c.status === "running");
  return ids.find(uses) ?? (ids.length === 1 ? ids[0] : undefined);
}

/** What a run did and said so far, in order. */
export function useParts(turn: Turn | undefined): TurnPart[] {
  return useMemo(() => (turn ? partsOf(turn) : []), [turn]);
}
export const useTurn = (sessionId: string) => useSyncExternalStore(subscribe, () => live.turns[sessionId]);
export const useTurns = () => useSyncExternalStore(subscribe, () => live.turns);
export const useRunning = () => useSyncExternalStore(subscribe, () => live.running);
export const useAsked = () => useSyncExternalStore(subscribe, () => live.asked);

/** A conversation: what is stored of it and the turn going on in it, each thing once. */
export function useConversation(sessionId: string | null) {
  const turn = useSyncExternalStore(subscribe, () => (sessionId ? live.turns[sessionId] : undefined));
  const running = useRunning().has(sessionId ?? "");
  const streaming = turn?.request !== undefined && !turn.done;
  const busy = running || streaming;
  const ended = turn?.done ?? false;

  const [messages, setMessages] = useState<MessageItem[]>([]);
  const [unread, setUnread] = useState("");
  const shown = useRef(sessionId);
  shown.current = sessionId;
  useEffect(() => {
    if (!sessionId) return;
    shownIn.set(sessionId, (shownIn.get(sessionId) ?? 0) + 1);
    return () => {
      const left = (shownIn.get(sessionId) ?? 1) - 1;
      if (left > 0) shownIn.set(sessionId, left);
      else shownIn.delete(sessionId);
    };
  }, [sessionId]);
  const load = useCallback(async () => {
    if (!sessionId) {
      setMessages([]);
      return;
    }
    try {
      const list = await api.getSessionMessages(sessionId);
      if (shown.current === sessionId) setMessages(list);
    } catch (e) {
      if (shown.current === sessionId) setUnread(String(e));
    }
  }, [sessionId]);
  useEffect(() => {
    setUnread("");
    void load();
  }, [load]);
  // Another window or a run can write to it too.
  useEffect(() => {
    const un = api.onSessionUpdated((sid) => {
      if (sid === sessionId && !busy) void load();
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [sessionId, busy, load]);
  // A finished turn stays until its stored copy is here, so nothing blinks in between.
  useEffect(() => {
    if (!sessionId || !ended) return;
    let current = true;
    void load().then(() => current && settleTurn(sessionId));
    return () => {
      current = false;
    };
  }, [sessionId, ended, load]);

  const now = useMemo<LiveTurn | null>(() => {
    const parts = turn ? partsOf(turn) : [];
    // A call that is running or waits for you says so itself.
    const doing = parts[parts.length - 1];
    const calling = doing?.kind === "tools" && doing.cards.some((c) => c.status === "running" || c.status === "pending");
    const thinking = busy && !calling ? { says: running ? "Agent 在做了" : "在想了", agent: running } : null;
    return busy || parts.length > 0 ? { parts, thinking } : null;
  }, [turn, busy, running]);
  const next = useSyncExternalStore(subscribe, () => (sessionId ? live.next[sessionId] : undefined));
  const items = useMemo(
    () => buildTimeline(now ? beforeLive(messages, now.parts) : messages),
    // Words are in the turn before they are stored, so they need not be compared with every one that comes in.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [messages, turn?.cards, now === null]
  );
  /** The call that waits for you: in the turn, or left in the history. */
  const waiting = useMemo<ToolCard | null>(() => {
    const live = turn?.cards ?? [];
    const asked = live.find((c) => c.status === "pending");
    if (asked) return asked;
    for (let i = messages.length - 1; i >= 0; i--) {
      const card = messages[i].role === "tool" ? parseCard(messages[i].content) : null;
      // The history was read while it waited; the turn knows what became of it.
      if (card?.status === "pending" && !live.some((c) => c.id === card.id)) return card;
    }
    return null;
  }, [turn?.cards, messages]);

  return { items, now, next, turn, running, streaming, busy, waiting, load, error: unread || (ended && turn?.error) || "" };
}
