import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AgentIcon,
  BookIcon,
  BookmarkIcon,
  ChatIcon,
  CheckIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  CloseIcon,
  CopyIcon,
  ExternalLinkIcon,
  EyeIcon,
  GlobeIcon,
  HistoryIcon,
  NoteIcon,
  PlusIcon,
  RefreshIcon,
} from "../shared/icons";
import { api } from "../shared/ipc";
import type { BrowserState } from "../shared/types";

const WIDTH_KEY = "glimpse.browser.width";
const BOOKMARKS_KEY = "glimpse.browser.bookmarks";
const HISTORY_KEY = "glimpse.browser.history";
const MAX_HISTORY = 30;
const MIN_WIDTH = 380;

interface SavedPage {
  url: string;
  title: string;
  at: number;
}

function readJson<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

function readWidth(): number {
  try {
    const n = Number(localStorage.getItem(WIDTH_KEY));
    if (Number.isFinite(n) && n >= MIN_WIDTH) return n;
  } catch {
    // ignore storage errors
  }
  return 560;
}

function hostOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
}

/** What was typed in the address bar: an address, or words to search for. */
function target(text: string): string {
  const t = text.trim();
  if (/^https?:\/\//i.test(t)) return t;
  if (/^[^\s]+\.[a-z]{2,}(\/\S*)?$/i.test(t)) return `https://${t}`;
  return `https://www.bing.com/search?q=${encodeURIComponent(t)}`;
}

/**
 * The built-in browser beside the conversation: resizable split, multi-tab strip, bookmarks,
 * recent history, and direct synergy with Chat and the Knowledge Base.
 */
export function BrowserPanel({
  state,
  covered,
  onClose,
  onSendToChat,
}: {
  state: BrowserState;
  covered: boolean;
  onClose: () => void;
  onSendToChat: (draft: string) => void;
}) {
  const areaRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const [width, setWidth] = useState<number>(readWidth);
  const [dragging, setDragging] = useState(false);
  const [address, setAddress] = useState(state.url);
  const [editing, setEditing] = useState(false);
  const [bookmarks, setBookmarks] = useState<SavedPage[]>(() => readJson<SavedPage[]>(BOOKMARKS_KEY, []));
  const [history, setHistory] = useState<SavedPage[]>(() => readJson<SavedPage[]>(HISTORY_KEY, []));
  const [showHistory, setShowHistory] = useState(false);
  const [clipMenuOpen, setClipMenuOpen] = useState(false);
  const [watching, setWatching] = useState(false);
  const [winWidth, setWinWidth] = useState(() => window.innerWidth);
  const [copied, setCopied] = useState(false);
  const [clipping, setClipping] = useState(false);
  const [extracting, setExtracting] = useState(false);
  const [toast, setToast] = useState<{ text: string; err?: boolean } | null>(null);
  const lastDownloadRef = useRef<string | null>(state.last_download ?? null);

  const flash = useCallback((text: string, err = false) => {
    setToast({ text, err });
    window.setTimeout(() => setToast((cur) => (cur?.text === text ? null : cur)), 3200);
  }, []);

  useEffect(() => {
    if (state.last_download && state.last_download !== lastDownloadRef.current) {
      lastDownloadRef.current = state.last_download;
      flash(`已下载到项目文件夹并记为成品 · ${state.last_download}`);
    }
  }, [state.last_download, flash]);

  useEffect(() => {
    const onResize = () => setWinWidth(window.innerWidth);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  useEffect(() => {
    if (!editing) setAddress(state.url);
  }, [state.url, editing]);

  // Record visited http(s) pages in local history.
  useEffect(() => {
    if (!state.url || !/^https?:\/\//i.test(state.url)) return;
    const label = state.title.trim() || hostOf(state.url);
    setHistory((cur) => {
      const next: SavedPage[] = [{ url: state.url, title: label, at: Date.now() }, ...cur.filter((h) => h.url !== state.url)].slice(0, MAX_HISTORY);
      try {
        localStorage.setItem(HISTORY_KEY, JSON.stringify(next));
      } catch {
        // ignore storage errors
      }
      return next;
    });
  }, [state.url, state.title]);

  const clampedWidth = useMemo(() => {
    const maxW = Math.max(MIN_WIDTH, Math.min(1080, Math.floor(winWidth * 0.65)));
    return Math.min(maxW, Math.max(MIN_WIDTH, width));
  }, [width, winWidth]);

  const showPage = Boolean(state.url) && !covered && !dragging && !showHistory && !clipMenuOpen;
  useEffect(() => {
    const el = areaRef.current;
    if (!el) return;
    let raf = 0;
    const place = () => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => {
        const r = el.getBoundingClientRect();
        void api.browserBounds(r.left, r.top, r.width, r.height, showPage && r.width > 0 && r.height > 0);
      });
    };
    place();
    const ro = new ResizeObserver(place);
    ro.observe(el);
    window.addEventListener("resize", place);
    // Re-sync bounds when dragged across monitors with different DPI scaling.
    let mq: MediaQueryList | null = null;
    const listenDpr = () => {
      mq?.removeEventListener("change", onDpr);
      mq = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
      mq.addEventListener("change", onDpr);
    };
    const onDpr = () => {
      place();
      listenDpr();
    };
    listenDpr();
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      window.removeEventListener("resize", place);
      mq?.removeEventListener("change", onDpr);
    };
  }, [showPage, clampedWidth, bookmarks.length, state.agent, state.paused, Boolean(toast)]);

  // Leaving the chat page or closing the panel takes the native webview away with it.
  useEffect(() => () => void api.browserBounds(0, 0, 0, 0, false), []);

  // Drag handle to resize browser panel smoothly without child HWND swallowing pointer events.
  const startResize = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = clampedWidth;
    setDragging(true);
    let latest = startW;
    const onMove = (ev: PointerEvent) => {
      const maxW = Math.max(MIN_WIDTH, Math.min(1080, Math.floor(window.innerWidth * 0.65)));
      latest = Math.min(maxW, Math.max(MIN_WIDTH, startW + (startX - ev.clientX)));
      setWidth(latest);
    };
    const onUp = () => {
      setDragging(false);
      try {
        localStorage.setItem(WIDTH_KEY, String(Math.round(latest)));
      } catch {
        // ignore storage errors
      }
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const go = (raw?: string) => {
    const input = (raw ?? address).trim();
    if (!input) return;
    setEditing(false);
    setShowHistory(false);
    void api.browserOpen(target(input));
  };

  const isBookmarked = Boolean(state.url && bookmarks.some((b) => b.url === state.url));
  const toggleBookmark = () => {
    if (!state.url) return;
    setBookmarks((cur) => {
      const next = cur.some((b) => b.url === state.url)
        ? cur.filter((b) => b.url !== state.url)
        : [{ url: state.url, title: state.title.trim() || hostOf(state.url), at: Date.now() }, ...cur];
      try {
        localStorage.setItem(BOOKMARKS_KEY, JSON.stringify(next));
      } catch {
        // ignore storage errors
      }
      return next;
    });
  };

  const removeBookmark = (url: string) => {
    setBookmarks((cur) => {
      const next = cur.filter((b) => b.url !== url);
      try {
        localStorage.setItem(BOOKMARKS_KEY, JSON.stringify(next));
      } catch {
        // ignore storage errors
      }
      return next;
    });
  };

  const clearHistory = () => {
    setHistory([]);
    try {
      localStorage.removeItem(HISTORY_KEY);
    } catch {
      // ignore storage errors
    }
  };

  const copyUrl = async () => {
    if (!state.url) return;
    try {
      await navigator.clipboard.writeText(state.url);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      flash("复制网址失败", true);
    }
  };

  const sendToChat = async () => {
    if (!state.url || extracting) return;
    setExtracting(true);
    try {
      const clip = await api.browserExtract();
      const body = clip.selection
        ? `> ${clip.selection.replace(/\n/g, "\n> ")}`
        : clip.text.slice(0, 1200).trim();
      const draft = `参考当前网页：${clip.title} (${clip.url})\n\n${body}${!clip.selection && clip.text.length > 1200 ? "\n…" : ""}\n\n`;
      onSendToChat(draft);
      flash("已将当前网页内容填入对话输入框");
    } catch (e) {
      flash(String(e), true);
    } finally {
      setExtracting(false);
    }
  };

  const clipToKnowledge = async (selectionOnly: boolean) => {
    if (!state.url || clipping) return;
    setClipMenuOpen(false);
    setClipping(true);
    try {
      const file = await api.browserClipKnowledge(selectionOnly);
      flash(`已${selectionOnly ? "剪藏选中内容" : "剪藏整页"}到知识库 · ${file}`);
    } catch (e) {
      flash(String(e), true);
    } finally {
      setClipping(false);
    }
  };

  const clipToNote = async (selectionOnly: boolean) => {
    if (!state.url || clipping) return;
    setClipMenuOpen(false);
    setClipping(true);
    try {
      await api.browserClipNote(selectionOnly);
      flash(`已${selectionOnly ? "剪藏选中内容" : "剪藏整页"}到随手记`);
    } catch (e) {
      flash(String(e), true);
    } finally {
      setClipping(false);
    }
  };

  const watchCurrentPage = async () => {
    if (!state.url || watching) return;
    setWatching(true);
    try {
      const title = state.title.trim() || hostOf(state.url);
      await api.saveRoutine(null, {
        name: `盯梢 ${title}`.slice(0, 20),
        prompt: `检查网页 ${state.url} 是否有实质更新。如果有变化，用 2–4 条要点总结变动并提醒我；如果没有变化，保持安静。`,
        repeat: "hourly",
        watch_url: state.url,
      });
      flash(`已开启网页盯梢 · 每小时监测 ${hostOf(state.url)}`);
    } catch (e) {
      flash(String(e), true);
    } finally {
      setWatching(false);
    }
  };

  const openNewTab = () => {
    setShowHistory(false);
    void api.browserNewTab(null).then(() => {
      setAddress("");
      window.setTimeout(() => inputRef.current?.focus(), 0);
    });
  };

  const tabs = state.tabs ?? [];

  return (
    <aside
      style={{ width: `${clampedWidth}px` }}
      className="relative shrink-0 border-l border-[var(--border-hairline)] flex flex-col bg-[var(--bg-canvas)]"
    >
      {/* Left resize splitter */}
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label="拖拽调节浏览器宽度"
        onPointerDown={startResize}
        className={`absolute left-0 top-0 bottom-0 w-1.5 -ml-[3px] z-20 cursor-col-resize transition-colors ${
          dragging ? "bg-[var(--accent)]" : "hover:bg-[var(--accent)]/40"
        }`}
      />

      {/* Multi-tab strip */}
      <div className="h-9 shrink-0 px-2 flex items-center gap-1 border-b border-[var(--border-hairline)] bg-[var(--bg-subtle)]/50">
        <div className="flex-1 min-w-0 flex items-center gap-1 overflow-x-auto no-scrollbar">
          {tabs.length === 0 ? (
            <div className="h-7 px-2.5 rounded-md bg-[var(--bg-surface)] border border-[var(--border-hairline)] flex items-center gap-1.5 text-[11.5px] text-[var(--text-secondary)]">
              <GlobeIcon className="w-3 h-3 shrink-0 text-[var(--text-muted)]" />
              <span>新标签页</span>
            </div>
          ) : (
            tabs.map((t) => {
              const active = t.id === state.active_tab;
              const label = t.title.trim() || (t.url ? hostOf(t.url) : "新标签页");
              return (
                <div
                  key={t.id}
                  onMouseDown={(e) => {
                    if (e.button === 1) {
                      e.preventDefault();
                      void api.browserCloseTab(t.id);
                    }
                  }}
                  className={`group h-7 max-w-[168px] shrink-0 pl-2.5 pr-1 rounded-md flex items-center gap-1.5 text-[11.5px] transition-colors ${
                    active
                      ? "bg-[var(--bg-surface)] text-[var(--text-primary)] border border-[var(--border-hairline)] font-medium"
                      : "text-[var(--text-muted)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  <button
                    type="button"
                    onClick={() => {
                      setShowHistory(false);
                      setClipMenuOpen(false);
                      void api.browserSwitchTab(t.id);
                    }}
                    title={t.owner === "agent" ? `Agent 标签 · ${t.url || label}` : t.url || label}
                    className="flex-1 min-w-0 flex items-center gap-1.5 text-left cursor-pointer"
                  >
                    {t.loading ? (
                      <RefreshIcon className="w-3 h-3 shrink-0 animate-spin text-[var(--accent)]" />
                    ) : t.owner === "agent" ? (
                      <AgentIcon className="w-3 h-3 shrink-0 text-[var(--accent)]" />
                    ) : (
                      <GlobeIcon className="w-3 h-3 shrink-0 text-[var(--text-muted)]" />
                    )}
                    <span className="truncate">{label}</span>
                  </button>
                  <button
                    type="button"
                    title="关闭标签页"
                    onClick={(e) => {
                      e.stopPropagation();
                      void api.browserCloseTab(t.id);
                    }}
                    className="w-4 h-4 rounded flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] cursor-pointer opacity-70 group-hover:opacity-100"
                  >
                    <CloseIcon className="w-2.5 h-2.5" />
                  </button>
                </div>
              );
            })
          )}
        </div>
        <button type="button" title="新建标签页" onClick={openNewTab} className="ui-icon-btn !w-7 !h-7 shrink-0">
          <PlusIcon className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          title="最近访问"
          onClick={() => setShowHistory((v) => !v)}
          className={`ui-icon-btn !w-7 !h-7 shrink-0 ${showHistory ? "bg-[var(--accent-soft)] text-[var(--accent)]" : ""}`}
        >
          <HistoryIcon className="w-3.5 h-3.5" />
        </button>
        <button type="button" title="收起浏览器" onClick={onClose} className="ui-icon-btn !w-7 !h-7 shrink-0">
          <CloseIcon className="w-3.5 h-3.5" />
        </button>
      </div>

      {/* Navigation + address bar + synergy actions */}
      <header className="h-11 shrink-0 px-2.5 flex items-center gap-1 border-b border-[var(--border-hairline)]">
        <button type="button" title="后退" disabled={!state.url} onClick={() => void api.browserNavigate("back")} className="ui-icon-btn !w-7 !h-7 disabled:opacity-40">
          <ChevronLeftIcon className="w-4 h-4" />
        </button>
        <button type="button" title="前进" disabled={!state.url} onClick={() => void api.browserNavigate("forward")} className="ui-icon-btn !w-7 !h-7 disabled:opacity-40">
          <ChevronRightIcon className="w-4 h-4" />
        </button>
        <button
          type="button"
          title="刷新"
          disabled={!state.url}
          onClick={() => void api.browserNavigate("reload")}
          className="ui-icon-btn !w-7 !h-7 disabled:opacity-40"
        >
          <RefreshIcon className={`w-3.5 h-3.5 ${state.loading ? "animate-spin" : ""}`} />
        </button>
        <form
          className="flex-1 min-w-0 mx-0.5"
          onSubmit={(e) => {
            e.preventDefault();
            go();
          }}
        >
          <input
            ref={inputRef}
            aria-label="网址"
            value={address}
            onFocus={(e) => {
              setEditing(true);
              e.currentTarget.select();
            }}
            onBlur={() => setEditing(false)}
            onChange={(e) => setAddress(e.target.value)}
            placeholder="输入网址或要搜索的内容"
            className="w-full h-7 px-2.5 rounded-md bg-[var(--bg-subtle)] outline-none text-[12px] font-mono-num placeholder:font-sans placeholder:text-[var(--text-muted)]"
          />
        </form>
        <button
          type="button"
          title={isBookmarked ? "取消书签" : "收藏为书签"}
          disabled={!state.url}
          onClick={toggleBookmark}
          className={`ui-icon-btn !w-7 !h-7 disabled:opacity-40 ${isBookmarked ? "text-[var(--accent)]" : ""}`}
        >
          <BookmarkIcon className="w-3.5 h-3.5" fill={isBookmarked ? "currentColor" : "none"} />
        </button>
        <button
          type="button"
          title="把当前页（或选中文本）发给对话"
          disabled={!state.url || extracting}
          onClick={() => void sendToChat()}
          className="ui-icon-btn !w-7 !h-7 disabled:opacity-40"
        >
          <ChatIcon className="w-3.5 h-3.5" />
        </button>
        <div className="relative">
          <button
            type="button"
            title="网页剪藏（知识库 / 随手记）"
            disabled={!state.url || clipping}
            onClick={() => setClipMenuOpen((v) => !v)}
            className={`ui-icon-btn !w-7 !h-7 disabled:opacity-40 ${clipMenuOpen ? "bg-[var(--accent-soft)] text-[var(--accent)]" : ""}`}
          >
            <BookIcon className="w-3.5 h-3.5" />
          </button>
          {clipMenuOpen && (
            <div className="absolute right-0 top-8 z-30 w-44 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] py-1 shadow-md text-[12px]">
              <button
                type="button"
                onClick={() => void clipToKnowledge(false)}
                className="w-full px-3 py-1.5 text-left flex items-center gap-2 hover:bg-[var(--bg-subtle)] cursor-pointer"
              >
                <BookIcon className="w-3.5 h-3.5 text-[var(--text-muted)]" />
                <span>整页存入知识库</span>
              </button>
              <button
                type="button"
                onClick={() => void clipToKnowledge(true)}
                className="w-full px-3 py-1.5 text-left flex items-center gap-2 hover:bg-[var(--bg-subtle)] cursor-pointer"
              >
                <BookIcon className="w-3.5 h-3.5 text-[var(--accent)]" />
                <span>选中内容存知识库</span>
              </button>
              <div className="my-1 border-t border-[var(--border-hairline)]" />
              <button
                type="button"
                onClick={() => void clipToNote(false)}
                className="w-full px-3 py-1.5 text-left flex items-center gap-2 hover:bg-[var(--bg-subtle)] cursor-pointer"
              >
                <NoteIcon className="w-3.5 h-3.5 text-[var(--text-muted)]" />
                <span>整页存入随手记</span>
              </button>
              <button
                type="button"
                onClick={() => void clipToNote(true)}
                className="w-full px-3 py-1.5 text-left flex items-center gap-2 hover:bg-[var(--bg-subtle)] cursor-pointer"
              >
                <NoteIcon className="w-3.5 h-3.5 text-[var(--accent)]" />
                <span>选中内容存随手记</span>
              </button>
            </div>
          )}
        </div>
        <button
          type="button"
          title="网页盯梢：每小时检测本页更新，有变化时提醒"
          disabled={!state.url || watching}
          onClick={() => void watchCurrentPage()}
          className="ui-icon-btn !w-7 !h-7 disabled:opacity-40"
        >
          <EyeIcon className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          title={copied ? "已复制网址" : "复制网址"}
          disabled={!state.url}
          onClick={() => void copyUrl()}
          className={`ui-icon-btn !w-7 !h-7 disabled:opacity-40 ${copied ? "text-[var(--accent)]" : ""}`}
        >
          {copied ? <CheckIcon className="w-3.5 h-3.5" /> : <CopyIcon className="w-3.5 h-3.5" />}
        </button>
        <button
          type="button"
          title="在系统浏览器中打开"
          disabled={!state.url}
          onClick={() => void api.browserOpenExternal(state.url).catch((e) => flash(String(e), true))}
          className="ui-icon-btn !w-7 !h-7 disabled:opacity-40"
        >
          <ExternalLinkIcon className="w-3.5 h-3.5" />
        </button>
      </header>

      {/* Bookmarks bar (shown when at least one bookmark exists) */}
      {bookmarks.length > 0 && (
        <div className="h-8 shrink-0 px-2.5 flex items-center gap-1 border-b border-[var(--border-hairline)] overflow-x-auto no-scrollbar">
          {bookmarks.map((b) => (
            <div
              key={b.url}
              className="group shrink-0 max-w-[160px] h-6 pl-2 pr-1 rounded-md flex items-center gap-1 text-[11.5px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
            >
              <button type="button" onClick={() => go(b.url)} title={b.url} className="min-w-0 truncate cursor-pointer">
                {b.title}
              </button>
              <button
                type="button"
                title="移除书签"
                onClick={() => removeBookmark(b.url)}
                className="w-3.5 h-3.5 rounded opacity-0 group-hover:opacity-100 flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer"
              >
                <CloseIcon className="w-2.5 h-2.5" />
              </button>
            </div>
          ))}
        </div>
      )}

      {/* Agent takeover banner */}
      {(state.agent || state.paused) && (
        <div className="shrink-0 h-9 px-4 flex items-center gap-2 border-b border-[var(--border-hairline)] text-[12px]">
          <span className={`min-w-0 flex-1 truncate ${state.paused ? "text-[var(--text-secondary)]" : "text-[var(--accent)]"}`}>
            {state.paused ? "你在操作网页，Agent 等你交还" : "Agent 正在用这个网页"}
          </span>
          <button
            type="button"
            onClick={() => void api.browserTakeover(!state.paused)}
            className="h-6 px-2.5 rounded-full text-[11.5px] font-medium bg-[var(--accent)] text-white hover:opacity-90 cursor-pointer"
          >
            {state.paused ? "交还给 Agent" : "接管"}
          </button>
        </div>
      )}

      {/* Synergy action toast */}
      {toast && (
        <div
          className={`shrink-0 px-4 py-1.5 border-b border-[var(--border-hairline)] text-[11.5px] truncate ${
            toast.err ? "text-[var(--danger)] bg-[var(--danger-soft)]" : "text-[var(--accent)] bg-[var(--accent-soft)]"
          }`}
        >
          {toast.text}
        </div>
      )}

      {/* Page viewport host / blank start / history drawer */}
      <div ref={areaRef} className="flex-1 min-h-0 relative">
        {showHistory ? (
          <div className="absolute inset-0 overflow-y-auto glass-scroll px-5 py-4 space-y-3 bg-[var(--bg-canvas)]">
            <div className="flex items-center justify-between">
              <h2 className="text-[13px] font-medium">最近访问</h2>
              <div className="flex items-center gap-2">
                {history.length > 0 && (
                  <button type="button" onClick={clearHistory} className="text-[11.5px] text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer">
                    清空记录
                  </button>
                )}
                <button type="button" onClick={() => setShowHistory(false)} className="text-[11.5px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer">
                  返回页面
                </button>
              </div>
            </div>
            {history.length === 0 ? (
              <p className="text-[12px] text-[var(--text-muted)]">还没有访问记录</p>
            ) : (
              <ul className="divide-y divide-[var(--border-hairline)] border-y border-[var(--border-hairline)]">
                {history.map((h) => (
                  <li key={h.url}>
                    <button
                      type="button"
                      onClick={() => go(h.url)}
                      className="w-full py-2 text-left hover:bg-[var(--bg-subtle)] cursor-pointer"
                    >
                      <div className="text-[12.5px] truncate">{h.title}</div>
                      <div className="text-[11px] font-mono-num text-[var(--text-muted)] truncate">{h.url}</div>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        ) : !state.url ? (
          <div className="absolute inset-0 overflow-y-auto glass-scroll px-6 py-8 flex flex-col justify-center">
            <div className="max-w-[400px] mx-auto w-full space-y-6">
              <div className="text-center space-y-1.5 text-[var(--text-muted)]">
                <GlobeIcon className="w-6 h-6 mx-auto" />
                <p className="text-[12.5px]">输入网址或关键词开始浏览，或点对话里的链接</p>
              </div>
              {history.length > 0 && (
                <section className="space-y-1.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">最近访问</div>
                  <div className="divide-y divide-[var(--border-hairline)] border-y border-[var(--border-hairline)]">
                    {history.slice(0, 6).map((h) => (
                      <button
                        key={h.url}
                        type="button"
                        onClick={() => go(h.url)}
                        className="w-full py-2 text-left hover:bg-[var(--bg-subtle)] cursor-pointer"
                      >
                        <div className="text-[12.5px] truncate text-[var(--text-primary)]">{h.title}</div>
                        <div className="text-[11px] font-mono-num text-[var(--text-muted)] truncate">{hostOf(h.url)}</div>
                      </button>
                    ))}
                  </div>
                </section>
              )}
            </div>
          </div>
        ) : (covered || dragging || clipMenuOpen) ? (
          <div
            onClick={() => clipMenuOpen && setClipMenuOpen(false)}
            className="absolute inset-0 bg-[var(--bg-subtle)] flex items-center justify-center text-[12px] text-[var(--text-muted)]"
          >
            {dragging ? `${Math.round(clampedWidth)} px` : null}
          </div>
        ) : null}
      </div>
    </aside>
  );
}
