import { useEffect, useState } from "react";
import { BOT_COLORS, BOT_SHAPES, BOT_SHAPE_LABEL, BotAvatar, botLook } from "../shared/BotAvatar";
import { COLOR_BY_ID } from "../shared/bloub/skins";
import { CustomSelect } from "../shared/CustomSelect";
import { api } from "../shared/ipc";
import type { AgentMode, Bot, SkillPack } from "../shared/types";

export const BOT_MODE_LABEL: Record<AgentMode, string> = {
  Plan: "Plan",
  ReadOnly: "只读",
  Default: "默认",
  Auto: "Auto",
  Turbo: "Turbo",
};

const MODE_OPTIONS = (Object.keys(BOT_MODE_LABEL) as AgentMode[]).map((m) => ({ value: m, label: BOT_MODE_LABEL[m] }));
const TIER_OPTIONS = [
  { value: "deep", label: "深度模型" },
  { value: "light", label: "轻量模型" },
];

export const NEW_BOT: Bot = { id: "", handle: "", name: "", rules: "", tier: "light", mode: "ReadOnly", builtin: false, look: "" };

/** The avatar: a shape and a color; until picked, both come from the handle. */
function LookPicker({ bot, onPick }: { bot: Bot; onPick: (look: string) => void }) {
  const { shape, color } = botLook(bot);
  return (
    <div className="flex items-center gap-3 py-0.5 flex-wrap">
      <div className="flex items-center gap-0.5">
        {BOT_SHAPES.map((s) => (
          <button
            key={s}
            type="button"
            title={BOT_SHAPE_LABEL[s]}
            onClick={() => onPick(`${s}:${color}`)}
            className={`p-0.5 rounded-md cursor-pointer ${s === shape ? "bg-[var(--bg-subtle)]" : "hover:bg-[var(--bg-subtle)]"}`}
          >
            <BotAvatar bot={{ handle: bot.handle || "new", look: `${s}:${color}` }} size={24} frozen />
          </button>
        ))}
      </div>
      <div className="flex items-center gap-1">
        {BOT_COLORS.map((c, i) => (
          <button
            key={c}
            type="button"
            aria-label={`颜色 ${i + 1}`}
            onClick={() => onPick(`${shape}:${c}`)}
            className={`w-4 h-4 rounded-full cursor-pointer border border-[var(--border-hairline)] ${c === color ? "ring-2 ring-offset-1 ring-[var(--text-secondary)] ring-offset-[var(--bg-surface)]" : ""}`}
            style={{ background: COLOR_BY_ID.get(c)!.hex }}
          />
        ))}
      </div>
    </div>
  );
}

export function BotForm({ bot, onDone }: { bot: Bot; onDone: (saved: boolean) => void }) {
  const [draft, setDraft] = useState(bot);
  const [skills, setSkills] = useState<SkillPack[]>([]);
  const [selectedSkills, setSelectedSkills] = useState<string[]>([]);
  const [err, setErr] = useState("");
  const set = (patch: Partial<Bot>) => setDraft((d) => ({ ...d, ...patch }));

  useEffect(() => {
    api
      .listSkills()
      .then((list) => {
        setSkills(list);
        if (bot.id) {
          setSelectedSkills(list.filter((s) => s.bot_ids.includes(bot.id)).map((s) => s.id));
        } else {
          setSelectedSkills([]);
        }
      })
      .catch(() => {});
  }, [bot.id]);

  const toggleSkill = (id: string) => {
    setSelectedSkills((cur) => (cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id]));
  };

  return (
    <form
      className="space-y-3"
      onSubmit={(e) => {
        e.preventDefault();
        api
          .saveBot(draft)
          .then(async (saved) => {
            if (skills.length > 0) {
              await api.setBotSkills(saved.id, selectedSkills);
            }
            onDone(true);
          })
          .catch((e) => setErr(String(e)));
      }}
    >
      <div className="flex items-center gap-2">
        <input
          autoFocus
          aria-label="称呼"
          value={draft.handle}
          onChange={(e) => set({ handle: e.target.value })}
          placeholder="称呼"
          className="ui-input font-mono-num !w-[132px]"
        />
        <input
          aria-label="角色"
          value={draft.name}
          onChange={(e) => set({ name: e.target.value })}
          placeholder="角色，如 文案"
          className="ui-input flex-1 min-w-0"
        />
      </div>
      <div className="flex items-center gap-2">
        <CustomSelect ariaLabel="模型" value={draft.tier} options={TIER_OPTIONS} onChange={(v) => set({ tier: v })} className="flex-1" />
        <CustomSelect
          ariaLabel="最高权限"
          value={draft.mode}
          options={MODE_OPTIONS}
          onChange={(v) => set({ mode: v as AgentMode })}
          className="flex-1"
        />
      </div>
      <LookPicker bot={draft} onPick={(look) => set({ look })} />
      <textarea
        aria-label="职责"
        value={draft.rules}
        onChange={(e) => set({ rules: e.target.value })}
        rows={4}
        placeholder="负责什么、怎么做、做完交给谁"
        className="ui-input !h-auto py-2 leading-relaxed resize-none block"
      />
      {skills.length > 0 && (
        <div className="pt-1 space-y-1.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">已安装技能包（{selectedSkills.length}）</div>
          <div className="flex flex-wrap gap-1.5">
            {skills.map((sk) => {
              const on = selectedSkills.includes(sk.id);
              return (
                <button
                  key={sk.id}
                  type="button"
                  onClick={() => toggleSkill(sk.id)}
                  title={sk.description || sk.slug}
                  className={`h-7 px-2.5 rounded-md border text-[12px] cursor-pointer transition-colors ${
                    on
                      ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)] font-medium"
                      : "border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                  }`}
                >
                  {sk.name}
                </button>
              );
            })}
          </div>
        </div>
      )}
      <div className="flex items-center justify-end gap-2 pt-1">
        <span className="flex-1 min-w-0 text-[11.5px] text-[var(--danger)]">{err}</span>
        <button type="button" onClick={() => onDone(false)} className="h-8 px-3 win-btn text-[12.5px] text-[var(--text-primary)] cursor-pointer">
          取消
        </button>
        <button type="submit" disabled={!draft.handle.trim() || !draft.rules.trim()} className="ui-btn-primary !h-8">
          保存
        </button>
      </div>
    </form>
  );
}
