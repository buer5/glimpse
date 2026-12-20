import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "../shared/ipc";
import { CheckIcon, CloseIcon, MicIcon } from "../shared/icons";
import type { ControlAuditEntry, ControlRunSnapshot, ControlSafetyTier } from "../shared/types";

const TIER_OPTIONS: { value: ControlSafetyTier; label: string; tip: string }[] = [
  { value: "dry_run", label: "预览", tip: "Dry-Run 演练：仅描框预览，不注入键鼠" },
  { value: "confirm_every", label: "确认", tip: "每步动作弹窗确认后执行" },
  { value: "guarded_auto", label: "自动", tip: "在隐私黑名单与 Esc+Esc 急停护栏内自动执行" },
];

const ROUTER_LABEL: Record<string, string> = {
  local_rule: "本地规则",
  local_model: "本地模型",
  cloud_model: "云端规划",
};

function applyDocTheme(theme: string) {
  const prefersDark = window.matchMedia?.("(prefers-color-scheme: dark)").matches ?? true;
  const dark = theme === "dark" || (theme !== "light" && prefersDark);
  document.documentElement.classList.toggle("dark", dark);
}

export function SkydiveBarApp() {
  const [snap, setSnap] = useState<ControlRunSnapshot | null>(null);
  const [tier, setTier] = useState<ControlSafetyTier>("guarded_auto");
  const [goalInput, setGoalInput] = useState("");
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [audits, setAudits] = useState<ControlAuditEntry[]>([]);
  const [err, setErr] = useState("");

  useEffect(() => {
    api.getState().then((s) => applyDocTheme(s.theme)).catch(() => applyDocTheme("dark"));
    api.getUseApiConfig().then((u) => setTier(u.safety_tier)).catch(() => {});
    api.getComputerUseStatus().then(setSnap).catch(() => {});
    const un1 = api.onComputerUse((s) => {
      setSnap(s);
      if (s.safety_tier) setTier(s.safety_tier);
    });
    const un2 = api.onState((s) => applyDocTheme(s.theme));
    return () => {
      un1.then((f) => f());
      un2.then((f) => f());
    };
  }, []);

  const hasApproval = snap?.status === "waiting_approval" && Boolean(snap.pending_approval);
  const hasNotice = Boolean(err || snap?.fallback_notice || snap?.message);

  useEffect(() => {
    let h = 56;
    if (hasApproval) h += 64;
    if (drawerOpen) h += 248;
    else if (hasNotice && snap?.status !== "idle") h += 30;
    void api.resizeSkydiveBar(640, h);
    if (drawerOpen) {
      api.listControlAuditLogs(snap?.run_id || undefined, undefined, 25).then(setAudits).catch(() => {});
    }
  }, [hasApproval, drawerOpen, hasNotice, snap?.status, snap?.run_id, snap?.step]);

  const isRunning = snap?.status === "running" || snap?.status === "waiting_approval";
  const isPaused = snap?.status === "paused_takeover";

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const g = goalInput.trim();
    if (!g) return;
    setErr("");
    try {
      const next = await api.startComputerUseWithTier(g, tier);
      setSnap(next);
    } catch (e2) {
      setErr(String(e2));
    }
  };

  const pickTier = (t: ControlSafetyTier) => {
    setTier(t);
    void api.setControlSafetyTier(t);
  };

  const toggleVoice = async () => {
    try {
      const active = await api.toggleControlVoice();
      setSnap((prev) => (prev ? { ...prev, voice_listening: active } : prev));
    } catch (e2) {
      setErr(String(e2));
    }
  };

  return (
    <div className="w-full h-full p-0.5 select-none">
      <div className="w-full h-full rounded-[12px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-primary)] flex flex-col overflow-hidden">
        {/* Primary OpenAI-Skydive-aligned top floating control bar */}
        <form onSubmit={(e) => void handleSubmit(e)} className="h-[52px] shrink-0 px-2.5 flex items-center gap-2">
          {/* Drag grip */}
          <button
            type="button"
            title="拖动顶部操控栏"
            onMouseDown={() => void getCurrentWindow().startDragging()}
            className="w-5 h-7 rounded-[6px] hover:bg-[var(--bg-subtle)] text-[var(--text-muted)] flex items-center justify-center cursor-grab shrink-0"
          >
            <svg viewBox="0 0 12 16" className="w-3 h-3.5" fill="currentColor">
              <circle cx="3.5" cy="4" r="1" />
              <circle cx="8.5" cy="4" r="1" />
              <circle cx="3.5" cy="8" r="1" />
              <circle cx="8.5" cy="8" r="1" />
              <circle cx="3.5" cy="12" r="1" />
              <circle cx="8.5" cy="12" r="1" />
            </svg>
          </button>

          {/* Voice barge-in mic toggle (AEC full-duplex) */}
          <button
            type="button"
            title={snap?.voice_listening ? "语音监听中：直接开口指令或说「停止 / 暂停」（点击静音）" : "开启连续语音随行操控（支持 AEC 防自激打断）"}
            onClick={() => void toggleVoice()}
            className={`w-8 h-8 rounded-[8px] border flex items-center justify-center cursor-pointer shrink-0 transition-colors ${
              snap?.voice_listening
                ? "border-[var(--accent)] bg-[var(--accent)]/15 text-[var(--accent)]"
                : "border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
            }`}
          >
            <MicIcon className="w-3.5 h-3.5" />
          </button>

          {/* Inline goal command box */}
          <div className="flex-1 min-w-0 flex items-center gap-1.5 rounded-[8px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-2.5 h-8">
            <input
              aria-label="桌面操控指令"
              value={goalInput}
              onChange={(e) => setGoalInput(e.target.value)}
              placeholder={isRunning ? snap?.goal : "输入桌面操控指令，或开口说话…"}
              className="flex-1 min-w-0 bg-transparent text-[12px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none"
            />
            {snap && snap.step > 0 && (
              <span className="shrink-0 font-mono-num text-[10.5px] text-[var(--text-muted)] whitespace-nowrap">
                {ROUTER_LABEL[snap.active_router_tier ?? "local_rule"] ?? snap.active_router_tier} · {snap.step}步
              </span>
            )}
          </div>

          {/* Execution safety tier pill */}
          <div className="ui-seg shrink-0 !h-8">
            {TIER_OPTIONS.map((opt) => (
              <button
                key={opt.value}
                type="button"
                title={opt.tip}
                data-active={tier === opt.value}
                onClick={() => pickTier(opt.value)}
                className="!px-2 !text-[11px]"
              >
                {opt.label}
              </button>
            ))}
          </div>

          {/* Live controls */}
          <div className="flex items-center gap-1 shrink-0">
            {isPaused ? (
              <button
                type="button"
                onClick={() => void api.resumeComputerUseTask()}
                className="h-8 px-2.5 rounded-[7px] bg-[var(--accent)] text-[var(--accent-fg)] text-[11px] font-medium cursor-pointer"
              >
                恢复
              </button>
            ) : isRunning ? (
              <button
                type="button"
                onClick={() => void api.pauseComputerUseTask()}
                className="h-8 px-2 rounded-[7px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] hover:bg-[var(--bg-subtle)] text-[11px] text-[var(--text-secondary)] cursor-pointer"
              >
                暂停
              </button>
            ) : (
              <button
                type="submit"
                disabled={!goalInput.trim()}
                className="h-8 px-2.5 rounded-[7px] bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-[var(--accent-fg)] text-[11px] font-medium cursor-pointer disabled:opacity-45"
              >
                执行
              </button>
            )}

            {isRunning && (
              <button
                type="button"
                title="硬急停（全局双击 Esc）"
                onClick={() => void api.abortComputerUseTask()}
                className="h-8 px-2 rounded-[7px] border border-[var(--danger)]/50 bg-[var(--danger)]/12 text-[var(--danger)] text-[11px] font-medium cursor-pointer"
              >
                急停
              </button>
            )}

            <button
              type="button"
              title="步骤轨迹与脱敏审计日志"
              onClick={() => setDrawerOpen((v) => !v)}
              className={`h-8 px-2 rounded-[7px] border text-[11px] cursor-pointer ${
                drawerOpen
                  ? "border-[var(--accent)]/50 bg-[var(--accent)]/12 text-[var(--accent)]"
                  : "border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              }`}
            >
              轨迹
            </button>

            <button
              type="button"
              title="退出操控模式"
              onClick={() => void api.closeSkydiveMode()}
              className="w-7 h-8 rounded-[7px] text-[var(--text-muted)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] flex items-center justify-center cursor-pointer"
            >
              <CloseIcon className="w-3.5 h-3.5" />
            </button>
          </div>
        </form>

        {/* OpenSkydive-style Confirm Pill when high-risk / ConfirmEvery action awaits approval */}
        {hasApproval && snap?.pending_approval && (
          <div className="mx-2.5 mb-2 px-3 py-2 rounded-[8px] border border-[#d97706]/50 bg-[#d97706]/12 flex items-center justify-between gap-3 shrink-0">
            <div className="min-w-0">
              <div className="text-[11.5px] font-medium text-[#f59e0b] truncate">
                需确认：{snap.pending_approval.action}
              </div>
              <div className="text-[10.5px] text-[var(--text-secondary)] truncate">
                {snap.pending_approval.reason}
              </div>
            </div>
            <div className="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                onClick={() => void api.respondComputerUseApproval(false)}
                className="px-2.5 h-7 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[11px] text-[var(--text-secondary)] cursor-pointer"
              >
                拒绝
              </button>
              <button
                type="button"
                onClick={() => void api.respondComputerUseApproval(true)}
                className="px-2.5 h-7 rounded-[6px] bg-[var(--accent)] text-[var(--accent-fg)] text-[11px] font-medium flex items-center gap-1 cursor-pointer"
              >
                <CheckIcon className="w-3 h-3" />
                <span>允许</span>
              </button>
            </div>
          </div>
        )}

        {/* Compact status strip when drawer closed */}
        {!drawerOpen && hasNotice && snap?.status !== "idle" && (
          <div className="px-3 pb-2 text-[11px] flex items-center justify-between gap-2 text-[var(--text-secondary)] truncate">
            <span className={err ? "text-[var(--danger)] truncate" : "truncate"}>
              {err || snap?.fallback_notice || snap?.message}
            </span>
            {snap && snap.cost_usd > 0 && (
              <span className="shrink-0 font-mono-num text-[10.5px] text-[var(--text-muted)]">
                ${snap.cost_usd.toFixed(4)}
              </span>
            )}
          </div>
        )}

        {/* Collapsible trace + desensitized audit drawer */}
        {drawerOpen && (
          <div className="flex-1 min-h-0 border-t border-[var(--border-hairline)] bg-[var(--bg-surface)] px-3 py-2 overflow-y-auto glass-scroll space-y-2 text-[11.5px]">
            {(err || snap?.fallback_notice || snap?.message) && (
              <div className={`px-2.5 py-1.5 rounded-[6px] border ${err ? "border-[var(--danger)]/40 text-[var(--danger)]" : "border-[var(--border-hairline)] text-[var(--text-secondary)]"}`}>
                {err || snap?.fallback_notice || snap?.message}
              </div>
            )}

            {snap && snap.history.length > 0 && (
              <div className="space-y-1">
                <div className="text-[10.5px] font-medium text-[var(--text-muted)]">本次执行步骤</div>
                {snap.history.slice(-8).map((h) => (
                  <div key={`${h.step}-${h.action}`} className="flex items-center justify-between gap-2 py-1 border-b border-[var(--border-hairline)]/60">
                    <div className="min-w-0 truncate">
                      <span className="font-mono-num text-[10.5px] text-[var(--accent)] mr-1.5">#{h.step}</span>
                      <span className="font-mono-num text-[var(--text-primary)]">{h.action}</span>
                    </div>
                    <span className="shrink-0 text-[10.5px] text-[var(--text-muted)]">
                      {[ROUTER_LABEL[h.router_tier ?? ""] ?? h.router_tier, h.outcome].filter(Boolean).join(" · ")}
                    </span>
                  </div>
                ))}
              </div>
            )}

            {audits.length > 0 && (
              <div className="space-y-1 pt-1">
                <div className="text-[10.5px] font-medium text-[var(--text-muted)]">最近脱敏审计记录</div>
                {audits.slice(0, 10).map((a) => (
                  <div key={a.id} className="py-1 border-b border-[var(--border-hairline)]/50 text-[10.5px] text-[var(--text-secondary)] flex items-center justify-between gap-2">
                    <div className="min-w-0 truncate">
                      <span className="font-mono-num text-[var(--text-muted)] mr-1">
                        [{a.source === "agent_tool" ? "Agent" : "Skydive"}]
                      </span>
                      <span className="text-[var(--text-primary)]">{a.action_kind}</span>
                      {a.redacted_input && <span className="ml-1 text-[var(--text-muted)]">({a.redacted_input})</span>}
                    </div>
                    <span className="shrink-0 font-mono-num text-[var(--text-muted)]">
                      {a.duration_ms}ms · {a.outcome}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
