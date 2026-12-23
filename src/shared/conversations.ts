import type { MenuItems } from "./menu";
import type { SessionItem } from "./types";

const DAY = 86_400_000;

/** Small talk Glimpse started by itself. */
const isSmallTalk = (s: SessionItem) => s.origin === "auto" || s.title.startsWith("闲聊·");

function groupOf(s: SessionItem, midnight: number): string {
  if (s.pinned) return "置顶";
  const at = s.updated_at * 1000;
  return at >= midnight ? "今天" : at >= midnight - DAY ? "昨天" : "更早";
}

/** The conversations by the day they were last in use, pinned ones first, and Glimpse's own small talk apart.
 *  `midnight` is when today began. */
export function byDay(sessions: SessionItem[], midnight: number): { groups: [string, SessionItem[]][]; smallTalk: SessionItem[] } {
  const sorted = [...sessions].sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updated_at - a.updated_at);
  const groups = new Map<string, SessionItem[]>();
  for (const s of sorted) {
    if (isSmallTalk(s) && !s.pinned) continue;
    const label = groupOf(s, midnight);
    groups.set(label, [...(groups.get(label) ?? []), s]);
  }
  return { groups: [...groups], smallTalk: sorted.filter((s) => isSmallTalk(s) && !s.pinned) };
}

/** What to know before these are deleted. */
export const deletingNote = (sessions: SessionItem[]) =>
  sessions.some((s) => s.unfinished) ? "里面还有没做完的任务，会一起放弃，不能恢复。" : "删掉的对话不能恢复。";

/** What can be done with a conversation in a list. */
export const sessionActions = (session: SessionItem, act: { pin: () => void; rename: () => void; remove: () => void }): MenuItems => [
  { label: session.pinned ? "取消置顶" : "置顶", onPick: act.pin },
  { label: "重命名", onPick: act.rename },
  { label: "删除", tone: "danger", apart: true, ask: { note: deletingNote([session]), confirm: "确认删除" }, onPick: act.remove },
];
