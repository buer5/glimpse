import { displayText } from "../../shared/agent/protocol";
import { toolDoing, waitingFor } from "../../shared/agent/tools";
import type { BotState } from "../../shared/BotAvatar";
import type { Bot, BotThread, Routine, Team } from "../../shared/types";
import type { Turn } from "../chat/live";
import type { Tone } from "../../shared/panels";

export interface BotStatus {
  state: BotState;
  /** What it is doing or last said, in one line. */
  line: string;
}

/** What was said without the "@handle" it opens with: on its own page that goes without saying. */
export function withoutCall(text: string, handle: string): string {
  const call = `@${handle}`;
  return text.toLowerCase().startsWith(call.toLowerCase()) ? text.slice(call.length).trimStart() : text;
}

export function statusOf({
  bot,
  thread,
  run,
  running,
  failed,
  seenAt,
}: {
  bot: Bot;
  thread: BotThread | undefined;
  run: Turn | undefined;
  running: boolean;
  /** A routine of its that did not finish. */
  failed: Routine | undefined;
  /** When you last looked in, in unix seconds. */
  seenAt: number;
}): BotStatus {
  if (running) {
    const cards = run?.cards ?? [];
    const pending = cards.find((c) => c.status === "pending");
    if (pending) return { state: "waiting", line: `${waitingFor(pending)}：${pending.summary}` };
    const now = cards.find((c) => c.status === "running");
    return now ? { state: "working", line: `${toolDoing(now.tool)} ${now.summary}` } : { state: "thinking", line: "在想下一步" };
  }
  if (run?.error) return { state: "blocked", line: run.error };
  if (failed) return { state: "blocked", line: [`例行任务“${failed.name}”没做完`, failed.last_note].filter(Boolean).join("：") };
  const last = thread?.last_text ? withoutCall(displayText(thread.last_text), bot.handle) : "";
  if (thread?.last_role === "assistant" && thread.updated_at > seenAt) return { state: "done", line: last || "做完了" };
  return { state: "idle", line: last || "还没派过活" };
}

export const toneOf = (state: BotState): Tone => (state === "waiting" ? "accent" : state === "blocked" ? "danger" : "muted");

export const TEAM_STATUS_LABEL: Record<Team["status"], string> = {
  planning: "总管在拆任务",
  running: "进行中",
  summarizing: "总管在汇总",
  done: "已交付",
  stopped: "已停下",
  failed: "没能完成",
};

export const teamLive = (t: Team) => t.status === "planning" || t.status === "running" || t.status === "summarizing";

const GROUP_CHAT = "[自由群聊] 请各位参与的 Bot 围绕以下话题自由讨论并互相补充，可用 @handle 互相点名回应：\n";

/** The goal a team gets when it is meant to talk something over instead of splitting it into tasks. */
export const groupChatGoal = (topic: string) => GROUP_CHAT + topic;

const BEFORE = "\n\n[这个 Team 上一次的交付]\n";
const BEFORE_CHARS = 3000;

/** The goal of a team that goes on from what it delivered. */
export const nextGoal = (text: string, before: Team) => (before.summary ? `${text}${BEFORE}${before.summary.slice(0, BEFORE_CHARS)}` : text);

/** A team's goal as you wrote it. */
export const teamTitle = (t: Team) => t.goal.replace(/^\[自由群聊\][^\n]*\n/, "").split(BEFORE)[0];
