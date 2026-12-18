import { useCallback, useEffect, useMemo, useState } from "react";
import { BotAvatar } from "../shared/BotAvatar";
import { DownloadIcon, PlugIcon, PlusIcon, SearchIcon, TrashIcon, UploadIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { Bot, SkillPack, SkillPackInput } from "../shared/types";
import { McpDebugView } from "./McpDebugView";
import { TemplatePackDialog } from "./TemplatePackDialog";

export type EcosystemTab = "skills" | "mcp";

const COMMON_TOOLS = ["Read", "Grep", "Glob", "Edit", "Write", "Run", "WebSearch", "WebFetch", "BrowserOpen"];

interface DraftSkill {
  id: string | null;
  slug: string;
  name: string;
  description: string;
  prompt: string;
  toolsText: string;
  template: string;
  installed_agent: boolean;
  bot_ids: string[];
  builtin: boolean;
}

const EMPTY_DRAFT: DraftSkill = {
  id: null,
  slug: "",
  name: "",
  description: "",
  prompt: "",
  toolsText: "",
  template: "",
  installed_agent: true,
  bot_ids: [],
  builtin: false,
};

function toDraft(s: SkillPack): DraftSkill {
  return {
    id: s.id,
    slug: s.slug,
    name: s.name,
    description: s.description,
    prompt: s.prompt,
    toolsText: s.tools.join(", "),
    template: s.template,
    installed_agent: s.installed_agent,
    bot_ids: [...s.bot_ids],
    builtin: s.builtin,
  };
}

function parseTools(text: string): string[] {
  return text
    .split(/[,，\n]/)
    .map((s) => s.trim())
    .filter(Boolean);
}

/** Studio Skills & Ecosystem Manager: Skill Packs (Agent & Bots), MCP Manager, and Import/Export. */
export function EcosystemView({
  initialTab = "skills",
  tabRequest,
}: {
  initialTab?: EcosystemTab;
  tabRequest?: { tab: EcosystemTab; openPack?: boolean; n: number } | null;
}) {
  const [tab, setTab] = useState<EcosystemTab>(initialTab);
  const [packDialogOpen, setPackDialogOpen] = useState(false);

  const [skills, setSkills] = useState<SkillPack[]>([]);
  const [bots, setBots] = useState<Bot[]>([]);
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string | "new" | null>(null);
  const [draft, setDraft] = useState<DraftSkill>(EMPTY_DRAFT);
  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");

  useEffect(() => {
    if (!tabRequest) return;
    setTab(tabRequest.tab);
    if (tabRequest.openPack) setPackDialogOpen(true);
  }, [tabRequest]);

  const loadAll = useCallback(async () => {
    try {
      const [sk, bt] = await Promise.all([api.listSkills(), api.listBots()]);
      setSkills(sk);
      setBots(bt);
      setSelectedId((cur) => {
        if (cur === "new") return "new";
        if (cur && sk.some((s) => s.id === cur)) {
          const matched = sk.find((s) => s.id === cur)!;
          setDraft(toDraft(matched));
          return cur;
        }
        if (sk[0]) {
          setDraft(toDraft(sk[0]));
          return sk[0].id;
        }
        return null;
      });
    } catch (e) {
      setError(String(e));
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const filteredSkills = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return skills;
    return skills.filter(
      (s) =>
        s.name.toLowerCase().includes(q) ||
        s.slug.toLowerCase().includes(q) ||
        s.description.toLowerCase().includes(q) ||
        s.tools.some((t) => t.toLowerCase().includes(q))
    );
  }, [skills, query]);

  const selectSkill = (sk: SkillPack) => {
    setSelectedId(sk.id);
    setDraft(toDraft(sk));
    setNotice("");
    setError("");
  };

  const startNewSkill = () => {
    setSelectedId("new");
    setDraft({ ...EMPTY_DRAFT });
    setNotice("");
    setError("");
  };

  const toggleToolChip = (toolName: string) => {
    const list = parseTools(draft.toolsText);
    const exists = list.some((t) => t.toLowerCase() === toolName.toLowerCase());
    const next = exists ? list.filter((t) => t.toLowerCase() !== toolName.toLowerCase()) : [...list, toolName];
    setDraft((d) => ({ ...d, toolsText: next.join(", ") }));
  };

  const toggleBotBinding = async (botId: string) => {
    const installed = draft.bot_ids.includes(botId);
    const nextIds = installed ? draft.bot_ids.filter((x) => x !== botId) : [...draft.bot_ids, botId];
    setDraft((d) => ({ ...d, bot_ids: nextIds }));
    if (draft.id) {
      try {
        await api.setBotSkillInstalled(botId, draft.id, !installed);
        setSkills((cur) => cur.map((s) => (s.id === draft.id ? { ...s, bot_ids: nextIds } : s)));
      } catch (e) {
        setError(String(e));
      }
    }
  };

  const toggleAgentBinding = async () => {
    const next = !draft.installed_agent;
    setDraft((d) => ({ ...d, installed_agent: next }));
    if (draft.id) {
      try {
        const updated = await api.setSkillAgentInstalled(draft.id, next);
        setSkills((cur) => cur.map((s) => (s.id === updated.id ? updated : s)));
      } catch (e) {
        setError(String(e));
      }
    }
  };

  const saveDraft = async () => {
    setSaving(true);
    setError("");
    setNotice("");
    try {
      const input: SkillPackInput = {
        id: draft.id,
        slug: draft.slug.trim(),
        name: draft.name.trim(),
        description: draft.description.trim(),
        prompt: draft.prompt.trim(),
        tools: parseTools(draft.toolsText),
        template: draft.template.trim(),
        installed_agent: draft.installed_agent,
      };
      const saved = await api.saveSkill(input);
      // Persist any bot bindings chosen while creating a brand-new skill.
      if (!draft.id && draft.bot_ids.length > 0) {
        for (const botId of draft.bot_ids) {
          await api.setBotSkillInstalled(botId, saved.id, true);
        }
      }
      await loadAll();
      setSelectedId(saved.id);
      setNotice(`已保存技能包「${saved.name}」`);
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };

  const removeCurrent = async () => {
    if (!draft.id) return;
    setError("");
    setNotice("");
    try {
      await api.deleteSkill(draft.id);
      setSelectedId(null);
      await loadAll();
      setNotice(`已删除技能包「${draft.name}」`);
    } catch (e) {
      setError(String(e));
    }
  };

  const exportSingle = async () => {
    if (!draft.id) return;
    setError("");
    setNotice("");
    try {
      const path = await api.exportSkillPack(draft.id, draft.slug || "skill");
      if (path) setNotice(`已导出技能包：${path}`);
    } catch (e) {
      setError(String(e));
    }
  };

  const activeTools = useMemo(() => new Set(parseTools(draft.toolsText).map((t) => t.toLowerCase())), [draft.toolsText]);

  return (
    <div className="h-full flex flex-col">
      {/* Top header */}
      <header className="shrink-0 px-8 py-5 border-b border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-4">
        <div className="flex items-center gap-4">
          <h1 className="text-[18px] font-semibold tracking-tight">技能与生态</h1>
          <div className="inline-flex items-center rounded-lg bg-[var(--bg-subtle)] p-0.5 text-[12px]">
            {[
              { id: "skills" as const, label: `技能包 (${skills.length})` },
              { id: "mcp" as const, label: "MCP 管理" },
            ].map((item) => (
              <button
                key={item.id}
                type="button"
                onClick={() => setTab(item.id)}
                className={`h-7 px-3 rounded-md cursor-pointer transition-colors ${
                  tab === item.id
                    ? "bg-[var(--bg-surface)] text-[var(--text-primary)] font-medium shadow-2xs"
                    : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                }`}
              >
                {item.label}
              </button>
            ))}
          </div>
        </div>

        <button
          type="button"
          onClick={() => setPackDialogOpen(true)}
          className="h-8 px-3 win-btn inline-flex items-center gap-1.5 text-[12px] text-[var(--text-primary)] cursor-pointer"
        >
          <UploadIcon className="w-3.5 h-3.5" />
          导入 / 导出模板包
        </button>
      </header>

      {/* Body */}
      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-8 py-6">
        {tab === "skills" ? (
          <div className="max-w-[1120px] mx-auto grid grid-cols-[270px_minmax(0,1fr)] gap-6 items-start">
            {/* Left: Skills roster */}
            <aside className="space-y-3">
              <div className="flex items-center gap-1.5">
                <div className="relative flex-1 min-w-0">
                  <SearchIcon className="w-3.5 h-3.5 text-[var(--text-muted)] absolute left-2.5 top-1/2 -translate-y-1/2" />
                  <input
                    type="text"
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                    placeholder="搜索技能包…"
                    className="ui-input !h-8 !pl-8 text-[12px]"
                  />
                </div>
                <button
                  type="button"
                  onClick={startNewSkill}
                  title="新建技能包"
                  className="ui-btn-primary !h-8 !px-2.5 inline-flex items-center gap-1 shrink-0"
                >
                  <PlusIcon className="w-3.5 h-3.5" />
                  新建
                </button>
              </div>

              <div className="space-y-1.5">
                {filteredSkills.map((s) => {
                  const active = selectedId === s.id;
                  const targets = [
                    s.installed_agent ? "Agent" : null,
                    s.bot_ids.length > 0 ? `${s.bot_ids.length} 个 Bot` : null,
                  ]
                    .filter(Boolean)
                    .join(" · ");
                  return (
                    <button
                      key={s.id}
                      type="button"
                      onClick={() => selectSkill(s)}
                      className={`w-full px-3 py-2.5 rounded-lg text-left border cursor-pointer transition-colors ${
                        active
                          ? "border-[var(--accent)] bg-[var(--bg-surface)]"
                          : "border-[var(--border-hairline)] bg-[var(--bg-surface)]/50 hover:bg-[var(--bg-subtle)]"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-[13px] font-medium truncate">{s.name}</span>
                        <span className="font-mono-num text-[11px] text-[var(--text-muted)] shrink-0">{s.tools.length} 工具</span>
                      </div>
                      <div className="mt-0.5 text-[11px] font-mono-num text-[var(--text-muted)] truncate">
                        {s.slug} · {targets || "未安装"}
                      </div>
                      {s.description && (
                        <div className="mt-1 text-[11.5px] text-[var(--text-secondary)] line-clamp-2 leading-snug">
                          {s.description}
                        </div>
                      )}
                    </button>
                  );
                })}
                {filteredSkills.length === 0 && (
                  <p className="py-6 text-center text-[12px] text-[var(--text-muted)]">没有匹配的技能包</p>
                )}
              </div>
            </aside>

            {/* Right: Skill editor & bindings */}
            {selectedId ? (
              <section className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-5 space-y-5">
                <div className="flex flex-wrap items-center justify-between gap-3 pb-3 border-b border-[var(--border-hairline)]">
                  <div>
                    <h2 className="text-[14.5px] font-semibold">
                      {selectedId === "new" ? "新建技能包" : draft.name || "编辑技能包"}
                    </h2>
                    <p className="text-[11.5px] text-[var(--text-muted)]">
                      把提示词、推荐工具与输出模板打包成可复用流程，安装后自动注入 Agent 或指定 Bot 的上下文。
                    </p>
                  </div>
                  <div className="flex items-center gap-1.5">
                    {draft.id && (
                      <>
                        <button
                          type="button"
                          onClick={() => void exportSingle()}
                          className="h-7 px-2.5 win-btn inline-flex items-center gap-1 text-[11.5px] cursor-pointer"
                        >
                          <DownloadIcon className="w-3.5 h-3.5" />
                          导出 JSON
                        </button>
                        <button
                          type="button"
                          onClick={() => void removeCurrent()}
                          title="删除技能包"
                          className="h-7 w-7 win-btn inline-flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer"
                        >
                          <TrashIcon className="w-3.5 h-3.5" />
                        </button>
                      </>
                    )}
                  </div>
                </div>

                {/* Basic fields */}
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <label className="space-y-1 text-[12px]">
                    <span className="text-[var(--text-secondary)]">技能名称</span>
                    <input
                      type="text"
                      value={draft.name}
                      onChange={(e) => setDraft((d) => ({ ...d, name: e.target.value }))}
                      placeholder="例如：代码审查流程"
                      className="ui-input"
                    />
                  </label>
                  <label className="space-y-1 text-[12px]">
                    <span className="text-[var(--text-secondary)]">唯一标识（slug）</span>
                    <input
                      type="text"
                      value={draft.slug}
                      onChange={(e) => setDraft((d) => ({ ...d, slug: e.target.value }))}
                      placeholder="例如：code-review"
                      className="ui-input font-mono-num"
                    />
                  </label>
                </div>

                <label className="block space-y-1 text-[12px]">
                  <span className="text-[var(--text-secondary)]">一句话简介</span>
                  <input
                    type="text"
                    value={draft.description}
                    onChange={(e) => setDraft((d) => ({ ...d, description: e.target.value }))}
                    placeholder="说明适用场景，方便 Agent 与 Bot 判断何时启用此技能"
                    className="ui-input"
                  />
                </label>

                {/* Installation targets: Global Agent + Bots */}
                <div className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-subtle)]/40 p-3.5 space-y-3">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[12px] font-medium text-[var(--text-primary)]">安装目标（Agent 与 Bot）</span>
                    <label className="inline-flex items-center gap-2 text-[12px] cursor-pointer select-none">
                      <input
                        type="checkbox"
                        checked={draft.installed_agent}
                        onChange={() => void toggleAgentBinding()}
                        className="accent-[var(--accent)]"
                      />
                      <span>安装到全局 Agent</span>
                    </label>
                  </div>
                  {bots.length > 0 && (
                    <div className="flex flex-wrap gap-1.5">
                      {bots.map((b) => {
                        const on = draft.bot_ids.includes(b.id);
                        return (
                          <button
                            key={b.id}
                            type="button"
                            onClick={() => void toggleBotBinding(b.id)}
                            className={`h-7 pl-1.5 pr-2.5 rounded-md border inline-flex items-center gap-1.5 text-[12px] cursor-pointer transition-colors ${
                              on
                                ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)] font-medium"
                                : "border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                            }`}
                          >
                            <BotAvatar bot={b} size={18} frozen />
                            <span className="font-mono-num">@{b.handle}</span>
                            <span className="text-[11px] opacity-80">{b.name}</span>
                          </button>
                        );
                      })}
                    </div>
                  )}
                </div>

                {/* Tools */}
                <div className="space-y-1.5 text-[12px]">
                  <span className="text-[var(--text-secondary)]">推荐工具（内置工具或 mcp__服务__工具，逗号分隔）</span>
                  <input
                    type="text"
                    value={draft.toolsText}
                    onChange={(e) => setDraft((d) => ({ ...d, toolsText: e.target.value }))}
                    placeholder="Read, Grep, Edit, Run, mcp__github__list_issues"
                    className="ui-input font-mono-num"
                  />
                  <div className="flex flex-wrap gap-1 pt-0.5">
                    {COMMON_TOOLS.map((t) => {
                      const on = activeTools.has(t.toLowerCase());
                      return (
                        <button
                          key={t}
                          type="button"
                          onClick={() => toggleToolChip(t)}
                          className={`h-6 px-2 rounded border text-[11px] font-mono-num cursor-pointer transition-colors ${
                            on
                              ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)]"
                              : "border-[var(--border-hairline)] text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                          }`}
                        >
                          {t}
                        </button>
                      );
                    })}
                  </div>
                </div>

                {/* Workflow Prompt */}
                <label className="block space-y-1 text-[12px]">
                  <span className="text-[var(--text-secondary)]">流程提示词</span>
                  <textarea
                    value={draft.prompt}
                    onChange={(e) => setDraft((d) => ({ ...d, prompt: e.target.value }))}
                    rows={6}
                    placeholder="写清执行步骤、约束与验收标准…"
                    className="ui-input !h-auto py-2 leading-relaxed resize-y block"
                  />
                </label>

                {/* Reusable Template */}
                <label className="block space-y-1 text-[12px]">
                  <span className="text-[var(--text-secondary)]">输出模板（可选，Markdown / 结构骨架）</span>
                  <textarea
                    value={draft.template}
                    onChange={(e) => setDraft((d) => ({ ...d, template: e.target.value }))}
                    rows={6}
                    spellCheck={false}
                    placeholder="## 结论&#10;- ...&#10;&#10;## 下一步"
                    className="ui-input !h-auto py-2 font-mono-num text-[12px] leading-relaxed resize-y block"
                  />
                </label>

                {/* Footer save bar */}
                <div className="pt-2 flex items-center justify-between gap-3">
                  <div className="min-w-0 text-[12px]">
                    {error && <span className="text-[var(--danger)]">{error}</span>}
                    {!error && notice && <span className="text-[var(--accent)]">{notice}</span>}
                  </div>
                  <button
                    type="button"
                    disabled={saving || !draft.name.trim() || !draft.slug.trim() || !draft.prompt.trim()}
                    onClick={() => void saveDraft()}
                    className="ui-btn-primary !h-8 !px-4"
                  >
                    {saving ? "保存中…" : "保存技能包"}
                  </button>
                </div>
              </section>
            ) : (
              <div className="py-16 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-center space-y-2 text-[var(--text-muted)]">
                <PlugIcon className="w-6 h-6 mx-auto" />
                <p className="text-[13px]">选择一个技能包查看详情，或点击左侧「新建」创建可复用流程。</p>
              </div>
            )}
          </div>
        ) : (
          <div className="max-w-[1120px] mx-auto">
            <McpDebugView />
          </div>
        )}
      </div>

      {packDialogOpen && (
        <TemplatePackDialog
          onClose={() => setPackDialogOpen(false)}
          onImported={() => void loadAll()}
        />
      )}
    </div>
  );
}
