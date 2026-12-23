import { useCallback, useEffect, useState, type FormEvent } from "react";
import { formatWhen } from "../../shared/format";
import { ArrowUpIcon, CloseIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { Bot, NodeView, RemoteNodeTask } from "../../shared/types";
import { CopyButton, EmptyState, IconButton, Switch } from "../../shared/ui";
import { Choice, MoreButton } from "../../shared/menu";
import { Fold, PanelHead, PanelHint, PanelSection } from "../../shared/panels";

const DEPLOY = `# 在常开的 Linux 机器上编译并运行，只绑定局域网或 Tailscale 地址
cd glimpse-node && cargo build --release
GLIMPSE_NODE_BIND=100.64.x.x:7427 ./target/release/glimpse-node

# 开机自动运行
sudo cp target/release/glimpse-node /usr/local/bin/
sudo cp glimpse-node.service /etc/systemd/system/
sudo systemctl enable --now glimpse-node`;

function uptime(secs: number): string {
  const days = Math.floor(secs / 86400);
  const hours = Math.floor((secs % 86400) / 3600);
  const mins = Math.max(1, Math.floor((secs % 3600) / 60));
  if (days > 0) return `${days} 天 ${hours} 小时`;
  return hours > 0 ? `${hours} 小时 ${mins} 分` : `${mins} 分钟`;
}

const megabytes = (bytes: number) => `${(bytes / 1024 / 1024).toFixed(1)} MB`;

const TASK_STATE: Record<string, string> = { queued: "排队中", running: "在做", done: "做完了", failed: "没做成" };

/** A task of the node: what it is and how it stands. What it said opens under it; why it failed shows at once. */
function TaskRow({ task: t }: { task: RemoteNodeTask }) {
  const [open, setOpen] = useState(false);
  const state = t.status === "done" ? !t.synced && "还没取回" : (TASK_STATE[t.status] ?? t.status);
  return (
    <button
      type="button"
      disabled={!t.output && !t.error}
      aria-expanded={open}
      onClick={() => setOpen((v) => !v)}
      className="ui-line w-full block text-left cursor-pointer disabled:cursor-default"
    >
      <span className="flex items-center gap-4">
        <span className="min-w-0 flex-1 truncate">{t.title}</span>
        <span className="shrink-0 text-ui text-[var(--text-muted)]">{[t.bot_handle, state, formatWhen(t.created_at)].filter(Boolean).join(" · ")}</span>
      </span>
      {(open || t.error) && (
        <span className={`mt-0.5 block text-ui leading-[1.65] whitespace-pre-wrap break-words ${open ? "" : "truncate"} ${t.error ? "text-[var(--danger)]" : "text-[var(--text-secondary)]"}`}>
          {t.error ?? t.output}
        </span>
      )}
    </button>
  );
}

/** Where the node is, how to get in, and what to keep on it without being asked. */
function Connection({ view, onSaved, onError }: { view: NodeView; onSaved: (view: NodeView) => void; onError: (e: unknown) => void }) {
  const [draft, setDraft] = useState({
    enabled: view.enabled,
    url: view.url,
    auto_sync_backup: view.auto_sync_backup,
    auto_sync_routines: view.auto_sync_routines,
  });
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const changed = token.trim() !== "" || (Object.keys(draft) as (keyof typeof draft)[]).some((k) => draft[k] !== view[k]);
  const set = (patch: Partial<typeof draft>) => setDraft((d) => ({ ...d, ...patch }));
  const save = (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    api
      .nodeSaveConfig({ ...draft, url: draft.url.trim(), token: token.trim() || null })
      .then((next) => {
        setToken("");
        onSaved(next);
      })
      .catch(onError)
      .finally(() => setBusy(false));
  };
  const switches = [
    { key: "enabled", label: "用这台节点" },
    { key: "auto_sync_routines", label: "例行任务和网页盯梢交给它" },
    { key: "auto_sync_backup", label: "每次备份也存一份过去" },
  ] as const;
  return (
      <form onSubmit={save} className="px-row pt-1 pb-2 space-y-3">
        <div>
          <label htmlFor="node-url" className="ui-label block">
            地址
          </label>
          <input
            id="node-url"
            spellCheck={false}
            title="只能是局域网或 Tailscale 地址"
            value={draft.url}
            onChange={(e) => set({ url: e.target.value })}
            placeholder="http://100.64.1.20:7427"
            className="ui-input font-code"
          />
        </div>
        <div>
          <label htmlFor="node-token" className="ui-label block">
            访问口令
          </label>
          <input
            id="node-token"
            type="password"
            value={token}
            onChange={(e) => setToken(e.target.value)}
            placeholder={view.token_masked ? `已保存 ${view.token_masked}` : "节点启动时输出的 Token"}
            className="ui-input"
          />
        </div>
        <div className="space-y-2.5 py-1">
          {switches.map((s) => (
            <div key={s.key} className="flex items-center gap-3">
              <span className="flex-1">{s.label}</span>
              <Switch label={s.label} checked={draft[s.key]} onChange={(v) => set({ [s.key]: v })} />
            </div>
          ))}
        </div>
        {(changed || !view.online) && (
          <button type="submit" disabled={busy} className="ui-btn-primary w-full">
            保存并连接
          </button>
        )}
      </form>
  );
}

/** An always-on Linux machine that carries on while this computer is off. */
export function NodePage({ onOpenChat }: { onOpenChat: () => void }) {
  const [view, setView] = useState<NodeView | null>(null);
  const [bots, setBots] = useState<Bot[]>([]);
  const [prompt, setPrompt] = useState("");
  const [botId, setBotId] = useState("");
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<{ text: string; failed?: boolean; results?: boolean } | null>(null);
  const [about, setAbout] = useState(false);
  const load = useCallback(() => api.nodeView().then(setView), []);
  useEffect(() => {
    load().catch((e) => setNotice({ text: String(e), failed: true }));
    api.listBots().then(setBots).catch(() => {});
  }, [load]);

  const attempt = async (work: () => Promise<{ text: string; results?: boolean } | null>) => {
    setBusy(true);
    setNotice(null);
    try {
      const said = await work();
      await load();
      setNotice(said);
    } catch (e) {
      setNotice({ text: String(e), failed: true });
    } finally {
      setBusy(false);
    }
  };
  const dispatch = () =>
    attempt(async () => {
      await api.nodeDispatchTask(prompt.trim(), botId || null);
      setPrompt("");
      return { text: "交给节点了，这台电脑关机也会接着做" };
    });
  const fetchResults = () =>
    attempt(async () => {
      const n = await api.nodeSyncResults();
      return n > 0 ? { text: `取回了 ${n} 条结果，放进对话里了`, results: true } : { text: "没有新的结果" };
    });

  if (!view) return notice && <p className="px-6 py-4 text-[var(--danger)]">{notice.text}</p>;
  const st = view.online ? view.status : null;
  const state = st
    ? `在线 · ${st.platform} · 开着 ${uptime(st.uptime_secs)}`
    : view.enabled && view.url
      ? (view.error ?? "连不上")
      : "只走局域网或 Tailscale";

  const connection = (
    <Connection
      view={view}
      onSaved={(next) => {
        setView(next);
        setNotice(next.error ? { text: next.error, failed: true } : { text: next.online ? "连上了" : "已保存" });
      }}
      onError={(e) => setNotice({ text: String(e), failed: true })}
    />
  );

  return (
    <div className="page-columns">
      <section aria-label="常开节点" className="ui-panel flex-1 flex flex-col">
        <PanelHead
          title={st?.hostname ?? "常开节点"}
          meta={state}
          tone={!st && view.error ? "danger" : "muted"}
          more="看它在做什么、备份和连接"
          open={about}
          onMore={st ? () => setAbout((v) => !v) : undefined}
        >
          {st && st.pending_sync_tasks > 0 && (
            <button type="button" disabled={busy} onClick={() => void fetchResults()} className="ui-btn">
              取回 {st.pending_sync_tasks} 条结果
            </button>
          )}
          <MoreButton
            size="md"
            items={[
              { label: "刷新", disabled: busy, onPick: () => void attempt(async () => null) },
              st?.pending_sync_tasks === 0 && { label: "取回结果", disabled: busy, onPick: () => void fetchResults() },
              st && {
                label: "现在同步例行任务",
                apart: true,
                disabled: busy,
                onPick: () => void attempt(async () => ({ text: `同步了 ${await api.nodeSyncRoutines()} 条例行任务和盯梢` })),
              },
              st && {
                label: "现在存一份备份",
                disabled: busy,
                onPick: () => void attempt(async () => ({ text: `备份已存到节点：${await api.nodeSyncBackup()}` })),
              },
            ]}
          />
        </PanelHead>
        <div className="flex-1 min-h-0 overflow-y-auto glass-scroll">
          {notice && (
            <p role="status" className={`px-[19px] pb-3 text-ui ${notice.failed ? "text-[var(--danger)]" : "text-[var(--text-secondary)]"}`}>
              {notice.text}
              {notice.results && (
                <button type="button" onClick={onOpenChat} data-tone="accent" className="ui-link ml-2">
                  去看
                </button>
              )}
            </p>
          )}
          {st ? (
            <>
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  void dispatch();
                }}
                className="composer mx-[19px]"
              >
                <div className="composer-line">
                  <textarea
                    aria-label="交给节点做的事"
                    value={prompt}
                    onChange={(e) => setPrompt(e.target.value)}
                    rows={1}
                    placeholder="交给它做，这台电脑关机也不会断"
                  />
                  <div className="composer-end">
                    {prompt.trim() && (
                      <Choice
                        label="交给谁"
                        value={botId}
                        options={[{ id: "", label: "Glimpse" }, ...bots.map((b) => ({ id: b.id, label: b.handle, hint: b.name }))]}
                        onChange={setBotId}
                      />
                    )}
                    <button type="submit" aria-label="交给节点" disabled={busy || !prompt.trim()} className="send-btn">
                      <ArrowUpIcon className="w-[18px] h-[18px]" />
                    </button>
                  </div>
                </div>
              </form>
              <div className="px-[7px] pt-3 pb-2">
                {view.tasks.length === 0 && <EmptyState>还没有派给它的活</EmptyState>}
                {view.tasks.map((t) => (
                  <TaskRow key={t.id} task={t} />
                ))}
              </div>
            </>
          ) : (
            <div className="mx-auto max-w-[920px] px-8 pt-[7vh] pb-9 grid grid-cols-[minmax(0,1fr)_320px] gap-x-12 items-start">
              <div>
                <h2 className="text-heading font-semibold tracking-tight">这台电脑关机，活也不停</h2>
                <p className="mt-3 text-title leading-[1.75] text-[var(--text-secondary)]">
                  找一台一直开着的 Linux 机器装上节点。例行任务、网页盯梢和派给它的活由它接着做，开机后把结果取回来。
                </p>
                <div className="-mx-row mt-4">
                  <Fold title="怎么装" value="编译、运行、开机自动启动">
                    <div className="relative mx-row mb-2">
                      <pre className="ui-inset pl-4 pr-12 py-3 overflow-x-auto glass-scroll text-ui font-code leading-[1.8] text-[var(--text-secondary)]">{DEPLOY}</pre>
                      <CopyButton text={DEPLOY} label="复制命令" className="!absolute top-1.5 right-1.5" />
                    </div>
                  </Fold>
                </div>
              </div>
              <div>
                <h2 className="px-row pb-2 font-semibold">装好后填上它输出的地址和 Token</h2>
                {connection}
              </div>
            </div>
          )}
        </div>
      </section>

      {st && about && (
        <aside aria-label="关于这台节点" className="ui-panel ui-panel-rows slide-in w-[320px] shrink-0 overflow-y-auto glass-scroll space-y-5">
          <PanelSection
            title="它在看着的"
            action={
              <IconButton label="收起" size="sm" onClick={() => setAbout(false)}>
                <CloseIcon />
              </IconButton>
            }
          >
            <PanelHint>
              {st.active_routines} 条例行任务 · {st.active_watches} 个网页
            </PanelHint>
          </PanelSection>
          <PanelSection title="备份">
            <PanelHint>{st.backup_count > 0 ? `${st.backup_count} 份 · ${megabytes(st.backup_total_bytes)}` : "节点上还没有备份"}</PanelHint>
            {view.backups.slice(0, 5).map((b) => (
              <div key={b.name} title={b.name} className="px-row py-1 flex items-center gap-3 text-ui">
                <span className="min-w-0 flex-1 truncate">{b.name}</span>
                <span className="shrink-0 text-[var(--text-muted)]">{formatWhen(b.uploaded_at)}</span>
              </div>
            ))}
          </PanelSection>
          <PanelSection title="连接">{connection}</PanelSection>
        </aside>
      )}
    </div>
  );
}
