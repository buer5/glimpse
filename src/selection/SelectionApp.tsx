import { useCallback, useEffect, useRef, useState } from "react";
import { Thinking } from "../shared/agent/Thinking";
import { CheckIcon, ChevronDownIcon, CloseIcon, CopyIcon, PinIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import { MarkdownView } from "../shared/MarkdownView";
import type { SelectionPopupPayload } from "../shared/types";
import { IconButton, Segmented } from "../shared/ui";
import { useCopyFeedback } from "../shared/useCopyFeedback";
import { useSize } from "../shared/useSize";
import { useTheme } from "../shared/useTheme";

type View = "translate" | "explain";

interface Answer {
  text: string;
  /** Who gave it. */
  by: string;
  busy: boolean;
  error: string;
}

const LANGUAGES = [
  { value: "auto", label: "中英互译" },
  { value: "zh-CN", label: "简体中文" },
  { value: "en", label: "English" },
  { value: "ja", label: "日本語" },
  { value: "ko", label: "한국어" },
  { value: "fr", label: "Français" },
  { value: "de", label: "Deutsch" },
];
const VIEWS = [
  { id: "translate", label: "翻译" },
  { id: "explain", label: "解释" },
] as const;
const BY_AI = "AI";
/** Room around the card for its shadow. The same as `EDGE` in win/selection_menu.rs. */
const EDGE = 10;

/** What a mark in any program brings up: two things to do with it, and then the answer in the same place. */
export function SelectionApp() {
  const [payload, setPayload] = useState<SelectionPopupPayload | null>(null);
  const [view, setView] = useState<View | null>(null);
  const [answers, setAnswers] = useState<Partial<Record<View, Answer>>>({});
  const [language, setLanguage] = useState("auto");
  const [choosing, setChoosing] = useState(false);
  const [pinned, setPinned] = useState(false);
  const [copied, markCopied] = useCopyFeedback();
  const [box, size] = useSize();
  /** The question each view waits for; answers to earlier ones are dropped. */
  const asked = useRef<Partial<Record<View, string>>>({});
  useTheme(payload?.theme);

  const change = useCallback((of: View, what: (was: Answer) => Partial<Answer>) => {
    setAnswers((all) => {
      const was = all[of] ?? { text: "", by: "", busy: false, error: "" };
      return { ...all, [of]: { ...was, ...what(was) } };
    });
  }, []);

  useEffect(() => {
    const take = (p: SelectionPopupPayload) => {
      asked.current = {};
      setPayload(p);
      setView(null);
      setAnswers({});
      setLanguage(p.default_target_lang || "auto");
      setChoosing(false);
      setPinned(false);
    };
    api.selectionLatestPayload().then((p) => p && take(p)).catch(() => {});
    const un = [
      api.onSelectionPopup(take),
      api.onSelectionPinned(setPinned),
      api.onSelectionAiDelta((ev) => {
        const of = VIEWS.find((v) => asked.current[v.id] === ev.request_id)?.id;
        if (of) change(of, (was) => ({ text: was.text + ev.delta, error: ev.error ?? "", busy: !ev.done }));
      }),
    ];
    return () => un.forEach((p) => void p.then((fn) => fn()));
  }, [change]);

  useEffect(() => {
    if (size) void api.selectionResize(size.w + EDGE * 2, size.h + EDGE * 2).catch(() => {});
  }, [size]);

  if (!payload) return null;

  const begin = (of: View, by: string) => {
    const id = `sel-${of}-${Date.now()}`;
    asked.current[of] = id;
    change(of, () => ({ text: "", by, busy: true, error: "" }));
    return id;
  };
  const translate = (to: string) => {
    const id = begin("translate", "");
    const end = (what: Partial<Answer>) => {
      if (asked.current.translate === id) change("translate", () => ({ ...what, busy: false }));
    };
    api.selectionTranslate(payload.text, to, payload.engine_priority).then(
      (r) => end({ text: r.translated_text, by: r.provider }),
      (e) => end({ error: String(e) })
    );
  };
  const askAi = (of: View) => {
    const id = begin(of, BY_AI);
    api.selectionAiStream(id, of === "translate" ? "ai_translate" : "explain", payload.text, language).catch((e) => {
      if (asked.current[of] === id) change(of, () => ({ error: String(e), busy: false }));
    });
  };
  const open = (to: View) => {
    setChoosing(false);
    setView(to);
    if (answers[to]) return;
    if (to === "translate") translate(language);
    else askAi("explain");
  };
  const close = () => void api.selectionHide(true).catch(() => {});

  if (!view) {
    return (
      <div className="float-window">
        <div ref={box} className="float-surface float-pill">
          {VIEWS.map((v) => (
            <button key={v.id} type="button" onClick={() => open(v.id)} className="float-pill-btn">
              {v.label}
            </button>
          ))}
          <IconButton label="关闭" size="sm" onClick={close}>
            <CloseIcon />
          </IconButton>
        </div>
      </div>
    );
  }

  const answer = answers[view]!;
  const pin = () => {
    setPinned(!pinned);
    void api.selectionSetPinned(!pinned).catch(() => {});
  };
  return (
    <div className="float-window">
      <div ref={box} className="float-surface float-card">
        <header className="flex-none flex items-center gap-1 p-2">
          <Segmented label="要做什么" value={view} options={VIEWS} onChange={open} />
          {view === "translate" && (
            <button type="button" aria-expanded={choosing} onClick={() => setChoosing(!choosing)} className="ui-trigger ml-1">
              {LANGUAGES.find((l) => l.value === language)?.label ?? language}
              <ChevronDownIcon className="w-3.5 h-3.5" />
            </button>
          )}
          <span className="flex-1" />
          <IconButton label={pinned ? "取消固定" : "固定，点别处也不收起"} active={pinned} onClick={pin}>
            <PinIcon />
          </IconButton>
          <IconButton label="关闭" onClick={close}>
            <CloseIcon />
          </IconButton>
        </header>

        {choosing ? (
          <div role="group" aria-label="翻译成" className="flex flex-wrap gap-0.5 px-2 pt-1 pb-4">
            {LANGUAGES.map((l) => (
              <button
                key={l.value}
                type="button"
                aria-pressed={l.value === language}
                onClick={() => {
                  setLanguage(l.value);
                  setChoosing(false);
                  translate(l.value);
                }}
                className="ui-chip aria-pressed:!text-[var(--accent-text)]"
              >
                {l.label}
              </button>
            ))}
          </div>
        ) : (
          <div className="min-h-0 overflow-y-auto glass-scroll px-[18px] pt-1 pb-3 select-text">
            <p title={payload.text} className="line-clamp-2 text-ui text-[var(--text-muted)]">
              {payload.text}
            </p>
            <div aria-live="polite" className="mt-2.5 text-title leading-[1.7] break-words">
              {answer.error ? (
                <p role="alert" className="text-ui text-[var(--danger)]">
                  {answer.error}
                </p>
              ) : answer.text ? (
                <MarkdownView content={answer.text} />
              ) : (
                answer.busy && <Thinking says={view === "translate" ? "正在翻译" : "在想了"} beat={view} />
              )}
            </div>
          </div>
        )}

        <footer className="flex-none flex items-center gap-1 p-2 pt-0">
          <IconButton
            label={copied ? "已复制" : "复制"}
            disabled={!answer.text}
            onClick={() => void api.selectionCopyText(answer.text).then(() => markCopied(true))}
          >
            {copied ? <CheckIcon /> : <CopyIcon />}
          </IconButton>
          <button type="button" disabled={answer.busy} onClick={() => askAi(view)} className="ui-pill">
            {answer.by === BY_AI ? "重新回答" : "用 AI 再译"}
          </button>
          <span className="flex-1 truncate text-right text-caption text-[var(--text-muted)]">{answer.by}</span>
          <button
            type="button"
            data-tone="primary"
            disabled={answer.busy}
            onClick={() => void api.selectionOpenFollowup(payload.text, answer.text, "panel")}
            className="ui-pill ml-2"
          >
            继续追问
          </button>
        </footer>
      </div>
    </div>
  );
}
