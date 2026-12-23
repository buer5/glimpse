import { useEffect, useState, type FormEvent } from "react";
import { api } from "../../../shared/ipc";
import type { McpCatalogEntry } from "../../../shared/types";
import { Choice } from "../../../shared/menu";
import { SearchField } from "../../../shared/ui";

const ALL = "全部种类";

/** What a server of the catalogue needs before it can start: a path, a key. */
function Setup({ entry, busy, onInstall, onCancel }: { entry: McpCatalogEntry; busy: boolean; onInstall: (arg: string, env: Record<string, string>) => void; onCancel: () => void }) {
  const [arg, setArg] = useState("");
  const [env, setEnv] = useState<Record<string, string>>({});
  const submit = (e: FormEvent) => {
    e.preventDefault();
    onInstall(arg.trim(), Object.fromEntries(Object.entries(env).filter(([, v]) => v.trim()).map(([k, v]) => [k, v.trim()])));
  };
  return (
    <form onSubmit={submit} className="px-row pt-1 pb-3 flex flex-wrap items-center gap-1.5">
      {entry.arg_hint && (
        <input autoFocus aria-label={entry.arg_hint} value={arg} onChange={(e) => setArg(e.target.value)} placeholder={entry.arg_hint} className="ui-input flex-1 min-w-[220px]" />
      )}
      {entry.env_keys.map((k) => (
        <input
          key={k}
          type="password"
          aria-label={k}
          value={env[k] ?? ""}
          onChange={(e) => setEnv((cur) => ({ ...cur, [k]: e.target.value }))}
          placeholder={`${k}，加密存在本机`}
          className="ui-input flex-1 min-w-[260px]"
        />
      ))}
      <button type="button" onClick={onCancel} className="ui-btn">
        取消
      </button>
      <button type="submit" disabled={busy || (entry.arg_hint !== null && !arg.trim())} className="ui-btn-primary">
        接入
      </button>
    </form>
  );
}

/** Connects a server: from its own instructions, or from the ones Glimpse knows. */
export function AddServer({ installed, onAdded }: { installed: string[]; onAdded: (name: string | null) => void }) {
  const [text, setText] = useState("");
  const [catalog, setCatalog] = useState<McpCatalogEntry[]>([]);
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState(ALL);
  const [setup, setSetup] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [remote, setRemote] = useState<string[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    api.mcpCatalog().then(setCatalog).catch(() => {});
  }, []);

  const attempt = async (work: () => Promise<void>) => {
    setError("");
    setRemote([]);
    setBusy(true);
    try {
      await work();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  const addPasted = () =>
    attempt(async () => {
      const skipped = await api.addMcpServers(text);
      setRemote(skipped);
      // The addresses of remote servers are in the pasted text.
      if (skipped.length === 0) {
        setText("");
        onAdded(null);
      }
    });
  const install = (entry: McpCatalogEntry, arg: string, env: Record<string, string>) =>
    attempt(async () => {
      await api.installMcpCatalogServer(entry.name, entry.command, arg ? [...entry.args, arg] : entry.args, env);
      onAdded(entry.name);
    });

  const q = query.trim().toLowerCase();
  const has = new Set(installed.map((n) => n.toLowerCase()));
  const shown = catalog.filter(
    (c) => (category === ALL || c.category === category) && [c.name, c.description, c.category].some((t) => t.toLowerCase().includes(q))
  );

  return (
    <section aria-label="接入 MCP 服务" className="ui-panel flex-1 overflow-y-auto glass-scroll">
      <div className="mx-auto max-w-[760px] px-8 pt-[9vh] pb-8">
        <h1 className="mb-6 text-center text-display font-semibold tracking-tight">接入 MCP 服务</h1>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void addPasted();
          }}
          data-big="true"
          className="composer"
        >
          <div className="composer-line">
            <textarea
              aria-label="启动命令或 JSON 配置"
              value={text}
              onChange={(e) => setText(e.target.value)}
              spellCheck={false}
              placeholder="粘贴服务说明里的启动命令或 JSON 配置"
              className="font-code !text-ui"
            />
            <span className="col-span-2 self-center pl-2.5 text-ui text-[var(--text-muted)]">它会作为程序在这台电脑上运行，只接入信得过的来源</span>
            <div className="composer-end">
              <button type="submit" disabled={busy || !text.trim()} className="ui-btn-primary !rounded-xl">
                接入
              </button>
            </div>
          </div>
        </form>
        {remote.length > 0 && (
          <p className="mt-3 text-ui text-[var(--text-secondary)]">
            {remote.join("、")} 是远程服务，可以换成 <span className="font-code">{"npx -y mcp-remote <地址>"}</span> 接入。
          </p>
        )}
        {error && <p className="mt-3 text-ui whitespace-pre-wrap break-words text-[var(--danger)]">{error}</p>}

        {catalog.length > 0 && (
          <>
            <div className="mt-9 flex items-center gap-1.5">
              <h2 className="flex-1 text-title font-semibold">常用的服务</h2>
              <Choice
                label="看哪一类"
                value={category}
                options={[ALL, ...new Set(catalog.map((c) => c.category))].map((c) => ({ id: c, label: c }))}
                onChange={setCategory}
              />
              <SearchField label="搜索服务" placeholder="搜索" value={query} onChange={setQuery} className="w-[160px]" />
            </div>
            <div className="mt-2 -mx-row">
              {shown.map((entry) => (
                <div key={entry.id}>
                  <div data-row title={`${entry.command} ${entry.args.join(" ")}`} className="ui-line ui-list-item flex items-center gap-4 min-h-[44px] !py-1">
                    <span className="w-[120px] shrink-0 truncate font-semibold">{entry.name}</span>
                    <span className="min-w-0 flex-1 text-ui leading-[1.6] text-[var(--text-muted)]">{entry.description}</span>
                    {has.has(entry.name.toLowerCase()) ? (
                      <span className="shrink-0 px-3 text-ui text-[var(--text-muted)]">已接入</span>
                    ) : (
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => {
                          if (entry.arg_hint || entry.env_keys.length > 0) setSetup(setup === entry.id ? null : entry.id);
                          else void install(entry, "", {});
                        }}
                        className={`ui-btn shrink-0 hover:!bg-[var(--bg-press)] ${setup === entry.id ? "" : "on-point"}`}
                      >
                        接入
                      </button>
                    )}
                  </div>
                  {setup === entry.id && (
                    <Setup entry={entry} busy={busy} onInstall={(arg, env) => void install(entry, arg, env)} onCancel={() => setSetup(null)} />
                  )}
                </div>
              ))}
              {shown.length === 0 && <p className="px-row py-2 text-ui text-[var(--text-muted)]">没有找到</p>}
            </div>
          </>
        )}
      </div>
    </section>
  );
}
