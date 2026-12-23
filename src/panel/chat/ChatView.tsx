import { useCallback, useEffect, useRef, useState } from "react";
import { displayText } from "../../shared/agent/protocol";
import { CloseIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { MenuButton } from "../../shared/menu";
import { IconButton } from "../../shared/ui";
import { useStable } from "../../shared/useStable";
import { speechText } from "../../shared/useVoice";
import { ChatHead } from "../shell/Header";
import { useFrame } from "../shell/frame";
import { usePanelStore } from "../store";
import { CallNote } from "./CallNote";
import { Composer } from "./Composer";
import { Messages, type MessageActions } from "./Messages";
import { Start } from "./Start";
import { useFiles } from "./useFiles";

const READ_ALOUD_MAX = 90;
const QUOTE_MAX = 80;

const firstLine = (text: string) =>
  text
    .split("\n")
    .map((l) => l.trim())
    .find((l) => l && !l.startsWith("```")) ?? "";

/** The conversation, with the composer under it. */
export function ChatView({ onMenu }: { onMenu: () => void }) {
  const {
    snap,
    messages,
    streaming,
    streamError,
    clearStreamError,
    activeSessionId,
    agentEnabled,
    draft,
    setDraft,
    setTab,
    openSettings,
    sendMessage,
    runAgentTask,
    regenerateLastReply,
    editUserMessage,
    saveMessageToMemory,
    saveMessageToNote,
    downvoteMessage,
    undoToolCard,
  } = usePanelStore();
  const { call } = useFrame();
  const input = useRef<HTMLTextAreaElement>(null);
  const focus = useCallback(() => input.current?.focus(), []);
  const files = useFiles(focus);

  /** Answers marked to come back to, for as long as the conversation is open. */
  const [starred, setStarred] = useState<string[]>([]);
  useEffect(() => setStarred([]), [activeSessionId]);

  const unread = snap?.unread_session_id ?? null;
  // Opening it from anywhere counts as having read it.
  useEffect(() => {
    if (unread && unread === activeSessionId) void api.dismissUnreadSession().catch(() => {});
  }, [unread, activeSessionId]);

  const act = useStable<MessageActions>({
    ask: (text) => void sendMessage(text, false),
    edit: (m) => {
      editUserMessage(m.id);
      focus();
    },
    quote: (text) => {
      const line = firstLine(text).slice(0, QUOTE_MAX);
      if (line) setDraft(`> ${line}\n\n${draft}`);
      requestAnimationFrame(focus);
    },
    again: () => void regenerateLastReply(),
    readAloud: (text) => void api.voiceSpeak(speechText(text, READ_ALOUD_MAX)).catch(() => {}),
    star: (id) => setStarred((cur) => (cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id])),
    toMemory: saveMessageToMemory,
    toNote: saveMessageToNote,
    notUseful: downvoteMessage,
    undoCard: undoToolCard,
    undoRun: () => api.rewindSession(activeSessionId ?? ""),
    go: setTab,
  });

  const scanning = snap?.visual_state === "Scanning";
  const agent = activeSessionId !== null && (snap?.agent_running_sessions.includes(activeSessionId) ?? false);
  const waiting = messages.some((m) => m.card?.status === "pending" && m.card.confirm == null);
  const elsewhere = !waiting && snap?.agent_status === "WaitingApproval" && snap.agent_running_sessions.some((id) => id !== activeSessionId);
  const fresh = messages.length === 0 && !streaming && !scanning && !streamError;
  return (
    <>
      <ChatHead onMenu={onMenu}>
        {starred.length > 0 && (
          <MenuButton
            label="标星的回答"
            align="start"
            className="ui-trigger shrink-0"
            items={starred.map((id) => ({
              label: firstLine(displayText(messages.find((m) => m.id === id)?.content ?? "")),
              onPick: () => document.querySelector(`[data-msg="${id}"]`)?.scrollIntoView({ behavior: "smooth", block: "center" }),
            }))}
          >
            {starred.length} 条标星
          </MenuButton>
        )}
      </ChatHead>
      {call.active && <CallNote call={call} />}
      {elsewhere && (
        <div className="panel-note">
          <span className="min-w-0 flex-1 truncate">另一段对话里 Agent 在等你</span>
          <button type="button" onClick={() => void api.openUnreadSession().catch(() => {})} className="ui-pill">
            看看
          </button>
        </div>
      )}
      {!elsewhere && unread && unread !== activeSessionId && (
        <div className="panel-note">
          <span className="min-w-0 flex-1 truncate">
            <span className="text-[var(--text-muted)]">小球刚提到</span>&ensp;{snap?.unread_session_title}
          </span>
          <button type="button" onClick={() => void api.openUnreadSession().catch(() => {})} className="ui-pill">
            看看
          </button>
          <IconButton label="忽略" size="sm" onClick={() => void api.dismissUnreadSession().catch(() => {})} className="-ml-2">
            <CloseIcon />
          </IconButton>
        </div>
      )}
      {fresh ? (
        <Start />
      ) : (
        <Messages
          sessionId={activeSessionId}
          messages={messages}
          streaming={streaming}
          waiting={waiting}
          scanning={scanning}
          agent={agent}
          starred={starred}
          act={act}
        >
          {streamError && (
            <div role="alert" className="ui-inset flex items-start gap-2 py-1.5 pl-row pr-1.5 text-ui !bg-[var(--danger-soft)] text-[var(--danger)]">
              <span className="min-w-0 flex-1 py-1 [overflow-wrap:anywhere]">{streamError}</span>
              {streamError.includes("API Key") && (
                <button type="button" onClick={() => openSettings("model")} className="ui-pill">
                  去设置
                </button>
              )}
              {agentEnabled && streamError.includes("「继续」") && (
                <button
                  type="button"
                  onClick={() => {
                    clearStreamError();
                    runAgentTask("继续");
                  }}
                  className="ui-pill"
                >
                  继续
                </button>
              )}
              <IconButton label="知道了" size="sm" onClick={clearStreamError}>
                <CloseIcon />
              </IconButton>
            </div>
          )}
        </Messages>
      )}
      <div className="chat-foot">
        <Composer input={input} running={streaming && agent} waiting={waiting} onPaste={files.paste} />
      </div>
      {files.over && <div className="panel-drop">松手，添加到这次对话</div>}
    </>
  );
}
