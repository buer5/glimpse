import { useState } from "react";
import { useHost } from "../shared/host";

/** Create Projects 2.0: describe the project, and the assistant asks what it needs and sets it up. */
export function AskGlimpse() {
  const { submitAssistantEntry } = useHost();
  const [text, setText] = useState("");
  const [tip, setTip] = useState("");
  const send = async () => {
    const rawText = text.trim();
    if (!rawText) return;
    const sent = await submitAssistantEntry({ target: "project", rawText });
    setTip(sent ? "" : "正在回答上一条，等它说完再发");
    if (sent) setText("");
  };
  return (
    <section className="space-y-2">
      <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-4 py-3">
        <textarea
          aria-label="想做的项目"
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              void send();
            }
          }}
          rows={3}
          placeholder="比如：一个记录读书笔记的小网站，放在 D 盘"
          className="w-full resize-none bg-transparent outline-none text-[13.5px] leading-relaxed placeholder:text-[var(--text-muted)]"
        />
        <div className="flex items-center justify-end gap-3">
          {tip && <span className="text-[11.5px] text-[var(--text-muted)]">{tip}</span>}
          <button type="button" onClick={() => void send()} disabled={!text.trim()} className="ui-btn-primary !h-8">
            交给 Glimpse 建
          </button>
        </div>
      </div>
    </section>
  );
}
