import { useEffect, useState } from "react";
import { CustomSelect } from "../../shared/CustomSelect";
import { api } from "../../shared/ipc";
import { NumberInput } from "../../shared/Pickers";
import type { ControlSafetyTier, ProviderKind, UseApiConfigView, UseApiRoutingMode } from "../../shared/types";
import { Switch } from "./settingsUi";

const USE_API_PROVIDERS = [
  { value: "OpenAiCompatible", label: "OpenAI 兼容" },
  { value: "Claude", label: "Claude" },
  { value: "Gemini", label: "Gemini" },
];

const ROUTING_MODES: { value: UseApiRoutingMode; label: string }[] = [
  { value: "hybrid", label: "混合（本地快执行 + 云端规划）" },
  { value: "cloud_only", label: "纯云端 UseAPI" },
  { value: "local_only", label: "纯本地模型" },
];

const SAFETY_TIERS: { value: ControlSafetyTier; label: string }[] = [
  { value: "dry_run", label: "Dry-Run 预览" },
  { value: "confirm_every", label: "安全确认" },
  { value: "guarded_auto", label: "自动执行" },
];

/** Control-tier model input matching the main tier fields, with optional independent UseAPI overrides. */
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

  const isLocal = cfg.backend === "local";
  const activeModel = isLocal ? cfg.local_model : cfg.cloud_model;

  const setActiveModel = (val: string) => {
    setCfg((prev) => {
      if (!prev) return prev;
      return prev.backend === "local" ? { ...prev, local_model: val } : { ...prev, cloud_model: val };
    });
  };

  const save = async (next: UseApiConfigView = cfg, clearKey = false) => {
    setSaving(true);
    setStatusMsg("");
    const hasConfiguredModel =
      Boolean(next.cloud_model.trim()) ||
      Boolean(next.local_model.trim()) ||
      Boolean(keyInput.trim());
    const effectiveEnabled = next.enabled || hasConfiguredModel;
    try {
      const saved = await api.saveUseApiConfig({
        enabled: effectiveEnabled,
        backend: next.backend,
        cloud_provider: next.cloud_provider,
        cloud_base_url: next.cloud_base_url,
        cloud_model: next.cloud_model,
        cloud_api_key: clearKey ? null : keyInput.trim() || null,
        clear_cloud_api_key: clearKey || undefined,
        cloud_concurrency: next.cloud_concurrency,
        cloud_rate_limit_rpm: next.cloud_rate_limit_rpm,
        local_base_url: next.local_base_url,
        local_model: next.local_model,
        max_cost_usd_per_task: next.max_cost_usd_per_task,
        max_steps_per_task: next.max_steps_per_task,
        show_control_mode_debug: next.show_control_mode_debug,
        routing_mode: next.routing_mode,
        safety_tier: next.safety_tier,
        voice_feedback: next.voice_feedback,
      });
      setCfg(saved);
      setKeyInput("");
      setStatusMsg(clearKey ? "已清除独立密钥并保存" : "已保存");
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
    <div className="space-y-2.5">
      <label className="block">
        <div className="flex items-center justify-between gap-2 mb-1">
          <span className="ui-label !mb-0">操控档模型</span>
          <button
            type="button"
            onClick={() => setExpanded((v) => !v)}
            className="text-[11px] text-[var(--accent)] hover:underline cursor-pointer shrink-0"
          >
            {expanded ? "收起通道设置" : "独立通道设置"}
          </button>
        </div>
        <input
          type="text"
          spellCheck={false}
          value={activeModel}
          onChange={(e) => setActiveModel(e.target.value)}
          onBlur={() => void save(cfg)}
          placeholder="留空待配 · 可选独立 Endpoint、DPAPI 密钥或本地服务"
          className="ui-input font-mono-num"
        />
      </label>

      {expanded && (
        <div className="pt-2.5 border-t border-[var(--border-hairline)] space-y-2.5 text-[12px] ui-pop">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11.5px] text-[var(--text-secondary)]">启用独立通道</span>
            <Switch
              label="启用独立通道"
              checked={cfg.enabled}
              onChange={(v) => setCfg({ ...cfg, enabled: v })}
            />
          </div>

          <div className="flex items-center justify-between gap-2">
            <span className="ui-label !mb-0">后端类型</span>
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

          {!isLocal ? (
            <>
              <div className="grid grid-cols-2 gap-2">
                <div className="space-y-1">
                  <span className="ui-label">协议</span>
                  <CustomSelect
                    ariaLabel="操控通道协议"
                    value={cfg.cloud_provider}
                    options={USE_API_PROVIDERS}
                    onChange={(v) => setCfg({ ...cfg, cloud_provider: v as ProviderKind })}
                    className="w-full"
                  />
                </div>
                <label className="space-y-1">
                  <span className="ui-label">并发上限</span>
                  <NumberInput
                    ariaLabel="并发上限"
                    min={1}
                    max={16}
                    step={1}
                    value={cfg.cloud_concurrency}
                    onChange={(v) => setCfg({ ...cfg, cloud_concurrency: Math.max(1, Number(v) || 1) })}
                    className="w-full"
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
                      onClick={() => void save(cfg, true)}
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
                  <span className="ui-label">速率限制（RPM）</span>
                  <NumberInput
                    ariaLabel="速率限制"
                    min={1}
                    max={600}
                    step={5}
                    value={cfg.cloud_rate_limit_rpm}
                    onChange={(v) => setCfg({ ...cfg, cloud_rate_limit_rpm: Math.max(1, Number(v) || 1) })}
                    className="w-full"
                  />
                </label>
                <label className="space-y-1">
                  <span className="ui-label">单任务步数上限</span>
                  <NumberInput
                    ariaLabel="单任务步数上限"
                    min={0}
                    max={500}
                    step={5}
                    value={cfg.max_steps_per_task}
                    onChange={(v) => setCfg({ ...cfg, max_steps_per_task: Math.max(0, Number(v) || 0) })}
                    className="w-full"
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
                <span className="ui-label">单任务步数上限</span>
                <NumberInput
                  ariaLabel="单任务步数上限"
                  min={0}
                  max={500}
                  step={5}
                  value={cfg.max_steps_per_task}
                  onChange={(v) => setCfg({ ...cfg, max_steps_per_task: Math.max(0, Number(v) || 0) })}
                  className="w-full"
                />
              </label>
            </div>
          )}

          <div className="grid grid-cols-2 gap-2">
            <div className="space-y-1">
              <span className="ui-label">推理路由策略</span>
              <CustomSelect
                ariaLabel="推理路由策略"
                value={cfg.routing_mode}
                options={ROUTING_MODES}
                onChange={(v) => setCfg({ ...cfg, routing_mode: v as UseApiRoutingMode })}
                className="w-full"
              />
            </div>
            <div className="space-y-1">
              <span className="ui-label">默认执行档位</span>
              <CustomSelect
                ariaLabel="默认执行档位"
                value={cfg.safety_tier}
                options={SAFETY_TIERS}
                onChange={(v) => setCfg({ ...cfg, safety_tier: v as ControlSafetyTier })}
                className="w-full"
              />
            </div>
          </div>

          <div className="grid grid-cols-2 gap-2 items-end">
            <label className="space-y-1">
              <span className="ui-label">单任务花费上限（USD）</span>
              <NumberInput
                ariaLabel="单任务花费上限"
                min={0}
                step={0.1}
                value={cfg.max_cost_usd_per_task}
                onChange={(v) => setCfg({ ...cfg, max_cost_usd_per_task: Math.max(0, Number(v) || 0) })}
                className="w-full"
              />
            </label>
            <div className="flex items-center justify-between gap-2 h-8 text-[11.5px] text-[var(--text-secondary)]">
              <span className="truncate">语音播报操控反馈</span>
              <Switch
                label="语音播报操控反馈"
                checked={cfg.voice_feedback}
                onChange={(v) => setCfg({ ...cfg, voice_feedback: v })}
              />
            </div>
          </div>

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
                onClick={() => void save(cfg, false)}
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
