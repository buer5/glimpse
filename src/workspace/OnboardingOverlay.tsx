import { useEffect, useState } from "react";
import { api } from "../shared/ipc";

export const ONBOARDING_KEY = "glimpse.onboarding.done";

const STEPS = [
  {
    title: "连接模型",
    body: "先在「设置 → 模型」填写 API Key 或切换本地兼容服务。配置完成后，对话、Agents、Bots 和例行任务都会共用同一份四层提示词缓存。",
  },
  {
    title: "感知与隐私边界",
    body: "后台扫屏只在隐私黑名单之外记录极短摘要（本地 SQLite 环形保留最近 50 条或 24 小时），无实质画面变化时零 Token 跳过；可在输入栏按需勾选「扫屏摘要」附带到当前问题。",
  },
  {
    title: "效率与快捷操作",
    body: "按 Ctrl+K 随时直达任意页面、会话、技能包、MCP 管理器或重新打开本引导；所有快捷键都可在「设置 → 快捷键」统一自定义并检测冲突。",
  },
] as const;

/** Solid-surface first-run onboarding wizard. */
export function OnboardingOverlay({
  onClose,
  onOpenSettings,
}: {
  onClose: () => void;
  onOpenSettings: () => void;
}) {
  const [step, setStep] = useState(0);
  const [hasKey, setHasKey] = useState<boolean | null>(null);

  useEffect(() => {
    api
      .getConfig()
      .then((cfg) => setHasKey(Boolean(cfg.has_api_key)))
      .catch(() => setHasKey(null));
  }, []);

  const finish = () => {
    try {
      window.localStorage.setItem(ONBOARDING_KEY, "1");
    } catch {
      // ignore storage errors
    }
    onClose();
  };

  const current = STEPS[step];
  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="首次使用引导"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-6"
    >
      <div className="w-full max-w-[480px] rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-primary)] p-6 space-y-5 shadow-[0_18px_48px_rgba(0,0,0,0.45)]">
        <div className="flex items-center justify-between gap-3">
          <div className="text-[12px] text-[var(--text-muted)] font-mono-num">
            {step + 1} / {STEPS.length} · Glimpse Studio
          </div>
          <button
            type="button"
            onClick={finish}
            className="text-[12px] text-[var(--text-muted)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            跳过
          </button>
        </div>

        <div className="space-y-2">
          <h2 className="text-[18px] font-semibold tracking-tight">{current.title}</h2>
          <p className="text-[13px] leading-[1.7] text-[var(--text-secondary)]">{current.body}</p>
          {step === 0 && hasKey !== null && (
            <p className="text-[12px] pt-1 font-mono-num text-[var(--text-muted)]">
              当前状态：{hasKey ? "已检测到可用 API Key" : "尚未填写 API Key"}
            </p>
          )}
        </div>

        <div className="flex items-center gap-1.5" aria-hidden="true">
          {STEPS.map((_, idx) => (
            <span
              key={idx}
              className={`h-1 rounded-full transition-all ${
                idx === step ? "w-7 bg-[var(--accent)]" : "w-2 bg-[var(--border-hairline)]"
              }`}
            />
          ))}
        </div>

        <div className="flex items-center justify-between gap-2 pt-1">
          <button
            type="button"
            disabled={step === 0}
            onClick={() => setStep((s) => Math.max(0, s - 1))}
            className="h-8 px-3 rounded-md border border-[var(--border-hairline)] text-[12.5px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer disabled:opacity-40"
          >
            上一步
          </button>

          <div className="flex items-center gap-2">
            {step === 0 && hasKey === false && (
              <button
                type="button"
                onClick={() => {
                  finish();
                  onOpenSettings();
                }}
                className="h-8 px-3 rounded-md border border-[var(--border-hairline)] text-[12.5px] text-[var(--text-primary)] hover:bg-[var(--bg-subtle)] cursor-pointer"
              >
                去配置模型
              </button>
            )}
            {step < STEPS.length - 1 ? (
              <button
                type="button"
                onClick={() => setStep((s) => Math.min(STEPS.length - 1, s + 1))}
                className="ui-btn-primary !h-8 px-4"
              >
                下一步
              </button>
            ) : (
              <button type="button" onClick={finish} className="ui-btn-primary !h-8 px-4">
                开始使用
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
