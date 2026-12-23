import { useState, type ReactNode } from "react";
import { useHost } from "../host";
import { PlusIcon } from "../icons";
import type { EntryTargetKind } from "../types";

/** One line in plain words, handed to the assistant to sort out and file. Its button comes with the first word. */
export function QuickAdd({
  target,
  label,
  placeholder,
  quiet = false,
  lead,
  children,
}: {
  target: EntryTargetKind;
  label: string;
  placeholder: string;
  /** Looks like a line of the list below it. */
  quiet?: boolean;
  /** Stands before the text: another way to add. */
  lead?: ReactNode;
  /** Shown while the line is in use, e.g. what kind of thing to add. */
  children?: ReactNode;
}) {
  const { submitAssistantEntry } = useHost();
  const [text, setText] = useState("");
  const [tip, setTip] = useState("");
  const rawText = text.trim();
  const send = async () => {
    if (!rawText) return;
    const sent = await submitAssistantEntry({ target, rawText });
    if (sent) setText("");
    else setTip("正在回答上一条，等它说完再发");
  };
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void send();
      }}
    >
      <div data-typed={rawText !== ""} className={quiet ? "side-search" : "ui-entry"}>
        {quiet && <PlusIcon className="w-4 h-4 shrink-0" />}
        {lead}
        <input
          aria-label={label}
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            setTip("");
          }}
          placeholder={placeholder}
        />
        {children && <span className="in-use">{children}</span>}
        {rawText && (
          <button type="submit" className={quiet ? "ui-link shrink-0" : "ui-btn-primary"} data-tone={quiet ? "accent" : undefined}>
            添加
          </button>
        )}
      </div>
      {tip && <p className="px-row pt-1.5 text-ui text-[var(--text-muted)]">{tip}</p>}
    </form>
  );
}
