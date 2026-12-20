import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { CustomSelect } from "../../shared/CustomSelect";
import { formatM, formatWhen } from "../../shared/format";
import { ChevronRightIcon, RefreshIcon, TrashIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type {
  CalendarSettings,
  KnowledgeSource,
  KnowledgeView,
  McpServerView,
  McpToolRule,
  McpToolView,
  SyncAccountView,
  SyncProvider,
} from "../../shared/types";
import { Group, Row, Switch } from "./settingsUi";

const DOCUMENT_EXTENSIONS = ["pdf", "docx", "pptx", "xlsx", "md", "txt", "html", "csv", "json", "log"];

function sourceStatus(source: KnowledgeSource, view: KnowledgeView): string {
  const progress = view.progress?.source_id === source.id ? view.progress : null;
  if (progress) return `正在读取 ${progress.done + 1} / ${progress.total}`;
  if (!source.indexed_at) return source.error ? "" : "等待读取";
  const parts = [`${source.docs} 个文档`];
  if (source.without_text > 0) parts.push(`${source.without_text} 个读不出文字`);
  if (source.note) parts.push(source.note);
  parts.push(`${formatWhen(source.indexed_at)}更新`);
  return parts.join(" · ");
}

/** Folders and files Glimpse can look things up in. */
export function KnowledgeGroup() {
  const [view, setView] = useState<KnowledgeView>({ sources: [], progress: null });
  const [error, setError] = useState("");

  useEffect(() => {
    api.knowledgeView().then(setView).catch((e) => setError(String(e)));
    const un = api.onKnowledge(setView);
    return () => {
      un.then((fn) => fn());
    };
  }, []);

  const apply = (change: Promise<KnowledgeView>) => {
    setError("");
    change.then(setView).catch((e) => setError(String(e)));
  };

  const add = async (directory: boolean) => {
    const picked = await openDialog({
      directory,
      multiple: true,
      title: directory ? "选择要加入知识库的文件夹" : "选择要加入知识库的文件",
      filters: directory ? undefined : [{ name: "文档", extensions: DOCUMENT_EXTENSIONS }],
    });
    if (picked && picked.length > 0) apply(api.addKnowledgeSources(picked));
  };

  return (
    <Group
      title="知识库"
      aside={
        view.sources.length > 0 && (
          <button
            type="button"
            title="现在检查新增和改动的文件"
            disabled={view.progress !== null}
            onClick={() => api.refreshKnowledge()}
            className="ui-icon-btn !w-6 !h-6 disabled:opacity-40"
          >
            <RefreshIcon className="w-3 h-3" />
          </button>
        )
      }
    >
      {view.sources.map((source) => {
        const name = source.path.split("\\").filter(Boolean).pop() ?? source.path;
        const status = sourceStatus(source, view);
        return (
          <Row
            key={source.id}
            title={name}
            desc={
              <>
                <span className="block truncate font-mono-num" title={source.path}>
                  {source.path}
                </span>
                {status && <span className="block">{status}</span>}
                {source.error && (
                  <span className="block text-[var(--danger)]">
                    {source.error}
                    {source.docs > 0 && "，之前读到的内容仍能查到"}
                  </span>
                )}
              </>
            }
          >
            <button
              type="button"
              title="移出知识库，文件本身不受影响"
              data-tone="danger"
              onClick={() => apply(api.removeKnowledgeSource(source.id))}
              className="ui-icon-btn"
            >
              <TrashIcon className="w-3.5 h-3.5" />
            </button>
          </Row>
        );
      })}
      <div className="ui-block space-y-2">
        {view.sources.length === 0 && (
          <p className="ui-label">
            加入放笔记、合同、论文的文件夹，聊天时就能问里面的内容。支持 PDF、Word、Excel、PPT、Markdown 和文本；索引只存在本机，回答时用到的片段会发给模型。
          </p>
        )}
        <div className="flex items-center gap-1.5">
          <button type="button" onClick={() => add(true)} className="h-7 px-3 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer">
            添加文件夹
          </button>
          <button type="button" onClick={() => add(false)} className="h-7 px-3 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer">
            添加文件
          </button>
          {error && <span className="min-w-0 text-[11px] text-[var(--danger)]">{error}</span>}
        </div>
      </div>
    </Group>
  );
}

const ALERT_OPTIONS = [
  { value: "-1", label: "不提醒" },
  { value: "0", label: "准时" },
  { value: "5", label: "5 分钟" },
  { value: "10", label: "10 分钟" },
  { value: "15", label: "15 分钟" },
  { value: "30", label: "30 分钟" },
  { value: "60", label: "1 小时" },
];

/** Calendars kept elsewhere that show next to the user's own events, and when events are announced. */
function CalendarGroup() {
  const [settings, setSettings] = useState<CalendarSettings | null>(null);
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    api.calendarSettings().then(setSettings).catch((e) => setError(String(e)));
  }, []);

  const apply = async (change: Promise<CalendarSettings>): Promise<boolean> => {
    setError("");
    setBusy(true);
    try {
      setSettings(await change);
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const add = async () => {
    if (!(await apply(api.addCalendarFeed(url.trim(), name.trim())))) return;
    setUrl("");
    setName("");
  };

  if (!settings) return error ? <p className="text-[11px] text-[var(--danger)]">{error}</p> : null;
  return (
    <Group
      title="日历"
      aside={
        settings.feeds.length > 0 && (
          <button
            type="button"
            title="现在更新订阅的日历"
            disabled={busy}
            onClick={() => void apply(api.refreshCalendarFeeds())}
            className="ui-icon-btn !w-6 !h-6 disabled:opacity-40"
          >
            <RefreshIcon className="w-3 h-3" />
          </button>
        )
      }
    >
      <Row title="日程开始前提醒">
        <CustomSelect
          ariaLabel="日程开始前多久提醒"
          value={String(settings.alert_minutes)}
          options={ALERT_OPTIONS}
          onChange={(v) => void apply(api.setCalendarAlert(Number(v)))}
          className="!w-[104px]"
        />
      </Row>
      {settings.feeds.map((feed) => (
        <Row
          key={feed.id}
          title={feed.name}
          desc={
            <>
              <span className="block truncate">
                {[feed.host, feed.checked_at > 0 && `${formatWhen(feed.checked_at)}更新`].filter(Boolean).join(" · ")}
              </span>
              {feed.error && <span className="block text-[var(--danger)]">{feed.error}</span>}
            </>
          }
        >
          <button
            type="button"
            title="取消订阅"
            data-tone="danger"
            disabled={busy}
            onClick={() => void apply(api.removeCalendarFeed(feed.id))}
            className="ui-icon-btn"
          >
            <TrashIcon className="w-3.5 h-3.5" />
          </button>
        </Row>
      ))}
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void add();
        }}
        className="ui-block space-y-2"
      >
        {settings.feeds.length === 0 && (
          <p className="ui-label">
            粘贴日历的 iCal 订阅地址，日程就会一起显示、提前叫你，每 30 分钟更新一次。地址在这里找：Google 日历的「设置 → 集成日历 → iCal
            格式的私密地址」，Outlook 的「设置 → 共享日历 → 发布日历 → ICS」，iCloud 的「共享日历 → 公开日历」。
          </p>
        )}
        <div className="flex items-center gap-1.5">
          <input
            aria-label="日历订阅地址"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder="https:// 或 webcal:// 地址"
            className="ui-input flex-1 min-w-0"
          />
          <input
            aria-label="日历名称"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="名称"
            className="ui-input !w-[84px] shrink-0"
          />
          <button type="submit" disabled={busy || !url.trim()} className="ui-btn-primary shrink-0">
            订阅
          </button>
        </div>
        {error && <p className="text-[11px] text-[var(--danger)]">{error}</p>}
      </form>
    </Group>
  );
}

const RULE_OPTIONS: { value: McpToolRule; label: string }[] = [
  { value: "ask", label: "询问" },
  { value: "allow", label: "直接执行" },
  { value: "off", label: "停用" },
];

function ToolRule({ tool, onChange }: { tool: McpToolView; onChange: (rule: McpToolRule) => void }) {
  return (
    <li className="flex items-center justify-between gap-3 py-1">
      <div className="min-w-0">
        <div className="truncate font-mono-num text-[11px] text-[var(--text-primary)]" title={tool.name}>
          {tool.name}
        </div>
        <div className="ui-row-desc truncate" title={tool.description}>
          {[tool.read_only && "只读", tool.description].filter(Boolean).join(" · ")}
        </div>
      </div>
      <CustomSelect
        ariaLabel={`${tool.name} 的调用方式`}
        value={tool.rule}
        options={RULE_OPTIONS}
        onChange={(rule) => onChange(rule as McpToolRule)}
        className="!w-[92px] shrink-0"
      />
    </li>
  );
}

function McpServer({
  server,
  apply,
}: {
  server: McpServerView;
  apply: (change: Promise<McpServerView[]>) => Promise<void>;
}) {
  const [open, setOpen] = useState(false);
  const [restarting, setRestarting] = useState(false);
  const [removal, setRemoval] = useState<"asked" | "running" | null>(null);
  // Stopping a server takes seconds; the switch moves with the click.
  const [wanted, setWanted] = useState<boolean | null>(null);

  const on = server.enabled && wanted !== false;
  const starting = on && (server.starting || restarting);
  const tools = on ? server.tools : [];
  const error = starting ? null : server.error;
  const known = `${tools.length} 个工具 · 约 ${formatM(server.tokens)} token`;

  const toggle = async (next: boolean) => {
    setWanted(next);
    await apply(api.setMcpServerEnabled(server.name, next));
    setWanted(null);
  };

  const restart = async () => {
    setRestarting(true);
    // Why it did not come up is part of the server's view.
    await apply(api.restartMcpServer(server.name).catch(() => api.mcpServers()));
    setRestarting(false);
  };

  const remove = async () => {
    setRemoval("running");
    await apply(api.removeMcpServer(server.name));
    setRemoval(null);
  };

  return (
    <div className="ui-block !p-0">
      <Row
        title={server.name}
        desc={
          <>
            {server.command && (
              <span
                className="block truncate font-mono-num"
                title={[server.command, server.env.length > 0 && `环境变量：${server.env.join("、")}`].filter(Boolean).join("\n")}
              >
                {server.command}
              </span>
            )}
            {tools.length > 0 ? (
              <button
                type="button"
                aria-expanded={open}
                onClick={() => setOpen((v) => !v)}
                className="flex items-center gap-0.5 hover:text-[var(--text-primary)] cursor-pointer"
              >
                {starting ? `启动中 · ${known}` : known}
                <ChevronRightIcon className={`w-3 h-3 shrink-0 transition-transform ${open ? "rotate-90" : ""}`} />
              </button>
            ) : (
              <span className="block">{!on ? "已停用" : starting ? "启动中" : error ? "" : "没有提供工具"}</span>
            )}
            {starting && server.progress && (
              <span className="block truncate font-mono-num" title={server.progress}>
                {server.progress}
              </span>
            )}
          </>
        }
      >
        <div className="flex items-center gap-1">
          <Switch label={`启用 ${server.name}`} checked={wanted ?? server.enabled} onChange={toggle} />
          <button
            type="button"
            title="重新启动"
            disabled={!on || starting}
            onClick={restart}
            className="ui-icon-btn ml-1 disabled:opacity-40"
          >
            <RefreshIcon className={`w-3.5 h-3.5 ${starting ? "animate-spin" : ""}`} />
          </button>
          <button
            type="button"
            title="删除"
            data-tone="danger"
            disabled={removal === "running"}
            onClick={() => setRemoval((v) => (v ? null : "asked"))}
            className="ui-icon-btn"
          >
            <TrashIcon className="w-3.5 h-3.5" />
          </button>
        </div>
      </Row>
      {removal && (
        <div className="flex items-center gap-3 px-3 pb-2.5 text-[11.5px]">
          <span className="text-[var(--text-secondary)]">启动命令和保存的密钥会一起删除</span>
          {removal === "running" ? (
            <span className="text-[var(--text-muted)]">正在删除</span>
          ) : (
            <>
              <button type="button" onClick={remove} className="text-[var(--danger)] hover:underline cursor-pointer">
                确认删除
              </button>
              <button
                type="button"
                onClick={() => setRemoval(null)}
                className="text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
              >
                不删
              </button>
            </>
          )}
        </div>
      )}
      {error && (
        <p className="mx-3 mb-2.5 max-h-24 overflow-y-auto glass-scroll whitespace-pre-wrap break-words text-[10.5px] leading-[1.45] text-[var(--danger)]">
          {error}
        </p>
      )}
      {open && tools.length > 0 && (
        <ul className="max-h-72 overflow-y-auto glass-scroll px-3 pb-2">
          {tools.map((tool) => (
            <ToolRule
              key={tool.name}
              tool={tool}
              onChange={(rule) => void apply(api.setMcpToolRule(server.name, tool.name, rule))}
            />
          ))}
        </ul>
      )}
    </div>
  );
}

/** Programs that lend the model their tools over MCP. */
function McpGroup() {
  const [servers, setServers] = useState<McpServerView[] | null>(null);
  const [text, setText] = useState("");
  const [adding, setAdding] = useState(false);
  const [remote, setRemote] = useState<string[]>([]);
  const [error, setError] = useState("");

  useEffect(() => {
    api.mcpServers().then(setServers).catch((e) => setError(String(e)));
    const un = api.onMcp(setServers);
    return () => {
      un.then((fn) => fn());
    };
  }, []);

  // A start sends no news until it ends; while one runs, its progress is read every second.
  const anyStarting = servers?.some((s) => s.enabled && s.starting) ?? false;
  useEffect(() => {
    if (!anyStarting) return;
    const id = window.setInterval(() => api.mcpServers().then(setServers).catch(() => {}), 1000);
    return () => window.clearInterval(id);
  }, [anyStarting]);

  const apply = (change: Promise<McpServerView[]>) => {
    setError("");
    return change.then(setServers).catch((e) => setError(String(e)));
  };

  const add = async () => {
    setError("");
    setRemote([]);
    setAdding(true);
    try {
      const skipped = await api.addMcpServers(text);
      setRemote(skipped);
      // The addresses of remote servers are in the pasted text.
      if (skipped.length === 0) setText("");
    } catch (e) {
      setError(String(e));
    } finally {
      setAdding(false);
    }
  };

  if (!servers) return error ? <p className="text-[11px] text-[var(--danger)]">{error}</p> : null;
  return (
    <Group title="外部工具（MCP）">
      {servers.map((server) => (
        <McpServer key={server.name} server={server} apply={apply} />
      ))}
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void add();
        }}
        className="ui-block space-y-2"
      >
        <textarea
          aria-label="MCP 服务的 JSON 配置或启动命令"
          value={text}
          onChange={(e) => setText(e.target.value)}
          rows={Math.min(10, Math.max(2, text.split("\n").length))}
          spellCheck={false}
          placeholder="npx -y @modelcontextprotocol/server-filesystem D:\Notes"
          className="ui-input block font-mono-num glass-scroll"
        />
        <div className="flex items-start gap-3">
          {(servers.length === 0 || text.trim()) && (
            <p className="ui-label min-w-0">
              粘贴服务说明里的 JSON 配置，或一行启动命令。服务会作为程序在这台电脑上运行，只接入你信任的来源。
            </p>
          )}
          <button type="submit" disabled={adding || !text.trim()} className="ui-btn-primary shrink-0 ml-auto">
            接入
          </button>
        </div>
        {remote.length > 0 && (
          <p className="text-[11px] text-[var(--text-secondary)]">
            {remote.join("、")} 是远程服务，可以用 <span className="font-mono-num">{"npx -y mcp-remote <地址>"}</span> 接入。
          </p>
        )}
        {error && <p className="whitespace-pre-wrap break-words text-[11px] text-[var(--danger)]">{error}</p>}
      </form>
    </Group>
  );
}

const TARGET_SOURCE_OPTIONS = [
  { value: "local", label: "本地（默认）" },
  { value: "google", label: "Google" },
  { value: "outlook", label: "Outlook" },
  { value: "icloud", label: "iCloud" },
];

const PROVIDER_BADGE: Record<SyncProvider, string> = {
  google: "Google Calendar + Tasks",
  outlook: "Outlook / M365 Calendar + To Do",
  icloud: "Apple iCloud / CalDAV",
};

function SyncAccountsGroup() {
  const [accounts, setAccounts] = useState<SyncAccountView[]>([]);
  const [defCal, setDefCal] = useState("local");
  const [defTodo, setDefTodo] = useState("local");
  const [tab, setTab] = useState<SyncProvider>("google");
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [appleId, setAppleId] = useState("");
  const [appPassword, setAppPassword] = useState("");
  const [caldavUrl, setCaldavUrl] = useState("");
  const [label, setLabel] = useState("");
  const [busy, setBusy] = useState(false);
  const [syncingId, setSyncingId] = useState<string | null>(null);
  const [msg, setMsg] = useState<{ tone: "ok" | "err"; text: string } | null>(null);

  const loadAll = async () => {
    try {
      const [accs, targets] = await Promise.all([
        api.listSyncAccounts(),
        api.getDefaultSyncTargets(),
      ]);
      setAccounts(accs);
      setDefCal(targets[0] || "local");
      setDefTodo(targets[1] || "local");
    } catch {
      // ignore preview
    }
  };

  useEffect(() => {
    void loadAll();
    const un = api.onCalendarUpdated(() => {
      void loadAll();
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  const handleTargetsChange = async (nextCal: string, nextTodo: string) => {
    setDefCal(nextCal);
    setDefTodo(nextTodo);
    try {
      const saved = await api.setDefaultSyncTargets(nextCal, nextTodo);
      setDefCal(saved[0]);
      setDefTodo(saved[1]);
      setMsg({ tone: "ok", text: "默认写入目标已保存" });
    } catch (e) {
      setMsg({ tone: "err", text: String(e) });
    }
  };

  const handleConnect = async (e: React.FormEvent) => {
    e.preventDefault();
    setMsg(null);
    setBusy(true);
    try {
      if (tab === "icloud") {
        await api.connectIcloudAccount(
          appleId.trim(),
          appPassword.trim(),
          caldavUrl.trim() || undefined,
          label.trim() || undefined,
        );
        setAppPassword("");
      } else {
        await api.startOAuthConnect(
          tab,
          clientId.trim(),
          clientSecret.trim() || undefined,
          label.trim() || undefined,
        );
      }
      await loadAll();
      setMsg({ tone: "ok", text: `已连接 ${PROVIDER_BADGE[tab]} 并完成首次同步` });
    } catch (err) {
      setMsg({ tone: "err", text: String(err) });
    } finally {
      setBusy(false);
    }
  };

  const toggleSelection = async (acc: SyncAccountView, kind: "calendar" | "tasks", colId: string, on: boolean) => {
    const nextCals =
      kind === "calendar"
        ? on
          ? [...new Set([...acc.selected_calendar_ids, colId])]
          : acc.selected_calendar_ids.filter((id) => id !== colId)
        : acc.selected_calendar_ids;
    const nextTasks =
      kind === "tasks"
        ? on
          ? [...new Set([...acc.selected_task_list_ids, colId])]
          : acc.selected_task_list_ids.filter((id) => id !== colId)
        : acc.selected_task_list_ids;
    setSyncingId(acc.id);
    try {
      const updated = await api.updateSyncSelections(acc.id, nextCals, nextTasks);
      setAccounts((prev) => prev.map((a) => (a.id === updated.id ? updated : a)));
    } catch (err) {
      setMsg({ tone: "err", text: String(err) });
    } finally {
      setSyncingId(null);
    }
  };

  const syncNow = async (accId: string) => {
    setSyncingId(accId);
    setMsg(null);
    try {
      const updated = await api.syncExternalAccount(accId);
      setAccounts((prev) => prev.map((a) => (a.id === updated.id ? updated : a)));
      setMsg({ tone: "ok", text: `${updated.label} 同步完成` });
    } catch (err) {
      await loadAll();
      setMsg({ tone: "err", text: String(err) });
    } finally {
      setSyncingId(null);
    }
  };

  const syncAll = async () => {
    setBusy(true);
    setMsg(null);
    try {
      const list = await api.syncAllExternalAccounts();
      setAccounts(list);
      setMsg({ tone: "ok", text: "已同步全部外部账户" });
    } catch (err) {
      setMsg({ tone: "err", text: String(err) });
    } finally {
      setBusy(false);
    }
  };

  const disconnect = async (accId: string, name: string) => {
    await api.disconnectSyncAccount(accId);
    await loadAll();
    setMsg({ tone: "ok", text: `已断开并清理「${name}」同步缓存` });
  };

  return (
    <Group
      title="双向日历与待办连接器（Google / Outlook / iCloud）"
      aside={
        accounts.length > 0 && (
          <button
            type="button"
            disabled={busy}
            onClick={() => void syncAll()}
            className="px-2 py-1 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] hover:bg-[var(--bg-subtle)] text-[11px] text-[var(--text-secondary)] flex items-center gap-1 cursor-pointer disabled:opacity-45"
          >
            <RefreshIcon className={`w-3 h-3 ${busy ? "animate-spin" : ""}`} />
            <span>全部同步</span>
          </button>
        )
      }
    >
      <Row title="Agent 默认日历写入目标" desc="当对话或例行任务未指定来源时使用的目标日历">
        <CustomSelect
          ariaLabel="默认日历写入目标"
          value={defCal}
          options={TARGET_SOURCE_OPTIONS}
          onChange={(v) => void handleTargetsChange(v, defTodo)}
          className="!w-[140px]"
        />
      </Row>
      <Row title="Agent 默认待办写入目标" desc="当对话或例行任务未指定来源时使用的待办列表">
        <CustomSelect
          ariaLabel="默认待办写入目标"
          value={defTodo}
          options={TARGET_SOURCE_OPTIONS}
          onChange={(v) => void handleTargetsChange(defCal, v)}
          className="!w-[140px]"
        />
      </Row>

      {accounts.map((acc) => {
        const calendars = acc.collections.filter((c) => c.kind === "calendar");
        const taskLists = acc.collections.filter((c) => c.kind === "tasks");
        const isSyncing = syncingId === acc.id || acc.sync_status === "syncing";
        return (
          <div key={acc.id} className="px-4 py-3 border-t border-[var(--border-hairline)] space-y-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="min-w-0">
                <div className="flex items-center gap-2">
                  <span className="text-[12.5px] font-medium text-[var(--text-primary)]">{acc.label}</span>
                  <span className="px-1.5 py-0.5 rounded border border-[var(--border-hairline)] text-[10px] text-[var(--text-muted)]">
                    {PROVIDER_BADGE[acc.provider]}
                  </span>
                </div>
                <div className="text-[11px] text-[var(--text-muted)] mt-0.5">
                  状态：
                  {acc.sync_status === "ok"
                    ? "已同步"
                    : acc.sync_status === "offline"
                    ? "离线（自动重试）"
                    : acc.sync_status === "error"
                    ? "同步受阻"
                    : acc.sync_status === "syncing"
                    ? "同步中…"
                    : "待同步"}
                  {acc.last_synced_at ? ` · ${formatWhen(acc.last_synced_at)}更新` : ""}
                </div>
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  disabled={isSyncing}
                  onClick={() => void syncNow(acc.id)}
                  className="px-2.5 py-1 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] hover:bg-[var(--bg-subtle)] text-[11px] text-[var(--text-secondary)] cursor-pointer disabled:opacity-45"
                >
                  {isSyncing ? "同步中…" : "立即同步"}
                </button>
                <button
                  type="button"
                  title="断开并清理缓存"
                  onClick={() => void disconnect(acc.id, acc.label)}
                  className="ui-icon-btn !w-7 !h-7"
                  data-tone="danger"
                >
                  <TrashIcon className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>

            {acc.last_error && (
              <div className="rounded-[6px] border border-[var(--danger)]/40 bg-[var(--danger)]/10 px-2.5 py-1.5 text-[11px] text-[var(--danger)] flex items-center justify-between gap-2">
                <span className="break-words">{acc.last_error}</span>
                <button
                  type="button"
                  onClick={() => void syncNow(acc.id)}
                  className="shrink-0 underline cursor-pointer"
                >
                  重试
                </button>
              </div>
            )}

            {!acc.vtodo_supported && acc.vtodo_note && (
              <div className="rounded-[6px] border border-[#d97706]/40 bg-[#d97706]/10 px-2.5 py-1.5 text-[11px] text-[#f59e0b]">
                {acc.vtodo_note}
              </div>
            )}

            {(calendars.length > 0 || taskLists.length > 0) && (
              <div className="grid grid-cols-1 md:grid-cols-2 gap-3 pt-1">
                {calendars.length > 0 && (
                  <div className="rounded-[8px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] p-2.5 space-y-1.5">
                    <div className="text-[10.5px] font-medium text-[var(--text-secondary)]">同步的日历</div>
                    {calendars.map((c) => {
                      const active =
                        acc.selected_calendar_ids.length === 0
                          ? calendars[0]?.id === c.id
                          : acc.selected_calendar_ids.includes(c.id);
                      return (
                        <div key={c.id} className="flex items-center justify-between gap-2 text-[11.5px]">
                          <span className="truncate text-[var(--text-primary)]" title={c.name}>
                            {c.name}
                            {c.read_only ? " (只读)" : ""}
                          </span>
                          <Switch
                            label={`同步日历 ${c.name}`}
                            checked={active}
                            onChange={(next) => void toggleSelection(acc, "calendar", c.id, next)}
                          />
                        </div>
                      );
                    })}
                  </div>
                )}
                {taskLists.length > 0 && (
                  <div className="rounded-[8px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] p-2.5 space-y-1.5">
                    <div className="text-[10.5px] font-medium text-[var(--text-secondary)]">同步的待办清单</div>
                    {taskLists.map((tl) => {
                      const active =
                        acc.selected_task_list_ids.length === 0
                          ? taskLists[0]?.id === tl.id
                          : acc.selected_task_list_ids.includes(tl.id);
                      return (
                        <div key={tl.id} className="flex items-center justify-between gap-2 text-[11.5px]">
                          <span className="truncate text-[var(--text-primary)]" title={tl.name}>
                            {tl.name}
                          </span>
                          <Switch
                            label={`同步待办 ${tl.name}`}
                            checked={active}
                            onChange={(next) => void toggleSelection(acc, "tasks", tl.id, next)}
                          />
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            )}
          </div>
        );
      })}

      <form onSubmit={(e) => void handleConnect(e)} className="ui-block border-t border-[var(--border-hairline)] space-y-2.5">
        <div className="ui-seg ui-seg-fill w-full">
          {(["google", "outlook", "icloud"] as SyncProvider[]).map((p) => (
            <button key={p} type="button" data-active={tab === p} onClick={() => setTab(p)}>
              {p === "google" ? "Google (OAuth PKCE)" : p === "outlook" ? "Outlook / M365" : "iCloud / CalDAV"}
            </button>
          ))}
        </div>

        {tab === "icloud" ? (
          <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
            <input
              aria-label="Apple ID 或 CalDAV 用户名"
              value={appleId}
              onChange={(e) => setAppleId(e.target.value)}
              placeholder="Apple ID 邮箱（如 name@icloud.com）"
              className="ui-input"
            />
            <input
              aria-label="App 专用密码"
              type="password"
              value={appPassword}
              onChange={(e) => setAppPassword(e.target.value)}
              placeholder="App 专用密码（DPAPI 本机加密）"
              className="ui-input"
            />
            <input
              aria-label="CalDAV 服务器地址（可选）"
              value={caldavUrl}
              onChange={(e) => setCaldavUrl(e.target.value)}
              placeholder="CalDAV 地址，默认 https://caldav.icloud.com"
              className="ui-input"
            />
            <input
              aria-label="账户备注名称（可选）"
              value={label}
              onChange={(e) => setLabel(e.target.value)}
              placeholder="显示名称（可选）"
              className="ui-input"
            />
          </div>
        ) : (
          <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
            <input
              aria-label="OAuth Client ID"
              value={clientId}
              onChange={(e) => setClientId(e.target.value)}
              placeholder={tab === "google" ? "Google Desktop OAuth Client ID" : "Microsoft Entra App Client ID"}
              className="ui-input"
            />
            {tab === "google" ? (
              <input
                aria-label="Client Secret（可选）"
                type="password"
                value={clientSecret}
                onChange={(e) => setClientSecret(e.target.value)}
                placeholder="Client Secret（桌面端可选）"
                className="ui-input"
              />
            ) : (
              <input
                aria-label="账户备注名称（可选）"
                value={label}
                onChange={(e) => setLabel(e.target.value)}
                placeholder="显示名称（可选）"
                className="ui-input"
              />
            )}
          </div>
        )}

        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-[11px] text-[var(--text-muted)]">
            {tab === "icloud"
              ? "采用标准 CalDAV 与 ETag 乐观锁；凭证经 Windows DPAPI 加密保存于本机。"
              : "将打开系统浏览器完成 OAuth 2.0 PKCE 授权并回传至 127.0.0.1 回环端口，令牌经 DPAPI 加密存储。"}
          </span>
          <button
            type="submit"
            disabled={busy || (tab === "icloud" ? !appleId.trim() || !appPassword.trim() : !clientId.trim())}
            className="ui-btn-primary shrink-0 disabled:opacity-45"
          >
            {busy ? "正在连接…" : tab === "icloud" ? "连接 iCloud / CalDAV" : "浏览器授权并连接"}
          </button>
        </div>

        {msg && (
          <p className={`text-[11px] ${msg.tone === "err" ? "text-[var(--danger)]" : "text-[var(--accent)]"}`}>
            {msg.text}
          </p>
        )}
      </form>
    </Group>
  );
}

/** Where Glimpse gets more to work with: the user's calendars, documents and connected tools. */
export function ConnectionsSettings() {
  return (
    <>
      <SyncAccountsGroup />
      <CalendarGroup />
      <KnowledgeGroup />
      <McpGroup />
    </>
  );
}
