import { displayText } from "../../shared/agent/protocol";
import type { ToolCard } from "../../shared/types";
import { ATTACHMENT_MARKER, type UiMessage } from "../store";

/** A piece of an answer: some text, a question that was answered, or calls with nothing said in between. */
export type AnswerPart =
  | { kind: "text"; id: string; message: UiMessage }
  | { kind: "ask"; id: string; card: ToolCard }
  | { kind: "tools"; id: string; cards: ToolCard[] };

/** Everything said and done between two messages of yours is one answer. */
export type Turn = { kind: "line"; message: UiMessage } | { kind: "answer"; id: string; parts: AnswerPart[] };

const plain = (m: UiMessage) => displayText(m.content).replace(/\s+/g, "");

export function groupTurns(messages: UiMessage[]): Turn[] {
  const turns: Turn[] = [];
  for (const m of messages) {
    if (m.role !== "assistant" && m.role !== "tool") {
      turns.push({ kind: "line", message: m });
      continue;
    }
    let turn = turns[turns.length - 1];
    if (turn?.kind !== "answer") {
      turn = { kind: "answer", id: m.id, parts: [] };
      turns.push(turn);
    }
    const { parts } = turn;
    const last = parts[parts.length - 1];
    if (m.card) {
      if (m.card.tool === "Ask" && m.card.status === "done") parts.push({ kind: "ask", id: m.id, card: m.card });
      else if (last?.kind === "tools") last.cards.push(m.card);
      else parts.push({ kind: "tools", id: m.id, cards: [m.card] });
    } else if (displayText(m.content) || m.webSteps?.length) {
      const text = { kind: "text", id: m.id, message: m } as const;
      // A step that says the last one's text again (a retry after a reply that carried no call) takes its place.
      if (last?.kind === "text" && plain(m).startsWith(plain(last.message))) parts[parts.length - 1] = text;
      else parts.push(text);
    }
  }
  return turns.filter((t) => t.kind === "line" || t.parts.length > 0);
}

/** The last thing an answer says. */
export function lastWords(parts: AnswerPart[]): UiMessage | undefined {
  for (const p of [...parts].reverse()) if (p.kind === "text") return p.message;
  return undefined;
}

/** A message of yours as it is shown: its words, and the files it names by absolute `@path` or `@"path"`. */
export function splitFileRefs(content: string): { text: string; files: string[] } {
  const files: string[] = [];
  const take = (_: string, lead: string, path: string) => {
    files.push(path);
    return lead;
  };
  const text = content
    .split(ATTACHMENT_MARKER)[0]
    .replace(/(^|\s)@"([A-Za-z]:[\\/][^"]+|~[\\/][^"]+)"/g, take)
    .replace(/(^|\s)@([A-Za-z]:[\\/]\S+|~[\\/]\S+)/g, take)
    .trim();
  return { text, files };
}

export const fileName = (path: string) => path.split(/[\\/]/).pop() || path;
