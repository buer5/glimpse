import { useState } from "react";
import { BotAvatar } from "../../shared/BotAvatar";
import { api } from "../../shared/ipc";
import type { Bot, SkillPack } from "../../shared/types";
import { Switch } from "../../shared/ui";
import { MoreButton } from "../../shared/menu";
import { Fold } from "../../shared/panels";

/** The agent's tools a workflow usually needs; others, like `mcp__github__list_issues`, are typed in. */
const COMMON_TOOLS = ["Read", "Search", "Glob", "Edit", "Write", "Command", "WebSearch", "WebFetch", "Browser"];

interface Draft {
  name: string;
  slug: string;
  description: string;
  prompt: string;
  template: string;
  tools: string[];
}

const draftOf = (s: SkillPack | null): Draft => ({
  name: s?.name ?? "",
  slug: s?.slug ?? "",
  description: s?.description ?? "",
  prompt: s?.prompt ?? "",
  template: s?.template ?? "",
  tools: s?.tools ?? [],
});

/** One skill pack, read and changed where it stands: when to use it and how to go about it. Who has it, its tools and
 *  what it hands in fold away under that. */
export function SkillEditor({
  skill,
  bots,
  onSaved,
  onChanged,
  onRemoved,
}: {
  /** `null` starts a new one. */
  skill: SkillPack | null;
  bots: Bot[];
  onSaved: (id: string) => void;
  onChanged: () => void;
  onRemoved: () => void;
}) {
  const [draft, setDraft] = useState(() => draftOf(skill));
  /** Who gets a new one; a saved one is installed or taken away at once. */
  const [forAgent, setForAgent] = useState(true);
  const [forBots, setForBots] = useState<string[]>([]);
  const [tool, setTool] = useState("");
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const set = (patch: Partial<Draft>) => {
    setDraft((d) => ({ ...d, ...patch }));
    setNotice("");
  };

  const onAgent = skill ? skill.installed_agent : forAgent;
  const onBots = skill ? skill.bot_ids : forBots;
  const dirty = JSON.stringify(draft) !== JSON.stringify(draftOf(skill));
  const complete = Boolean(draft.name.trim() && draft.slug.trim() && draft.prompt.trim());

  const attempt = async (work: () => Promise<string | void>) => {
    setError("");
    setNotice("");
    setBusy(true);
    try {
      setNotice((await work()) || "");
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const save = () =>
    attempt(async () => {
      const saved = await api.saveSkill({
        id: skill?.id ?? null,
        slug: draft.slug.trim(),
        name: draft.name.trim(),
        description: draft.description.trim(),
        prompt: draft.prompt.trim(),
        tools: draft.tools,
        template: draft.template.trim(),
        installed_agent: onAgent,
      });
      if (!skill) for (const id of forBots) await api.setBotSkillInstalled(id, saved.id, true);
      setDraft(draftOf(saved));
      onSaved(saved.id);
      return "已保存";
    });

  const toggleAgent = () => {
    if (skill) void attempt(() => api.setSkillAgentInstalled(skill.id, !onAgent).then(onChanged));
    else setForAgent(!onAgent);
  };
  const toggleBot = (id: string) => {
    const on = onBots.includes(id);
    if (skill) void attempt(() => api.setBotSkillInstalled(id, skill.id, !on).then(onChanged));
    else setForBots(on ? forBots.filter((x) => x !== id) : [...forBots, id]);
  };
  const toggleTool = (name: string) =>
    set({ tools: draft.tools.includes(name) ? draft.tools.filter((t) => t !== name) : [...draft.tools, name] });
  const addTool = () => {
    const name = tool.trim();
    setTool("");
    if (name && !draft.tools.includes(name)) set({ tools: [...draft.tools, name] });
  };

  const users = [onAgent && "对话里的 Agent", ...bots.filter((b) => onBots.includes(b.id)).map((b) => b.handle)].filter(Boolean);

  return (
    <form
      aria-label={skill ? skill.name : "新建技能包"}
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
      className="ui-panel flex-1 flex flex-col"
    >
      <header className="panel-bar">
        <span className={`min-w-0 flex-1 truncate text-ui ${error ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>{error || notice}</span>
        {dirty && (
          <button type="submit" disabled={busy || !complete} className="ui-btn-primary">
            保存
          </button>
        )}
        {skill && (
          <MoreButton
            size="md"
            items={[
              {
                label: "导出这个技能包",
                disabled: busy,
                onPick: () => void attempt(() => api.exportSkillPack(skill.id, skill.slug).then((path) => (path ? `已导出到 ${path}` : ""))),
              },
              {
                label: "删除",
                tone: "danger",
                apart: true,
                disabled: busy,
                ask: { note: "装了它的 Bot 也会一起卸下。", confirm: "确认删除" },
                onPick: () => void attempt(() => api.deleteSkill(skill.id).then(onRemoved)),
              },
            ]}
          />
        )}
      </header>

      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll">
        <div className="mx-auto max-w-[760px] px-8 pb-10">
          <input
            autoFocus={!skill}
            aria-label="名字"
            value={draft.name}
            onChange={(e) => set({ name: e.target.value })}
            placeholder="给它起个名字"
            className="ui-bare text-heading font-semibold tracking-tight"
          />
          <textarea
            aria-label="什么时候用"
            value={draft.description}
            onChange={(e) => set({ description: e.target.value })}
            rows={1}
            placeholder="什么时候用？一句话说清，Agent 和 Bot 靠它判断"
            className="ui-bare text-[var(--text-secondary)]"
          />
          <textarea
            aria-label="怎么做"
            value={draft.prompt}
            onChange={(e) => set({ prompt: e.target.value })}
            rows={4}
            placeholder="怎么做：步骤、要守的规矩，和做到什么样算完"
            className="ui-bare mt-3 text-title leading-[1.8]"
          />
          <div className="-mx-row mt-6">
            <Fold title="谁会用它" value={users.length > 0 ? users.join("、") : "还没装给谁"} start={!skill}>
              <div className="px-row pt-1 pb-3 flex flex-wrap items-center gap-1.5">
                <div className="flex items-center gap-3 h-10 pr-4">
                  <Switch label="对话里的 Agent" checked={onAgent} onChange={toggleAgent} />
                  <span>对话里的 Agent</span>
                </div>
                {bots.map((b) => {
                  const on = onBots.includes(b.id);
                  return (
                    <button key={b.id} type="button" aria-pressed={on} data-active={on} onClick={() => toggleBot(b.id)} className="ui-pick !h-10 !pl-2">
                      <BotAvatar bot={b} size={24} frozen />
                      {b.handle}
                    </button>
                  );
                })}
              </div>
            </Fold>
            <Fold title="用到的工具" value={draft.tools.join("、") || "不限"}>
              <div className="px-row pt-1 pb-3 flex flex-wrap items-center gap-1.5">
                {[...new Set([...COMMON_TOOLS, ...draft.tools])].map((name) => {
                  const on = draft.tools.includes(name);
                  return (
                    <button key={name} type="button" aria-pressed={on} data-active={on} onClick={() => toggleTool(name)} className="ui-pick !h-8 font-code">
                      {name}
                    </button>
                  );
                })}
                <input
                  aria-label="加一个别的工具"
                  value={tool}
                  onChange={(e) => setTool(e.target.value)}
                  onBlur={addTool}
                  onKeyDown={(e) => {
                    if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
                    e.preventDefault();
                    addTool();
                  }}
                  placeholder="别的工具，回车加上"
                  className="ui-input !h-8 !w-[190px]"
                />
              </div>
            </Fold>
            <Fold title="交出来的样子" value={draft.template.replace(/[#\s]+/g, " ").trim() || "不限"}>
              <div className="px-row pt-1 pb-3">
                <textarea
                  aria-label="交出来的样子"
                  value={draft.template}
                  onChange={(e) => set({ template: e.target.value })}
                  rows={8}
                  spellCheck={false}
                  placeholder={"## 结论\n- …\n\n## 下一步\n- …"}
                  className="ui-input block font-code"
                />
              </div>
            </Fold>
            <Fold title="标识" value={draft.slug} start={!skill}>
              <div className="px-row pt-1 pb-3">
                <input
                  aria-label="标识"
                  value={draft.slug}
                  onChange={(e) => set({ slug: e.target.value })}
                  placeholder="英文、数字和短横线，比如 code-review"
                  className="ui-input font-code"
                />
              </div>
            </Fold>
          </div>
        </div>
      </div>
    </form>
  );
}
