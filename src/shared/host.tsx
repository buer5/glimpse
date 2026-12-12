import { createContext, useContext } from "react";
import type { AssistantEntryRequest } from "./types";

/** What a view shared by the small and the big window asks of the window it is in. */
export interface Host {
  /** Shows a conversation. */
  openSession: (sessionId: string) => void;
  /** Hands a line to the assistant ("加一个例行任务：…") in a conversation; false while one is busy. */
  submitAssistantEntry: (req: AssistantEntryRequest) => Promise<boolean>;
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
