import { useState } from "react";
import { CloseIcon, PlayIcon } from "../../../shared/icons";
import { api } from "../../../shared/ipc";
import type { McpTestResult, McpToolDebugView } from "../../../shared/types";
import { CopyButton, IconButton } from "../../../shared/ui";
import { pretty } from "./servers";

/** Arguments to start from: the required ones, or all when there are few. */
function starterArgs(schema: Record<string, unknown>): string {
  const props = Object.entries((schema.properties ?? {}) as Record<string, { type?: string; default?: unknown }>);
  const required = new Set(Array.isArray(schema.required) ? schema.required.map(String) : []);
  const EMPTY: Record<string, unknown> = { number: 0, integer: 0, boolean: false, array: [], object: {} };
  const out = props
    .filter(([name]) => required.has(name) || props.length <= 4)
    .map(([name, p]) => [name, p.default ?? EMPTY[p.type ?? ""] ?? ""]);
  return JSON.stringify(Object.fromEntries(out), null, 2);
}

/** Calls one tool by hand to see what it gives back. */
export function ToolRunner({
  server,
  tool,
  disabled,
  onClose,
}: {
  server: string;
  tool: McpToolDebugView;
  disabled: boolean;
  onClose: () => void;
}) {
  const [args, setArgs] = useState(() => starterArgs(tool.input_schema));
  const [result, setResult] = useState<McpTestResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const run = async () => {
    setError("");
    let parsed: unknown;
    try {
      parsed = JSON.parse(args.trim() || "{}");
    } catch (e) {
      setError(`参数不是合法的 JSON：${e instanceof Error ? e.message : e}`);
      return;
    }
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      setError("参数要写成 JSON 对象，比如 {}");
      return;
    }
    setBusy(true);
    try {
      setResult(await api.mcpTestTool(server, tool.name, parsed as Record<string, unknown>));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  const output = result && (result.ok ? pretty(result.output) || "没有返回内容" : (result.error ?? ""));

  return (
    <aside aria-label={`试跑 ${tool.name}`} className="ui-panel slide-in w-[380px] shrink-0 flex flex-col">
      <header className="panel-bar">
        <h2 className="min-w-0 flex-1 truncate font-code text-ui font-semibold">{tool.name}</h2>
        <IconButton label="收起" onClick={onClose}>
          <CloseIcon />
        </IconButton>
      </header>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void run();
        }}
        className="flex-1 min-h-0 overflow-y-auto glass-scroll px-[19px] pb-5 space-y-4"
      >
        <p className="leading-[1.65] text-[var(--text-secondary)]">{tool.description}</p>
        <div>
          <div className="flex items-start justify-between">
            <span className="ui-label">参数</span>
            {args !== starterArgs(tool.input_schema) && (
              <button type="button" onClick={() => setArgs(starterArgs(tool.input_schema))} className="ui-link text-ui">
                还原
              </button>
            )}
          </div>
          <textarea
            aria-label="参数"
            value={args}
            onChange={(e) => setArgs(e.target.value)}
            rows={Math.min(14, Math.max(4, args.split("\n").length))}
            spellCheck={false}
            className="ui-input block font-code"
          />
        </div>
        <div className="flex items-center gap-3">
          <button type="submit" disabled={disabled || busy} className="ui-btn-primary">
            <PlayIcon className="w-3.5 h-3.5" />
            试跑
          </button>
          {!tool.read_only && <span className="text-ui text-[var(--warning)]">会真的执行，可能改动数据</span>}
        </div>
        {error && <p className="text-ui text-[var(--danger)]">{error}</p>}
        {result && output !== null && (
          <section>
            <header className="flex items-center min-h-8">
              <span className={`flex-1 text-ui ${result.ok ? "text-[var(--text-secondary)]" : "text-[var(--danger)]"}`}>
                {result.ok ? "成功" : "失败"} · {result.elapsed_ms} 毫秒
              </span>
              <CopyButton text={output} label="复制结果" className="-mr-[6px]" />
            </header>
            <pre className="ui-inset px-4 py-3 text-ui font-code leading-[1.7] whitespace-pre-wrap break-words">{output}</pre>
          </section>
        )}
      </form>
    </aside>
  );
}
