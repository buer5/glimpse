import { useCallback, useEffect, useRef, useState } from "react";
import { CustomSelect } from "../shared/CustomSelect";
import { api } from "../shared/ipc";
import { CheckIcon, CloseIcon, CopyIcon } from "../shared/icons";
import { MarkdownView } from "../shared/MarkdownView";
import type { SelectionPopupPayload } from "../shared/types";

type PopupView = "pill" | "translate" | "explain";

const TARGET_LANG_OPTIONS = [
  { value: "auto", label: "中英智能互译" },
  { value: "zh-CN", label: "简体中文" },
  { value: "en", label: "English" },
  { value: "ja", label: "日本語" },
  { value: "ko", label: "한국어" },
  { value: "fr", label: "Français" },
  { value: "de", label: "Deutsch" },
];

function TranslateIcon({ className = "w-3.5 h-3.5" }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" className={className} fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
      <path d="M2.5 4.2h6.5M5.8 2.5v1.7M7.8 4.2c-.5 2.4-2 4.3-4.6 5.6M4.4 6.1c.7 1.3 1.7 2.4 3 3.2" />
      <path d="M8.8 13.5 11.4 7l2.6 6.5M9.6 11.6h3.6" />
    </svg>
  );
}

function SparkIcon({ className = "w-3.5 h-3.5" }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" className={className} fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
      <path d="M8 2.2 9.4 6.1 13.3 7.5 9.4 8.9 8 12.8 6.6 8.9 2.7 7.5 6.6 6.1Z" />
    </svg>
  );
}

function PinIcon({ className = "w-3.5 h-3.5", active = false }: { className?: string; active?: boolean }) {
  return (
    <svg viewBox="0 0 16 16" className={className} fill={active ? "currentColor" : "none"} stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round">
      <path d="M5.5 2.5h5l-.8 3.6 2.1 2.1v1.3H8.6v4l-.6.7-.6-.7v-4H4.2V8.2l2.1-2.1Z" />
    </svg>
  );
}

function ChatFollowIcon({ className = "w-3.5 h-3.5" }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" className={className} fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
      <path d="M3 3.2h10a1 1 0 0 1 1 1v6.6a1 1 0 0 1-1 1H6.6L3.4 14v-2.2H3a1 1 0 0 1-1-1V4.2a1 1 0 0 1 1-1Z" />
    </svg>
  );
}

function applyDocTheme(theme: string) {
  const prefersDark = window.matchMedia?.("(prefers-color-scheme: dark)").matches ?? true;
  const dark = theme === "dark" || (theme !== "light" && prefersDark);
  document.documentElement.classList.toggle("dark", dark);
}

export function SelectionApp() {
  const [payload, setPayload] = useState<SelectionPopupPayload | null>(null);
  const [view, setView] = useState<PopupView>("pill");
  const [pinned, setPinned] = useState(false);

  // Translate state
  const [targetLang, setTargetLang] = useState("auto");
  const [translated, setTranslated] = useState("");
  const [providerTag, setProviderTag] = useState("");
  const [translateBusy, setTranslateBusy] = useState(false);
  const [translateError, setTranslateError] = useState("");

  // AI stream state (shared for AI Translate & Explain)
  const [explainText, setExplainText] = useState("");
  const [aiStreaming, setAiStreaming] = useState(false);
  const [aiError, setAiError] = useState("");
  const [copied, setCopied] = useState(false);

  const activeReqRef = useRef<string>("");
  const activeModeRef = useRef<"ai_translate" | "explain">("explain");

  const resetForPayload = useCallback((p: SelectionPopupPayload) => {
    applyDocTheme(p.theme);
    setPayload(p);
    setView("pill");
    setPinned(false);
    setTargetLang(p.default_target_lang || "auto");
    setTranslated("");
    setProviderTag("");
    setTranslateBusy(false);
    setTranslateError("");
    setExplainText("");
    setAiStreaming(false);
    setAiError("");
    setCopied(false);
    activeReqRef.current = "";
  }, []);

  useEffect(() => {
    api.selectionLatestPayload().then((p) => {
      if (p) resetForPayload(p);
    }).catch(() => {});
    const un1 = api.onSelectionPopup(resetForPayload);
    const un2 = api.onSelectionPinned(setPinned);
    const un3 = api.onSelectionAiDelta((ev) => {
      if (ev.request_id !== activeReqRef.current) return;
      if (ev.delta) {
        if (activeModeRef.current === "ai_translate") {
          setTranslated((prev) => prev + ev.delta);
        } else {
          setExplainText((prev) => prev + ev.delta);
        }
      }
      if (ev.error) {
        if (activeModeRef.current === "ai_translate") {
          setTranslateError(ev.error);
        } else {
          setAiError(ev.error);
        }
      }
      if (ev.done) {
        setAiStreaming(false);
        setTranslateBusy(false);
      }
    });
    return () => {
      un1.then((f) => f());
      un2.then((f) => f());
      un3.then((f) => f());
    };
  }, [resetForPayload]);

  const runStandardTranslate = async (nextLang: string, current: SelectionPopupPayload) => {
    setView("translate");
    void api.selectionResize(436, 316);
    setTranslateBusy(true);
    setTranslateError("");
    setAiStreaming(false);
    activeReqRef.current = "";
    try {
      const res = await api.selectionTranslate(
        current.text,
        nextLang,
        current.engine_priority,
      );
      setTranslated(res.translated_text);
      setProviderTag(res.provider);
    } catch (e) {
      setTranslateError(String(e));
    } finally {
      setTranslateBusy(false);
    }
  };

  const runAiTranslate = async () => {
    if (!payload) return;
    const reqId = `sel-tr-${Date.now()}`;
    activeReqRef.current = reqId;
    activeModeRef.current = "ai_translate";
    setTranslated("");
    setProviderTag("AI 轻量");
    setTranslateError("");
    setTranslateBusy(true);
    setAiStreaming(true);
    try {
      await api.selectionAiStream(reqId, "ai_translate", payload.text, targetLang);
    } catch (e) {
      setTranslateError(String(e));
      setAiStreaming(false);
      setTranslateBusy(false);
    }
  };

  const runExplain = async () => {
    if (!payload) return;
    const reqId = `sel-ex-${Date.now()}`;
    activeReqRef.current = reqId;
    activeModeRef.current = "explain";
    setView("explain");
    void api.selectionResize(446, 366);
    setExplainText("");
    setAiError("");
    setAiStreaming(true);
    try {
      await api.selectionAiStream(reqId, "explain", payload.text);
    } catch (e) {
      setAiError(String(e));
      setAiStreaming(false);
    }
  };

  const togglePin = () => {
    const next = !pinned;
    setPinned(next);
    void api.selectionSetPinned(next);
  };

  const handleCopy = async (txt: string) => {
    if (!txt.trim()) return;
    await api.selectionCopyText(txt);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1600);
  };

  const handleFollowup = async () => {
    if (!payload) return;
    await api.selectionOpenFollowup(payload.text, explainText || translated, "panel");
  };

  if (!payload) {
    return null;
  }

  if (view === "pill") {
    return (
      <div className="w-full h-full flex items-center justify-center p-1 select-none">
        <div className="w-full h-full rounded-full border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_6px_18px_rgba(0,0,0,0.34)] px-1.5 flex items-center gap-0.5">
          <button
            type="button"
            onMouseDown={(e) => e.stopPropagation()}
            onClick={() => void runStandardTranslate(targetLang, payload)}
            className="flex-1 h-[26px] px-2 rounded-full hover:bg-[var(--bg-subtle)] active:scale-95 text-[12px] font-medium text-[var(--text-primary)] flex items-center justify-center gap-1.5 cursor-pointer transition-all whitespace-nowrap"
          >
            <TranslateIcon className="w-3.5 h-3.5 text-[var(--accent)]" />
            <span>翻译</span>
          </button>
          <span className="w-px h-3.5 bg-[var(--border-hairline)] shrink-0" aria-hidden="true" />
          <button
            type="button"
            onMouseDown={(e) => e.stopPropagation()}
            onClick={() => void runExplain()}
            className="flex-1 h-[26px] px-2 rounded-full hover:bg-[var(--bg-subtle)] active:scale-95 text-[12px] font-medium text-[var(--text-primary)] flex items-center justify-center gap-1.5 cursor-pointer transition-all whitespace-nowrap"
          >
            <SparkIcon className="w-3.5 h-3.5 text-[var(--accent)]" />
            <span>解释</span>
          </button>
          <button
            type="button"
            title="关闭"
            onMouseDown={(e) => e.stopPropagation()}
            onClick={() => void api.selectionHide(true)}
            className="w-6 h-6 rounded-full hover:bg-[var(--bg-subtle)] text-[var(--text-muted)] hover:text-[var(--text-primary)] flex items-center justify-center cursor-pointer shrink-0 transition-colors"
          >
            <CloseIcon className="w-3 h-3" />
          </button>
        </div>
      </div>
    );
  }

  return (
    <div className="w-full h-full p-1">
      <div className="w-full h-full rounded-[12px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_12px_32px_rgba(0,0,0,0.40)] text-[var(--text-primary)] flex flex-col overflow-hidden">
        {/* Top bar */}
        <header className="h-10 shrink-0 px-3.5 border-b border-[var(--border-hairline)] bg-[var(--bg-surface)] flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <span className="inline-flex items-center gap-1.5 text-[12.5px] font-semibold tracking-tight whitespace-nowrap">
              {view === "translate" ? (
                <TranslateIcon className="w-3.5 h-3.5 text-[var(--accent)]" />
              ) : (
                <SparkIcon className="w-3.5 h-3.5 text-[var(--accent)]" />
              )}
              {view === "translate" ? "划词翻译" : "划词解释"}
            </span>
            {view === "translate" ? (
              <CustomSelect
                ariaLabel="目标语言"
                value={targetLang}
                options={TARGET_LANG_OPTIONS}
                onChange={(lang) => {
                  setTargetLang(lang);
                  void runStandardTranslate(lang, payload);
                }}
                className="!w-[118px] !h-7 !text-[11px]"
              />
            ) : (
              <span className="px-1.5 py-0.5 rounded-[5px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[10px] font-mono-num text-[var(--text-muted)]">
                AI 轻量
              </span>
            )}
          </div>

          <div className="flex items-center gap-1 shrink-0">
            {view === "translate" && providerTag && (
              <span className="px-1.5 py-0.5 rounded-[5px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[10px] font-mono-num text-[var(--text-muted)]">
                {providerTag}
              </span>
            )}
            <button
              type="button"
              title={pinned ? "取消固定" : "固定浮窗"}
              onMouseDown={(e) => e.stopPropagation()}
              onClick={togglePin}
              className={`w-7 h-7 rounded-[6px] flex items-center justify-center cursor-pointer transition-colors ${
                pinned
                  ? "bg-[var(--accent)]/15 text-[var(--accent)]"
                  : "text-[var(--text-muted)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
              }`}
            >
              <PinIcon className="w-3.5 h-3.5" active={pinned} />
            </button>
            <button
              type="button"
              title="关闭"
              onMouseDown={(e) => e.stopPropagation()}
              onClick={() => void api.selectionHide(true)}
              className="w-7 h-7 rounded-[6px] text-[var(--text-muted)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] flex items-center justify-center cursor-pointer transition-colors"
            >
              <CloseIcon className="w-3.5 h-3.5" />
            </button>
          </div>
        </header>

        {/* Source excerpt */}
        <div className="px-3.5 py-2 border-b border-[var(--border-hairline)] bg-[var(--bg-surface)]/50 shrink-0 select-text">
          <div className="pl-2.5 border-l-2 border-[var(--accent)]/60 text-[11px] leading-snug text-[var(--text-muted)] line-clamp-2">
            {payload.text}
          </div>
        </div>

        {/* Result body */}
        <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-4 py-3.5 text-[13px] leading-relaxed select-text">
          {view === "translate" ? (
            translateError ? (
              <p className="text-[12px] text-[var(--danger)] break-words">{translateError}</p>
            ) : translateBusy && !translated ? (
              <div className="flex items-center gap-2 text-[12px] text-[var(--text-muted)]">
                <span className="w-1.5 h-1.5 rounded-full bg-[var(--accent)] animate-pulse" />
                <span>正在翻译…</span>
              </div>
            ) : (
              <div className="whitespace-pre-wrap break-words text-[var(--text-primary)]">
                {translated}
                {aiStreaming && <span className="inline-block w-1.5 h-3.5 ml-0.5 bg-[var(--accent)] align-middle animate-pulse" />}
              </div>
            )
          ) : aiError ? (
            <p className="text-[12px] text-[var(--danger)] break-words">{aiError}</p>
          ) : aiStreaming && !explainText ? (
            <div className="flex items-center gap-2 text-[12px] text-[var(--text-muted)]">
              <span className="w-1.5 h-1.5 rounded-full bg-[var(--accent)] animate-pulse" />
              <span>正在思考与整理要点…</span>
            </div>
          ) : (
            <MarkdownView content={explainText} />
          )}
        </div>

        {/* Footer */}
        <footer className="h-11 shrink-0 px-3.5 border-t border-[var(--border-hairline)] bg-[var(--bg-surface)] flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={!(view === "translate" ? translated : explainText)}
              onClick={() => void handleCopy(view === "translate" ? translated : explainText)}
              className="px-2.5 h-7 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] hover:bg-[var(--bg-subtle)] text-[11px] text-[var(--text-secondary)] flex items-center gap-1 cursor-pointer disabled:opacity-45 transition-colors"
            >
              {copied ? <CheckIcon className="w-3 h-3 text-[var(--accent)]" /> : <CopyIcon className="w-3 h-3" />}
              <span>{copied ? "已复制" : "复制"}</span>
            </button>
            {view === "translate" && providerTag === "AI 轻量" && !aiStreaming && (
              <button
                type="button"
                onClick={() => void runAiTranslate()}
                className="px-2.5 h-7 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] hover:bg-[var(--bg-subtle)] text-[11px] text-[var(--text-secondary)] cursor-pointer transition-colors"
              >
                重新生成
              </button>
            )}
          </div>

          {view === "translate" ? (
            <button
              type="button"
              disabled={aiStreaming}
              onClick={() => void runAiTranslate()}
              className="px-3 h-7 rounded-[6px] bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[var(--accent-fg)] text-[11.5px] font-medium flex items-center gap-1.5 cursor-pointer disabled:opacity-50 transition-colors"
            >
              <SparkIcon className="w-3.5 h-3.5" />
              <span>{aiStreaming ? "AI 翻译中…" : "AI 翻译"}</span>
            </button>
          ) : (
            <button
              type="button"
              onClick={() => void handleFollowup()}
              className="px-3 h-7 rounded-[6px] bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[var(--accent-fg)] text-[11.5px] font-medium flex items-center gap-1.5 cursor-pointer transition-colors"
            >
              <ChatFollowIcon className="w-3.5 h-3.5" />
              <span>继续追问</span>
            </button>
          )}
        </footer>
      </div>
    </div>
  );
}
