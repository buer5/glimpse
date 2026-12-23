import { useCallback, useEffect, useState, type Dispatch, type ReactNode, type SetStateAction } from "react";
import { api } from "../../shared/ipc";
import type { AgentCheckpoint, Bot, ModelTier, Project, SessionItem, ThinkingLevel } from "../../shared/types";
import { ChatPane, type Thinking } from "./ChatPane";
import { ConversationList } from "./ConversationList";
import { useAsked, useRunning } from "./live";

/** What this page has open. Kept by the window, so it is still there after a look at another page. */
export interface ChatView {
  /** One conversation or two side by side; `null` for one that has not started yet. */
  panes: (string | null)[];
  /** The one in use. */
  focus: number;
  /** Text for the box of the one in use. */
  draft: { text: string; n: number } | null;
}

/** Which model answers and how long it thinks, the same in every conversation. */
function useThinking(): Thinking {
  const [level, setLevel] = useState<ThinkingLevel | null>(null);
  const [tier, setTier] = useState<ModelTier>("Light");
  useEffect(() => {
    const show = (s: { thinking_level: ThinkingLevel | null; model_tier: ModelTier }) => {
      setLevel(s.thinking_level);
      setTier(s.model_tier);
    };
    api.getState().then(show).catch(() => {});
    const un = api.onState(show);
    return () => {
      un.then((fn) => fn());
    };
  }, []);
  return {
    level,
    tier,
    setLevel: (next) => {
      setLevel(next);
      void api.setThinkingLevel(next).catch(() => {});
    },
    setTier: (next) => {
      setTier(next);
      void api.setModelTier(next).catch(() => {});
    },
  };
}

/** The conversations: the list, and one or two of them open side by side. */
export function ChatPage({
  view,
  onView,
  onOpenBot,
  browser,
  onToggleBrowser,
}: {
  view: ChatView;
  onView: Dispatch<SetStateAction<ChatView>>;
  onOpenBot: (botId: string) => void;
  /** The built-in browser, beside the conversations while it is open. */
  browser: ReactNode;
  onToggleBrowser: () => void;
}) {
  const [sessions, setSessions] = useState<SessionItem[]>([]);
  const [projects, setProjects] = useState<Project[]>([]);
  const [bots, setBots] = useState<Bot[]>([]);
  const [checkpoints, setCheckpoints] = useState<AgentCheckpoint[]>([]);
  const [query, setQuery] = useState("");
  const { panes, focus, draft } = view;
  const running = useRunning();
  const asked = useAsked();
  const thinking = useThinking();

  const loadSessions = useCallback(() => {
    api.listSessions(undefined, query.trim() || undefined).then(setSessions).catch(() => {});
  }, [query]);
  useEffect(() => {
    const wait = window.setTimeout(loadSessions, 200);
    const un = api.onSessionUpdated(loadSessions);
    return () => {
      window.clearTimeout(wait);
      un.then((fn) => fn());
    };
  }, [loadSessions]);

  const loadCheckpoints = useCallback(() => api.listAgentCheckpoints().then(setCheckpoints).catch(() => {}), []);
  useEffect(() => {
    const loadProjects = () => void api.listProjects().then(setProjects).catch(() => {});
    api.listBots().then(setBots).catch(() => {});
    loadProjects();
    void loadCheckpoints();
    const subs = [
      api.onState(() => void loadCheckpoints()),
      api.onSessionUpdated(() => {
        loadProjects();
        void loadCheckpoints();
      }),
    ];
    return () => {
      subs.forEach((un) => un.then((fn) => fn()));
    };
  }, [loadCheckpoints]);

  const openIn = (index: number, sid: string | null) =>
    onView((cur) => ({ ...cur, panes: cur.panes.map((p, i) => (i === index ? sid : p)) }));
  const draftTaken = useCallback(() => onView((cur) => ({ ...cur, draft: null })), [onView]);

  // Downloads of the built-in browser go to the project of the conversation in use.
  const inUse = panes[focus] ?? null;
  useEffect(() => {
    void api.browserSetContext(inUse);
  }, [inUse]);

  const remove = async (s: SessionItem) => {
    await api.deleteSession(s.id).catch(() => {});
    onView((cur) => ({ ...cur, panes: cur.panes.map((p) => (p === s.id ? null : p)) }));
    loadSessions();
  };

  const split = panes.length > 1;

  return (
    <div className="page-columns" data-browser={Boolean(browser)}>
      <ConversationList
        sessions={sessions}
        running={running}
        asked={asked}
        query={query}
        current={panes}
        onQuery={setQuery}
        onPick={(sid) => openIn(focus, sid)}
        onPin={(sid) => void api.toggleSessionPin(sid).then(loadSessions).catch(() => {})}
        onRename={(sid, title) => void api.renameSession(sid, title).then(loadSessions).catch(() => {})}
        onDelete={(s) => void remove(s)}
      />
      {panes.map((sid, i) => (
        <ChatPane
          key={i}
          sessionId={sid}
          session={sessions.find((s) => s.id === sid)}
          checkpoint={checkpoints.find((c) => c.session_id === sid)}
          draft={focus === i ? draft : null}
          bots={bots}
          projects={projects}
          thinking={thinking}
          focused={split && focus === i}
          more={
            i === panes.length - 1
              ? [
                  !split && { label: "并排开另一段对话", apart: sid !== null, onPick: () => onView((cur) => ({ ...cur, panes: [...cur.panes, null], focus: 1 })) },
                  { label: browser ? "收起浏览器" : "打开浏览器", apart: split && sid !== null, onPick: onToggleBrowser },
                ]
              : undefined
          }
          onFocus={() => focus !== i && onView((cur) => ({ ...cur, focus: i }))}
          onDraftTaken={draftTaken}
          onSession={(next) => {
            openIn(i, next);
            loadSessions();
          }}
          onClose={
            split
              ? () => onView((cur) => ({ ...cur, panes: cur.panes.filter((_, j) => j !== i), focus: 0 }))
              : undefined
          }
          onSessionsChanged={loadSessions}
          onCheckpoint={(action, id) =>
            void (action === "resume" ? api.resumeAgentCheckpoint(id) : api.dismissAgentCheckpoint(id)).then(loadCheckpoints).catch(() => {})
          }
          onOpenBot={onOpenBot}
        />
      ))}
      {browser}
    </div>
  );
}
