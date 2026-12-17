import { useCallback, useEffect, useState } from "react";
import { CustomSelect } from "../shared/CustomSelect";
import { formatWhen } from "../shared/format";
import { HardDriveIcon, PlayIcon, RefreshIcon, RepeatIcon, ServerIcon, UploadIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { Bot, NodeView as NodeViewData } from "../shared/types";
import { Switch } from "../panel/tabs/settingsUi";

function formatUptime(secs: number): string {
  const days = Math.floor(secs / 86400);
  const hours = Math.floor((secs % 86400) / 3600);
  const mins = Math.floor((secs % 3600) / 60);
  if (days > 0) return `${days} 天 ${hours} 小时`;
  if (hours > 0) return `${hours} 小时 ${mins} 分`;
  return `${Math.max(1, mins)} 分钟`;
}

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

const STATUS_LABEL: Record<string, string> = {
  queued: "排队中",
  running: "运行中",
  done: "已完成",
  failed: "失败",
};

/** Glimpse Studio 24/7 Always-On Node page (LAN / Tailscale only). */
export function NodeView({ onOpenChat }: { onOpenChat: () => void }) {
  const [data, setData] = useState<NodeViewData | null>(null);
  const [bots, setBots] = useState<Bot[]>([]);
  const [enabled, setEnabled] = useState(false);
  const [url, setUrl] = useState("");
  const [tokenInput, setTokenInput] = useState("");
  const [autoBackup, setAutoBackup] = useState(true);
  const [autoRoutines, setAutoRoutines] = useState(true);
  const [showDeploy, setShowDeploy] = useState(false);

  const [prompt, setPrompt] = useState("");
  const [botId, setBotId] = useState("");

  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ text: string; err?: boolean } | null>(null);

  const flash = useCallback((text: string, err = false) => {
    setNotice({ text, err });
  }, []);

  const refresh = useCallback(async (syncForm = false) => {
    setBusy("refresh");
    try {
      const view = await api.nodeView();
      setData(view);
      if (syncForm) {
        setEnabled(view.enabled);
        setUrl(view.url);
        setAutoBackup(view.auto_sync_backup);
        setAutoRoutines(view.auto_sync_routines);
      }
    } catch (e) {
      flash(String(e), true);
    } finally {
      setBusy(null);
    }
  }, [flash]);

  useEffect(() => {
    void refresh(true);
    api.listBots().then(setBots).catch(() => {});
  }, [refresh]);

  const saveConfig = async () => {
    setBusy("save");
    setNotice(null);
    try {
      const view = await api.nodeSaveConfig({
        enabled,
        url: url.trim(),
        token: tokenInput.trim() || null,
        auto_sync_backup: autoBackup,
        auto_sync_routines: autoRoutines,
      });
      setData(view);
      setTokenInput("");
      if (view.online) {
        flash(`已连接常开节点 · ${view.status?.hostname ?? view.url}`);
      } else if (view.error) {
        flash(view.error, true);
      } else {
        flash("节点配置已保存");
      }
    } catch (e) {
      flash(String(e), true);
    } finally {
      setBusy(null);
    }
  };

  const dispatch = async () => {
    const text = prompt.trim();
    if (!text) return;
    setBusy("dispatch");
    setNotice(null);
    try {
      await api.nodeDispatchTask(text, botId || null);
      setPrompt("");
      flash("任务已派发到常开节点，完成后可自动或手动同步回本机");
      await refresh(false);
    } catch (e) {
      flash(String(e), true);
    } finally {
      setBusy(null);
    }
  };

  const syncResults = async () => {
    setBusy("results");
    setNotice(null);
    try {
      const n = await api.nodeSyncResults();
      flash(n > 0 ? `已将 ${n} 条节点运行结果同步回本机对话` : "没有新的待同步结果");
      await refresh(false);
    } catch (e) {
      flash(String(e), true);
    } finally {
      setBusy(null);
    }
  };

  const syncRoutines = async () => {
    setBusy("routines");
    setNotice(null);
    try {
      const n = await api.nodeSyncRoutines();
      flash(`已同步 ${n} 条例行任务与网页盯梢到常开节点`);
      await refresh(false);
    } catch (e) {
      flash(String(e), true);
    } finally {
      setBusy(null);
    }
  };

  const syncBackup = async () => {
    setBusy("backup");
    setNotice(null);
    try {
      const name = await api.nodeSyncBackup();
      flash(`已将本机备份同步到节点 · ${name}`);
      await refresh(false);
    } catch (e) {
      flash(String(e), true);
    } finally {
      setBusy(null);
    }
  };

  const st = data?.status;
  const headerMeta = data?.online && st
    ? [`在线`, st.hostname, st.platform, `已运行 ${formatUptime(st.uptime_secs)}`, `v${st.version}`, `仅局域网 / Tailscale`]
        .join(" · ")
    : data?.url
      ? `离线 · ${data.error ?? "等待连接"} · 仅局域网 / Tailscale`
      : "未配置 · 只走局域网或 Tailscale，不开公网端口";

  const botOptions = [
    { value: "", label: "默认 Glimpse" },
    ...bots.map((b) => ({ value: b.id, label: `@${b.handle} · ${b.name}` })),
  ];

  return (
    <div className="h-full overflow-y-auto glass-scroll">
      <div className="max-w-[1040px] mx-auto px-10 py-8 space-y-6">
        <header className="flex items-start justify-between gap-4 border-b border-[var(--border-hairline)] pb-4">
          <div className="min-w-0">
            <h1 className="text-[18px] font-semibold tracking-tight flex items-center gap-2">
              <ServerIcon className="w-5 h-5 text-[var(--accent)]" />
              <span>常开节点（24/7）</span>
            </h1>
            <p className={`mt-1 text-[12px] font-mono-num ${data?.online ? "text-[var(--text-secondary)]" : "text-[var(--text-muted)]"}`}>
              {headerMeta}
            </p>
          </div>
          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              disabled={busy !== null}
              onClick={() => void refresh(false)}
              className="h-8 px-3 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[12px] flex items-center gap-1.5 hover:bg-[var(--bg-subtle)] cursor-pointer disabled:opacity-50"
            >
              <RefreshIcon className={`w-3.5 h-3.5 ${busy === "refresh" ? "animate-spin" : ""}`} />
              <span>刷新状态</span>
            </button>
            <button
              type="button"
              disabled={busy !== null || !data?.online}
              onClick={() => void syncResults()}
              className="h-8 px-3 rounded-md bg-[var(--accent)] text-white text-[12px] font-medium hover:opacity-90 cursor-pointer disabled:opacity-40"
            >
              同步结果回本机{st && st.pending_sync_tasks > 0 ? ` (${st.pending_sync_tasks})` : ""}
            </button>
          </div>
        </header>

        {notice && (
          <div
            className={`px-3.5 py-2 rounded-lg border text-[12px] flex items-center justify-between gap-3 ${
              notice.err
                ? "border-[var(--danger)]/30 bg-[var(--danger-soft)] text-[var(--danger)]"
                : "border-[var(--accent)]/30 bg-[var(--accent-soft)] text-[var(--accent)]"
            }`}
          >
            <span className="truncate">{notice.text}</span>
            {!notice.err && notice.text.includes("同步回本机对话") && (
              <button type="button" onClick={onOpenChat} className="underline shrink-0 cursor-pointer">
                去对话查看
              </button>
            )}
          </div>
        )}

        {/* Metrics strip when online */}
        {data?.online && st && (
          <div className="grid grid-cols-4 gap-3">
            {[
              { label: "运行中任务", value: String(st.running_tasks) },
              { label: "待同步结果", value: String(st.pending_sync_tasks) },
              { label: "托管例行 / 盯梢", value: `${st.active_routines} / ${st.active_watches}` },
              { label: "节点备份", value: `${st.backup_count} 份 · ${formatBytes(st.backup_total_bytes)}` },
            ].map((m) => (
              <div key={m.label} className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-4 py-3">
                <div className="text-[11.5px] text-[var(--text-muted)]">{m.label}</div>
                <div className="mt-1 text-[16px] font-semibold font-mono-num">{m.value}</div>
              </div>
            ))}
          </div>
        )}

        {/* Connection & Auto-Sync Configuration */}
        <section className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-5 space-y-4">
          <div className="flex items-center justify-between gap-4">
            <div>
              <h2 className="text-[13.5px] font-medium">节点连接与自动同步</h2>
              <p className="text-[11.5px] text-[var(--text-muted)] mt-0.5">
                仅允许局域网私有 IP（192.168.x.x / 10.x.x.x）或 Tailscale（100.64.x.x / *.ts.net），拒绝公网地址。
              </p>
            </div>
            <div className="flex items-center gap-2">
              <span className="text-[12px] text-[var(--text-secondary)]">启用常开节点</span>
              <Switch checked={enabled} label="启用常开节点" onChange={setEnabled} />
            </div>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <label className="space-y-1">
              <span className="text-[11.5px] text-[var(--text-secondary)]">节点地址（局域网 / Tailscale）</span>
              <input
                type="text"
                spellCheck={false}
                value={url}
                onChange={(e) => setUrl(e.target.value)}
                placeholder="http://100.64.1.20:7427 或 http://mybox.ts.net:7427"
                className="ui-input w-full font-mono-num"
              />
            </label>
            <label className="space-y-1">
              <span className="text-[11.5px] text-[var(--text-secondary)]">
                访问 Token{data?.token_masked ? `（已保存 ${data.token_masked}）` : ""}
              </span>
              <input
                type="password"
                spellCheck={false}
                value={tokenInput}
                onChange={(e) => setTokenInput(e.target.value)}
                placeholder={data?.has_token ? "留空保持已保存的 Token" : "粘贴 Linux 节点启动时输出的 Token"}
                className="ui-input w-full font-mono-num"
              />
            </label>
          </div>

          <div className="flex items-center justify-between gap-4 pt-1 border-t border-[var(--border-hairline)]">
            <div className="flex items-center gap-6">
              <div className="flex items-center gap-2">
                <Switch checked={autoBackup} label="自动同步本机备份到节点" onChange={setAutoBackup} />
                <span className="text-[12px] text-[var(--text-secondary)]">本机备份自动同步一份到节点</span>
              </div>
              <div className="flex items-center gap-2">
                <Switch checked={autoRoutines} label="自动同步例行任务与网页盯梢" onChange={setAutoRoutines} />
                <span className="text-[12px] text-[var(--text-secondary)]">自动托管例行任务与网页盯梢</span>
              </div>
            </div>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => setShowDeploy((v) => !v)}
                className="h-8 px-3 rounded-md border border-[var(--border-hairline)] text-[12px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] cursor-pointer"
              >
                {showDeploy ? "收起部署说明" : "Linux 部署命令"}
              </button>
              <button
                type="button"
                disabled={busy !== null}
                onClick={() => void saveConfig()}
                className="h-8 px-3.5 rounded-md bg-[var(--accent)] text-white text-[12px] font-medium hover:opacity-90 cursor-pointer disabled:opacity-50"
              >
                保存并测试连接
              </button>
            </div>
          </div>

          {showDeploy && (
            <pre className="p-3 rounded-md bg-[var(--bg-subtle)] border border-[var(--border-hairline)] text-[11.5px] font-mono-num leading-relaxed overflow-x-auto text-[var(--text-secondary)]">
{`# 在常开的 Linux 机器上编译并运行（零 GUI 依赖，只绑定 Tailscale / 局域网 IP）
cd glimpse-node && cargo build --release
GLIMPSE_NODE_BIND=100.64.x.x:7427 ./target/release/glimpse-node

# 如需 systemd 常驻：
sudo cp target/release/glimpse-node /usr/local/bin/
sudo cp glimpse-node.service /etc/systemd/system/
sudo systemctl enable --now glimpse-node`}
            </pre>
          )}
        </section>

        {/* Dispatch to Node */}
        <section className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-5 space-y-3">
          <div className="flex items-center justify-between">
            <h2 className="text-[13.5px] font-medium">把活派给常开节点</h2>
            <div className="w-[210px]">
              <CustomSelect ariaLabel="指派 Bot" value={botId} options={botOptions} onChange={setBotId} />
            </div>
          </div>
          <textarea
            rows={3}
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            placeholder="输入要交给 Linux 常开节点在后台运行的任务；电脑关机或睡眠也不会中断，结果会在上线后同步回本机…"
            className="ui-input w-full !h-auto py-2 resize-none leading-relaxed"
          />
          <div className="flex justify-end">
            <button
              type="button"
              disabled={busy !== null || !data?.online || !prompt.trim()}
              onClick={() => void dispatch()}
              className="h-8 px-3.5 rounded-md bg-[var(--accent)] text-white text-[12px] font-medium flex items-center gap-1.5 hover:opacity-90 cursor-pointer disabled:opacity-40"
            >
              <PlayIcon className="w-3.5 h-3.5" />
              <span>派发给节点</span>
            </button>
          </div>

          {/* Remote task list */}
          {data && data.tasks.length > 0 && (
            <div className="pt-3 border-t border-[var(--border-hairline)] space-y-2">
              <div className="text-[11.5px] text-[var(--text-muted)]">节点任务记录（最近 {data.tasks.length} 条）</div>
              <div className="divide-y divide-[var(--border-hairline)] border-y border-[var(--border-hairline)]">
                {data.tasks.slice(0, 12).map((t) => (
                  <div key={t.id} className="py-2.5 space-y-1">
                    <div className="flex items-center justify-between gap-2 text-[12.5px]">
                      <span className="font-medium truncate">
                        {t.kind === "routine" ? "[例行/盯梢] " : ""}
                        {t.title}
                      </span>
                      <span className="shrink-0 text-[11px] font-mono-num text-[var(--text-muted)]">
                        {[
                          STATUS_LABEL[t.status] ?? t.status,
                          t.synced ? "已同步本机" : t.status === "done" ? "待同步" : "",
                          formatWhen(t.created_at),
                        ]
                          .filter(Boolean)
                          .join(" · ")}
                      </span>
                    </div>
                    {(t.output || t.error) && (
                      <p className={`text-[12px] line-clamp-2 ${t.error ? "text-[var(--danger)]" : "text-[var(--text-secondary)]"}`}>
                        {t.error ?? t.output}
                      </p>
                    )}
                  </div>
                ))}
              </div>
            </div>
          )}
        </section>

        {/* 24/7 Routines/Watches & Remote Backups */}
        <div className="grid grid-cols-2 gap-4">
          <section className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-5 space-y-3">
            <div className="flex items-center justify-between gap-2">
              <h2 className="text-[13.5px] font-medium flex items-center gap-1.5">
                <RepeatIcon className="w-4 h-4 text-[var(--text-muted)]" />
                <span>24/7 例行任务与网页盯梢</span>
              </h2>
              <button
                type="button"
                disabled={busy !== null || !data?.online}
                onClick={() => void syncRoutines()}
                className="h-7 px-2.5 rounded-md border border-[var(--border-hairline)] text-[11.5px] hover:bg-[var(--bg-subtle)] cursor-pointer disabled:opacity-40"
              >
                立即同步规则
              </button>
            </div>
            <p className="text-[12px] text-[var(--text-muted)] leading-relaxed">
              将本机已开启的定时例行任务与网页盯梢托管到常开节点。本机关机或睡眠期间，节点照常定时巡检并在网页变动时总结提醒，上线后自动同步结果。
            </p>
            <div className="text-[12px] font-mono-num text-[var(--text-secondary)]">
              {data?.online && st
                ? `节点当前托管 ${st.active_routines} 条例行任务 · ${st.active_watches} 条网页盯梢`
                : "连接节点后查看托管状态"}
            </div>
          </section>

          <section className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-5 space-y-3">
            <div className="flex items-center justify-between gap-2">
              <h2 className="text-[13.5px] font-medium flex items-center gap-1.5">
                <HardDriveIcon className="w-4 h-4 text-[var(--text-muted)]" />
                <span>本机备份异地同步</span>
              </h2>
              <button
                type="button"
                disabled={busy !== null || !data?.online}
                onClick={() => void syncBackup()}
                className="h-7 px-2.5 rounded-md border border-[var(--border-hairline)] text-[11.5px] flex items-center gap-1 hover:bg-[var(--bg-subtle)] cursor-pointer disabled:opacity-40"
              >
                <UploadIcon className="w-3 h-3" />
                <span>立即同步备份</span>
              </button>
            </div>
            {data?.last_backup_synced && (
              <div className="text-[11.5px] font-mono-num text-[var(--text-muted)]">
                最近已同步：{data.last_backup_synced}
              </div>
            )}
            {data && data.backups.length > 0 ? (
              <div className="divide-y divide-[var(--border-hairline)] border-y border-[var(--border-hairline)]">
                {data.backups.slice(0, 5).map((b) => (
                  <div key={b.name} className="py-1.5 flex items-center justify-between gap-2 text-[11.5px] font-mono-num">
                    <span className="truncate text-[var(--text-primary)]">{b.name}</span>
                    <span className="shrink-0 text-[var(--text-muted)]">
                      {formatBytes(b.bytes)} · {formatWhen(b.uploaded_at)}
                    </span>
                  </div>
                ))}
              </div>
            ) : (
              <p className="text-[12px] text-[var(--text-muted)]">节点上还没有备份副本，点击右上角或开启自动同步即可推送。</p>
            )}
          </section>
        </div>
      </div>
    </div>
  );
}
