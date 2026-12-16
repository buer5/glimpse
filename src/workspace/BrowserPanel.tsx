import { useEffect, useRef, useState } from "react";
import { ChevronLeftIcon, ChevronRightIcon, CloseIcon, GlobeIcon, RefreshIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { BrowserState } from "../shared/types";

/** What was typed in the address bar: an address, or words to search for. */
function target(text: string): string {
  const t = text.trim();
  if (/^https?:\/\//i.test(t)) return t;
  if (/^[^\s]+\.[a-z]{2,}(\/\S*)?$/i.test(t)) return `https://${t}`;
  return `https://www.bing.com/search?q=${encodeURIComponent(t)}`;
}

/**
 * The built-in browser beside the conversation. The page itself is a separate webview laid over
 * the area below the toolbar; this component keeps it in place and hides it while something
 * covers it (`covered`) or when the panel goes away.
 */
export function BrowserPanel({ state, covered, onClose }: { state: BrowserState; covered: boolean; onClose: () => void }) {
  const areaRef = useRef<HTMLDivElement>(null);
  const [address, setAddress] = useState(state.url);
  const [editing, setEditing] = useState(false);
  useEffect(() => {
    if (!editing) setAddress(state.url);
  }, [state.url, editing]);

  const showPage = Boolean(state.url) && !covered;
  useEffect(() => {
    const el = areaRef.current;
    if (!el) return;
    const place = () => {
      const r = el.getBoundingClientRect();
      void api.browserBounds(r.left, r.top, r.width, r.height, showPage && r.width > 0 && r.height > 0);
    };
    place();
    const ro = new ResizeObserver(place);
    ro.observe(el);
    window.addEventListener("resize", place);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", place);
    };
  }, [showPage]);
  // Leaving the chat page or closing the panel takes the page away with it.
  useEffect(() => () => void api.browserBounds(0, 0, 0, 0, false), []);

  const go = () => {
    if (!address.trim()) return;
    setEditing(false);
    void api.browserOpen(target(address));
  };

  return (
    <aside className="w-[46%] min-w-[420px] max-w-[880px] shrink-0 border-l border-[var(--border-hairline)] flex flex-col">
      <header className="h-14 shrink-0 px-3 flex items-center gap-1 border-b border-[var(--border-hairline)]">
        <button type="button" title="后退" disabled={!state.url} onClick={() => void api.browserNavigate("back")} className="ui-icon-btn !w-8 !h-8 disabled:opacity-40">
          <ChevronLeftIcon className="w-4 h-4" />
        </button>
        <button type="button" title="前进" disabled={!state.url} onClick={() => void api.browserNavigate("forward")} className="ui-icon-btn !w-8 !h-8 disabled:opacity-40">
          <ChevronRightIcon className="w-4 h-4" />
        </button>
        <button
          type="button"
          title="刷新"
          disabled={!state.url}
          onClick={() => void api.browserNavigate("reload")}
          className="ui-icon-btn !w-8 !h-8 disabled:opacity-40"
        >
          <RefreshIcon className={`w-3.5 h-3.5 ${state.loading ? "animate-spin" : ""}`} />
        </button>
        <form
          className="flex-1 min-w-0 mx-1"
          onSubmit={(e) => {
            e.preventDefault();
            go();
          }}
        >
          <input
            aria-label="网址"
            value={address}
            onFocus={(e) => {
              setEditing(true);
              e.currentTarget.select();
            }}
            onBlur={() => setEditing(false)}
            onChange={(e) => setAddress(e.target.value)}
            placeholder="输入网址或要搜索的内容"
            className="w-full h-8 px-3 rounded-md bg-[var(--bg-subtle)] outline-none text-[12.5px] font-mono-num placeholder:font-sans placeholder:text-[var(--text-muted)]"
          />
        </form>
        <button type="button" title="收起浏览器" onClick={onClose} className="ui-icon-btn !w-8 !h-8">
          <CloseIcon className="w-4 h-4" />
        </button>
      </header>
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
      <div ref={areaRef} className="flex-1 min-h-0 relative">
        {!state.url && (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 text-[var(--text-muted)]">
            <GlobeIcon className="w-6 h-6" />
            <p className="text-[12.5px]">对话里的链接和 Agent 打开的网页显示在这里</p>
          </div>
        )}
        {state.url && covered && <div className="absolute inset-0 bg-[var(--bg-subtle)]" />}
      </div>
    </aside>
  );
}
