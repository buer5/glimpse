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

/** Where Glimpse gets more to work with: the user's calendars, documents and connected tools. */
export function ConnectionsSettings() {
  return (
    <>
      <CalendarGroup />
      <KnowledgeGroup />
      <McpGroup />
    </>
  );
}
