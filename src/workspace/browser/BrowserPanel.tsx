import { useEffect, useRef, useState } from "react";
import {
  BookmarkIcon,
  ChatIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  CloseIcon,
  HistoryIcon,
  MoreIcon,
  PlusIcon,
  RefreshIcon,
} from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { BrowserState } from "../../shared/types";
import { EmptyState, IconButton, Segmented } from "../../shared/ui";
import { useDialogOpen } from "../shell/Dialog";
import { SideHeading, SideRow } from "../../shared/panels";
import { addressOf, hostOf, useSavedPages, type SavedPage } from "./pages";
import { TabStrip } from "./TabStrip";
import { useNativePage } from "./useNativePage";

const WIDTH_KEY = "glimpse.browser.width";
const NARROWEST = 380;
const WIDEST = 1080;
const RECENT = 30;

/** The widest the browser may be here: the conversation keeps 420px, and in a wide window its list stays too. */
const roomFor = (win: number) => Math.max(NARROWEST, Math.min(WIDEST, win - (win > 1180 ? 272 : 0) - 24 - 420));

/** The panel's width, and the handle in the gap at its left that changes it. */
function useWidth() {
  const [win, setWin] = useState(window.innerWidth);
  const [wanted, setWanted] = useState(() => Number(localStorage.getItem(WIDTH_KEY)) || 560);
  const [dragging, setDragging] = useState(false);
  const from = useRef(0);
  useEffect(() => {
    const onResize = () => setWin(window.innerWidth);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  const fit = (w: number) => Math.round(Math.min(roomFor(win), Math.max(NARROWEST, w)));
  const width = fit(wanted);
  const handle = (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label="拖动改变浏览器的宽度"
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        from.current = e.clientX + width;
        setDragging(true);
      }}
      onPointerMove={(e) => dragging && setWanted(fit(from.current - e.clientX))}
      onLostPointerCapture={() => {
        setDragging(false);
        localStorage.setItem(WIDTH_KEY, String(width));
      }}
      className="group absolute -left-[9px] inset-y-0 w-2 cursor-col-resize"
    >
      <span
        className={`absolute left-[3px] inset-y-6 w-0.5 rounded-full transition-colors ${
          dragging ? "bg-[var(--accent)]" : "group-hover:bg-[var(--border-strong)]"
        }`}
      />
    </div>
  );
  return { width, dragging, handle };
}

/** The built-in browser beside the conversation: the user's tabs and the agent's, and what a page can be used for. */
export function BrowserPanel({
  state,
  onClose,
  onSendToChat,
}: {
  state: BrowserState;
  onClose: () => void;
  onSendToChat: (draft: string) => void;
}) {
  const { width, dragging, handle } = useWidth();
  const [address, setAddress] = useState(state.url);
  const [editing, setEditing] = useState(false);
  const [bookmarks, setBookmarks] = useSavedPages("glimpse.browser.bookmarks");
  const [recent, setRecent] = useSavedPages("glimpse.browser.history");
  const [showRecent, setShowRecent] = useState(false);
  const [more, setMore] = useState(false);
  const [part, setPart] = useState<"page" | "selection">("page");
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<{ text: string; failed: boolean } | null>(null);
  const field = useRef<HTMLInputElement>(null);

  const listing = showRecent || !state.url;
  const covered = useDialogOpen();
  const area = useNativePage(!listing && !covered && !dragging);
  const title = state.title.trim() || hostOf(state.url);
  // The agent has a tab of its own, and what it does there is said there.
  const agentHere = state.agent && state.active_tab === state.agent_tab;

  useEffect(() => {
    if (!editing) setAddress(state.url);
  }, [state.url, editing]);
  useEffect(() => {
    if (!/^https?:/i.test(state.url)) return;
    setRecent((now) => [{ url: state.url, title, at: Date.now() }, ...now.filter((p) => p.url !== state.url)].slice(0, RECENT));
  }, [state.url, title, setRecent]);
  const seenDownload = useRef(state.last_download);
  useEffect(() => {
    if (!state.last_download || state.last_download === seenDownload.current) return;
    seenDownload.current = state.last_download;
    setSaid({ text: state.last_download, failed: false });
  }, [state.last_download]);
  useEffect(() => {
    if (!said) return;
    const timer = window.setTimeout(() => setSaid(null), 4000);
    return () => window.clearTimeout(timer);
  }, [said]);

  const open = (text: string) => {
    const to = text.trim();
    if (!to) return;
    field.current?.blur();
    setShowRecent(false);
    void api.browserOpen(addressOf(to));
  };
  const newTab = () => {
    setShowRecent(false);
    void api.browserNewTab(null).then(() => field.current?.focus());
  };
  const marked = bookmarks.some((b) => b.url === state.url);
  const unmark = (url: string) => setBookmarks((now) => now.filter((b) => b.url !== url));
  const toggleMark = () => (marked ? unmark(state.url) : setBookmarks((now) => [{ url: state.url, title, at: Date.now() }, ...now]));

  /** Runs something on the page, and says how it went. */
  const act = async (work: () => Promise<string>) => {
    setBusy(true);
    try {
      setSaid({ text: await work(), failed: false });
    } catch (e) {
      setSaid({ text: String(e), failed: true });
    } finally {
      setBusy(false);
    }
  };
  const toChat = () =>
    act(async () => {
      const page = await api.browserExtract();
      const quote = page.selection ? `> ${page.selection.replace(/\n/g, "\n> ")}` : page.text.slice(0, 1200).trim();
      const cut = !page.selection && page.text.length > 1200 ? "\n…" : "";
      onSendToChat(`参考当前网页：${page.title} (${page.url})\n\n${quote}${cut}\n\n`);
      return "放进对话的输入框了";
    });
  const actions: { label: string; work: () => Promise<string> }[] = [
    { label: "存进知识库", work: async () => `存进知识库了：${await api.browserClipKnowledge(part === "selection")}` },
    {
      label: "存成随手记",
      work: async () => {
        await api.browserClipNote(part === "selection");
        return "存成随手记了";
      },
    },
  ];
  const others: typeof actions = [
    {
      label: "有变化时提醒我",
      work: async () => {
        await api.saveRoutine(null, {
          name: `盯梢 ${title}`.slice(0, 20),
          prompt: `检查网页 ${state.url} 是否有实质更新。如果有变化，用 2–4 条要点总结变动并提醒我；如果没有变化，保持安静。`,
          repeat: "hourly",
          watch_url: state.url,
        });
        return `每小时看一次 ${hostOf(state.url)}，有变化就提醒你`;
      },
    },
    {
      label: "复制网址",
      work: async () => {
        await navigator.clipboard.writeText(state.url);
        return "网址复制好了";
      },
    },
    {
      label: "用系统浏览器打开",
      work: async () => {
        await api.browserOpenExternal(state.url);
        return "在系统浏览器里打开了";
      },
    },
  ];
  const button = (a: (typeof actions)[number]) => (
    <button key={a.label} type="button" disabled={busy} onClick={() => void act(a.work)} className="ui-chip">
      {a.label}
    </button>
  );

  return (
    <aside aria-label="浏览器" style={{ width }} className="ui-panel relative shrink-0 flex flex-col">
      {handle}
      <div className="panel-bar !pl-[7px]">
        <TabStrip state={state} onSwitch={() => setShowRecent(false)} />
        <IconButton label="新标签页" onClick={newTab}>
          <PlusIcon />
        </IconButton>
        <div className="flex-1" />
        <IconButton label="最近打开" active={showRecent} onClick={() => setShowRecent((v) => !v)}>
          <HistoryIcon />
        </IconButton>
        <IconButton label="收起浏览器" onClick={onClose}>
          <CloseIcon />
        </IconButton>
      </div>

      <div className="flex items-center gap-1 px-[7px] pb-[7px]">
        <IconButton label="后退" disabled={!state.url} onClick={() => void api.browserNavigate("back")}>
          <ChevronLeftIcon />
        </IconButton>
        <IconButton label="前进" disabled={!state.url} onClick={() => void api.browserNavigate("forward")}>
          <ChevronRightIcon />
        </IconButton>
        <IconButton label="刷新" disabled={!state.url} onClick={() => void api.browserNavigate("reload")}>
          <RefreshIcon className={state.loading ? "animate-spin" : ""} />
        </IconButton>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            open(address);
          }}
          className="flex-1 min-w-0"
        >
          <label className="side-search">
            <input
              ref={field}
              aria-label="网址"
              spellCheck={false}
              value={address}
              onFocus={(e) => {
                setEditing(true);
                e.currentTarget.select();
              }}
              onBlur={() => setEditing(false)}
              onChange={(e) => setAddress(e.target.value)}
              placeholder="网址，或者要找的东西"
            />
          </label>
        </form>
        <IconButton label={marked ? "取消收藏" : "收藏"} disabled={!state.url} active={marked} onClick={toggleMark}>
          <BookmarkIcon fill={marked ? "currentColor" : "none"} />
        </IconButton>
        <IconButton label="发到对话，选中了文字就只发选中的" disabled={!state.url || busy} onClick={() => void toChat()}>
          <ChatIcon />
        </IconButton>
        <IconButton label="这个网页还能做什么" disabled={!state.url} active={more} onClick={() => setMore((v) => !v)}>
          <MoreIcon />
        </IconButton>
      </div>

      {/* In the flow of the panel: a menu would lie under the page. */}
      {more && state.url && (
        <div className="flex flex-wrap items-center px-[7px] pb-[7px]">
          <Segmented
            label="存哪些"
            value={part}
            options={[
              { id: "page", label: "整页" },
              { id: "selection", label: "选中的" },
            ]}
            onChange={setPart}
          />
          {actions.map(button)}
          {others.map(button)}
        </div>
      )}
      {!more && bookmarks.length > 0 && (
        <div className="flex shrink-0 gap-0.5 px-[7px] pb-[7px] overflow-x-auto no-scrollbar">
          {bookmarks.map((b) => (
            <div key={b.url} className="group shrink-0 max-w-[180px] flex items-center rounded-[var(--r-nested)] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]">
              <button type="button" title={b.url} onClick={() => open(b.url)} className="min-w-0 h-7 pl-2.5 truncate text-ui cursor-pointer">
                {b.title}
              </button>
              <button
                type="button"
                title="取消收藏"
                aria-label={`取消收藏 ${b.title}`}
                onClick={() => unmark(b.url)}
                className="h-7 px-1.5 opacity-0 group-hover:opacity-100 focus-visible:opacity-100 text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer"
              >
                <CloseIcon className="w-3 h-3" />
              </button>
            </div>
          ))}
        </div>
      )}
      {(agentHere || state.paused) && (
        <div className="composer-note flex shrink-0 items-center gap-3 mx-[7px] mb-[7px]">
          <span className="min-w-0 flex-1 truncate">{state.paused ? "你在用这个网页，Agent 等你交还" : "Agent 正在用这个网页"}</span>
          <button type="button" onClick={() => void api.browserTakeover(!state.paused)} data-tone={state.paused ? "primary" : undefined} className="ui-pill">
            {state.paused ? "交还给 Agent" : "我来操作"}
          </button>
        </div>
      )}
      {said && (
        <p role="status" className={`composer-note shrink-0 mx-[7px] mb-[7px] break-words ${said.failed ? "text-[var(--danger)]" : ""}`}>
          {said.text}
        </p>
      )}

      <div ref={area} className={`flex-1 min-h-0 mx-[7px] mb-[7px] rounded-xl ${listing ? "" : "bg-[var(--bg-subtle)]"}`}>
        {listing && <Recent pages={recent} onOpen={open} onClear={() => setRecent([])} />}
      </div>
    </aside>
  );
}

function Recent({ pages, onOpen, onClear }: { pages: SavedPage[]; onOpen: (url: string) => void; onClear: () => void }) {
  if (pages.length === 0) return <EmptyState>输入网址或者要找的东西，对话里的链接也会在这里打开。</EmptyState>;
  return (
    <div className="h-full overflow-y-auto glass-scroll">
      <SideHeading
        actions={
          <button type="button" onClick={onClear} className="ui-link pr-2 text-ui">
            清空
          </button>
        }
      >
        最近打开
      </SideHeading>
      {pages.map((p) => (
        <SideRow key={p.url} active={false} onClick={() => onOpen(p.url)} title={p.title} meta={hostOf(p.url)} />
      ))}
    </div>
  );
}
