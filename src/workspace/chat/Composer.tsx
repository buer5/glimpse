import { useEffect, useImperativeHandle, useMemo, useRef, useState, type ClipboardEvent, type KeyboardEvent, type ReactNode, type Ref } from "react";
import { BotAvatar } from "../../shared/BotAvatar";
import { readImage, type EncodedImage } from "../../shared/composeImages";
import { ArrowUpIcon, CloseIcon, PlusIcon, StopIcon } from "../../shared/icons";
import type { Bot } from "../../shared/types";
import { IconButton } from "../../shared/ui";
import { MenuButton, type MenuItems } from "../../shared/menu";

const MAX_IMAGES = 6;

export interface SlashCommand {
  cmd: string;
  hint: string;
  /** Runs as soon as it is picked; the others wait for what comes after them. */
  immediate?: boolean;
}

export interface Outgoing {
  text: string;
  images: EncodedImage[];
  /** Sends a picture of the screen along. */
  screen: boolean;
  /** Sends along what the last looks at the screen came to, in words. */
  looks: boolean;
}

export interface ComposerHandle {
  /** Puts `text` in the box, ready to be changed or sent. */
  fill: (text: string) => void;
  focus: () => void;
}

type Completion =
  | { kind: "command"; items: SlashCommand[] }
  /** `from` is where the `@` stands. */
  | { kind: "bot"; items: Bot[]; from: number };

function completionOf(draft: string, commands: SlashCommand[], bots: Bot[]): Completion | null {
  if (/^\/\S*$/.test(draft)) {
    const items = commands.filter((c) => c.cmd.startsWith(draft.toLowerCase()));
    return items.length > 0 ? { kind: "command", items } : null;
  }
  const at = /(?:^|\s)@([^\s@]*)$/.exec(draft);
  if (!at) return null;
  const typed = at[1].toLowerCase();
  const items = bots.filter((b) => b.handle.toLowerCase().startsWith(typed) || b.name.toLowerCase().includes(typed));
  return items.length > 0 ? { kind: "bot", items, from: draft.length - at[1].length - 1 } : null;
}

const NO_COMMANDS: SlashCommand[] = [];
const NO_BOTS: Bot[] = [];

/** The box you type into: one line that grows with the text. `note` sits above it (a run's progress, a question), and
 *  what can go along with a message is behind its 「＋」. */
export function Composer({
  ref,
  label,
  placeholder,
  big = false,
  attach = false,
  commands = NO_COMMANDS,
  bots = NO_BOTS,
  streaming = false,
  running = false,
  asking = false,
  note,
  tools,
  onSend,
  onStop,
  onCallBot,
}: {
  ref?: Ref<ComposerHandle>;
  label: string;
  placeholder: string;
  /** The first message: more room to write, with the buttons under it. */
  big?: boolean;
  /** Lets pictures and the screen go along. */
  attach?: boolean;
  commands?: SlashCommand[];
  bots?: Bot[];
  /** A reply is coming in: it can be stopped, and nothing sent. */
  streaming?: boolean;
  /** A run is going: it can be stopped, or told something more. */
  running?: boolean;
  /** Something in `note` waits for an answer. */
  asking?: boolean;
  note?: ReactNode;
  /** Stands before the send button: how the message is answered. */
  tools?: ReactNode;
  /** Resolves to false when nothing was sent, which puts the text back. */
  onSend: (message: Outgoing) => Promise<boolean>;
  onStop: () => void;
  /** A bot was called at the start of the message. */
  onCallBot?: () => void;
}) {
  const [draft, setDraft] = useState("");
  const [images, setImages] = useState<EncodedImage[]>([]);
  const [screen, setScreen] = useState(false);
  const [looks, setLooks] = useState(false);
  const [sending, setSending] = useState(false);
  const [picked, setPicked] = useState(0);
  /** The draft whose suggestions were waved away. */
  const [dismissed, setDismissed] = useState<string | null>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const files = useRef<HTMLInputElement>(null);

  useImperativeHandle(ref, () => {
    const focus = () => window.setTimeout(() => input.current?.focus(), 0);
    return {
      focus,
      fill: (text) => {
        setDraft(text);
        focus();
      },
    };
  }, []);

  const completion = useMemo(
    () => (draft === dismissed ? null : completionOf(draft, commands, bots)),
    [draft, dismissed, commands, bots]
  );
  useEffect(() => setPicked(0), [completion?.kind, completion?.items.length]);

  const ready = !sending && !streaming && (draft.trim() !== "" || images.length > 0);

  const send = async (text = draft.trim()) => {
    if (sending || streaming || (!text && images.length === 0)) return;
    setDraft("");
    setImages([]);
    setScreen(false);
    setLooks(false);
    setSending(true);
    const sent = await onSend({ text, images, screen, looks });
    setSending(false);
    if (sent) return;
    setDraft((cur) => cur || draft);
    setImages(images);
    setScreen(screen);
    setLooks(looks);
  };

  /** Opens the suggestions for `sign` after what is written. */
  const begin = (sign: "/" | "@") => {
    setDraft((cur) => (sign === "/" ? "/" : cur && !/\s$/.test(cur) ? `${cur} @` : `${cur}@`));
    setDismissed(null);
    window.setTimeout(() => input.current?.focus(), 0);
  };

  const complete = (c: Completion, i: number) => {
    if (c.kind === "command") {
      const item = c.items[i];
      if (item.immediate) void send(item.cmd);
      else setDraft(`${item.cmd} `);
    } else {
      const before = draft.slice(0, c.from);
      setDraft(`${before}@${c.items[i].handle} `);
      if (!before.trim()) onCallBot?.();
    }
    input.current?.focus();
  };

  const addImages = async (list: File[]) => {
    const added = await Promise.all(list.filter((f) => f.type.startsWith("image/")).map((f) => readImage(f).catch(() => null)));
    setImages((cur) => [...cur, ...added.filter((x) => x !== null)].slice(0, MAX_IMAGES));
  };

  const onPaste = (e: ClipboardEvent) => {
    const list = Array.from(e.clipboardData.files);
    if (!attach || !list.some((f) => f.type.startsWith("image/"))) return;
    e.preventDefault();
    void addImages(list);
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.nativeEvent.isComposing) return;
    if (completion) {
      const n = completion.items.length;
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        setPicked((i) => (i + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
        return;
      }
      if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) {
        e.preventDefault();
        complete(completion, picked);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        setDismissed(draft);
        return;
      }
    }
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      void send();
    }
  };

  const extras: MenuItems = [
    attach && { label: "添加图片", hint: "也可以直接粘贴", onPick: () => files.current?.click() },
    attach && { label: "带上屏幕画面", checked: screen, onPick: () => setScreen((v) => !v) },
    attach && { label: "带上最近看到的内容", checked: looks, onPick: () => setLooks((v) => !v) },
    bots.length > 0 && { label: "点名一个 Bot", hint: "@", apart: attach, onPick: () => begin("@") },
    commands.length > 0 && { label: "命令", hint: "/", onPick: () => begin("/") },
  ];
  const along = [
    screen && { key: "screen", label: "屏幕画面", drop: () => setScreen(false) },
    looks && { key: "looks", label: "最近看到的内容", drop: () => setLooks(false) },
  ].filter((x) => x !== false);
  const stoppable = streaming || running;

  return (
    <div className="composer relative" data-approval={asking} data-big={big}>
      {completion && (
        <div role="listbox" className="menu-pop ui-menu absolute inset-x-0 bottom-full mb-2 z-30 max-h-[296px] overflow-y-auto glass-scroll">
          {completion.kind === "command"
            ? completion.items.map((c, i) => (
                <button
                  key={c.cmd}
                  type="button"
                  role="option"
                  aria-selected={i === picked}
                  data-active={i === picked}
                  onMouseDown={(e) => {
                    e.preventDefault();
                    complete(completion, i);
                  }}
                  className="ui-menu-item"
                >
                  <span className="w-20 shrink-0 font-code font-semibold">{c.cmd}</span>
                  <span className="min-w-0 truncate text-[var(--text-secondary)]">{c.hint}</span>
                </button>
              ))
            : completion.items.map((b, i) => (
                <button
                  key={b.id}
                  type="button"
                  role="option"
                  aria-selected={i === picked}
                  data-active={i === picked}
                  onMouseDown={(e) => {
                    e.preventDefault();
                    complete(completion, i);
                  }}
                  className="ui-menu-item"
                >
                  <BotAvatar bot={b} size={22} frozen />
                  <span className="font-semibold">@{b.handle}</span>
                  <span className="min-w-0 truncate text-[var(--text-secondary)]">{b.name}</span>
                </button>
              ))}
        </div>
      )}

      {note && <div className="composer-notes">{note}</div>}

      {(images.length > 0 || along.length > 0) && (
        <div className="flex flex-wrap items-end gap-2 px-1 pt-1 pb-2">
          {images.map((img, i) => (
            <div key={i} className="relative w-16 h-16">
              <img src={`data:${img.mime};base64,${img.base64}`} alt={`图片 ${i + 1}`} className="w-full h-full object-cover rounded-xl" />
              <button
                type="button"
                aria-label={`移除图片 ${i + 1}`}
                title="移除"
                onClick={() => setImages((cur) => cur.filter((_, j) => j !== i))}
                className="absolute -top-1.5 -right-1.5 w-5 h-5 rounded-full border border-[var(--border-strong)] bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:text-[var(--text-primary)] flex items-center justify-center cursor-pointer"
              >
                <CloseIcon className="w-3 h-3" />
              </button>
            </div>
          ))}
          {along.map((a) => (
            <span key={a.key} className="composer-along">
              {a.label}
              <IconButton label={`不带${a.label}`} size="xs" onClick={a.drop}>
                <CloseIcon />
              </IconButton>
            </span>
          ))}
        </div>
      )}

      <div className="composer-line">
        {extras.some(Boolean) && (
          <MenuButton label="添加" align="start" items={extras} disabled={streaming} size="md">
            <PlusIcon />
          </MenuButton>
        )}
        <textarea
          ref={input}
          aria-label={label}
          autoFocus={big}
          rows={1}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onPaste={onPaste}
          onKeyDown={onKeyDown}
          placeholder={placeholder}
        />
        <div className="composer-end">
          {tools}
          {stoppable && (
            <button type="button" aria-label="停止" title="停止" onClick={onStop} className="stop-btn">
              <StopIcon className="w-3 h-3" />
            </button>
          )}
          {/* While something runs, the send button waits for something to add. */}
          {!streaming && (!running || ready) && (
            <button type="button" aria-label={running ? "补充" : "发送"} title={running ? "补充" : "发送"} disabled={!ready} onClick={() => void send()} className="send-btn">
              <ArrowUpIcon className="w-[18px] h-[18px]" />
            </button>
          )}
        </div>
      </div>
      <input
        ref={files}
        type="file"
        accept="image/*"
        multiple
        hidden
        onChange={(e) => {
          void addImages(Array.from(e.target.files ?? []));
          e.target.value = "";
        }}
      />
    </div>
  );
}
