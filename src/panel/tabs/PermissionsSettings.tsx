import { useCallback, useEffect, useState } from "react";
import { api } from "../../shared/ipc";
import type {
  CrudAction,
  DomainPermissionsMatrix,
  McpServerView,
  McpToolRule,
  PermDecision,
  PermissionDomain,
} from "../../shared/types";
import { Group } from "./settingsUi";

interface DomainRowMeta {
  domain: PermissionDomain;
  label: string;
  desc: string;
  group: "calendar" | "todo" | "personal" | "capability";
  actionLabels?: Partial<Record<CrudAction, string>>;
}

const DOMAIN_ROWS: DomainRowMeta[] = [
  {
    domain: "calendar_local",
    label: "本地日历",
    desc: "本机 SQLite 日程读取与增删改",
    group: "calendar",
  },
  {
    domain: "calendar_google",
    label: "Google 日历",
    desc: "Google Calendar API v3 双向同步日历",
    group: "calendar",
  },
  {
    domain: "calendar_outlook",
    label: "Outlook 日历",
    desc: "Microsoft Graph Calendar 双向同步日历",
    group: "calendar",
  },
  {
    domain: "calendar_icloud",
    label: "iCloud 日历",
    desc: "Apple iCloud / CalDAV VEVENT 双向同步日历",
    group: "calendar",
  },
  {
    domain: "todo_local",
    label: "本地待办",
    desc: "随手记待办与定时提醒",
    group: "todo",
  },
  {
    domain: "todo_google",
    label: "Google Tasks",
    desc: "Google Tasks API v1 任务清单",
    group: "todo",
  },
  {
    domain: "todo_outlook",
    label: "Outlook To Do",
    desc: "Microsoft Graph To Do 任务清单",
    group: "todo",
  },
  {
    domain: "todo_icloud",
    label: "iCloud 提醒事项",
    desc: "CalDAV VTODO 任务清单（视服务端支持）",
    group: "todo",
  },
  {
    domain: "life",
    label: "随手记 / 习惯 / 倒数日",
    desc: "打卡、新建与清理个人习惯和倒数日",
    group: "personal",
  },
  {
    domain: "memory",
    label: "记忆本与项目记忆",
    desc: "长期记忆检索、写入与遗忘",
    group: "personal",
  },
  {
    domain: "knowledge",
    label: "知识库",
    desc: "本地索引检索、剪藏与更新",
    group: "capability",
  },
  {
    domain: "routines",
    label: "例行任务与成品",
    desc: "定时任务、网页盯梢创建与启停",
    group: "capability",
  },
  {
    domain: "browser",
    label: "内置浏览器",
    desc: "网页浏览、交互填表与剪藏下载",
    group: "capability",
    actionLabels: {
      read: "读取页面",
      create: "点击与填写",
      update: "下载与剪藏",
      delete: "关闭标签",
    },
  },
];

const CRUD_COLS: { action: CrudAction; label: string }[] = [
  { action: "read", label: "读取" },
  { action: "create", label: "添加" },
  { action: "update", label: "编辑" },
  { action: "delete", label: "删除" },
];

const DEFAULT_MATRIX: DomainPermissionsMatrix = {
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

const NEXT_DECISION: Record<PermDecision, PermDecision> = {
  allow: "ask",
  ask: "deny",
  deny: "allow",
};

const NEXT_MCP_RULE: Record<McpToolRule, McpToolRule> = {
  allow: "ask",
  ask: "off",
  off: "allow",
};

function DecisionIcon({ decision }: { decision: PermDecision }) {
  if (decision === "allow") {
    return (
      <svg viewBox="0 0 16 16" className="w-3.5 h-3.5 shrink-0" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
        <path d="M3.5 8.5 6.5 11.5 12.5 4.5" />
      </svg>
    );
  }
  if (decision === "ask") {
    return (
      <svg viewBox="0 0 16 16" className="w-3.5 h-3.5 shrink-0" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
        <circle cx="8" cy="8" r="6" />
        <path d="M6.4 6.2a1.7 1.7 0 0 1 3.2.7c0 1.1-1.6 1.4-1.6 2.5" />
        <circle cx="8" cy="11.7" r="0.6" fill="currentColor" stroke="none" />
      </svg>
    );
  }
  return (
    <svg viewBox="0 0 16 16" className="w-3.5 h-3.5 shrink-0" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round">
      <circle cx="8" cy="8" r="6" />
      <path d="M4.2 11.8 11.8 4.2" />
    </svg>
  );
}

function decisionMeta(d: PermDecision): { text: string; cls: string } {
  if (d === "allow") {
    return {
      text: "允许",
      cls: "border-[var(--accent)]/40 bg-[var(--accent)]/12 text-[var(--accent)]",
    };
  }
  if (d === "ask") {
    return {
      text: "请求批准",
      cls: "border-[#d97706]/40 bg-[#d97706]/12 text-[#f59e0b]",
    };
  }
  return {
    text: "拒绝",
    cls: "border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-muted)] line-through",
  };
}

function mcpRuleMeta(r: McpToolRule): { text: string; cls: string } {
  if (r === "allow") return decisionMeta("allow");
  if (r === "ask") return decisionMeta("ask");
  return {
    text: "停用",
    cls: "border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-muted)]",
  };
}

export function PermissionsSettings() {
  const [matrix, setMatrix] = useState<DomainPermissionsMatrix>(DEFAULT_MATRIX);
  const [servers, setServers] = useState<McpServerView[]>([]);
  const [expandedServer, setExpandedServer] = useState<string | null>(null);
  const [statusNote, setStatusNote] = useState("");

  const reload = useCallback(async () => {
    try {
      const [m, s] = await Promise.all([api.getDomainPermissions(), api.mcpServers()]);
      setMatrix(m);
      setServers(s);
    } catch {
      // keep fallback state
    }
  }, []);

  useEffect(() => {
    reload();
    const un = api.onMcp((updated) => {
      setServers(updated);
    });
    return () => {
      un.then((f) => f());
    };
  }, [reload]);

  const persistMatrix = async (next: DomainPermissionsMatrix, msg?: string) => {
    setMatrix(next);
    try {
      const saved = await api.saveDomainPermissions(next);
      setMatrix(saved);
      if (msg) {
        setStatusNote(msg);
        window.setTimeout(() => setStatusNote(""), 2200);
      }
    } catch (e) {
      setStatusNote(String(e));
    }
  };

  const toggleCell = (domain: PermissionDomain, action: CrudAction) => {
    const cur = matrix[domain]?.[action] ?? "ask";
    const nextDec = NEXT_DECISION[cur];
    const next: DomainPermissionsMatrix = {
      ...matrix,
      [domain]: {
        ...matrix[domain],
        [action]: nextDec,
      },
    };
    void persistMatrix(next);
  };

  const setRowAll = (domain: PermissionDomain, dec: PermDecision) => {
    const next: DomainPermissionsMatrix = {
      ...matrix,
      [domain]: { read: dec, create: dec, update: dec, delete: dec },
    };
    void persistMatrix(next, `已将「${DOMAIN_ROWS.find((r) => r.domain === domain)?.label ?? domain}」整行设为${decisionMeta(dec).text}`);
  };

  const setColumnAll = (action: CrudAction, dec: PermDecision) => {
    const next = { ...matrix };
    for (const row of DOMAIN_ROWS) {
      next[row.domain] = { ...next[row.domain], [action]: dec };
    }
    const label = CRUD_COLS.find((c) => c.action === action)?.label ?? action;
    void persistMatrix(next, `已将所有能力域的「${label}」设为${decisionMeta(dec).text}`);
  };

  const resetDefaults = () => {
    void persistMatrix(DEFAULT_MATRIX, "已恢复默认三态安全策略");
  };

  const handleBatchMcp = async (serverName: string, category: CrudAction, rule: McpToolRule) => {
    try {
      await api.setMcpServerCrudRules(serverName, category, rule);
      const refreshed = await api.mcpServers();
      setServers(refreshed);
      setStatusNote(`已更新 ${serverName} 的批量规则`);
      window.setTimeout(() => setStatusNote(""), 2200);
    } catch (e) {
      setStatusNote(String(e));
    }
  };

  const handleSingleMcpRule = async (serverName: string, toolName: string, rule: McpToolRule) => {
    const refreshed = await api.setMcpToolRule(serverName, toolName, rule);
    setServers(refreshed);
  };

  return (
    <div className="space-y-5">
      <div className="rounded-[10px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-4 py-3 flex flex-wrap items-center justify-between gap-3">
        <div className="space-y-0.5">
          <div className="text-[12.5px] font-medium text-[var(--text-primary)]">
            能力域与连接器三态权限矩阵（严格隔离文件与终端工具）
          </div>
          <div className="text-[11px] text-[var(--text-muted)]">
            文件系统（Read / List / Glob / Search / Edit / Write）与终端命令继续沿用「Agents 与项目」五档模式。Bot 调用取「全局矩阵」与「Bot 自身模式上限」中更严格者（拒绝 &gt; 请求批准 &gt; 允许）。
          </div>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          {statusNote && (
            <span className="text-[11px] text-[var(--accent)]">{statusNote}</span>
          )}
          <button
            type="button"
            onClick={resetDefaults}
            className="px-2.5 py-1.5 rounded-[7px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] hover:bg-[var(--bg-subtle)] text-[11px] text-[var(--text-secondary)] cursor-pointer transition-colors"
          >
            恢复默认安全策略
          </button>
        </div>
      </div>

      <Group title="能力域与云端日历/待办权限矩阵" aside={<span className="text-[11px] text-[var(--text-muted)]">点击单元格切换：允许 · 请求批准 · 拒绝</span>}>
        <div className="overflow-x-auto">
          <table className="w-full border-collapse text-left">
            <thead>
              <tr className="border-b border-[var(--border-hairline)] bg-[var(--bg-subtle)]">
                <th className="py-2.5 px-4 text-[11px] font-medium text-[var(--text-secondary)] min-w-[230px]">
                  能力域 / 来源
                </th>
                {CRUD_COLS.map((col) => (
                  <th key={col.action} className="py-2 px-2.5 text-center text-[11px] font-medium text-[var(--text-secondary)] min-w-[122px]">
                    <div className="flex flex-col items-center gap-1">
                      <span>{col.label}</span>
                      <div className="flex items-center gap-1">
                        {(["allow", "ask", "deny"] as PermDecision[]).map((dec) => (
                          <button
                            key={dec}
                            type="button"
                            onClick={() => setColumnAll(col.action, dec)}
                            className="px-1.5 py-0.5 rounded border border-[var(--border-hairline)] text-[10px] text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] cursor-pointer transition-colors"
                            title={`整列「${col.label}」设为${decisionMeta(dec).text}`}
                          >
                            {dec === "allow" ? "允" : dec === "ask" ? "问" : "拒"}
                          </button>
                        ))}
                      </div>
                    </div>
                  </th>
                ))}
                <th className="py-2.5 px-3 text-right text-[11px] font-medium text-[var(--text-secondary)] min-w-[104px]">
                  整行快捷
                </th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[var(--border-hairline)]">
              {DOMAIN_ROWS.map((row) => {
                const rule = matrix[row.domain] ?? DEFAULT_MATRIX[row.domain];
                return (
                  <tr key={row.domain} className="hover:bg-[var(--bg-subtle)]/50 transition-colors">
                    <td className="py-2.5 px-4 align-middle">
                      <div className="text-[12px] font-medium text-[var(--text-primary)]">
                        {row.label}
                      </div>
                      <div className="text-[10.5px] text-[var(--text-muted)]">{row.desc}</div>
                    </td>
                    {CRUD_COLS.map((col) => {
                      const decision = rule[col.action];
                      const meta = decisionMeta(decision);
                      const subLabel = row.actionLabels?.[col.action];
                      return (
                        <td key={col.action} className="py-2 px-2.5 text-center align-middle">
                          <button
                            type="button"
                            onClick={() => toggleCell(row.domain, col.action)}
                            className={`inline-flex items-center justify-center gap-1.5 px-2.5 py-1 rounded-[6px] border text-[11px] font-medium cursor-pointer transition-colors min-w-[96px] ${meta.cls}`}
                            title={`${row.label} · ${subLabel ?? col.label}：当前为「${meta.text}」，点击切换`}
                          >
                            <DecisionIcon decision={decision} />
                            <span>{subLabel ? `${subLabel} · ${meta.text}` : meta.text}</span>
                          </button>
                        </td>
                      );
                    })}
                    <td className="py-2 px-3 text-right align-middle">
                      <div className="inline-flex items-center gap-1">
                        {(["allow", "ask", "deny"] as PermDecision[]).map((dec) => (
                          <button
                            key={dec}
                            type="button"
                            onClick={() => setRowAll(row.domain, dec)}
                            className="px-1.5 py-0.5 rounded border border-[var(--border-hairline)] text-[10px] text-[var(--text-muted)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-elevated)] cursor-pointer transition-colors"
                            title={`整行「${row.label}」设为${decisionMeta(dec).text}`}
                          >
                            {dec === "allow" ? "全允" : dec === "ask" ? "全问" : "全拒"}
                          </button>
                        ))}
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </Group>

      <Group title="外部 MCP 服务分级批控与单工具策略" aside={<span className="text-[11px] text-[var(--text-muted)]">{servers.length} 个服务</span>}>
        {servers.length === 0 ? (
          <div className="px-4 py-4 text-[11.5px] text-[var(--text-muted)]">
            暂未接入外部 MCP 服务。前往「设置 → 连接」或「生态」安装后，可在此按 读取 / 添加 / 编辑 / 删除 批量控制或调整单个工具策略。
          </div>
        ) : (
          <div className="divide-y divide-[var(--border-hairline)]">
            {servers.map((srv) => {
              const isOpen = expandedServer === srv.name;
              return (
                <div key={srv.name} className="px-4 py-3 space-y-2.5">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="text-[12.5px] font-medium text-[var(--text-primary)]">{srv.name}</span>
                        <span className="text-[10.5px] text-[var(--text-muted)]">
                          {srv.enabled ? "已启用" : "已停用"} · {srv.tools.length} 个工具
                        </span>
                      </div>
                      <div className="text-[10.5px] text-[var(--text-muted)] truncate max-w-[420px]">
                        {srv.command}
                      </div>
                    </div>
                    <div className="flex flex-wrap items-center gap-1.5">
                      {CRUD_COLS.map((col) => {
                        const bucket = srv.tools.filter((t) => (t.crud_category ?? (t.read_only ? "read" : "create")) === col.action);
                        const firstRule: McpToolRule = bucket[0]?.rule ?? "ask";
                        const mixed = bucket.some((t) => t.rule !== firstRule);
                        const nextRule = NEXT_MCP_RULE[firstRule];
                        const meta = mcpRuleMeta(firstRule);
                        return (
                          <button
                            key={col.action}
                            type="button"
                            disabled={bucket.length === 0}
                            onClick={() => void handleBatchMcp(srv.name, col.action, nextRule)}
                            className={`px-2 py-1 rounded-[6px] border text-[10.5px] transition-colors ${
                              bucket.length === 0
                                ? "border-[var(--border-hairline)] text-[var(--text-muted)] opacity-45 cursor-not-allowed"
                                : `cursor-pointer ${mixed ? "border-[var(--border-hairline)] bg-[var(--bg-subtle)] text-[var(--text-secondary)]" : meta.cls}`
                            }`}
                            title={
                              bucket.length === 0
                                ? `${col.label}：该服务无此类工具`
                                : `批量设置 ${bucket.length} 个「${col.label}」工具为：${mcpRuleMeta(nextRule).text}`
                            }
                          >
                            {col.label} ({bucket.length}){bucket.length > 0 ? ` · ${mixed ? "混合" : meta.text}` : ""}
                          </button>
                        );
                      })}
                      <button
                        type="button"
                        onClick={() => setExpandedServer(isOpen ? null : srv.name)}
                        className="px-2 py-1 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] hover:bg-[var(--bg-subtle)] text-[10.5px] text-[var(--text-secondary)] cursor-pointer"
                      >
                        {isOpen ? "收起单工具" : "单工具策略"}
                      </button>
                    </div>
                  </div>
                  {isOpen && srv.tools.length > 0 && (
                    <div className="rounded-[8px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] divide-y divide-[var(--border-hairline)]">
                      {srv.tools.map((t) => {
                        const meta = mcpRuleMeta(t.rule);
                        return (
                          <div key={t.name} className="px-3 py-2 flex items-center justify-between gap-3">
                            <div className="min-w-0">
                              <div className="text-[11.5px] font-mono-num text-[var(--text-primary)] truncate">
                                {t.name}
                              </div>
                              <div className="text-[10.5px] text-[var(--text-muted)] truncate">{t.description}</div>
                            </div>
                            <button
                              type="button"
                              onClick={() => void handleSingleMcpRule(srv.name, t.name, NEXT_MCP_RULE[t.rule])}
                              className={`shrink-0 px-2.5 py-1 rounded-[6px] border text-[10.5px] font-medium cursor-pointer ${meta.cls}`}
                            >
                              {meta.text}
                            </button>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </Group>
    </div>
  );
}
