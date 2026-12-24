import { useCallback, useEffect, useRef, useState } from "react";
import { confirm } from "@tauri-apps/plugin-dialog";
import { ChangesCard, ControlLog } from "../../shared/agent/activity";
import { firstLine, quoteOf } from "../../shared/agent/AnswerBar";
import { displayText } from "../../shared/agent/protocol";
import { AgentModeMenu, AnswerMenu } from "../../shared/agent/menus";
import { composeImages } from "../../shared/composeImages";
import { CloseIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { MarkdownView } from "../../shared/MarkdownView";
import type {
  AgentCheckpoint,
  AgentMode,
  Bot,
  ControlAuditEntry,
  FileChange,
  InteractionMode,
  ModelTier,
  Project,
  SessionItem,
  ThinkingLevel,
  ToolCard,
} from "../../shared/types";
import { IconButton } from "../../shared/ui";
import { MoreButton, type MenuItems } from "../../shared/menu";
import { Composer, type ComposerHandle, type Outgoing, type SlashCommand } from "./Composer";
import { settleTurn, UNKNOWN_RUN, useConversation } from "./live";
import { Messages } from "./Messages";
import { NewChat } from "./NewChat";
import { useAnswers } from "./useAnswers";
import { CheckpointNote, Note, PlanNote, RunNote, WaitingNote } from "../../shared/agent/notes";

const COMMANDS: SlashCommand[] = [
  { cmd: "/plan", hint: "先出计划，点头以后再动手" },
  { cmd: "/budget", hint: "给这次任务设上限，比如 /budget 50k 或 /budget $0.5" },
  { cmd: "/project", hint: "把这段对话归入项目，/project - 是移出" },
  { cmd: "/compact", hint: "压缩前文，省出上下文", immediate: true },
  { cmd: "/detail", hint: "把上一条回答说得更细", immediate: true },
  { cmd: "/btw", hint: "顺口问一句，不进上下文" },
  { cmd: "/rewind", hint: "撤销 Agent 上一轮对文件的改动", immediate: true },
  { cmd: "/new", hint: "开一段新对话", immediate: true },
];

const AGENT_MODE_KEY = "glimpse.workspace.agentMode";
const AGENT_MODES: AgentMode[] = ["Plan", "ReadOnly", "Default", "Auto", "Turbo"];

/** What the agent may do without asking, remembered between windows. */
function useAgentMode() {
  const [mode, setMode] = useState<AgentMode>(() => AGENT_MODES.find((m) => m === localStorage.getItem(AGENT_MODE_KEY)) ?? "Default");
  const pick = useCallback((next: AgentMode) => {
    setMode(next);
    localStorage.setItem(AGENT_MODE_KEY, next);
  }, []);
  return [mode, pick] as const;
}

/** Chat, Agents or voice: an opened conversation goes on the way it was, a new one starts in the app-wide mode. */
function useMode(sessionId: string | null) {
  const [common, setCommon] = useState<InteractionMode>("fast");
  const [own, setOwn] = useState<"fast" | "deep" | null>(null);
  useEffect(() => {
    api.getState().then((s) => s.interaction_mode && setCommon(s.interaction_mode)).catch(() => {});
    const un = api.onInteractionMode((m) => {
      setCommon(m);
      setOwn(null);
    });
    return () => {
      un.then((fn) => fn());
    };
  }, []);
  useEffect(() => {
    if (!sessionId) {
      setOwn(null);
      return;
    }
    api.sessionAgent(sessionId).then((agent) => setOwn(agent ? "deep" : "fast")).catch(() => {});
  }, [sessionId]);
  const pick = (m: InteractionMode) => {
    setCommon(m);
    setOwn(null);
    if (m === "voice") void api.setVoiceDuplex(true).catch(() => {});
    void api.setInteractionMode(m).catch(() => {});
  };
  const mode = own === "deep" || (own === "fast" && common === "deep") ? own : common;
  return { mode, pick, enterAgents: useCallback(() => setOwn("deep"), []) };
}

/** The desktop control steps of a conversation. */
function useControlLog(sessionId: string | null): ControlAuditEntry[] {
  const [log, setLog] = useState<ControlAuditEntry[]>([]);
  useEffect(() => {
    setLog([]);
    if (!sessionId) return;
    const load = () => void api.listControlAuditLogs(undefined, sessionId, 25).then(setLog).catch(() => {});
    load();
    const un = api.onComputerUse((snap) => {
      if (snap.status !== "running") load();
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [sessionId]);
  return log;
}

export interface Thinking {
  level: ThinkingLevel | null;
  tier: ModelTier;
  setLevel: (level: ThinkingLevel | null) => void;
  setTier: (tier: ModelTier) => void;
}

/** One conversation: what was said, what is going on, and the box to go on from. */
export function ChatPane({
  sessionId,
  session,
  checkpoint,
  draft,
  bots,
  projects,
  thinking,
  focused,
  more,
  onFocus,
  onDraftTaken,
  onSession,
  onClose,
  onSessionsChanged,
  onCheckpoint,
  onOpenBot,
}: {
  /** `null` for one that has not started yet. */
  sessionId: string | null;
  session: SessionItem | undefined;
  checkpoint: AgentCheckpoint | undefined;
  /** Text another part of the window wants in the box. */
  draft: { text: string; n: number } | null;
  bots: Bot[];
  projects: Project[];
  thinking: Thinking;
  /** Set when it is one of two side by side and the one in use. */
  focused: boolean;
  /** What the page adds to the menu of this conversation. */
  more?: MenuItems;
  onFocus: () => void;
  /** `draft` is in the box now. */
  onDraftTaken: () => void;
  onSession: (sessionId: string | null) => void;
  /** Offered while two are side by side. */
  onClose?: () => void;
  onSessionsChanged: () => void;
  onCheckpoint: (action: "resume" | "dismiss", sessionId: string) => void;
  onOpenBot: (botId: string) => void;
}) {
  const { mode, pick: pickMode, enterAgents } = useMode(sessionId);
  const [agentMode, setAgentMode] = useAgentMode();
  const { items, now, next, turn, running, streaming, busy, waiting, load, error: turnError } = useConversation(sessionId);
  const controlLog = useControlLog(sessionId);
  const [controlOpen, setControlOpen] = useState(false);
  const [changes, setChanges] = useState<FileChange[]>([]);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  /** An answer that is shown once and not kept. */
  const [aside, setAside] = useState<{ title: string; text: string } | null>(null);
  const [planReady, setPlanReady] = useState(false);
  /** The message being changed: the conversation goes on from there. */
  const [editing, setEditing] = useState<number | null>(null);
  const composer = useRef<ComposerHandle>(null);
  const lastAgentMode = useRef(agentMode);

  useEffect(() => {
    if (!draft) return;
    composer.current?.fill(draft.text);
    onDraftTaken();
  }, [draft, onDraftTaken]);

  useEffect(() => {
    setControlOpen(false);
    setError("");
    setNotice("");
    setAside(null);
    setPlanReady(false);
    setEditing(null);
  }, [sessionId]);

  useEffect(() => {
    if (!sessionId || busy) return;
    api.lastRunChanges(sessionId).then(setChanges).catch(() => setChanges([]));
  }, [sessionId, busy, items]);

  const planned = turn !== undefined && !turn.request && turn.done && !turn.stopped && !turn.error;
  useEffect(() => {
    if (planned && lastAgentMode.current === "Plan") setPlanReady(true);
  }, [planned]);

  const fail = (e: unknown) => {
    setError(String(e));
    return false;
  };

  const startAgent = async (task: string, as: AgentMode): Promise<boolean> => {
    setError("");
    setNotice("");
    setPlanReady(false);
    lastAgentMode.current = as;
    try {
      if (editing !== null && sessionId) await api.truncateSessionFrom(sessionId, editing);
      setEditing(null);
      const sid = await api.sendAgentMessage(sessionId, task, as, null);
      if (sid !== sessionId) onSession(sid);
      else await load();
      return true;
    } catch (e) {
      return fail(e);
    }
  };

  const setProject = async (name: string | null) => {
    if (!sessionId) return;
    try {
      await api.assignSessionProject(sessionId, name);
      onSessionsChanged();
      setNotice(name ? `已归入项目“${name}”` : "已移出项目");
    } catch (e) {
      fail(e);
    }
  };

  const rewind = async (sid: string): Promise<string[]> => {
    const undone = await api.rewindSession(sid);
    setChanges([]);
    return undone;
  };

  /** Runs a `/command`; undefined when it is not one of this window's, and goes out as a message. */
  const runCommand = async (text: string): Promise<boolean | undefined> => {
    const [cmd] = text.split(/\s/, 1);
    const rest = text.slice(cmd.length).trim();
    const needsSession = (then: (sid: string) => Promise<void>, otherwise: string) =>
      sessionId ? then(sessionId).then(() => true, fail) : Promise.resolve(fail(otherwise));
    switch (cmd) {
      case "/new":
        onSession(null);
        return true;
      case "/compact":
        return needsSession(async (sid) => {
          await api.compactSession(sid);
          await load();
          setNotice("前文已经压缩");
        }, "先聊几句，再压缩前文");
      case "/detail":
        return needsSession(async (sid) => {
          setAside({ title: "说得更细一点，只在这里显示", text: await api.detailAnswer(sid) });
        }, "还没有可以展开的回答");
      case "/btw":
        if (!rest) return false;
        return api.sideQuestion(sessionId, rest).then((answer) => {
          setAside({ title: `顺口一问：${rest}`, text: answer });
          return true;
        }, fail);
      case "/rewind": {
        if (!sessionId) return true;
        const ok = await confirm("确定撤销这一轮 Agent 对文件的改动吗？", { title: "确认撤销改动", kind: "warning" });
        if (!ok) return true;
        return rewind(sessionId).then((undone) => {
          setNotice(undone.length > 0 ? `已撤销：${undone.join("、")}` : "没有可以撤销的改动");
          return true;
        }, fail);
      }
      case "/project":
        if (!sessionId) return fail("先聊起来，再归入项目");
        if (rest) await setProject(rest === "-" ? null : rest);
        else setNotice(projects.length > 0 ? `现有项目：${projects.map((p) => p.name).join("、")}` : "还没有项目");
        return true;
      case "/plan":
        if (!rest) return false;
        enterAgents();
        setAgentMode("Plan");
        return startAgent(rest, "Plan");
      default:
        return undefined;
    }
  };

  const send = async ({ text, images, screen, looks }: Outgoing): Promise<boolean> => {
    setError("");
    setNotice("");
    if (running && sessionId) {
      return api.steerAgent(sessionId, text).then(() => {
        setNotice("已经补充给正在做的任务");
        return true;
      }, fail);
    }
    if (text.startsWith("/") && images.length === 0) {
      const done = await runCommand(text);
      if (done !== undefined) return done;
    }
    const called = /^@(\S+)/.exec(text)?.[1].toLowerCase();
    if (mode === "deep" || text.startsWith("/budget ") || bots.some((b) => b.handle.toLowerCase() === called)) {
      enterAgents();
      return startAgent(text, agentMode);
    }
    try {
      if (editing !== null && sessionId) await api.truncateSessionFrom(sessionId, editing);
      setEditing(null);
      const image = images.length > 0 ? await composeImages(images) : null;
      const sid = await api.sendChatMessage({
        session_id: sessionId,
        text: text || "看看这张图",
        attach_screen: screen,
        attach_recent_scans: looks,
        allow_web: true,
        image_base64: image?.base64 ?? null,
        image_mime: image?.mime ?? null,
        window: "workspace",
      });
      if (sid !== sessionId) onSession(sid);
      else await load();
      return true;
    } catch (e) {
      return fail(e);
    }
  };

  /** Answers the last message once more, from the same words. */
  const again = async () => {
    const asked = [...items].reverse().find((i) => i.kind === "user");
    if (busy || !sessionId || !asked) return;
    setEditing(null);
    try {
      await api.truncateSessionFrom(sessionId, asked.index);
      await load();
    } catch (e) {
      fail(e);
      return;
    }
    await send({ text: displayText(asked.text), images: [], screen: false, looks: false });
  };
  const { kept, act } = useAnswers({
    ask: (text) => void send({ text, images: [], screen: false, looks: false }),
    quote: (text) => composer.current?.fill(quoteOf(text)),
    again: () => void again(),
    fail,
  });
  const starred = items.flatMap((i) => (i.kind === "turn" ? i.parts : [])).filter((p) => p.kind === "text" && kept[p.id]?.starred);

  const stop = () => {
    if (!sessionId) return;
    void api.stopSideStream(sessionId).then(() => load()).then(() => settleTurn(sessionId)).catch(fail);
  };

  const undoCard = useCallback(
    (card: ToolCard) => {
      if (sessionId) void api.resolveToolCard(sessionId, card.id, "undo").then(() => load()).catch((e) => setError(String(e)));
    },
    [sessionId, load]
  );
  const edit = useCallback((index: number, text: string) => {
    setEditing(index);
    composer.current?.fill(text);
  }, []);

  const respond = (card: ToolCard, approve: boolean) => {
    const answered =
      card.confirm != null && sessionId
        ? api.resolveToolCard(sessionId, card.id, approve ? "confirm" : "cancel").then(() => load())
        : api.respondAgentTool(card.id, approve);
    answered.catch(fail);
  };

  const note = (
    <>
      {editing !== null && (
        <Note
          actions={
            <button
              type="button"
              onClick={() => {
                setEditing(null);
                composer.current?.fill("");
              }}
              className="ui-pill"
            >
              不改了
            </button>
          }
        >
          发出后，会从改过的这一条重新回答
        </Note>
      )}
      {running && !waiting && <RunNote run={turn ?? UNKNOWN_RUN} />}
      {checkpoint && !running && (
        <CheckpointNote
          checkpoint={checkpoint}
          onResume={() => onCheckpoint("resume", checkpoint.session_id)}
          onDismiss={() => onCheckpoint("dismiss", checkpoint.session_id)}
        />
      )}
      {waiting && (
        <WaitingNote
          key={waiting.id}
          card={waiting}
          who={mode === "deep" ? "Agent" : "Glimpse"}
          onRespond={(ok) => respond(waiting, ok)}
          onAlways={() => void api.alwaysAllowTool(waiting.tool).then(() => respond(waiting, true)).catch(fail)}
        />
      )}
      {planReady && !busy && (
        <PlanNote
          onChange={() => {
            setPlanReady(false);
            composer.current?.focus();
          }}
          onRun={(as) => {
            setAgentMode(as);
            void startAgent("按上面的计划开始执行", as);
          }}
        />
      )}
    </>
  );
  const hasNote = editing !== null || running || Boolean(checkpoint) || waiting !== null || (planReady && !busy);

  const fresh = !sessionId;
  const box = (
    <Composer
      ref={composer}
      label="消息"
      big={fresh}
      placeholder={
        running
          ? "想到什么就补充，它会边做边看"
          : mode === "deep"
            ? "交代一件事"
            : fresh
              ? "问点什么"
              : "接着说"
      }
      attach={mode !== "deep"}
      commands={COMMANDS}
      bots={bots}
      streaming={streaming}
      running={running}
      asking={waiting !== null}
      note={hasNote && note}
      tools={
        !busy && (
          <>
            {mode === "deep" && <AgentModeMenu mode={agentMode} disabled={busy} onChange={setAgentMode} />}
            <AnswerMenu
              mode={mode}
              tier={thinking.tier}
              level={thinking.level}
              disabled={busy}
              onMode={pickMode}
              onTier={thinking.setTier}
              onLevel={thinking.setLevel}
            />
          </>
        )
      }
      onSend={send}
      onStop={stop}
      onCallBot={enterAgents}
    />
  );
  const project = session?.project;
  const menu: MenuItems = [
    sessionId !== null && {
      label: "归入项目",
      hint: project ?? undefined,
      none: "还没有项目，可以在“项目”页新建",
      choices: [
        ...projects.filter((p) => !p.archived).map((p) => ({ label: p.name, checked: p.name === project, onPick: () => void setProject(p.name) })),
        ...(project ? [{ label: "移出项目", apart: true, onPick: () => void setProject(null) }] : []),
      ],
    },
    starred.length > 0 && {
      label: "标星的回答",
      hint: String(starred.length),
      choices: starred.map((p) => ({
        label: p.kind === "text" ? firstLine(p.text) : "",
        onPick: () => document.querySelector(`[data-msg="${p.id}"]`)?.scrollIntoView({ behavior: "smooth", block: "center" }),
      })),
    },
    sessionId !== null && { label: "在小窗里继续", onPick: () => void api.openSessionInPanel(sessionId) },
    controlLog.length > 0 && { label: "操控记录", hint: `${controlLog.length} 步`, checked: controlOpen, onPick: () => setControlOpen((v) => !v) },
    ...(more ?? []),
  ];
  const notices = (
    <>
      {notice && <p className="text-ui text-[var(--text-muted)]">{notice}</p>}
      {(error || turnError) && (
        <p role="alert" className="text-ui text-[var(--danger)]">
          {error || turnError}
        </p>
      )}
    </>
  );

  return (
    <section aria-label={session?.title ?? "新对话"} onMouseDown={onFocus} data-focused={focused} className="ui-panel flex-1 flex flex-col">
      <header className="panel-bar">
        <h1 className="min-w-0 truncate text-title font-semibold">{fresh ? "" : (session?.title ?? "对话")}</h1>
        <span className="min-w-0 flex-1 shrink-[3] truncate pl-2 text-ui text-[var(--text-muted)]">{session?.project}</span>
        <MoreButton size="md" items={menu} />
        {onClose && (
          <IconButton label="关掉这一栏" onClick={onClose}>
            <CloseIcon />
          </IconButton>
        )}
      </header>
      {controlOpen && (
        <div className="shrink-0 mx-2 mb-2 ui-inset px-4 py-3 max-h-48 overflow-y-auto glass-scroll">
          <ControlLog rows={controlLog} />
        </div>
      )}
      {fresh ? (
        <NewChat bots={bots} onOpenBot={onOpenBot} onDraft={(text) => composer.current?.fill(text)}>
          {box}
          <div className="px-4 pt-3 empty:hidden space-y-1">{notices}</div>
        </NewChat>
      ) : (
        <>
          <Messages key={sessionId} items={items} live={now} next={next} kept={kept} act={act} onEdit={busy ? undefined : edit} onUndo={undoCard}>
            {changes.length > 0 && !busy && <ChangesCard changes={changes} onUndo={() => rewind(sessionId)} />}
            {aside && (
              <div className="ui-inset p-4">
                <div className="flex items-center justify-between gap-3 text-ui text-[var(--text-muted)]">
                  {aside.title}
                  <IconButton label="收起" size="sm" onClick={() => setAside(null)} className="-my-1.5 -mr-1.5">
                    <CloseIcon />
                  </IconButton>
                </div>
                <div className="mt-1 leading-[1.75]">
                  <MarkdownView content={aside.text} />
                </div>
              </div>
            )}
            {notices}
          </Messages>
          <div className="chat-foot">{box}</div>
        </>
      )}
    </section>
  );
}
