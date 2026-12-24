import { displayText, parseCard } from "../../shared/agent/protocol";
import type { MessageItem, ToolCard } from "../../shared/types";

export type TurnPart =
  | { kind: "text"; id: string; text: string }
  | { kind: "ask"; id: string; card: ToolCard }
  | { kind: "tools"; id: string; cards: ToolCard[] };

/** A conversation as it is read: what you said, and everything the answer to it did and said. */
export type TimelineItem =
  | { kind: "user"; id: string; index: number; text: string }
  | { kind: "summary"; id: string; text: string }
  | { kind: "turn"; id: string; parts: TurnPart[] };

/** What is being answered right now. */
export interface LiveTurn {
  parts: TurnPart[];
  /** What it is at while nothing else shows that. */
  thinking: { says: string; agent: boolean } | null;
}

export function addText(parts: TurnPart[], id: string, content: string) {
  const text = displayText(content);
  const last = parts[parts.length - 1];
  // A step the run already stored can be stored once more when it ends.
  if (text && !(last?.kind === "text" && last.text === text)) parts.push({ kind: "text", id, text });
}

/** Calls with nothing said in between go together. */
export function addCard(parts: TurnPart[], card: ToolCard) {
  const last = parts[parts.length - 1];
  if (card.tool === "Ask" && card.status === "done") parts.push({ kind: "ask", id: card.id, card });
  else if (last?.kind === "tools") last.cards.push(card);
  else parts.push({ kind: "tools", id: card.id, cards: [card] });
}

export function buildTimeline(messages: MessageItem[]): TimelineItem[] {
  const out: TimelineItem[] = [];
  const turn = (id: string): TurnPart[] => {
    const last = out[out.length - 1];
    if (last?.kind === "turn") return last.parts;
    const parts: TurnPart[] = [];
    out.push({ kind: "turn", id, parts });
    return parts;
  };
  messages.forEach((m, index) => {
    if (m.role === "user") out.push({ kind: "user", id: m.id, index, text: m.content });
    else if (m.role === "summary") out.push({ kind: "summary", id: m.id, text: m.content });
    else if (m.role === "assistant") addText(turn(m.id), m.id, m.content);
    else if (m.role === "tool") {
      const card = parseCard(m.content);
      if (card) addCard(turn(m.id), card);
    }
  });
  return out;
}

/** The stored messages without what the live turn shows. Every step is stored as soon as it is
 * done, so a conversation read in the middle of a turn has its first steps in both. */
export function beforeLive(messages: MessageItem[], live: TurnPart[]): MessageItem[] {
  const ids = new Set(live.flatMap((p) => (p.kind === "tools" ? p.cards.map((c) => c.id) : p.id)));
  const words = new Set(live.map((p) => (p.kind === "text" ? p.text : "")));
  const shared = (m: MessageItem) => m.role === "tool" && ids.has(parseCard(m.content)?.id ?? "");
  // The turn starts after what you asked, or before that when you added something while it ran.
  // The words of a step come right before its calls.
  const asked = messages.map((m) => m.role).lastIndexOf("user") + 1;
  const first = messages.findIndex(shared);
  const from = first < 0 ? asked : Math.min(first - 1, asked);
  return messages.filter((m, i) => i < from || (m.role === "assistant" ? !words.has(displayText(m.content)) : !shared(m)));
}
