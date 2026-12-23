import { useState } from "react";
import { useHost } from "../../shared/host";
import { ArrowUpIcon } from "../../shared/icons";
import type { Project } from "../../shared/types";
import { Fold } from "../../shared/panels";
import { NEW_PROJECT, ProjectForm } from "./ProjectForm";

/** Starts a project: say what it is and Glimpse asks for the rest, or fill it in by hand. */
export function NewProject({ onSaved }: { onSaved: (saved: Project) => void }) {
  const { submitAssistantEntry } = useHost();
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const ask = () => {
    const rawText = text.trim();
    if (rawText) submitAssistantEntry({ target: "project", rawText }).catch((e) => setError(String(e)));
  };
  return (
    <section aria-label="新建项目" className="ui-panel flex-1 overflow-y-auto glass-scroll">
      <div className="mx-auto max-w-[640px] px-8 pt-[12vh] pb-8">
        <h1 className="mb-6 text-center text-display font-semibold tracking-tight">想做个什么项目？</h1>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            ask();
          }}
          data-big="true"
          className="composer"
        >
          <div className="composer-line">
            <textarea
              autoFocus
              aria-label="想做的项目"
              value={text}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
                e.preventDefault();
                ask();
              }}
              placeholder="比如一个记录读书笔记的小网站，放在 D 盘"
            />
            <span className="col-span-2 self-center pl-2.5 text-ui text-[var(--text-muted)]">Glimpse 会先问清楚，再把项目建好</span>
            <div className="composer-end">
              <button type="submit" aria-label="交给 Glimpse 建" disabled={!text.trim()} className="send-btn">
                <ArrowUpIcon className="w-[18px] h-[18px]" />
              </button>
            </div>
          </div>
        </form>
        {error && <p className="mt-2 text-ui text-[var(--danger)]">{error}</p>}
        <div className="mt-5">
          <Fold title="自己填" value="名字、文件夹、说明">
            <div className="px-row pt-3 pb-2">
              <ProjectForm project={NEW_PROJECT} onSaved={onSaved} />
            </div>
          </Fold>
        </div>
      </div>
    </section>
  );
}
