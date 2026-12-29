import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { ControlLog } from "../../shared/agent/activity";
import { formatM } from "../../shared/format";
import { FolderOpenIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { ControlAuditEntry, ControlSafetyTier, CrudAction, DomainPermissionsMatrix, PermDecision, PermissionDomain } from "../../shared/types";
import { IconButton } from "../../shared/ui";
import { Choice, MenuButton } from "../../shared/menu";
import { ACTIONS } from "./actions";
import { Group, inUnit, Note, NumberField, Panel, Row, TextField, Toggle, type Preset } from "./fields";
import { useBotsTalk, useControl, usePermissions, type Config } from "./stored";

const TIERS: readonly { id: ControlSafetyTier; label: string }[] = [
  { id: "guarded_auto", label: "直接做" },
  { id: "confirm_every", label: "每步先问我" },
  { id: "dry_run", label: "画在屏幕上教我做" },
];

const DOLLARS: readonly Preset[] = [{ value: 0, label: "不限" }, ...inUnit("美元", [0.5, 1, 5])];
const TOKENS: readonly Preset[] = [
  { value: 0, label: "不限" },
  { value: 50_000, label: "5 万" },
  { value: 200_000, label: "20 万" },
  { value: 1_000_000, label: "100 万" },
];

const UNPRICED = "没设单价的模型，按每百万 token 输入 3 美元、输出 15 美元粗算";

/** Working the desktop: how far it goes alone, and what it did. */
function DesktopControl() {
  const { control: c, error, update } = useControl();
  const [log, setLog] = useState<ControlAuditEntry[]>([]);
  useEffect(() => {
    api.listControlAuditLogs(undefined, undefined, 25).then(setLog).catch(() => {});
  }, []);
  if (!c) return error ? <Note>{error}</Note> : null;
  return (
    <Group title="操控桌面" value={error || TIERS.find((t) => t.id === c.safety_tier)?.label} tone={error ? "danger" : "muted"}>
      {error && <Note>{error}</Note>}
      <Row title="怎么执行" desc="连按两次 Esc 随时停下">
        <Choice label="操控桌面怎么执行" value={c.safety_tier} options={TIERS} onChange={(safety_tier) => void update({ safety_tier })} />
      </Row>
      <Row title="一次最多几步">
        <NumberField label="一次最多几步" min={1} max={500} step={5} value={c.max_steps_per_task} onCommit={(n) => void update({ max_steps_per_task: Math.round(n) })} unit="步" presets={inUnit("步", [15, 30, 60, 100])} />
      </Row>
      <Row title="一次最多花多少" desc={UNPRICED}>
        <NumberField label="一次最多花多少美元" min={0} max={100} step={0.1} value={c.max_cost_usd_per_task} onCommit={(n) => void update({ max_cost_usd_per_task: n })} unit="美元" none="不限" presets={DOLLARS} />
      </Row>
      <Toggle label="操作时的轻微音效" checked={c.sounds} onChange={(sounds) => void update({ sounds })} />
      <Row title="最近做过的" state={log.length === 0 && "还没有操控过桌面"} />
      {log.length > 0 && (
        <div className="ui-block !pt-0 max-h-[240px] overflow-y-auto glass-scroll">
          <ControlLog rows={log} />
        </div>
      )}
    </Group>
  );
}

const DOMAINS: { id: PermissionDomain; label: string; actions?: Partial<Record<CrudAction, string>> }[] = [
  { id: "calendar_local", label: "本机日历" },
  { id: "calendar_google", label: "Google 日历" },
  { id: "calendar_outlook", label: "Outlook 日历" },
  { id: "calendar_icloud", label: "iCloud 日历" },
  { id: "todo_local", label: "本机待办和提醒" },
  { id: "todo_google", label: "Google Tasks" },
  { id: "todo_outlook", label: "Outlook 待办" },
  { id: "todo_icloud", label: "iCloud 提醒事项" },
  { id: "life", label: "习惯和倒数日" },
  { id: "memory", label: "记忆本和项目记忆" },
  { id: "knowledge", label: "知识库" },
  { id: "routines", label: "例行任务和成品" },
  { id: "browser", label: "内置浏览器", actions: { read: "读网页", create: "点击和填写", update: "下载和剪藏", delete: "关标签页" } },
];

const DECISIONS: readonly { id: PermDecision; label: string }[] = [
  { id: "allow", label: "允许" },
  { id: "ask", label: "先问我" },
  { id: "deny", label: "不许" },
];

const DEFAULTS: DomainPermissionsMatrix = {
  calendar_local: { read: "allow", create: "allow", update: "ask", delete: "ask" },
  calendar_google: { read: "allow", create: "ask", update: "ask", delete: "ask" },
  calendar_outlook: { read: "allow", create: "ask", update: "ask", delete: "ask" },
  calendar_icloud: { read: "allow", create: "ask", update: "ask", delete: "ask" },
  todo_local: { read: "allow", create: "allow", update: "ask", delete: "ask" },
  todo_google: { read: "allow", create: "ask", update: "ask", delete: "ask" },
  todo_outlook: { read: "allow", create: "ask", update: "ask", delete: "ask" },
  todo_icloud: { read: "allow", create: "ask", update: "ask", delete: "ask" },
  life: { read: "allow", create: "allow", update: "ask", delete: "ask" },
  memory: { read: "allow", create: "allow", update: "ask", delete: "ask" },
  knowledge: { read: "allow", create: "ask", update: "ask", delete: "deny" },
  routines: { read: "allow", create: "ask", update: "ask", delete: "ask" },
  browser: { read: "allow", create: "ask", update: "ask", delete: "ask" },
};

const GRID = "grid grid-cols-[minmax(0,1fr)_repeat(4,104px)] items-center";
const CELL = "h-9 w-full rounded-md text-ui cursor-pointer hover:bg-[var(--bg-subtle)] aria-expanded:bg-[var(--bg-subtle)]";

/** Who may do what, for everything but files and commands: those follow the mode of the conversation. What differs
 *  from the defaults is told by its colour; the name of a column changes the whole column. */
function Permissions({ onOpenMcp }: { onOpenMcp: () => void }) {
  const { value: matrix, error, update } = usePermissions();
  if (!matrix) return error ? <Note>{error}</Note> : null;
  const set = (domains: PermissionDomain[], action: CrudAction, decision: PermDecision) =>
    void update((now) => ({ ...now, ...Object.fromEntries(domains.map((d) => [d, { ...now[d], [action]: decision }])) }));
  const isDefault = (d: PermissionDomain, a: CrudAction) => matrix[d][a] === DEFAULTS[d][a];
  const changed = DOMAINS.flatMap((d) => ACTIONS.filter((a) => !isDefault(d.id, a.id))).length;
  return (
    <Group
      title="能动哪些东西"
      value={error || (changed > 0 ? `改过 ${changed} 处` : "看的不用问，修改和删除先问你")}
      tone={error ? "danger" : "muted"}
      actions={
        changed > 0 && (
          <button type="button" onClick={() => void update(() => DEFAULTS)} className="ui-link text-ui">
            恢复默认
          </button>
        )
      }
    >
      {error && <Note>{error}</Note>}
      <div className="ui-block !pt-0">
        <div className={GRID}>
          <span />
          {ACTIONS.map((a) => (
            <MenuButton
              key={a.id}
              label={`所有来源的${a.label}`}
              className={`${CELL} text-[var(--text-muted)] hover:text-[var(--text-primary)]`}
              items={DECISIONS.map((x) => ({
                label: `全部${x.label}`,
                checked: DOMAINS.every((d) => matrix[d.id][a.id] === x.id),
                onPick: () =>
                  set(
                    DOMAINS.map((d) => d.id),
                    a.id,
                    x.id
                  ),
              }))}
            >
              {a.label}
            </MenuButton>
          ))}
        </div>
        {DOMAINS.map((d) => (
          <div key={d.id} className={GRID}>
            <span className="truncate">{d.label}</span>
            {ACTIONS.map((a) => {
              const now = matrix[d.id][a.id];
              const says = DECISIONS.find((x) => x.id === now)!.label;
              return (
                <MenuButton
                  key={a.id}
                  label={`${d.label}，${d.actions?.[a.id] ?? a.label}：${says}`}
                  className={`${CELL} ${isDefault(d.id, a.id) ? (now === "allow" ? "" : "text-[var(--text-muted)]") : "text-[var(--accent-text)]"}`}
                  items={DECISIONS.map((x) => ({ label: x.label, checked: x.id === now, onPick: () => set([d.id], a.id, x.id) }))}
                >
                  {says}
                </MenuButton>
              );
            })}
          </div>
        ))}
      </div>
      <Row title="文件和命令" state="看对话里选的权限；Bot 的上限更严时，按更严的来" />
      <Row title="MCP 工具" state="每个工具单独定">
        <button type="button" onClick={onOpenMcp} className="ui-link text-ui">
          去 MCP 页
        </button>
      </Row>
    </Group>
  );
}

const EVERY: readonly Preset[] = [
  { value: 30, label: "30 分钟" },
  { value: 60, label: "1 小时" },
  { value: 120, label: "2 小时" },
  { value: 240, label: "4 小时" },
];

/** Whether the bots speak up while nothing goes on. */
function BotsTalk() {
  const { value: talk, error, update } = useBotsTalk();
  if (!talk) return error ? <Note>{error}</Note> : null;
  return (
    <>
      <Toggle
        label="Bots 空闲时主动开口"
        desc="隔一阵用轻量模型看看最近的群聊、对话和待办，有值得说的才来找你或找别的 Bot。你离开电脑时不看"
        checked={talk.on}
        onChange={(on) => void update((now) => ({ ...now, on }))}
      />
      {talk.on && (
        <>
          <Row title="多久看一次">
            <NumberField label="多久看一次" min={15} max={1440} step={15} value={talk.every_minutes} onCommit={(n) => void update((now) => ({ ...now, every_minutes: Math.round(n) }))} unit="分钟" presets={EVERY} />
          </Row>
          <Row title="一天最多开口几次">
            <NumberField label="一天最多开口几次" min={1} max={50} step={1} value={talk.per_day} onCommit={(n) => void update((now) => ({ ...now, per_day: Math.round(n) }))} unit="次" presets={inUnit("次", [2, 5, 10])} />
          </Row>
        </>
      )}
      {error && <Note>{error}</Note>}
    </>
  );
}

export function AgentsSection({ config: { cfg, update }, onOpenMcp }: { config: Config; onOpenMcp: () => void }) {
  const [tokens, dollars] = [cfg.agent_max_tokens_per_run, cfg.agent_max_cost_usd_per_run];
  const pickWorkspace = async () => {
    const picked = await openDialog({ directory: true, multiple: false, defaultPath: cfg.agent_workspace || undefined, title: "选择工作区" });
    if (typeof picked === "string") void update({ agent_workspace: picked });
  };
  return (
    <>
      <Panel>
        <Row title="工作区" desc="Auto 权限下，这里面的修改和命令直接执行，外面的先问你。根目录的 AGENTS.md 每次都会读">
          <TextField label="工作区文件夹" code value={cfg.agent_workspace} placeholder="D:\Work\Agent" onCommit={(agent_workspace) => void update({ agent_workspace })} className="!w-[300px]" />
          <IconButton label="选择文件夹" onClick={() => void pickWorkspace()}>
            <FolderOpenIcon />
          </IconButton>
        </Row>
        <Toggle
          label="同时跑的 Agent 各用各的副本"
          desc="在独立的 Git worktree 里改，做完合并回来；有冲突就留在单独的分支"
          checked={cfg.agent_worktree_isolation}
          onChange={(agent_worktree_isolation) => void update({ agent_worktree_isolation })}
        />
        <Toggle
          label="同一个问题再出现时直接处理"
          desc="看屏幕时第二次见到同一个本机故障，就交给 Agent，修改和命令仍先问你"
          checked={cfg.auto_agent_on_repeat}
          onChange={(auto_agent_on_repeat) => void update({ auto_agent_on_repeat })}
        />
      </Panel>

      <Panel>
        <BotsTalk />
      </Panel>

      <Panel>
        <Group title="一次任务的上限" value={[tokens > 0 && `${formatM(tokens)} token`, dollars > 0 && `${dollars} 美元`].filter(Boolean).join(" · ") || "不限"}>
          <Row title="Token" desc="到了会存好进度停下。单独指定某一次：在消息前加 /budget 50k">
            <NumberField label="一次任务的 token 上限" min={0} step={10000} value={tokens} onCommit={(n) => void update({ agent_max_tokens_per_run: Math.round(n) })} none="不限" presets={TOKENS} />
          </Row>
          <Row title="花费" desc={`到了会存好进度停下。单独指定某一次：/budget $0.5。${UNPRICED}`}>
            <NumberField
              label="一次任务的花费上限，美元"
              min={0}
              max={1000}
              step={0.1}
              value={dollars}
              onCommit={(agent_max_cost_usd_per_run) => void update({ agent_max_cost_usd_per_run })}
              unit="美元"
              none="不限"
              presets={DOLLARS}
            />
          </Row>
        </Group>

        <Permissions onOpenMcp={onOpenMcp} />
        <DesktopControl />
      </Panel>
    </>
  );
}
