import { useEffect, useRef, useState, type ClipboardEvent, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { ApprovalBar } from "../../shared/agent/ApprovalBar";
import { AgentModeMenu, AnswerMenu } from "../../shared/agent/menus";
import { Note, PlanNote, RunNote, WaitingNote } from "../../shared/agent/notes";
import { displayText } from "../../shared/agent/protocol";
import { todoItems } from "../../shared/agent/tools";
import { AgentIcon, ArrowUpIcon, CloseIcon, FileIcon, FolderIcon, MicIcon, PlusIcon, ScanIcon, StopIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { MenuButton } from "../../shared/menu";
import type { ToolCard } from "../../shared/types";
import { IconButton } from "../../shared/ui";
import { useVoiceSetup } from "../shell/useVoiceSetup";
import { usePanelStore } from "../store";
import { Attachments } from "./Attachments";
import { matchSlash, parseSlash, type SlashCommand } from "./slashCommands";
import { splitFileRefs } from "./turns";
import { useAnswerMode } from "./useAnswerMode";
import { useClipboardTip } from "./useClipboardTip";
import { useDictation } from "./useDictation";
import { isElsewhere, useMention } from "./useMention";

/** A command or a file that could finish what is being typed. */
interface Suggestion {
  key: string;
  pick: () => void;
  view: ReactNode;
}

/** The box you type into, with the choices that go with it. What needs an answer or is under way stands above the text. */
export function Composer({
  input,
  running,
  waiting,
  onPaste,
}: {
  input: RefObject<HTMLTextAreaElement | null>;
  /** An agent is at work on this conversation. */
  running: boolean;
  /** The reply holds still for an answer of yours. */
  waiting: boolean;
  onPaste: (e: ClipboardEvent) => void;
}) {
  const store = usePanelStore();
  const { snap, messages, streaming, draft, setDraft, attachScreen, setAttachScreen, stagedDrop, agentEnabled, addNotice, sendMessage } = store;
  const focus = () => input.current?.focus();
  const { mode, pick: pickMode } = useAnswerMode();
  const { tip, dismiss: dropTip } = useClipboardTip();
  const { wakeWord, talk, transcript } = useVoiceSetup();
  const speech = useDictation({ draft, setDraft, focus });
  const files = useMention({ input, draft, setDraft });

  /** How far back in your messages the arrow keys went, and what was being typed before. */
  const [back, setBack] = useState(-1);
  const typed = useRef("");
  const [picked, setPicked] = useState(0);
  /** The draft whose suggestions were waved away. */
  const [dismissed, setDismissed] = useState<string | null>(null);

  const cards = messages.flatMap((m) => (m.card ? [m.card] : []));
  const pending = cards.find((c) => c.status === "pending");
  const who = agentEnabled ? "Agent" : "Glimpse";

  const run = (cmd: SlashCommand, arg: string) => {
    setDraft("");
    const todos = [...cards].reverse().find(todoItems);
    const said = [...messages].reverse();
    const reply = said.find((m) => m.role === "assistant" && displayText(m.content));
    const context = {
      ...store,
      latestTodos: todos ? todoItems(todos) : null,
      lastReply: reply ? displayText(reply.content) : null,
      lastUserText: said.find((m) => m.role === "user")?.content ?? null,
      resend: (text: string) => (agentEnabled ? store.runAgentTask(text) : void sendMessage(text, false)),
      runWebQuery: (query: string) => void sendMessage(query, false),
      openToday: () => store.setTodayOpen(true),
    };
    void Promise.resolve(cmd.run(context, arg)).catch((e) => addNotice(`命令没有完成：${String(e)}`));
  };

  const suggestions: Suggestion[] = files.hits?.length
    ? files.hits.map((path) => {
        const Glyph = path.endsWith("/") ? FolderIcon : FileIcon;
        return {
          key: path,
          pick: () => files.pick(path),
          view: (
            <>
              <Glyph className="w-4 h-4 shrink-0 text-[var(--text-muted)]" />
              <span className="min-w-0 truncate font-code">{path}</span>
            </>
          ),
        };
      })
    : draft === dismissed
      ? []
      : matchSlash(draft).map((c) => ({
          key: c.name,
          pick: () => {
            if (c.args) {
              setDraft(`/${c.name} `);
              focus();
            } else run(c, "");
          },
          view: (
            <>
              <span className="shrink-0 font-code font-semibold">/{c.name}</span>
              <span className="min-w-0 truncate text-[var(--text-muted)]">{c.desc}</span>
            </>
          ),
        }));
  const choices = suggestions.map((s) => s.key).join("\n");
  useEffect(() => setPicked(0), [choices]);
  const says =
    files.query === null || files.hits === null
      ? null
      : isElsewhere(files.query)
        ? files.hits.length === 0 && "这里没有，换个名字或者往上一层找找"
        : files.hits.length === 0
          ? "工作区里没有，输入 ~/ 或 D:/ 看看别的位置"
          : "工作区里的文件，输入 ~/ 或 D:/ 看别的位置";

  const canSend = Boolean(draft.trim() || stagedDrop?.files.length || (!agentEnabled && attachScreen));

  const send = () => {
    setBack(-1);
    const text = draft.trim();
    if (text.startsWith("/")) {
      const command = parseSlash(draft);
      if (command) {
        run(command.cmd, command.arg);
        return;
      }
      setDraft("");
      addNotice(`没有 \`${text.split(/\s/)[0]}\` 这个命令，输入 \`/help\` 查看全部命令。`);
      return;
    }
    if (streaming) {
      if (!agentEnabled || !text) return;
      setDraft("");
      store.steerAgent(text).catch((e) => {
        setDraft(text);
        addNotice(String(e));
      });
      return;
    }
    if (canSend) void sendMessage();
  };

  /** Your messages of this conversation, the newest first. */
  const asked = () =>
    messages
      .filter((m) => m.role === "user")
      .map((m) => splitFileRefs(m.content).text)
      .filter(Boolean)
      .reverse();

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing || e.keyCode === 229) return;
    const n = suggestions.length;
    if (n > 0) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        setPicked((i) => (i + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
        return;
      }
      if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) {
        e.preventDefault();
        suggestions[Math.min(picked, n - 1)].pick();
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        files.close();
        setDismissed(draft);
        return;
      }
    }
    if ((e.key === "ArrowUp" || e.key === "ArrowDown") && !draft.includes("\n")) {
      const box = e.currentTarget;
      const atStart = box.selectionStart === 0 && box.selectionEnd === 0;
      const list = asked();
      const next = e.key === "ArrowUp" ? Math.min(list.length - 1, back + 1) : back - 1;
      if (e.key === "ArrowUp" ? next >= 0 && (atStart || back >= 0) : back >= 0) {
        e.preventDefault();
        if (back < 0) typed.current = draft;
        setBack(next);
        setDraft(next < 0 ? typed.current : list[next]);
        return;
      }
    }
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      send();
    }
  };

  const begin = () => {
    setDismissed(null);
    setDraft("/");
    focus();
  };

  const notes = [
    running && !pending && <RunNote key="run" run={{ startedAt: store.startedAt, cards: runCards(messages), budget: store.budget }} />,
    pending && (
      <WaitingNote
        key={pending.id}
        card={pending}
        who={who}
        onRespond={(ok) => store.respondTool(pending, ok)}
        onAlways={() => store.alwaysAllowTool(pending)}
      />
    ),
    store.agentRequest && (
      <div key="agents" className="composer-note !p-0">
        <ApprovalBar
          icon={<AgentIcon className="w-4 h-4" />}
          title="用 Agents 模式来做这件事？"
          summary={store.agentRequest.task}
          onRespond={store.answerAgentRequest}
        />
      </div>
    ),
    store.planReady && !streaming && (
      <PlanNote
        key="plan"
        onChange={() => {
          store.answerPlan(null);
          focus();
        }}
        onRun={store.answerPlan}
      />
    ),
    store.goal && agentEnabled && (
      <Note
        key="goal"
        actions={
          <IconButton label="取消目标" size="sm" onClick={() => store.setGoal(null)}>
            <CloseIcon />
          </IconButton>
        }
      >
        <p title={store.goal} className="truncate">
          <span className="text-[var(--text-muted)]">目标</span>&ensp;{store.goal}
        </p>
      </Note>
    ),
    !store.hasApiKey && (
      <Note
        key="key"
        actions={
          <button type="button" data-tone="primary" onClick={() => store.openSettings("model")} className="ui-pill">
            去设置
          </button>
        }
      >
        填好模型密钥就能用了
      </Note>
    ),
    tip && !streaming && (
      <Note
        key="tip"
        actions={
          <>
            <button
              type="button"
              onClick={() => {
                dropTip();
                void sendMessage(tip.prompt, false);
              }}
              className="ui-pill"
            >
              {tip.action}
            </button>
            <IconButton label="不用" size="sm" onClick={dropTip}>
              <CloseIcon />
            </IconButton>
          </>
        }
      >
        <p title={tip.preview} className="truncate">
          {tip.says}
        </p>
      </Note>
    ),
    speech.error && (
      <Note
        key="speech"
        actions={
          <IconButton label="知道了" size="sm" onClick={speech.dismiss}>
            <CloseIcon />
          </IconButton>
        }
      >
        <span className="text-[var(--danger)]">{speech.error}</span>
      </Note>
    ),
    speech.active && (
      <Note
        key="speech"
        actions={
          <>
            <button type="button" onClick={speech.cancel} className="ui-pill">
              取消
            </button>
            {speech.voice.phase === "listening" && (
              <button type="button" data-tone="primary" onClick={speech.finish} className="ui-pill">
                说完了
              </button>
            )}
          </>
        }
      >
        <p className="truncate">
          {speech.voice.phase === "thinking"
            ? "正在识别"
            : speech.voice.hold
              ? "在听，松开快捷键就发送"
              : speech.dictating
                ? "在听，停一下就填进来"
                : speech.voice.text || "在听，停一下就发送"}
        </p>
      </Note>
    ),
  ].filter(Boolean);

  return (
    <div className="composer relative" data-big="true" data-approval={waiting || store.agentRequest !== null}>
      {(suggestions.length > 0 || says) && (
        <div role="listbox" className="menu-pop ui-menu absolute inset-x-0 bottom-full mb-2 z-10 max-h-[300px] overflow-y-auto glass-scroll">
          {says && <p className="px-2.5 pt-1 pb-1.5 text-ui text-[var(--text-muted)]">{says}</p>}
          {suggestions.map((s, i) => (
            <button
              key={s.key}
              type="button"
              role="option"
              aria-selected={i === picked}
              data-active={i === picked}
              // Before the box loses the focus.
              onMouseDown={(e) => {
                e.preventDefault();
                s.pick();
              }}
              className="ui-menu-item"
            >
              {s.view}
            </button>
          ))}
        </div>
      )}

      {notes.length > 0 && <div className="composer-notes glass-scroll">{notes}</div>}
      {stagedDrop && <Attachments drop={stagedDrop} onClear={() => store.setStagedDrop(null)} />}

      <div className="composer-line">
        <textarea
          ref={input}
          aria-label="消息"
          rows={1}
          value={draft}
          onChange={(e) => {
            setBack(-1);
            setDismissed(null);
            if (speech.error) speech.dismiss();
            setDraft(e.target.value);
            if (agentEnabled) files.look(e.target.value, e.target.selectionStart);
          }}
          onBlur={files.close}
          onPaste={onPaste}
          onKeyDown={onKeyDown}
          placeholder={
            running
              ? "想到什么就补充，它会边做边看"
              : agentEnabled
                ? "交代一件事，用 @ 引用文件"
                : attachScreen
                  ? "针对当前屏幕问点什么"
                  : "问点什么"
          }
        />
        <div className="flex items-center gap-0.5">
          <MenuButton
            label="更多做法"
            align="start"
            note="文件和图片可以拖进来，也可以直接粘贴"
            items={[
              { label: "看一眼屏幕", hint: "Alt Shift G", disabled: snap?.visual_state === "Scanning", onPick: () => void api.triggerManualScan() },
              !agentEnabled && {
                label: "交给后台慢慢分析",
                disabled: streaming || !(draft.trim() || attachScreen),
                onPick: () => void store.dispatchAsyncDeep(),
              },
              {
                label: "说一句，说完就发送",
                hint: wakeWord ? `或说“${wakeWord}”` : talk,
                apart: true,
                onPick: () => void api.voiceStart("assistant").catch(() => {}),
              },
              { label: "实时转录", hint: transcript, onPick: () => window.dispatchEvent(new Event("glimpse:open-transcript")) },
              { label: "命令", hint: "/", apart: true, onPick: begin },
            ]}
          >
            <PlusIcon />
          </MenuButton>
          {!agentEnabled && (
            <IconButton
              label={attachScreen ? "会带上屏幕画面，点一下不带" : "带上屏幕画面"}
              active={attachScreen}
              onClick={() => setAttachScreen(!attachScreen)}
            >
              <ScanIcon />
            </IconButton>
          )}
        </div>
        <div className="composer-end">
          {agentEnabled && <AgentModeMenu mode={store.agentMode} disabled={streaming} onChange={store.setAgentMode} />}
          <AnswerMenu
            mode={mode}
            tier={snap?.model_tier ?? "Light"}
            level={snap?.thinking_level ?? null}
            disabled={streaming}
            onMode={pickMode}
            onTier={(t) => void api.setModelTier(t).catch(() => {})}
            onLevel={(l) => void api.setThinkingLevel(l).catch(() => {})}
          />
          <IconButton
            label={speech.dictating ? "说完了，填进来" : "用说的"}
            active={speech.dictating}
            disabled={speech.voice.phase === "thinking"}
            onClick={speech.toggle}
          >
            <MicIcon />
          </IconButton>
          {streaming && (
            <button type="button" aria-label="停止" title="停止" onClick={() => void store.stopStream()} className="stop-btn">
              <StopIcon className="w-3 h-3" />
            </button>
          )}
          {/* While the agent works, the send button waits for something to add. */}
          {(!streaming || (agentEnabled && draft.trim())) && (
            <button type="button" aria-label={streaming ? "补充" : "发送"} title={streaming ? "补充" : "发送"} disabled={!canSend} onClick={send} className="send-btn">
              <ArrowUpIcon className="w-[18px] h-[18px]" />
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

/** The calls of the run under way: everything since your last message. */
function runCards(messages: { role: string; card?: ToolCard }[]): ToolCard[] {
  const from = messages.map((m) => m.role).lastIndexOf("user") + 1;
  return messages.slice(from).flatMap((m) => (m.card ? [m.card] : []));
}
