import { useCallback, useEffect, useMemo, useState } from "react";
import { CheckIcon, CopyIcon, PlayIcon, PlugIcon, RefreshIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { McpServerDebugView, McpTestResult, McpToolDebugView } from "../shared/types";

const RULE_LABEL: Record<McpToolDebugView["rule"], string> = {
  allow: "直接执行",
  ask: "先询问",
  off: "已关闭",
};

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

/** Studio MCP Live Inspector & Tool Test Runner. */
export function McpDebugView() {
  const [servers, setServers] = useState<McpServerDebugView[]>([]);
  const [selectedServer, setSelectedServer] = useState<string | null>(null);
  const [selectedTool, setSelectedTool] = useState<string | null>(null);
  const [argsText, setArgsText] = useState("{}");
  const [running, setRunning] = useState(false);
  const [restarting, setRestarting] = useState<string | null>(null);
  const [result, setResult] = useState<McpTestResult | null>(null);
  const [error, setError] = useState("");
  const [copiedLogs, setCopiedLogs] = useState(false);
  const [copiedOut, setCopiedOut] = useState(false);

  const load = useCallback(() => {
    api
      .mcpDebugView()
      .then((list) => {
        setServers(list);
        setSelectedServer((cur) => (cur && list.some((s) => s.name === cur) ? cur : (list[0]?.name ?? null)));
      })
      .catch((e) => setError(String(e)));
  }, []);

  useEffect(() => {
    load();
    const timer = window.setInterval(load, 2500);
    return () => window.clearInterval(timer);
  }, [load]);

  const server = useMemo(() => servers.find((s) => s.name === selectedServer) ?? null, [servers, selectedServer]);
  const tool = useMemo(
    () => server?.tools.find((t) => t.name === selectedTool) ?? server?.tools[0] ?? null,
    [server, selectedTool]
  );

  // Sync selected tool & starter JSON whenever server or tool changes.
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
      load();
    } catch (e) {
      setError(String(e));
    } finally {
      setRunning(false);
    }
  };

  const restartServer = async (name: string) => {
    setRestarting(name);
    setError("");
    try {
      await api.restartMcpServer(name);
      load();
    } catch (e) {
      setError(String(e));
    } finally {
      setRestarting(null);
    }
  };

  const statusText = (s: McpServerDebugView) => {
    if (!s.enabled) return "已停用";
    if (s.starting) return s.elapsed_ms ? `启动中 ${(s.elapsed_ms / 1000).toFixed(1)}s` : "启动中";
    if (s.error) return "出错";
    if (s.running) return s.start_ms !== null ? `运行中 · 启动 ${s.start_ms} ms` : "运行中";
    return s.start_ms !== null ? `待机 · 上次启动 ${s.start_ms} ms` : "待机（按需启动）";
  };

  if (servers.length === 0) {
    return (
      <div className="py-12 text-center space-y-2 text-[var(--text-muted)]">
        <PlugIcon className="w-6 h-6 mx-auto" />
        <p className="text-[13px]">还没有接入 MCP 服务</p>
        <p className="text-[12px]">在「设置 → 连接与知识库」中粘贴命令或 JSON 配置即可接入。</p>
      </div>
    );
  }

  return (
    <div className="grid grid-cols-[240px_minmax(0,1fr)] gap-6 items-start">
      {/* Left: Server roster */}
      <aside className="space-y-1.5">
        <div className="px-1 flex items-center justify-between text-[12px] text-[var(--text-muted)]">
          <span>MCP 服务 ({servers.length})</span>
          <button type="button" onClick={load} className="hover:text-[var(--text-primary)] cursor-pointer">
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

      {/* Right: Logs + Tool Test Runner */}
      {server && (
        <div className="min-w-0 space-y-6">
          {/* Server header & stderr log tail */}
          <section className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] overflow-hidden">
            <header className="px-4 py-2.5 border-b border-[var(--border-hairline)] flex items-center justify-between gap-3">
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
              <div className="flex items-center gap-1.5 shrink-0">
                {server.logs.length > 0 && (
                  <button
                    type="button"
                    onClick={() => {
                      void navigator.clipboard.writeText(server.logs.join("\n")).then(() => {
                        setCopiedLogs(true);
                        window.setTimeout(() => setCopiedLogs(false), 2000);
                      });
                    }}
                    className="h-7 px-2 win-btn inline-flex items-center gap-1 text-[11.5px] cursor-pointer"
                  >
                    {copiedLogs ? <CheckIcon className="w-3 h-3" /> : <CopyIcon className="w-3 h-3" />}
                    复制日志
                  </button>
                )}
                <button
                  type="button"
                  disabled={!server.enabled || restarting === server.name}
                  onClick={() => void restartServer(server.name)}
                  className="h-7 px-2.5 win-btn inline-flex items-center gap-1 text-[11.5px] cursor-pointer disabled:opacity-40"
                >
                  <RefreshIcon className={`w-3 h-3 ${restarting === server.name ? "animate-spin" : ""}`} />
                  重启并拉取工具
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
                <span>实时诊断日志（stderr）</span>
                <span>{server.logs.length} 行</span>
              </div>
              {server.logs.length === 0 ? (
                <p className="text-[11.5px] text-[var(--text-muted)]">暂无 stderr 输出（服务尚未启动，或运行安静无输出）。</p>
              ) : (
                <pre className="max-h-[160px] overflow-auto glass-scroll text-[11px] leading-relaxed font-mono-num whitespace-pre-wrap break-all text-[var(--text-secondary)]">
                  {server.logs.join("\n")}
                </pre>
              )}
            </div>
          </section>

          {/* Tool Test Runner */}
          <section className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-4 space-y-4">
            <div className="flex items-center justify-between gap-2">
              <h3 className="text-[13px] font-medium">单工具试跑台</h3>
              <span className="text-[11.5px] text-[var(--text-muted)]">直接调用 MCP 服务并查看原始返回值与耗时</span>
            </div>

            {server.tools.length === 0 ? (
              <p className="text-[12px] text-[var(--text-muted)]">这个服务还没有拉取到工具列表，点击上方「重启并拉取工具」。</p>
            ) : (
              <div className="space-y-4">
                {/* Tool selector pills */}
                <div className="flex flex-wrap gap-1.5">
                  {server.tools.map((t) => (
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
                    <div className="text-[12px] text-[var(--text-secondary)] space-y-1">
                      <div className="flex items-center gap-2 text-[11.5px] text-[var(--text-muted)]">
                        <span>{tool.read_only ? "只读工具" : "可能修改数据"}</span>
                        <span>·</span>
                        <span>权限策略：{RULE_LABEL[tool.rule]}</span>
                      </div>
                      {tool.description && <p className="leading-relaxed">{tool.description}</p>}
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
                        rows={6}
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
                        <pre className="max-h-[280px] overflow-auto glass-scroll p-3.5 text-[11.5px] leading-relaxed font-mono-num whitespace-pre-wrap break-words text-[var(--text-primary)]">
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
  );
}
