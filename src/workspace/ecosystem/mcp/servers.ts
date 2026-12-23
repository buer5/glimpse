import { useCallback, useEffect, useState } from "react";
import { api } from "../../../shared/ipc";
import type { CrudAction, McpServerDebugView, McpServerView, McpToolDebugView, McpToolRule } from "../../../shared/types";
import type { Tone } from "../../../shared/panels";

/** A connected server: what it is, how it runs, and its tools with what each of them does to things. */
export type Server = Omit<McpServerDebugView, "tools"> & {
  tools: (McpToolDebugView & { category: CrudAction })[];
} & Pick<McpServerView, "env" | "progress" | "tokens">;

export const RULES: { id: McpToolRule; label: string }[] = [
  { id: "ask", label: "先问我" },
  { id: "allow", label: "直接执行" },
  { id: "off", label: "不给用" },
];

export function serverStatus(s: Server): { line: string; tone: Tone } {
  if (!s.enabled) return { line: "已停用", tone: "muted" };
  if (s.starting) return { line: s.progress ?? "正在启动", tone: "accent" };
  if (s.error) return { line: "没起来", tone: "danger" };
  const tools = `${s.tools.length} 个工具`;
  return { line: s.running ? `运行中 · ${tools}` : `用到时启动 · ${tools}`, tone: "muted" };
}

/** The connected servers, kept up to date while the page shows. */
export function useServers() {
  const [servers, setServers] = useState<Server[] | null>(null);
  const [error, setError] = useState("");
  const load = useCallback(async () => {
    try {
      const [live, stored] = await Promise.all([api.mcpDebugView(), api.mcpServers()]);
      setServers(
        live.map((s) => {
          const own = stored.find((v) => v.name === s.name);
          const tools = s.tools.map((t) => ({ ...t, category: own?.tools.find((v) => v.name === t.name)?.crud_category ?? (t.read_only ? "read" : "update") }));
          return { ...s, tools, env: own?.env ?? [], progress: own?.progress ?? null, tokens: own?.tokens ?? 0 };
        })
      );
    } catch (e) {
      setError(String(e));
    }
  }, []);
  // A start sends no news until it ends, and logs send none at all.
  const starting = servers?.some((s) => s.starting) ?? false;
  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(), starting ? 1000 : 3000);
    const un = api.onMcp(() => void load());
    return () => {
      window.clearInterval(timer);
      un.then((fn) => fn());
    };
  }, [load, starting]);
  return { servers, load, error };
}

/** JSON laid out to be read; anything else as it is. */
export function pretty(raw: string): string {
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
}
