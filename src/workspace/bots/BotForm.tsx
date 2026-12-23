import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { AGENT_MODES } from "../../shared/agent/modes";
import { BOT_COLORS, BOT_SHAPES, BOT_SHAPE_LABEL, BotAvatar, botLook } from "../../shared/BotAvatar";
import { COLOR_BY_ID } from "../../shared/bloub/skins";
import { CustomSelect } from "../../shared/CustomSelect";
import { api } from "../../shared/ipc";
import type { AgentMode, Bot, SkillPack } from "../../shared/types";
import { Segmented } from "../../shared/ui";
import { MoreButton } from "../../shared/menu";
import { Fold, Unfold } from "../../shared/panels";

const TIERS = [
  { id: "light", label: "轻量" },
  { id: "deep", label: "深度" },
] as const;
const MODES = AGENT_MODES.map((m) => ({ value: m.v, label: m.label, description: m.desc }));

export const NEW_BOT: Bot = { id: "", handle: "", name: "", rules: "", tier: "light", mode: "ReadOnly", builtin: false, look: "" };

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="min-w-0">
      <div className="ui-label">{label}</div>
      {children}
    </div>
  );
}

/** The shapes and colors of the avatar. Until one is picked, both come from the name. */
function LookPicker({ bot, onPick }: { bot: Bot; onPick: (look: string) => void }) {
  const { shape, color } = botLook(bot);
  return (
    <div className="flex flex-wrap items-center gap-x-6 gap-y-3 pt-4">
      <div className="flex gap-1">
        {BOT_SHAPES.map((s) => (
          <button
            key={s}
            type="button"
            title={BOT_SHAPE_LABEL[s]}
            aria-label={BOT_SHAPE_LABEL[s]}
            aria-pressed={s === shape}
            data-active={s === shape}
            onClick={() => onPick(`${s}:${color}`)}
            className="ui-icon-btn"
          >
            <BotAvatar bot={{ handle: bot.handle || "new", look: `${s}:${color}` }} size={24} frozen />
          </button>
        ))}
      </div>
      <div className="flex gap-2.5 px-1.5">
        {BOT_COLORS.map((c, i) => (
          <button
            key={c}
            type="button"
            aria-label={`颜色 ${i + 1}`}
            aria-pressed={c === color}
            onClick={() => onPick(`${shape}:${c}`)}
            className={`w-5 h-5 rounded-full cursor-pointer ${c === color ? "ring-2 ring-offset-2 ring-[var(--text-primary)] ring-offset-[var(--bg-surface)]" : ""}`}
            style={{ background: COLOR_BY_ID.get(c)!.hex }}
          />
        ))}
      </div>
    </div>
  );
}

/** Sets up a bot, or changes one: who it is, what it does, which model and skills it has, and what it may do. */
export function BotForm({ bot, onDone, onDeleted }: { bot: Bot; onDone: (saved: Bot | null) => void; onDeleted: () => void }) {
  const [draft, setDraft] = useState(bot);
  const [skills, setSkills] = useState<SkillPack[]>([]);
  const [chosen, setChosen] = useState<string[]>([]);
  const [error, setError] = useState("");
  const [dressing, setDressing] = useState(false);
  const set = (patch: Partial<Bot>) => setDraft((d) => ({ ...d, ...patch }));

  useEffect(() => {
    api
      .listSkills()
      .then((list) => {
        setSkills(list);
        setChosen(list.filter((s) => bot.id !== "" && s.bot_ids.includes(bot.id)).map((s) => s.id));
      })
      .catch(() => {});
  }, [bot.id]);

  const save = async (e: FormEvent) => {
    e.preventDefault();
    try {
      const saved = await api.saveBot(draft);
      if (skills.length > 0) await api.setBotSkills(saved.id, chosen);
      onDone(saved);
    } catch (err) {
      setError(String(err));
    }
  };
  const remove = () => void api.deleteBot(bot.id).then(onDeleted).catch((err) => setError(String(err)));
  const known = skills.filter((s) => chosen.includes(s.id)).map((s) => s.name);

  return (
    <section className="ui-panel flex-1 overflow-y-auto glass-scroll">
      <form onSubmit={(e) => void save(e)} className="mx-auto max-w-[640px] px-8 py-7 space-y-6">
        <header className="flex items-center justify-between">
          <h1 className="text-heading font-semibold tracking-tight">{bot.id ? `${bot.handle} 的设定` : "新建 Bot"}</h1>
          {bot.id && !bot.builtin && (
            <MoreButton size="md" items={[{ label: "删除", tone: "danger", ask: { note: "它的对话和例行任务会留着。", confirm: `删除 ${bot.handle}` }, onPick: remove }]} />
          )}
        </header>
        <div>
          <div className="flex items-center gap-5">
            <button type="button" title="换形状和颜色" aria-label="换形状和颜色" aria-expanded={dressing} onClick={() => setDressing((v) => !v)} className="bot-tile !min-w-0 !p-2">
              <BotAvatar bot={draft} state="idle" size={64} />
            </button>
            <div className="flex-1 grid grid-cols-2 gap-4">
              <Field label="称呼">
                <input
                  autoFocus
                  aria-label="称呼"
                  value={draft.handle}
                  onChange={(e) => set({ handle: e.target.value })}
                  placeholder="用 @ 叫它时写的"
                  className="ui-input"
                />
              </Field>
              <Field label="角色">
                <input aria-label="角色" value={draft.name} onChange={(e) => set({ name: e.target.value })} placeholder="比如文案" className="ui-input" />
              </Field>
            </div>
          </div>
          <Unfold open={dressing}>
            <LookPicker bot={draft} onPick={(look) => set({ look })} />
          </Unfold>
        </div>
        <Field label="怎么做事">
          <textarea
            aria-label="怎么做事"
            value={draft.rules}
            onChange={(e) => set({ rules: e.target.value })}
            rows={7}
            placeholder="负责什么，怎么做，做完交给谁"
            className="ui-input block"
          />
        </Field>
        <div className="-mx-row">
          <Fold title="模型和权限" value={[TIERS.find((t) => t.id === draft.tier)?.label ?? "深度", MODES.find((m) => m.value === draft.mode)?.label].join(" · ")}>
            <div className="grid grid-cols-2 gap-4 px-row pt-1 pb-4">
              <Field label="模型">
                <Segmented fill label="模型" value={draft.tier === "light" ? "light" : "deep"} options={TIERS} onChange={(tier) => set({ tier })} />
              </Field>
              <Field label="权限上限">
                <CustomSelect ariaLabel="权限上限" value={draft.mode} options={MODES} onChange={(v) => set({ mode: v as AgentMode })} className="w-full" />
              </Field>
            </div>
          </Fold>
          {skills.length > 0 && (
            <Fold title="技能" value={known.length > 0 ? known.join("、") : "还没有装"}>
              <div className="flex flex-wrap gap-1.5 px-row pt-1 pb-3">
                {skills.map((s) => {
                  const on = chosen.includes(s.id);
                  return (
                    <button
                      key={s.id}
                      type="button"
                      aria-pressed={on}
                      data-active={on}
                      title={s.description || s.slug}
                      onClick={() => setChosen((cur) => (on ? cur.filter((x) => x !== s.id) : [...cur, s.id]))}
                      className="ui-pick"
                    >
                      {s.name}
                    </button>
                  );
                })}
              </div>
            </Fold>
          )}
        </div>
        {error && <p className="text-ui text-[var(--danger)]">{error}</p>}
        <div className="flex items-center gap-2">
          <span className="flex-1" />
          <button type="button" onClick={() => onDone(null)} className="ui-btn">
            取消
          </button>
          <button type="submit" disabled={!draft.handle.trim() || !draft.rules.trim()} className="ui-btn-primary">
            保存
          </button>
        </div>
      </form>
    </section>
  );
}
