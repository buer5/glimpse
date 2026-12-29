import { useCallback, useEffect, useState } from "react";
import { PlusIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { formatWhen } from "../../shared/format";
import { MoreButton } from "../../shared/menu";
import { RowEnd, SideHeading, SideRow } from "../../shared/panels";
import type { Lesson, LessonStep, RecordingView } from "../../shared/types";
import { EmptyState, IconButton, SearchField } from "../../shared/ui";

/** A list this long is searched rather than read. */
const LONG = 8;

/** What was shown once on the desktop and can be done again. */
export function LessonsPage() {
  const [lessons, setLessons] = useState<Lesson[] | null>(null);
  const [picked, setPicked] = useState("");
  const [query, setQuery] = useState("");
  const [recording, setRecording] = useState<RecordingView>({ on: false, steps: 0, last: "" });
  const [error, setError] = useState("");
  const load = useCallback(() => void api.listLessons().then(setLessons).catch((e) => setError(String(e))), []);
  useEffect(() => {
    load();
    api.recordingState().then(setRecording).catch(() => {});
    const un = api.onRecording((view) => {
      setRecording(view);
      if (!view.on) load();
    });
    // The Skydive bar names what it recorded.
    window.addEventListener("focus", load);
    return () => {
      void un.then((f) => f());
      window.removeEventListener("focus", load);
    };
  }, [load]);

  const attempt = async (work: Promise<unknown>) => {
    setError("");
    try {
      await work;
      load();
    } catch (e) {
      setError(String(e));
    }
  };
  const record = () => void attempt(api.startRecording());
  const q = query.trim().toLowerCase();
  const shown = lessons?.filter((l) => l.name.toLowerCase().includes(q)) ?? [];
  const lesson = lessons?.find((l) => l.id === picked) ?? lessons?.[0];

  if (!lessons) return null;
  return (
    <div className="page-columns">
      {lessons.length > 0 && (
        <aside aria-label="录制" className="page-side">
          {lessons.length > LONG && <SearchField label="搜索录制" value={query} onChange={setQuery} className="mb-2" />}
          <SideHeading
            actions={
              <IconButton label="录一遍" size="sm" disabled={recording.on} onClick={record}>
                <PlusIcon />
              </IconButton>
            }
          >
            录制
          </SideHeading>
          <div className="flex-1 min-h-0 overflow-y-auto glass-scroll flex flex-col">
            {shown.map((l) => (
              <SideRow key={l.id} active={l === lesson} onClick={() => setPicked(l.id)} title={l.name} />
            ))}
            {q && shown.length === 0 && <p className="px-row py-2 text-ui text-[var(--text-muted)]">没有找到</p>}
          </div>
        </aside>
      )}
      {lesson ? (
        <LessonPanel
          key={lesson.id}
          lesson={lesson}
          error={error}
          onRun={() => void attempt(api.runLesson(lesson.name))}
          onSave={(name, steps) => void attempt(api.saveLesson(lesson.id, name, steps))}
          onRemove={() => void attempt(api.deleteLesson(lesson.id))}
        />
      ) : (
        <div className="ui-panel flex-1 flex items-center justify-center">
          <EmptyState
            action={
              <button type="button" disabled={recording.on} onClick={record} className="ui-btn-primary">
                录一遍
              </button>
            }
          >
            {error || "把一件常做的事做一遍给它看，以后说个名字，它就照着做。"}
          </EmptyState>
        </div>
      )}
    </div>
  );
}

/** One recording: its steps under the windows they were done in. A text can be changed, or left empty to be asked for. */
function LessonPanel({
  lesson,
  error,
  onRun,
  onSave,
  onRemove,
}: {
  lesson: Lesson;
  error: string;
  onRun: () => void;
  onSave: (name: string, steps: LessonStep[]) => void;
  onRemove: () => void;
}) {
  const [name, setName] = useState(lesson.name);
  useEffect(() => setName(lesson.name), [lesson.name]);
  const rename = () => {
    const next = name.trim();
    if (!next) setName(lesson.name);
    else if (next !== lesson.name) onSave(next, lesson.steps);
  };
  const { steps } = lesson;
  return (
    <section aria-label={lesson.name} className="ui-panel flex-1 min-w-0 flex flex-col">
      <header className="panel-bar">
        <span className={`min-w-0 flex-1 truncate text-ui ${error ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
          {error || (lesson.ran_at ? `上次运行 ${formatWhen(lesson.ran_at)}` : "")}
        </span>
        <button type="button" onClick={onRun} className="ui-btn-primary">
          照着做一遍
        </button>
        <MoreButton
          size="md"
          items={[{ label: "删除", tone: "danger", ask: { note: "录好的步骤会一起删掉。", confirm: "确认删除" }, onPick: onRemove }]}
        />
      </header>
      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll">
        <div className="mx-auto max-w-[760px] px-8 pb-10">
          <input
            aria-label="名字"
            value={name}
            maxLength={40}
            onChange={(e) => setName(e.target.value)}
            onBlur={rename}
            onKeyDown={(e) => e.key === "Enter" && !e.nativeEvent.isComposing && e.currentTarget.blur()}
            className="ui-bare text-heading font-semibold tracking-tight"
          />
          <ol className="-mx-row mt-3">
            {steps.map((step, i) => (
              <li key={`${steps.length}-${i}-${step.says}`}>
                {(i === 0 || steps[i - 1].title !== step.title) && (
                  <p className="px-row pt-4 pb-1 truncate text-ui text-[var(--text-muted)]">{step.title || step.app}</p>
                )}
                <div data-row className="ui-row">
                  <span className="w-6 shrink-0 font-mono-num text-ui text-[var(--text-muted)]">{i + 1}</span>
                  <span className="min-w-0 flex-1 flex items-center gap-3">
                    {step.kind === "type" && (step.text || !step.replace) ? (
                      <>
                        <span className="shrink-0">输入</span>
                        <input
                          aria-label={`第 ${i + 1} 步输入的内容`}
                          defaultValue={step.text}
                          placeholder="留空就到时候由你来填"
                          onBlur={(e) => {
                            const text = e.target.value;
                            if (text !== step.text) onSave(lesson.name, steps.map((s, at) => (at === i ? { ...s, text, replace: Boolean(text && s.replace) } : s)));
                          }}
                          onKeyDown={(e) => e.key === "Enter" && !e.nativeEvent.isComposing && e.currentTarget.blur()}
                          className="ui-input !h-8 min-w-0 flex-1"
                        />
                      </>
                    ) : (
                      <span className="truncate">{step.says}</span>
                    )}
                  </span>
                  {steps.length > 1 && (
                    <RowEnd items={[{ label: "去掉这一步", onPick: () => onSave(lesson.name, steps.filter((_, at) => at !== i)) }]} />
                  )}
                </div>
              </li>
            ))}
          </ol>
        </div>
      </div>
    </section>
  );
}
