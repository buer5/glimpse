import type { McpServerView, McpToolRule, McpToolView } from "./types";

/** The MCP servers the browser preview shows; nothing here runs inside the app. */

const START_MS = 1600;

const lookup = (name: string, description: string): McpToolView => ({ name, description, read_only: true, rule: "allow", crud_category: "read" });
const change = (name: string, description: string): McpToolView => ({ name, description, read_only: false, rule: "ask", crud_category: "create" });

/** What a server lists once it runs. */
const OFFERS: Record<string, McpToolView[]> = {
  filesystem: [
    lookup("read_text_file", "Read the complete contents of a file from the file system as text."),
    lookup("list_directory", "Get a detailed listing of all files and directories in a specified path."),
    lookup("search_files", "Recursively search for files and directories matching a pattern."),
    change("write_file", "Create a new file or completely overwrite an existing file with new content."),
    change("edit_file", "Make line-based edits to a text file."),
    change("move_file", "Move or rename files and directories."),
  ],
  github: [
    lookup("list_issues", "List issues in a GitHub repository with filtering options."),
    lookup("search_repositories", "Search for GitHub repositories."),
    change("create_issue", "Create a new issue in a GitHub repository."),
    change("create_or_update_file", "Create or update a single file in a GitHub repository."),
  ],
  context7: [
    lookup("resolve-library-id", "Resolves a package or product name to a Context7-compatible library ID."),
    lookup("get-library-docs", "Fetches up-to-date documentation for a library."),
  ],
};
const ANY_OFFER = [lookup("search", "Search the service."), change("update", "Change an entry in the service.")];

const NO_TOKEN = [
  "「github」启动失败：连接已断开",
  "服务器输出（stderr 最后 2 行）：",
  "Error: GITHUB_PERSONAL_ACCESS_TOKEN environment variable is not set",
  "Node.js v22.11.0",
  "（进程已退出，退出码 1）",
].join("\n");

const added = (name: string, command: string, env: string[] = []): McpServerView => ({
  name,
  command,
  env,
  enabled: true,
  starting: false,
  progress: null,
  error: null,
  tools: [],
  tokens: 0,
});

const tokensOf = (tools: McpToolView[]) => tools.filter((t) => t.rule !== "off").length * 160;

let servers: McpServerView[] = [
  {
    ...added("filesystem", "npx -y @modelcontextprotocol/server-filesystem D:\\Notes"),
    tools: OFFERS.filesystem,
    tokens: tokensOf(OFFERS.filesystem),
  },
  { ...added("github", "npx -y @modelcontextprotocol/server-github"), error: NO_TOKEN },
  {
    ...added("context7", "npx -y @upstash/context7-mcp@latest --api-key ***"),
    starting: true,
    progress: "已 14 秒 · npm warn exec The following package was not found and will be installed: @upstash/context7-mcp",
  },
];

const listeners = new Set<(servers: McpServerView[]) => void>();

function publish(next: McpServerView[]): McpServerView[] {
  servers = next;
  listeners.forEach((cb) => cb(servers));
  return servers;
}

const find = (name: string) => servers.find((s) => s.name === name);

function patch(name: string, fields: Partial<McpServerView>): McpServerView[] {
  return publish(
    servers.map((s) => (s.name === name ? { ...s, ...fields, tokens: tokensOf(fields.tools ?? s.tools) } : s))
  );
}

async function start(name: string): Promise<McpServerView[]> {
  patch(name, { starting: true, progress: null, error: null });
  await new Promise((r) => setTimeout(r, START_MS));
  const server = find(name);
  if (!server?.enabled) throw `「${name}」已经移除或停用`;
  if (name === "github" && server.env.length === 0) {
    patch(name, { starting: false, progress: null, error: NO_TOKEN });
    throw NO_TOKEN;
  }
  const tools = server.tools.length > 0 ? server.tools : (OFFERS[name] ?? ANY_OFFER);
  return patch(name, { starting: false, progress: null, tools });
}

interface ConfigEntry {
  command?: string;
  args?: string[];
  env?: Record<string, string>;
  url?: string;
}

function parseJson(text: string): [string, ConfigEntry][] {
  try {
    const config = JSON.parse(text);
    return Object.entries<ConfigEntry>(config.mcpServers ?? config);
  } catch (e) {
    throw `不是有效的 JSON：${(e as Error).message}`;
  }
}

/** `NAME=value npx -y @scope/some-server D:\Notes` */
function parseCommand(line: string): [string, ConfigEntry][] {
  const words = line.split(/\s+/);
  const first = words.findIndex((w) => !/^[A-Z_][A-Z0-9_]*=/.test(w));
  const [command, ...args] = words.slice(first);
  const id = args.find((w) => !w.startsWith("-")) ?? command;
  const base = id.split(/[\\/]/).pop()!.split("@")[0];
  const name = base.split("-").filter((part) => part !== "mcp" && part !== "server").join("-");
  const env = Object.fromEntries(words.slice(0, first).map((w) => w.split("=", 2)));
  return [[name || base, { command, args, env }]];
}

export const previewMcp = {
  servers: () => servers,
  async add(text: string): Promise<string[]> {
    const entries = text.trim().startsWith("{") ? parseJson(text) : parseCommand(text.trim());
    const local = entries.filter(([, entry]) => entry.command);
    for (const [name, { command, args, env }] of local) {
      const server = added(name, [command, ...(args ?? [])].join(" "), Object.keys(env ?? {}));
      publish(find(name) ? servers.map((s) => (s.name === name ? server : s)) : [...servers, server]);
      start(name).catch(() => {});
    }
    return entries.filter((entry) => !local.includes(entry)).map(([name]) => name);
  },
  setEnabled(name: string, enabled: boolean): McpServerView[] {
    patch(name, { enabled, starting: false, error: null });
    if (enabled && find(name)?.tools.length === 0) start(name).catch(() => {});
    return servers;
  },
  remove: (name: string) => publish(servers.filter((s) => s.name !== name)),
  restart: start,
  setRule(server: string, tool: string, rule: McpToolRule): McpServerView[] {
    const tools = find(server)!.tools.map((t) => (t.name === tool ? { ...t, rule } : t));
    return patch(server, { tools });
  },
  async alwaysAllow(exposed: string): Promise<void> {
    const [, server, tool] = exposed.split("__");
    if (!find(server)?.tools.some((t) => t.name === tool)) throw "这个工具已经不在了";
    previewMcp.setRule(server, tool, "allow");
  },
  subscribe(cb: (servers: McpServerView[]) => void): () => void {
    listeners.add(cb);
    return () => listeners.delete(cb);
  },
};
