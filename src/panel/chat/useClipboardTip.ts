import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../../shared/ipc";
import { isTauriRuntime } from "../../shared/lifePreview";
import { classifyClipboardSnippet } from "../../shared/v180Preview";

const TIPS = {
  error: { says: "刚复制了一段报错", action: "分析原因" },
  url: { says: "刚复制了一个链接", action: "总结网页" },
  english: { says: "刚复制了一段英文", action: "翻译并提炼" },
} as const;
const MAX = 4000;

export interface ClipboardTip {
  says: string;
  action: string;
  prompt: string;
  /** The beginning of what was copied. */
  preview: string;
}

/** Offers to take up an error, a link or a piece of English that was copied before the window opened. */
export function useClipboardTip(): { tip: ClipboardTip | null; dismiss: () => void } {
  const [tip, setTip] = useState<ClipboardTip | null>(null);
  /** What was offered last: it is not offered twice. */
  const seen = useRef("");
  useEffect(() => {
    if (!isTauriRuntime()) return;
    const check = () =>
      api
        .readClipboardText()
        .then((text) => {
          const raw = (text ?? "").trim();
          if (!raw || raw === seen.current || raw.length > MAX) return;
          const { kind, prompt, preview } = classifyClipboardSnippet(raw);
          if (kind === "plain") return;
          seen.current = raw;
          setTip({ ...TIPS[kind], prompt, preview });
        })
        .catch(() => {});
    void check();
    const un = api.onPanelAnim((kind) => {
      if (kind === "open") void check();
    });
    return () => {
      void un.then((fn) => fn());
    };
  }, []);
  const dismiss = useCallback(() => setTip(null), []);
  return { tip, dismiss };
}
