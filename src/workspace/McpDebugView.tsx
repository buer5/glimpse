import { useCallback, useEffect, useMemo, useState } from "react";
import { CustomSelect } from "../shared/CustomSelect";
import { formatWhen } from "../shared/format";
import { CheckIcon, CopyIcon, PlayIcon, PlugIcon, PlusIcon, RefreshIcon, SearchIcon, StopIcon, TrashIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { McpCallLog, McpCatalogEntry, McpServerDebugView, McpTestResult, McpToolDebugView, McpToolRule } from "../shared/types";

const RULE_OPTIONS: { value: McpToolRule; label: string }[] = [
  { value: "allow", label: "直接执行" },
  { value: "ask", label: "先询问" },
  { value: "off", label: "关闭" },
];

type McpSection = "installed" | "catalog" | "logs";

/** Generates a clean starter JSON object from a tool's JSON Schema `properties`. */
function starterArgs(schema: Record<string, unknown>): string {
  const props = schema?.properties;
  if (!props || typeof props !== "object") return "{}";
  const required = new Set(Array.isArray(schema.required) ? schema.required.map(String) : []);
  const out: Record<string, unknown> = {};
  for (const [k, raw] of Object.entries(props as Record<string, Record<string, unknown>>)) {
    if (!required.has(k) && Object.keys(props).length > 4) continue;
    const t = raw?.type;
    if (raw?.default !== undefined) out[k] = raw.default;
    else if (t === "number" || t === "integer") out[k] = 0;
    else if (t === "boolean") out[k] = false;
    else if (t === "array") out[k] = [];
    else if (t === "object") out[k] = {};
    else out[k] = "";
  }
  return JSON.stringify(out, null, 2);
}

function prettyOutput(raw: string): string {
  const trimmed = raw.trim();
  if ((trimmed.startsWith("{") && trimmed.endsWith("}")) || (trimmed.startsWith("[") && trimmed.endsWith("]"))) {
    try {
      return JSON.stringify(JSON.parse(trimmed), null, 2);
    } catch {
      return raw;
    }
  }
  return raw;
}

/** Studio MCP Manager: Browse & Install, Start/Stop/Configure, Call History Logs, and Tool Runner. */
export function McpDebugView() {
  const [section, setSection] = useState<McpSection>("installed");
  const [servers, setServers] = useState<McpServerDebugView[]>([]);
  const [catalog, setCatalog] = useState<McpCatalogEntry[]>([]);
  const [callLogs, setCallLogs] = useState<McpCallLog[]>([]);
  const [logServerFilter, setLogServerFilter] = useState<string>("");
  const [expandedLogId, setExpandedLogId] = useState<string | null>(null);

  const [selectedServer, setSelectedServer] = useState<string | null>(null);
  const [selectedTool, setSelectedTool] = useState<string | null>(null);
  const [argsText, setArgsText] = useState("{}");
  const [running, setRunning] = useState(false);
  const [busyServer, setBusyServer] = useState<string | null>(null);
  const [result, setResult] = useState<McpTestResult | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [copiedLogs, setCopiedLogs] = useState(false);
  const [copiedOut, setCopiedOut] = useState(false);

  // Browse & Install state
  const [catalogQuery, setCatalogQuery] = useState("");
  const [catalogCategory, setCatalogCategory] = useState("全部");
  const [installingId, setInstallingId] = useState<string | null>(null);
  const [installArg, setInstallArg] = useState("");
  const [installEnv, setInstallEnv] = useState<Record<string, string>>({});
  const [customPaste, setCustomPaste] = useState("");
  const [installingBusy, setInstallingBusy] = useState(false);

  const loadServers = useCallback(() => {
    api
      .mcpDebugView()
      .then((list) => {
        setServers(list);
        setSelectedServer((cur) => (cur && list.some((s) => s.name === cur) ? cur : (list[0]?.name ?? null)));
      })
      .catch((e) => setError(String(e)));
  }, []);

  const loadLogs = useCallback(() => {
    api
      .mcpCallLogs(logServerFilter || null, 120)
      .then(setCallLogs)
      .catch(() => {});
  }, [logServerFilter]);

  useEffect(() => {
    loadServers();
    api.mcpCatalog().then(setCatalog).catch(() => {});
    const timer = window.setInterval(loadServers, 3000);
    return () => window.clearInterval(timer);
  }, [loadServers]);

  useEffect(() => {
    if (section === "logs") loadLogs();
  }, [section, loadLogs]);

  const installedNames = useMemo(() => new Set(servers.map((s) => s.name.toLowerCase())), [servers]);
  const categories = useMemo(() => ["全部", ...Array.from(new Set(catalog.map((c) => c.category)))], [catalog]);
  const filteredCatalog = useMemo(() => {
    const q = catalogQuery.trim().toLowerCase();
    return catalog.filter((entry) => {
      if (catalogCategory !== "全部" && entry.category !== catalogCategory) return false;
      if (!q) return true;
      return (
        entry.name.toLowerCase().includes(q) ||
        entry.description.toLowerCase().includes(q) ||
        entry.category.toLowerCase().includes(q)
      );
    });
  }, [catalog, catalogQuery, catalogCategory]);

  const server = useMemo(() => servers.find((s) => s.name === selectedServer) ?? null, [servers, selectedServer]);
  const tool = useMemo(
    () => server?.tools.find((t) => t.name === selectedTool) ?? server?.tools[0] ?? null,
    [server, selectedTool]
  );

  useEffect(() => {
    if (!tool) {
      setSelectedTool(null);
      setArgsText("{}");
      return;
    }
    if (selectedTool !== tool.name) setSelectedTool(tool.name);
    setArgsText(starterArgs(tool.input_schema));
    setResult(null);
    setError("");
  }, [server?.name, tool?.name]); // eslint-disable-line react-hooks/exhaustive-deps

  const runTool = async () => {
    if (!server || !tool || running) return;
    setError("");
    let parsed: Record<string, unknown>;
    try {
      const val = JSON.parse(argsText.trim() || "{}");
      if (!val || typeof val !== "object" || Array.isArray(val)) {
        setError("参数必须是 JSON 对象，例如 {}");
        return;
      }
      parsed = val as Record<string, unknown>;
    } catch (e) {
      setError(`JSON 语法有误：${String(e)}`);
      return;
    }
    setRunning(true);
    try {
      const res = await api.mcpTestTool(server.name, tool.name, parsed);
      setResult(res);
      loadServers();
      loadLogs();
    } catch (e) {
      setError(String(e));
    } finally {
      setRunning(false);
    }
  };

  const restartServer = async (name: string) => {
    setBusyServer(name);
    setError("");
    try {
      await api.restartMcpServer(name);
      loadServers();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyServer(null);
    }
  };

  const stopServer = async (name: string) => {
    setBusyServer(name);
    setError("");
    try {
      const list = await api.stopMcpServer(name);
      setServers(list);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyServer(null);
    }
  };

  const toggleEnabled = async (name: string, next: boolean) => {
    setBusyServer(name);
    setError("");
    try {
      await api.setMcpServerEnabled(name, next);
      loadServers();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyServer(null);
    }
  };

  const removeServer = async (name: string) => {
    setBusyServer(name);
    setError("");
    try {
      await api.removeMcpServer(name);
      loadServers();
      setNotice(`已移除 MCP 服务「${name}」`);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyServer(null);
    }
  };

  const changeRule = async (serverName: string, toolName: string, rule: McpToolRule) => {
    try {
      await api.setMcpToolRule(serverName, toolName, rule);
      loadServers();
    } catch (e) {
      setError(String(e));
    }
  };

  const beginCatalogInstall = (entry: McpCatalogEntry) => {
    setError("");
    setNotice("");
    if (!entry.arg_hint && entry.env_keys.length === 0) {
      void confirmCatalogInstall(entry, "", {});
      return;
    }
    setInstallingId(entry.id);
    setInstallArg("");
    setInstallEnv(Object.fromEntries(entry.env_keys.map((k) => [k, ""])));
  };

  const confirmCatalogInstall = async (entry: McpCatalogEntry, argVal: string, envVal: Record<string, string>) => {
    setInstallingBusy(true);
    setError("");
    setNotice("");
    try {
      const args = [...entry.args];
      if (entry.arg_hint) {
        const trimmed = argVal.trim();
        if (!trimmed) {
          setError(`请填写：${entry.arg_hint}`);
          setInstallingBusy(false);
          return;
        }
        args.push(trimmed);
      }
      const env: Record<string, string> = {};
      for (const [k, v] of Object.entries(envVal)) {
        if (v.trim()) env[k] = v.trim();
      }
      await api.installMcpCatalogServer(entry.name, entry.command, args, env);
      setInstallingId(null);
      setNotice(`已安装并启动「${entry.name}」`);
      loadServers();
      setSelectedServer(entry.name);
      setSection("installed");
    } catch (e) {
      setError(String(e));
    } finally {
      setInstallingBusy(false);
    }
  };

  const installCustom = async () => {
    const text = customPaste.trim();
    if (!text) return;
    setInstallingBusy(true);
    setError("");
    setNotice("");
    try {
      const skipped = await api.addMcpServers(text);
      setCustomPaste("");
      setNotice(skipped.length > 0 ? `已接入服务；跳过不支持的远程服务：${skipped.join("、")}` : "已接入 MCP 服务并开始拉取工具");
      loadServers();
      setSection("installed");
    } catch (e) {
      setError(String(e));
    } finally {
      setInstallingBusy(false);
    }
  };

  const statusText = (s: McpServerDebugView) => {
    if (!s.enabled) return "已停用";
    if (s.starting) return s.elapsed_ms ? `启动中 ${(s.elapsed_ms / 1000).toFixed(1)}s` : "启动中";
    if (s.error) return "出错";
    if (s.running) return s.start_ms !== null ? `运行中 · ${s.start_ms} ms` : "运行中";
    return s.start_ms !== null ? `待机 · 上次 ${s.start_ms} ms` : "待机（按需启动）";
  };

  return (
    <div className="space-y-5">
      {/* Sub-navigation bar */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="inline-flex items-center rounded-lg bg-[var(--bg-subtle)] p-0.5 text-[12px]">
          {[
            { id: "installed" as const, label: `已安装与启停 (${servers.length})` },
            { id: "catalog" as const, label: "浏览与安装" },
            { id: "logs" as const, label: "调用记录" },
          ].map((tab) => (
            <button
              key={tab.id}
              type="button"
              onClick={() => {
                setSection(tab.id);
                setError("");
              }}
              className={`h-7 px-3 rounded-md cursor-pointer transition-colors ${
                section === tab.id
                  ? "bg-[var(--bg-surface)] text-[var(--text-primary)] font-medium shadow-2xs"
                  : "text-[var(--text-muted)] hover:text-[var(--text-primary)]"
              }`}
            >
              {tab.label}
            </button>
          ))}
        </div>
        {notice && <span className="text-[12px] text-[var(--accent)]">{notice}</span>}
        {error && section !== "installed" && <span className="text-[12px] text-[var(--danger)]">{error}</span>}
      </div>

      {/* Tab 1: Installed & Lifecycle + Tool Runner */}
      {section === "installed" &&
        (servers.length === 0 ? (
          <div className="py-12 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-center space-y-3 text-[var(--text-muted)]">
            <PlugIcon className="w-6 h-6 mx-auto" />
            <p className="text-[13px] text-[var(--text-primary)]">还没有接入 MCP 服务</p>
            <p className="text-[12px]">从内置目录一键安装，或粘贴 JSON 配置 / 启动命令接入。</p>
            <button
              type="button"
              onClick={() => setSection("catalog")}
              className="ui-btn-primary !h-8 inline-flex items-center gap-1.5"
            >
              <PlusIcon className="w-3.5 h-3.5" />
              去浏览与安装
            </button>
          </div>
        ) : (
          <div className="grid grid-cols-[240px_minmax(0,1fr)] gap-6 items-start">
            {/* Left: Server roster */}
            <aside className="space-y-1.5">
              <div className="px-1 flex items-center justify-between text-[12px] text-[var(--text-muted)]">
                <span>MCP 服务 ({servers.length})</span>
                <button type="button" onClick={loadServers} className="hover:text-[var(--text-primary)] cursor-pointer">
                  刷新
                </button>
              </div>
              {servers.map((s) => {
                const active = s.name === server?.name;
                return (
                  <button
                    key={s.name}
                    type="button"
                    onClick={() => {
                      setSelectedServer(s.name);
                      setSelectedTool(null);
                    }}
                    className={`w-full px-3 py-2 rounded-lg text-left border cursor-pointer transition-colors ${
                      active
                        ? "border-[var(--accent)] bg-[var(--bg-surface)]"
                        : "border-[var(--border-hairline)] bg-[var(--bg-surface)]/50 hover:bg-[var(--bg-subtle)]"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[13px] font-medium truncate">{s.name}</span>
                      <span className="font-mono-num text-[11px] text-[var(--text-muted)] shrink-0">{s.tools.length} 工具</span>
                    </div>
                    <div
                      className={`mt-0.5 text-[11px] font-mono-num truncate ${
                        s.error ? "text-[var(--danger)]" : s.running ? "text-[var(--accent)]" : "text-[var(--text-muted)]"
                      }`}
                    >
                      {statusText(s)}
                    </div>
                  </button>
                );
              })}
            </aside>

            {/* Right: Server controls + Logs + Tool Test Runner */}
            {server && (
              <div className="min-w-0 space-y-5">
                <section className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] overflow-hidden">
                  <header className="px-4 py-3 border-b border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-3">
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="text-[13.5px] font-semibold">{server.name}</span>
                        <span className="text-[11.5px] font-mono-num text-[var(--text-muted)]">{statusText(server)}</span>
                      </div>
                      {server.command && (
                        <div className="mt-0.5 text-[11px] font-mono-num text-[var(--text-muted)] truncate" title={server.command}>
                          {server.command}
                        </div>
                      )}
                    </div>
                    <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                      <button
                        type="button"
                        disabled={busyServer === server.name}
                        onClick={() => void toggleEnabled(server.name, !server.enabled)}
                        className="h-7 px-2.5 win-btn text-[11.5px] cursor-pointer disabled:opacity-40"
                      >
                        {server.enabled ? "停用" : "启用"}
                      </button>
                      {server.running && (
                        <button
                          type="button"
                          disabled={busyServer === server.name}
                          onClick={() => void stopServer(server.name)}
                          className="h-7 px-2.5 win-btn inline-flex items-center gap-1 text-[11.5px] cursor-pointer disabled:opacity-40"
                        >
                          <StopIcon className="w-3 h-3" />
                          停止进程
                        </button>
                      )}
                      <button
                        type="button"
                        disabled={!server.enabled || busyServer === server.name}
                        onClick={() => void restartServer(server.name)}
                        className="h-7 px-2.5 win-btn inline-flex items-center gap-1 text-[11.5px] cursor-pointer disabled:opacity-40"
                      >
                        <RefreshIcon className={`w-3 h-3 ${busyServer === server.name ? "animate-spin" : ""}`} />
                        {server.running ? "重启" : "启动并拉取工具"}
                      </button>
                      <button
                        type="button"
                        disabled={busyServer === server.name}
                        onClick={() => void removeServer(server.name)}
                        title="移除此服务"
                        className="h-7 w-7 win-btn inline-flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer disabled:opacity-40"
                      >
                        <TrashIcon className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </header>

                  {server.error && (
                    <div className="px-4 py-2 border-b border-[var(--border-hairline)] bg-[var(--danger-soft)] text-[12px] text-[var(--danger)] whitespace-pre-wrap break-words">
                      {server.error}
                    </div>
                  )}

                  <div className="px-4 py-3 bg-[var(--bg-subtle)]/40">
                    <div className="mb-1.5 flex items-center justify-between text-[11px] text-[var(--text-muted)] font-mono-num">
                      <span>实时诊断日志（stderr）· {server.logs.length} 行</span>
                      {server.logs.length > 0 && (
                        <button
                          type="button"
                          onClick={() => {
                            void navigator.clipboard.writeText(server.logs.join("\n")).then(() => {
                              setCopiedLogs(true);
                              window.setTimeout(() => setCopiedLogs(false), 2000);
                            });
                          }}
                          className="inline-flex items-center gap-1 hover:text-[var(--text-primary)] cursor-pointer font-sans"
                        >
                          {copiedLogs ? <CheckIcon className="w-3 h-3" /> : <CopyIcon className="w-3 h-3" />}
                          复制日志
                        </button>
                      )}
                    </div>
                    {server.logs.length === 0 ? (
                      <p className="text-[11.5px] text-[var(--text-muted)]">暂无 stderr 输出（服务尚未启动，或运行安静无输出）。</p>
                    ) : (
                      <pre className="max-h-[140px] overflow-auto glass-scroll text-[11px] leading-relaxed font-mono-num whitespace-pre-wrap break-all text-[var(--text-secondary)]">
                        {server.logs.join("\n")}
                      </pre>
                    )}
                  </div>
                </section>

                {/* Tool permissions & test runner */}
                <section className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-4 space-y-4">
                  <div className="flex items-center justify-between gap-2">
                    <h3 className="text-[13px] font-medium">工具权限与试跑台</h3>
                    <span className="text-[11.5px] text-[var(--text-muted)]">可调整单个工具的执行策略或直接试跑</span>
                  </div>

                  {server.tools.length === 0 ? (
                    <p className="text-[12px] text-[var(--text-muted)]">这个服务还没有拉取到工具列表，点击上方「启动并拉取工具」。</p>
                  ) : (
                    <div className="space-y-4">
                      <div className="flex flex-wrap gap-1.5">
                        {server.tools.map((t: McpToolDebugView) => (
                          <button
                            key={t.name}
                            type="button"
                            onClick={() => setSelectedTool(t.name)}
                            className={`h-7 px-2.5 rounded-md border text-[12px] font-mono-num cursor-pointer transition-colors ${
                              tool?.name === t.name
                                ? "border-[var(--accent)] bg-[var(--accent-soft)] text-[var(--accent)] font-medium"
                                : "border-[var(--border-hairline)] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                            }`}
                          >
                            {t.name}
                          </button>
                        ))}
                      </div>

                      {tool && (
                        <>
                          <div className="flex flex-wrap items-center justify-between gap-3 text-[12px] text-[var(--text-secondary)]">
                            <div className="min-w-0 space-y-0.5">
                              <div className="text-[11.5px] text-[var(--text-muted)]">
                                {tool.read_only ? "只读工具" : "可能修改数据"}
                              </div>
                              {tool.description && <p className="leading-relaxed">{tool.description}</p>}
                            </div>
                            <div className="w-[120px] shrink-0">
                              <CustomSelect
                                ariaLabel="工具权限"
                                value={tool.rule}
                                options={RULE_OPTIONS}
                                onChange={(v) => void changeRule(server.name, tool.name, v as McpToolRule)}
                              />
                            </div>
                          </div>

                          <div className="space-y-1.5">
                            <div className="flex items-center justify-between text-[11.5px] text-[var(--text-muted)]">
                              <span>JSON 参数</span>
                              <button
                                type="button"
                                onClick={() => setArgsText(starterArgs(tool.input_schema))}
                                className="hover:text-[var(--text-primary)] cursor-pointer"
                              >
                                重置参数模板
                              </button>
                            </div>
                            <textarea
                              aria-label="工具 JSON 参数"
                              value={argsText}
                              onChange={(e) => setArgsText(e.target.value)}
                              rows={5}
                              spellCheck={false}
                              className="w-full rounded-md border border-[var(--border-hairline)] bg-[var(--bg-canvas)] px-3 py-2 font-mono-num text-[12px] leading-relaxed outline-none focus:border-[var(--accent)]"
                            />
                          </div>

                          <div className="flex items-center gap-3">
                            <button
                              type="button"
                              disabled={!server.enabled || running}
                              onClick={() => void runTool()}
                              className="ui-btn-primary !h-8 inline-flex items-center gap-1.5"
                            >
                              <PlayIcon className="w-3.5 h-3.5" />
                              {running ? "执行中…" : "试跑工具"}
                            </button>
                            {error && <span className="text-[12px] text-[var(--danger)]">{error}</span>}
                          </div>

                          {result && (
                            <div className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-subtle)]/40 overflow-hidden">
                              <div className="px-3.5 py-2 border-b border-[var(--border-hairline)] flex items-center justify-between text-[11.5px] font-mono-num">
                                <span className={result.ok ? "text-[var(--accent)]" : "text-[var(--danger)]"}>
                                  {result.ok ? "调用成功" : "调用失败"} · {result.elapsed_ms} ms
                                </span>
                                {(result.output || result.error) && (
                                  <button
                                    type="button"
                                    onClick={() => {
                                      const text = result.ok ? result.output : (result.error ?? "");
                                      void navigator.clipboard.writeText(text).then(() => {
                                        setCopiedOut(true);
                                        window.setTimeout(() => setCopiedOut(false), 2000);
                                      });
                                    }}
                                    className="inline-flex items-center gap-1 text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer font-sans"
                                  >
                                    {copiedOut ? <CheckIcon className="w-3 h-3" /> : <CopyIcon className="w-3 h-3" />}
                                    复制结果
                                  </button>
                                )}
                              </div>
                              <pre className="max-h-[240px] overflow-auto glass-scroll p-3.5 text-[11.5px] leading-relaxed font-mono-num whitespace-pre-wrap break-words text-[var(--text-primary)]">
                                {result.ok ? prettyOutput(result.output || "（空返回）") : result.error}
                              </pre>
                            </div>
                          )}
                        </>
                      )}
                    </div>
                  )}
                </section>
              </div>
            )}
          </div>
        ))}

      {/* Tab 2: Browse & Install */}
      {section === "catalog" && (
        <div className="space-y-5">
          {/* Custom paste install */}
          <section className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-4 space-y-2.5">
            <div className="flex items-center justify-between gap-2">
              <h3 className="text-[13px] font-medium">自定义安装（粘贴命令或 JSON）</h3>
              <span className="text-[11.5px] text-[var(--text-muted)]">支持 Claude Desktop / Cursor 的 mcpServers JSON 或单行 npx / uvx 命令</span>
            </div>
            <textarea
              value={customPaste}
              onChange={(e) => setCustomPaste(e.target.value)}
              rows={3}
              spellCheck={false}
              placeholder={'例如：npx -y @upstash/context7-mcp@latest\n或粘贴 {"mcpServers": { ... }}'}
              className="w-full rounded-md border border-[var(--border-hairline)] bg-[var(--bg-canvas)] px-3 py-2 font-mono-num text-[12px] outline-none focus:border-[var(--accent)]"
            />
            <div className="flex items-center justify-end">
              <button
                type="button"
                disabled={installingBusy || !customPaste.trim()}
                onClick={() => void installCustom()}
                className="ui-btn-primary !h-8 inline-flex items-center gap-1.5"
              >
                <PlusIcon className="w-3.5 h-3.5" />
                {installingBusy ? "安装中…" : "接入并启动"}
              </button>
            </div>
          </section>

          {/* Curated MCP catalog */}
          <section className="space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-1.5 flex-wrap">
                {categories.map((cat) => (
                  <button
                    key={cat}
                    type="button"
                    onClick={() => setCatalogCategory(cat)}
                    className={`h-7 px-2.5 rounded-md text-[12px] cursor-pointer transition-colors ${
                      catalogCategory === cat
                        ? "bg-[var(--bg-surface)] border border-[var(--accent)] text-[var(--accent)] font-medium"
                        : "border border-[var(--border-hairline)] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)]"
                    }`}
                  >
                    {cat}
                  </button>
                ))}
              </div>
              <div className="relative w-[220px]">
                <SearchIcon className="w-3.5 h-3.5 text-[var(--text-muted)] absolute left-2.5 top-1/2 -translate-y-1/2" />
                <input
                  type="text"
                  value={catalogQuery}
                  onChange={(e) => setCatalogQuery(e.target.value)}
                  placeholder="搜索 MCP 服务…"
                  className="ui-input !h-7 !pl-8 text-[12px]"
                />
              </div>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {filteredCatalog.map((entry) => {
                const isInstalled = installedNames.has(entry.name.toLowerCase());
                const configuring = installingId === entry.id;
                return (
                  <div
                    key={entry.id}
                    className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-4 flex flex-col justify-between gap-3"
                  >
                    <div className="space-y-1.5">
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-2 min-w-0">
                          <span className="text-[13.5px] font-semibold truncate">{entry.name}</span>
                          <span className="text-[11px] text-[var(--text-muted)]">{entry.category}</span>
                        </div>
                        {isInstalled ? (
                          <span className="text-[11.5px] text-[var(--accent)] font-medium shrink-0">已安装</span>
                        ) : (
                          <button
                            type="button"
                            disabled={installingBusy}
                            onClick={() => beginCatalogInstall(entry)}
                            className="h-7 px-2.5 win-btn text-[11.5px] text-[var(--text-primary)] cursor-pointer shrink-0"
                          >
                            安装
                          </button>
                        )}
                      </div>
                      <p className="text-[12px] text-[var(--text-secondary)] leading-relaxed">{entry.description}</p>
                      <div className="text-[11px] font-mono-num text-[var(--text-muted)] truncate">
                        {entry.command} {entry.args.join(" ")}
                      </div>
                    </div>

                    {configuring && (
                      <div className="pt-2.5 border-t border-[var(--border-hairline)] space-y-2">
                        {entry.arg_hint && (
                          <input
                            type="text"
                            value={installArg}
                            onChange={(e) => setInstallArg(e.target.value)}
                            placeholder={entry.arg_hint}
                            className="ui-input text-[12px]"
                          />
                        )}
                        {entry.env_keys.map((k) => (
                          <input
                            key={k}
                            type="password"
                            value={installEnv[k] ?? ""}
                            onChange={(e) => setInstallEnv((cur) => ({ ...cur, [k]: e.target.value }))}
                            placeholder={`环境变量 ${k}（本机加密存储）`}
                            className="ui-input font-mono-num text-[12px]"
                          />
                        ))}
                        <div className="flex items-center justify-end gap-1.5">
                          <button
                            type="button"
                            onClick={() => setInstallingId(null)}
                            className="h-7 px-2.5 win-btn text-[11.5px] cursor-pointer"
                          >
                            取消
                          </button>
                          <button
                            type="button"
                            disabled={installingBusy}
                            onClick={() => void confirmCatalogInstall(entry, installArg, installEnv)}
                            className="ui-btn-primary !h-7 !px-3 text-[11.5px]"
                          >
                            {installingBusy ? "安装中…" : "确认安装"}
                          </button>
                        </div>
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          </section>
        </div>
      )}

      {/* Tab 3: Persistent Call Logs */}
      {section === "logs" && (
        <section className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] overflow-hidden">
          <header className="px-4 py-3 border-b border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-3">
              <h3 className="text-[13px] font-medium">MCP 工具调用记录</h3>
              <span className="font-mono-num text-[11.5px] text-[var(--text-muted)]">{callLogs.length} 条</span>
            </div>
            <div className="flex items-center gap-2">
              <div className="w-[150px]">
                <CustomSelect
                  ariaLabel="按服务筛选"
                  value={logServerFilter}
                  options={[
                    { value: "", label: "全部服务" },
                    ...servers.map((s) => ({ value: s.name, label: s.name })),
                  ]}
                  onChange={setLogServerFilter}
                />
              </div>
              <button type="button" onClick={loadLogs} className="h-7 px-2.5 win-btn text-[11.5px] cursor-pointer">
                刷新
              </button>
              <button
                type="button"
                disabled={callLogs.length === 0}
                onClick={() =>
                  api
                    .clearMcpCallLogs(logServerFilter || null)
                    .then(loadLogs)
                    .catch((e) => setError(String(e)))
                }
                className="h-7 px-2.5 win-btn text-[11.5px] text-[var(--text-secondary)] hover:text-[var(--danger)] cursor-pointer disabled:opacity-40"
              >
                清空记录
              </button>
            </div>
          </header>

          {callLogs.length === 0 ? (
            <div className="py-12 text-center text-[12px] text-[var(--text-muted)]">
              暂无 MCP 工具调用记录。当 Agent、对话或试跑台调用 MCP 工具后会自动留痕。
            </div>
          ) : (
            <ul className="divide-y divide-[var(--border-hairline)]">
              {callLogs.map((log) => {
                const open = expandedLogId === log.id;
                return (
                  <li key={log.id}>
                    <button
                      type="button"
                      onClick={() => setExpandedLogId(open ? null : log.id)}
                      className="w-full px-4 py-2.5 text-left hover:bg-[var(--bg-subtle)]/60 cursor-pointer transition-colors"
                    >
                      <div className="flex items-center justify-between gap-3 text-[12px]">
                        <div className="flex items-center gap-2 min-w-0">
                          <span className={`font-medium shrink-0 ${log.ok ? "text-[var(--accent)]" : "text-[var(--danger)]"}`}>
                            {log.ok ? "成功" : "失败"}
                          </span>
                          <span className="font-mono-num font-medium text-[var(--text-primary)] truncate">
                            {log.server} · {log.tool}
                          </span>
                          <span className="text-[11px] text-[var(--text-muted)] shrink-0">
                            {log.source === "workbench" ? "试跑台" : "Agent"}
                          </span>
                        </div>
                        <span className="font-mono-num text-[11px] text-[var(--text-muted)] shrink-0">
                          {log.elapsed_ms} ms · {formatWhen(log.created_at)}
                        </span>
                      </div>
                      {!open && (
                        <div className="mt-1 text-[11.5px] font-mono-num text-[var(--text-muted)] truncate">
                          {log.error ? `错误：${log.error}` : log.args_preview}
                        </div>
                      )}
                    </button>
                    {open && (
                      <div className="px-4 pb-3 pt-1 space-y-2 bg-[var(--bg-subtle)]/35 text-[11.5px]">
                        <div>
                          <div className="text-[11px] text-[var(--text-muted)] mb-1">参数（已脱敏）</div>
                          <pre className="p-2.5 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-canvas)] font-mono-num overflow-x-auto whitespace-pre-wrap break-all">
                            {prettyOutput(log.args_preview || "{}")}
                          </pre>
                        </div>
                        <div>
                          <div className="text-[11px] text-[var(--text-muted)] mb-1">{log.ok ? "输出摘要" : "错误信息"}</div>
                          <pre
                            className={`p-2.5 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-canvas)] font-mono-num max-h-[200px] overflow-auto whitespace-pre-wrap break-words ${
                              log.ok ? "text-[var(--text-primary)]" : "text-[var(--danger)]"
                            }`}
                          >
                            {log.ok ? prettyOutput(log.output_preview || "（空返回）") : (log.error ?? "")}
                          </pre>
                        </div>
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </section>
      )}
    </div>
  );
}
