import { useEffect, useState } from "react";
import { api } from "../../shared/ipc";
import type { ProviderKind, UseApiConfigView } from "../../shared/types";

/** Isolated UseAPI configuration cleanly nested inside the main API config box. */
export function UseApiSettings() {
  const [cfg, setCfg] = useState<UseApiConfigView | null>(null);
  const [expanded, setExpanded] = useState(false);
  const [keyInput, setKeyInput] = useState("");
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [statusMsg, setStatusMsg] = useState("");

  useEffect(() => {
    api.getUseApiConfig().then(setCfg).catch(() => {});
  }, []);

  if (!cfg) return null;

  const activeModel = cfg.backend === "local" ? cfg.local_model : cfg.cloud_model;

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
      setStatusMsg(clearKey ? "已清除独立密钥并保存" : "已保存（独立 DPAPI 密钥）");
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
    <div className="ui-block space-y-2.5">
      <div className="flex items-center justify-between gap-2">
        <div className="min-w-0 flex-1">
          <div className="text-[11px] text-[var(--text-secondary)]">
            操控档模型（UseAPI · 独立通道）
          </div>
          <div className="text-[10.5px] text-[var(--text-muted)] truncate">
            {cfg.enabled
              ? `${cfg.backend === "local" ? "本地" : "云端"}${activeModel ? ` · ${activeModel}` : ""}`
              : "未启用 · 供 4.0.0 操控模式独立配置"}
          </div>
        </div>
        <button
          type="button"
          onClick={() => setExpanded((v) => !v)}
          className="h-6 px-2.5 win-btn text-[11px] text-[var(--text-primary)] cursor-pointer shrink-0"
        >
          {expanded ? "收起配置" : "配置 UseAPI"}
        </button>
      </div>

      {expanded && (
        <div className="pt-2 border-t border-[var(--border-hairline)] space-y-2.5 text-[12px]">
          <div className="flex items-center justify-between gap-2">
            <label className="inline-flex items-center gap-1.5 text-[11.5px] cursor-pointer">
              <input
                type="checkbox"
                checked={cfg.enabled}
                onChange={(e) => setCfg({ ...cfg, enabled: e.target.checked })}
              />
              <span>启用独立通道</span>
            </label>
            <div className="ui-seg">
              {(
                [
                  ["cloud", "云端"],
                  ["local", "本地"],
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
              <div className="grid grid-cols-2 gap-2">
                <label className="space-y-1">
                  <span className="ui-label">协议</span>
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
                  <span className="ui-label">操控模型</span>
                  <input
                    value={cfg.cloud_model}
                    onChange={(e) => setCfg({ ...cfg, cloud_model: e.target.value })}
                    placeholder="computer-use-preview"
                    className="ui-input font-mono-num w-full"
                  />
                </label>
              </div>
              <label className="block space-y-1">
                <span className="ui-label">独立 Endpoint</span>
                <input
                  value={cfg.cloud_base_url}
                  onChange={(e) => setCfg({ ...cfg, cloud_base_url: e.target.value })}
                  placeholder="https://api.example.com/v1"
                  className="ui-input font-mono-num w-full"
                />
              </label>
              <div className="space-y-1">
                <div className="flex items-center justify-between text-[11px] text-[var(--text-muted)]">
                  <span>
                    独立 API Key（DPAPI）
                    {cfg.cloud_api_key_masked ? ` · ${cfg.cloud_api_key_masked}` : ""}
                  </span>
                  {cfg.has_cloud_api_key && (
                    <button
                      type="button"
                      onClick={() => void save(true)}
                      className="text-[var(--danger)] hover:underline cursor-pointer"
                    >
                      清除
                    </button>
                  )}
                </div>
                <input
                  type="password"
                  value={keyInput}
                  onChange={(e) => setKeyInput(e.target.value)}
                  placeholder={cfg.has_cloud_api_key ? "留空保持现有密钥" : "UseAPI 专用密钥"}
                  className="ui-input font-mono-num w-full"
                />
              </div>
              <div className="grid grid-cols-2 gap-2">
                <label className="space-y-1">
                  <span className="ui-label">并发上限</span>
                  <input
                    type="number"
                    min={1}
                    max={16}
                    value={cfg.cloud_concurrency}
                    onChange={(e) => setCfg({ ...cfg, cloud_concurrency: Number(e.target.value) || 1 })}
                    className="ui-input font-mono-num w-full"
                  />
                </label>
                <label className="space-y-1">
                  <span className="ui-label">速率限制（RPM）</span>
                  <input
                    type="number"
                    min={1}
                    max={600}
                    value={cfg.cloud_rate_limit_rpm}
                    onChange={(e) => setCfg({ ...cfg, cloud_rate_limit_rpm: Number(e.target.value) || 1 })}
                    className="ui-input font-mono-num w-full"
                  />
                </label>
              </div>
            </>
          ) : (
            <div className="grid grid-cols-2 gap-2">
              <label className="space-y-1">
                <span className="ui-label">本地服务地址</span>
                <input
                  value={cfg.local_base_url}
                  onChange={(e) => setCfg({ ...cfg, local_base_url: e.target.value })}
                  placeholder="http://127.0.0.1:11434/v1"
                  className="ui-input font-mono-num w-full"
                />
              </label>
              <label className="space-y-1">
                <span className="ui-label">本地模型 ID</span>
                <input
                  value={cfg.local_model}
                  onChange={(e) => setCfg({ ...cfg, local_model: e.target.value })}
                  placeholder="ui-tars"
                  className="ui-input font-mono-num w-full"
                />
              </label>
            </div>
          )}

          <div className="grid grid-cols-2 gap-2">
            <label className="space-y-1">
              <span className="ui-label">单任务花费上限（USD）</span>
              <input
                type="number"
                min={0}
                step={0.1}
                value={cfg.max_cost_usd_per_task}
                onChange={(e) => setCfg({ ...cfg, max_cost_usd_per_task: Number(e.target.value) || 0 })}
                className="ui-input font-mono-num w-full"
              />
            </label>
            <label className="space-y-1">
              <span className="ui-label">单任务步数上限</span>
              <input
                type="number"
                min={0}
                max={500}
                value={cfg.max_steps_per_task}
                onChange={(e) => setCfg({ ...cfg, max_steps_per_task: Number(e.target.value) || 0 })}
                className="ui-input font-mono-num w-full"
              />
            </label>
          </div>

          <label className="flex items-center justify-between gap-2 text-[11.5px] text-[var(--text-secondary)] cursor-pointer">
            <span>在对话模式栏显示「操控」入口（开发中）</span>
            <input
              type="checkbox"
              checked={cfg.show_control_mode_debug}
              onChange={(e) => setCfg({ ...cfg, show_control_mode_debug: e.target.checked })}
            />
          </label>

          <div className="flex items-center justify-between gap-2 pt-1">
            <span className="text-[11px] text-[var(--text-muted)] truncate">{statusMsg}</span>
            <div className="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                disabled={testing}
                onClick={() => void testConn()}
                className="h-7 px-2.5 win-btn text-[11.5px] cursor-pointer disabled:opacity-50"
              >
                测试连通性
              </button>
              <button
                type="button"
                disabled={saving}
                onClick={() => void save(false)}
                className="ui-btn-primary !h-7 px-3 disabled:opacity-50"
              >
                保存
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
