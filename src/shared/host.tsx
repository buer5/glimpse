import { createContext, useContext } from "react";
import type { AssistantEntryRequest, ScheduleView } from "./types";

/** What a view shared by the small and the big window asks of the window it is in. */
export interface Host {
  /** Shows a conversation. */
  openSession: (sessionId: string) => void;
  /** Hands a line to the assistant ("加一个例行任务：…") in a conversation; false while one is busy. */
  submitAssistantEntry: (req: AssistantEntryRequest) => Promise<boolean>;
  /** Brings `text` to a conversation: sent as a new message, or left in the composer to finish. */
  chatAbout: (text: string, send: boolean) => void;
  /** Hands a task to the agent; `notice` says what started. */
  runAgentTask: (task: string, notice: string) => void;
  /** Opens the settings for connected calendars and services. */
  openConnections: () => void;
  /** Which part of the schedule page shows. */
  scheduleView: ScheduleView;
  setScheduleView: (view: ScheduleView) => void;
}

/** How an assistant entry reads when sent as a message. */
export const ENTRY_VERB: Record<AssistantEntryRequest["target"], string> = {
  auto: "记一下",
  event: "加到日程",
  note: "加到待办",
  habit: "加一个习惯",
  countdown: "加一个重要日子",
  reminder: "设个提醒",
  routine: "加一个例行任务",
  project: "新建一个项目，先问清楚需求再建",
};

export function entryText(req: AssistantEntryRequest): string {
  return `${ENTRY_VERB[req.target]}：${[req.whenHint, req.rawText.trim()].filter(Boolean).join(" ")}`;
}

const HostContext = createContext<Host | null>(null);

export const HostProvider = HostContext.Provider;

export function useHost(): Host {
  const host = useContext(HostContext);
  if (!host) throw new Error("useHost needs a HostProvider");
  return host;
}
