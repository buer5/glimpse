import { useState } from "react";
import { CustomSelect } from "../CustomSelect";
import { useHost } from "../host";
import { FolderOpenIcon } from "../icons";
import { api } from "../ipc";
import {
  REPEAT_OPTIONS,
  ROUTINE_TEMPLATES,
  routineLast,
  routineState,
  useRoutineDraft,
  type RepeatChoice,
  type RoutineDraft,
} from "./routines";
import type { Routine } from "../types";
import { IconButton } from "../ui";
import { Fold, RowEnd } from "../panels";

/** Ready-made routines to start from, as lines for a list. */
export function RoutineTemplates({ onPick }: { onPick: (draft: RoutineDraft) => void }) {
  return ROUTINE_TEMPLATES.map((t) => (
    <button key={t.name} type="button" onClick={() => onPick(t)} className="ui-line w-full flex items-center gap-3 text-left cursor-pointer">
      <span className="min-w-0 flex-1 truncate">{t.name}</span>
      <span className="shrink-0 text-ui font-mono-num text-[var(--text-muted)]">{t.when}</span>
    </button>
  ));
}

/** A routine: what it is called, when it runs, and how its last run went. */
export function RoutineEntry({
  routine: r,
  active,
  onEdit,
  onChanged,
}: {
  routine: Routine;
  /** Being changed beside the list. */
  active: boolean;
  onEdit: () => void;
  onChanged: () => void;
}) {
  const { openSession } = useHost();
  const [error, setError] = useState("");
  const on = r.next_at !== null;
  const act = (done: Promise<unknown>) => {
    setError("");
    done.then(onChanged).catch((e) => setError(String(e)));
  };
  const last = routineLast(r);
  const lastTone = r.last_failed ? "text-[var(--danger)]" : "text-[var(--text-muted)]";
  const state = r.running ? "正在运行" : on ? r.when : "已暂停";

  return (
    <div data-row data-active={active} className="ui-list-item ui-line">
      <div className="flex items-center gap-3">
        <span
          title={`${r.prompt}\n${[r.when, routineState(r), r.watch_url ?? r.folder].filter(Boolean).join(" · ")}`}
          className={`min-w-0 flex-1 truncate ${on ? "" : "text-[var(--text-muted)]"}`}
        >
          {r.name}
        </span>
        <RowEnd
          items={[
            { label: r.repeat === "watch" ? "用最新的 3 个文件试一次" : "现在跑一次", disabled: r.running, onPick: () => act(api.runRoutine(r.id)) },
            { label: on ? "暂停" : "开启", onPick: () => act(api.setRoutineEnabled(r.id, !on)) },
            { label: "修改", onPick: onEdit },
            { label: "删除", tone: "danger", apart: true, ask: { confirm: "确认删除" }, onPick: () => act(api.deleteRoutine(r.id)) },
          ]}
        >
          <span className={`text-ui font-mono-num ${r.running ? "text-[var(--accent-text)]" : "text-[var(--text-muted)]"}`}>{state}</span>
        </RowEnd>
      </div>
      {last &&
        (r.last_session_id ? (
          <button
            type="button"
            title="打开这次的结果"
            onClick={() => openSession(r.last_session_id!)}
            className={`block max-w-full truncate text-left text-ui hover:underline cursor-pointer ${lastTone}`}
          >
            {last}
          </button>
        ) : (
          <div className={`truncate text-ui ${lastTone}`}>{last}</div>
        ))}
      {error && <p className="text-ui text-[var(--danger)]">{error}</p>}
    </div>
  );
}

/** Sets up a routine, or changes `routine`: what to do and when; its name and the page it watches fold away. */
export function RoutineForm({ routine, draft: from, onClose }: { routine: Routine | null; draft: RoutineDraft; onClose: () => void }) {
  const { draft, watching, error, ready, patch, pickFolder, save } = useRoutineDraft(routine, from, onClose);

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        save();
      }}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.stopPropagation();
        onClose();
      }}
      className="space-y-2"
    >
      <textarea
        autoFocus
        aria-label="要做的事"
        value={draft.prompt}
        onChange={(e) => patch({ prompt: e.target.value })}
        rows={6}
        placeholder={watching ? "新文件来了要做什么：提要点、找截止日期、归纳成表" : "每次要做什么：查什么、怎么汇报、什么情况才告诉你"}
        className="ui-input w-full resize-none block"
      />
      <div className="flex items-center gap-1.5">
        <CustomSelect
          ariaLabel="重复"
          value={draft.repeat}
          options={REPEAT_OPTIONS}
          onChange={(v) => patch({ repeat: v as RepeatChoice })}
          className="flex-1"
        />
        {!watching && (
          <input
            aria-label="时间"
            title="08:30、明天 09:00、周五 17:00、2026-12-20 09:00"
            value={draft.at}
            onChange={(e) => patch({ at: e.target.value })}
            placeholder={draft.repeat === "hourly" ? "09:15" : "08:30"}
            className="ui-input flex-1 min-w-0 font-mono-num"
          />
        )}
      </div>
      {watching && (
        <div className="flex items-center gap-1.5">
          <input
            aria-label="文件夹"
            value={draft.folder}
            onChange={(e) => patch({ folder: e.target.value })}
            placeholder="要盯着的文件夹"
            className="ui-input flex-1 min-w-0 font-mono-num"
          />
          <IconButton label="选择文件夹" onClick={pickFolder}>
            <FolderOpenIcon />
          </IconButton>
        </div>
      )}
      <div className="-mx-row">
        <Fold
          title={watching ? "名称" : "名称、盯着的网页"}
          value={[draft.name, !watching && draft.watchUrl].filter(Boolean).join(" · ")}
          start={from.watchUrl !== ""}
        >
          <div className="px-row pb-2 space-y-1.5">
            <input aria-label="名称" value={draft.name} onChange={(e) => patch({ name: e.target.value })} placeholder="不填会自动起一个" className="ui-input w-full" />
            {!watching && (
              <input
                aria-label="盯着的网页"
                value={draft.watchUrl}
                onChange={(e) => patch({ watchUrl: e.target.value })}
                placeholder="https:// 网页有变化时才跑"
                className="ui-input w-full font-mono-num"
              />
            )}
          </div>
        </Fold>
      </div>
      <div className="flex items-center justify-end gap-1.5">
        <span className="flex-1 min-w-0 text-ui text-[var(--danger)]">{error}</span>
        <button type="button" onClick={onClose} className="ui-btn">
          取消
        </button>
        <button type="submit" disabled={!ready} className="ui-btn-primary">
          保存
        </button>
      </div>
    </form>
  );
}
