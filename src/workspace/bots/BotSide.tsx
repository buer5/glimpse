import { useEffect, useState, type FormEvent } from "react";
import { REPEAT_OPTIONS } from "../../shared/planner/routines";
import { AGENT_MODES } from "../../shared/agent/modes";
import { CustomSelect } from "../../shared/CustomSelect";
import { formatWhen } from "../../shared/format";
import { useHost } from "../../shared/host";
import { CloseIcon, PlusIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { Artifact, Bot, Routine, SkillPack } from "../../shared/types";
import { IconButton } from "../../shared/ui";
import { PanelSection, RowEnd } from "../../shared/panels";

/** Watching a folder needs the full form, on the 例行 page. */
const REPEATS = REPEAT_OPTIONS.filter((o) => o.value !== "watch");

/** Gives the bot something to do on a schedule: a new routine, or one nobody has yet. */
function AddRoutine({ bot, unowned, onAdded }: { bot: Bot; unowned: Routine[]; onAdded: () => void }) {
  const [prompt, setPrompt] = useState("");
  const [at, setAt] = useState("09:00");
  const [repeat, setRepeat] = useState<string>("workdays");
  const [error, setError] = useState("");
  const save = (done: Promise<unknown>) => void done.then(onAdded).catch((e) => setError(String(e)));
  const submit = (e: FormEvent) => {
    e.preventDefault();
    save(api.saveRoutine(null, { prompt: prompt.trim(), at: at.trim(), repeat, bot_id: bot.id }));
  };
  return (
    <form onSubmit={submit} className="px-row pb-2 space-y-2">
      <textarea
        autoFocus
        aria-label="每次做什么"
        value={prompt}
        onChange={(e) => setPrompt(e.target.value)}
        rows={2}
        placeholder="每次做什么，比如汇总昨天的提交"
        className="ui-input block"
      />
      <div className="flex items-center gap-1.5">
        <CustomSelect ariaLabel="重复" value={repeat} options={REPEATS} onChange={setRepeat} className="flex-1" />
        <input aria-label="时间" value={at} onChange={(e) => setAt(e.target.value)} placeholder="09:00" className="ui-input font-mono-num !w-[70px]" />
        <button type="submit" disabled={!prompt.trim()} className="ui-btn-primary">
          添加
        </button>
      </div>
      {unowned.length > 0 && (
        <CustomSelect
          ariaLabel="交给它一个现有的例行任务"
          value=""
          placeholder="或者交给它一个现有的"
          options={unowned.map((r) => ({ value: r.id, label: `${r.name} · ${r.when}` }))}
          onChange={(id) => save(api.saveRoutine(id, { bot_id: bot.id }))}
        />
      )}
      {error && <p className="text-ui text-[var(--danger)]">{error}</p>}
    </form>
  );
}

function RoutineRow({ routine: r, onChanged }: { routine: Routine; onChanged: () => void }) {
  const [error, setError] = useState("");
  const on = r.next_at !== null;
  const act = (done: Promise<unknown>) => void done.then(onChanged).catch((e) => setError(String(e)));
  return (
    <div data-row className="ui-line ui-list-item flex items-center gap-2" title={r.prompt}>
      <div className="min-w-0 flex-1">
        <div className={`truncate ${on ? "" : "text-[var(--text-muted)]"}`}>{r.name}</div>
        <div className={`truncate text-caption ${error || r.last_failed ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
          {error || [r.when, !on && "已暂停", r.last_failed && `上次没做完${r.last_note ? `：${r.last_note}` : ""}`].filter(Boolean).join(" · ")}
        </div>
      </div>
      <RowEnd
        label="这条例行任务"
        items={[
          { label: "现在跑一次", disabled: r.running, onPick: () => act(api.runRoutine(r.id)) },
          { label: on ? "暂停" : "开启", onPick: () => act(api.setRoutineEnabled(r.id, !on)) },
          { label: "删除", tone: "danger", apart: true, ask: { confirm: "确认删除" }, onPick: () => act(api.deleteRoutine(r.id)) },
        ]}
      />
    </div>
  );
}

/** Beside the conversation: how the bot works, what it does on schedule, and what it made. Parts with nothing in them
 *  are left out. */
export function BotSide({
  bot,
  routines,
  unowned,
  skills,
  made,
  onChanged,
  onEdit,
  onClose,
}: {
  bot: Bot;
  routines: Routine[];
  /** Routines nobody runs yet, which can be handed to this one. */
  unowned: Routine[];
  skills: SkillPack[];
  made: Artifact[];
  onChanged: () => void;
  onEdit: () => void;
  onClose: () => void;
}) {
  const { openSession } = useHost();
  const [adding, setAdding] = useState(false);
  const [wholeRules, setWholeRules] = useState(false);
  useEffect(() => {
    setAdding(false);
    setWholeRules(false);
  }, [bot.id]);
  const facts = [
    bot.tier === "light" ? "轻量模型" : "深度模型",
    `${AGENT_MODES.find((m) => m.v === bot.mode)?.label}权限`,
    skills.length > 0 && `会${skills.map((s) => s.name).join("、")}`,
  ];
  return (
    <aside aria-label={`${bot.handle} 的例行、成品和技能`} className="ui-panel ui-panel-rows slide-in w-[296px] shrink-0 overflow-y-auto glass-scroll space-y-5">
      <PanelSection
        title="怎么做事"
        action={
          <IconButton label="收起" size="sm" onClick={onClose}>
            <CloseIcon />
          </IconButton>
        }
      >
        <button
          type="button"
          title={wholeRules ? undefined : "看全文"}
          onClick={() => setWholeRules((v) => !v)}
          className="px-row block text-left leading-[1.75] text-[var(--text-secondary)] cursor-pointer"
        >
          <span className={`whitespace-pre-wrap ${wholeRules ? "" : "line-clamp-4"}`}>{bot.rules}</span>
        </button>
        <p className="px-row pt-2 text-ui text-[var(--text-muted)]">{facts.filter(Boolean).join(" · ")}</p>
        <button type="button" onClick={onEdit} className="ui-link px-row pt-1.5 text-ui">
          改设定
        </button>
      </PanelSection>

      <PanelSection
        title="例行任务"
        action={
          <IconButton label={adding ? "不加了" : "加一个例行任务"} size="sm" active={adding} onClick={() => setAdding((v) => !v)}>
            <PlusIcon />
          </IconButton>
        }
      >
        {adding && (
          <AddRoutine
            bot={bot}
            unowned={unowned}
            onAdded={() => {
              setAdding(false);
              onChanged();
            }}
          />
        )}
        {routines.map((r) => (
          <RoutineRow key={r.id} routine={r} onChanged={onChanged} />
        ))}
      </PanelSection>

      {made.length > 0 && (
        <PanelSection title="成品">
          {made.slice(0, 12).map((a) => (
            <button
              key={a.id}
              type="button"
              disabled={!a.session_id}
              onClick={() => a.session_id && openSession(a.session_id)}
              className="ui-line flex w-full items-center gap-3 text-left cursor-pointer disabled:cursor-default"
            >
              <span className="min-w-0 flex-1 truncate">{a.title}</span>
              <span className="shrink-0 text-caption text-[var(--text-muted)]">{formatWhen(a.created_at)}</span>
            </button>
          ))}
        </PanelSection>
      )}
    </aside>
  );
}
