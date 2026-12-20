import { useEffect, useState } from "react";
import { api } from "../../shared/ipc";
import type { ProviderKind, UseApiConfigView } from "../../shared/types";

/** Isolated configuration card for Computer Use (`control` mode) in Settings → Model. */
export function UseApiSettings() {
  const [cfg, setCfg] = useState<UseApiConfigView | null>(null);
  const [keyInput, setKeyInput] = useState("");
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [statusMsg, setStatusMsg] = useState("");

  useEffect(() => {
    api.getUseApiConfig().then(setCfg).catch(() => {});
  }, []);

  if (!cfg) return null;

  const save = async (clearKey = false) => {
    setSaving(true);
    setStatusMsg("");
    try {
      const saved = await api.saveUseApiConfig({
        enabled: cfg.enabled,
        backend: cfg.backend,
        cloud_provider: cfg.cloud_provider,
        cloud_base_url: cfg.cloud_base_url,
        cloud_model: cfg.cloud_model,
        cloud_api_key: clearKey ? null : keyInput.trim() || null,
        clear_cloud_api_key: clearKey || undefined,
        cloud_concurrency: cfg.cloud_concurrency,
        cloud_rate_limit_rpm: cfg.cloud_rate_limit_rpm,
        local_base_url: cfg.local_base_url,
        local_model: cfg.local_model,
        max_cost_usd_per_task: cfg.max_cost_usd_per_task,
        max_steps_per_task: cfg.max_steps_per_task,
        show_control_mode_debug: cfg.show_control_mode_debug,
      });
      setCfg(saved);
      setKeyInput("");
      setStatusMsg(clearKey ? "已清除独立密钥并保存" : "已保存（密钥使用 DPAPI 独立加密）");
    } catch (e) {
      setStatusMsg(String(e));
    } finally {
      setSaving(false);
    }
  };

  const testConn = async () => {
    setTesting(true);
    setStatusMsg("正在检测连通性…");
    try {
      const msg = await api.testUseApiConnection();
      setStatusMsg(msg);
    } catch (e) {
      setStatusMsg(String(e));
    } finally {
      setTesting(false);
    }
  };

  return (
    <section className="space-y-3 pt-2">
      <div className="flex items-center justify-between gap-2">
        <div>
          <h2 className="text-[13px] font-medium text-[var(--text-primary)]">
            操控模式（UseAPI）
          </h2>
          <p className="text-[11.5px] text-[var(--text-muted)]">
            与主对话 API 完全解耦，专供后续 4.0.0 屏幕操控模式使用，独立 DPAPI 密钥与预算上限。
          </p>
        </div>
        <label className="inline-flex items-center gap-1.5 text-[12px] cursor-pointer">
          <input
            type="checkbox"
            checked={cfg.enabled}
            onChange={(e) => setCfg({ ...cfg, enabled: e.target.checked })}
          />
          <span>启用通道</span>
        </label>
      </div>

      <div className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-4 space-y-3.5 text-[12.5px]">
        <div className="flex items-center justify-between gap-3">
          <span className="text-[var(--text-secondary)]">后端类型</span>
          <div className="ui-seg">
            {(
              [
                ["cloud", "云端（Cloud）"],
                ["local", "本地（Local）"],
              ] as const
            ).map(([v, label]) => (
              <button
                key={v}
                type="button"
                data-active={cfg.backend === v}
                onClick={() => setCfg({ ...cfg, backend: v })}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        {cfg.backend === "cloud" ? (
          <>
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              <label className="space-y-1">
                <span className="text-[11.5px] text-[var(--text-muted)]">协议</span>
                <select
                  value={cfg.cloud_provider}
                  onChange={(e) => setCfg({ ...cfg, cloud_provider: e.target.value as ProviderKind })}
                  className="ui-input w-full"
                >
                  <option value="OpenAiCompatible">OpenAI 兼容</option>
                  <option value="Claude">Claude</option>
                  <option value="Gemini">Gemini</option>
                </select>
              </label>
              <label className="space-y-1">
                <span className="text-[11.5px] text-[var(--text-muted)]">操控模型</span>
                <input
                  value={cfg.cloud_model}
                  onChange={(e) => setCfg({ ...cfg, cloud_model: e.target.value })}
                  placeholder="例如：computer-use-preview"
                  className="ui-input w-full"
                />
              </label>
            </div>

            <label className="block space-y-1">
              <span className="text-[11.5px] text-[var(--text-muted)]">独立 Endpoint</span>
              <input
                value={cfg.cloud_base_url}
                onChange={(e) => setCfg({ ...cfg, cloud_base_url: e.target.value })}
                placeholder="https://api.example.com/v1"
                className="ui-input w-full"
              />
            </label>

            <div className="space-y-1">
              <div className="flex items-center justify-between text-[11.5px] text-[var(--text-muted)]">
                <span>
                  独立 API Key（DPAPI 加密）
                  {cfg.cloud_api_key_masked ? ` · 当前 ${cfg.cloud_api_key_masked}` : ""}
                </span>
                {cfg.has_cloud_api_key && (
                  <button
                    type="button"
                    onClick={() => void save(true)}
                    className="text-[var(--danger)] hover:underline cursor-pointer"
                  >
                    清除密钥
                  </button>
                )}
              </div>
              <input
                type="password"
                value={keyInput}
                onChange={(e) => setKeyInput(e.target.value)}
                placeholder={cfg.has_cloud_api_key ? "留空保持现有密钥不变" : "填写 UseAPI 专用密钥"}
                className="ui-input w-full"
              />
            </div>

            <div className="grid grid-cols-2 gap-3">
              <label className="space-y-1">
                <span className="text-[11.5px] text-[var(--text-muted)]">最大并发</span>
                <input
                  type="number"
                  min={1}
                  max={16}
                  value={cfg.cloud_concurrency}
                  onChange={(e) => setCfg({ ...cfg, cloud_concurrency: Number(e.target.value) || 1 })}
                  className="ui-input w-full font-mono-num"
                />
              </label>
              <label className="space-y-1">
                <span className="text-[11.5px] text-[var(--text-muted)]">速率限制（RPM）</span>
                <input
                  type="number"
                  min={1}
                  max={600}
                  value={cfg.cloud_rate_limit_rpm}
                  onChange={(e) => setCfg({ ...cfg, cloud_rate_limit_rpm: Number(e.target.value) || 1 })}
                  className="ui-input w-full font-mono-num"
                />
              </label>
            </div>
          </>
        ) : (
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <label className="space-y-1">
              <span className="text-[11.5px] text-[var(--text-muted)]">本地推理服务地址</span>
              <input
                value={cfg.local_base_url}
                onChange={(e) => setCfg({ ...cfg, local_base_url: e.target.value })}
                placeholder="http://127.0.0.1:11434/v1"
                className="ui-input w-full"
              />
            </label>
            <label className="space-y-1">
              <span className="text-[11.5px] text-[var(--text-muted)]">本地模型 ID</span>
              <input
                value={cfg.local_model}
                onChange={(e) => setCfg({ ...cfg, local_model: e.target.value })}
                placeholder="例如：ui-tars / qwen2.5-vl"
                className="ui-input w-full"
              />
            </label>
          </div>
        )}

        <div className="grid grid-cols-2 gap-3 pt-1 border-t border-[var(--border-hairline)]">
          <label className="space-y-1">
            <span className="text-[11.5px] text-[var(--text-muted)]">单任务花费上限（USD，0 不限）</span>
            <input
              type="number"
              min={0}
              step={0.1}
              value={cfg.max_cost_usd_per_task}
              onChange={(e) => setCfg({ ...cfg, max_cost_usd_per_task: Number(e.target.value) || 0 })}
              className="ui-input w-full font-mono-num"
            />
          </label>
          <label className="space-y-1">
            <span className="text-[11.5px] text-[var(--text-muted)]">单任务步数上限（0 不限）</span>
            <input
              type="number"
              min={0}
              max={500}
              value={cfg.max_steps_per_task}
              onChange={(e) => setCfg({ ...cfg, max_steps_per_task: Number(e.target.value) || 0 })}
              className="ui-input w-full font-mono-num"
            />
          </label>
        </div>

        <label className="flex items-center justify-between gap-3 pt-1 cursor-pointer">
          <span className="text-[12px] text-[var(--text-secondary)]">
            在对话模式栏显示「操控」入口（开发中 / 仅调试）
          </span>
          <input
            type="checkbox"
            checked={cfg.show_control_mode_debug}
            onChange={(e) => setCfg({ ...cfg, show_control_mode_debug: e.target.checked })}
          />
        </label>

        <div className="flex flex-wrap items-center justify-between gap-2 pt-2">
          <span className="text-[11.5px] text-[var(--text-muted)] min-w-0 truncate">{statusMsg}</span>
          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              disabled={testing}
              onClick={() => void testConn()}
              className="h-8 px-3 win-btn text-[12px] cursor-pointer disabled:opacity-50"
            >
              测试连通性
            </button>
            <button
              type="button"
              disabled={saving}
              onClick={() => void save(false)}
              className="ui-btn-primary !h-8 px-4 disabled:opacity-50"
            >
              保存 UseAPI
            </button>
          </div>
        </div>
      </div>
    </section>
  );
}
