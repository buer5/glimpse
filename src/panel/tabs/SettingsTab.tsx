import { formatM } from "../../shared/format";
import { useEffect, useState, type ReactNode } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { CloseIcon, FolderOpenIcon, HardDriveIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { isTauriRuntime } from "../../shared/lifePreview";
import { MarkdownView } from "../../shared/MarkdownView";
import {
  ASR_MODELS,
  DRIVE_PRESETS,
  KWS_MODELS,
  computeVoiceFootprint,
  formatMb,
  getVoiceState,
  patchVoiceState,
  subscribeVoiceState,
  type PttHotkey,
  type VoiceDemoState,
  type WakeSensitivity,
} from "../../shared/voiceCatalog";
import type { ConfigView, Place, PlaceInfo, ProviderKind, UsageSummary, VisualState } from "../../shared/types";
import { usePanelStore } from "../store";

export type SettingsSection = "model" | "privacy" | "voice" | "agents" | "lab";

const AGENT_MODE_HELP = [
  { label: "Plan", desc: "先调研出计划，每一步修改都问你" },
  { label: "只读", desc: "只读取和查找，修改留给你来做" },
  { label: "默认", desc: "读取直接执行，修改和命令先问你" },
  { label: "Auto", desc: "工作区内直接执行；删除、写到工作区外、改系统、装软件等命令先问你" },
  { label: "Turbo", desc: "所有操作直接执行" },
];

const PROVIDER_DEFAULT_URLS: Record<ProviderKind, string> = {
  OpenAiCompatible: "https://api.openai.com/v1",
  Gemini: "https://generativelanguage.googleapis.com",
  Claude: "https://api.anthropic.com",
};

const BUILTIN_URLS = new Set(Object.values(PROVIDER_DEFAULT_URLS));

const PREVIEW_STATES: { state: VisualState; label: string; phrase: string | null }[] = [
  { state: "Idle", label: "待机流光", phrase: null },
  { state: "Scanning", label: "扫屏思考", phrase: "分析上下文" },
  { state: "UnreadResult", label: "未读脉冲", phrase: "发现报错线索" },
  { state: "Chatting", label: "闲聊", phrase: "这段终于跑通了，歇口气？" },
  { state: "PrivacyClosed", label: "闭眼隐私", phrase: null },
  { state: "Sleep", label: "休眠", phrase: null },
];

const PROVIDER_OPTIONS = [
  { v: "OpenAiCompatible", label: "OpenAI 兼容" },
  { v: "Gemini", label: "Gemini" },
  { v: "Claude", label: "Claude" },
] as const;

const THEME_OPTIONS = [
  { v: "system", label: "跟随系统" },
  { v: "light", label: "浅色" },
  { v: "dark", label: "深色" },
] as const;

const SECTIONS = [
  { id: "model", label: "模型" },
  { id: "privacy", label: "感知" },
  { id: "voice", label: "语音" },
  { id: "agents", label: "Agents" },
  { id: "lab", label: "外观" },
] as const;

function Group({ title, aside, children }: { title: string; aside?: ReactNode; children: ReactNode }) {
  return (
    <section>
      <div className="ui-group-title flex items-center justify-between gap-2">
        <span>{title}</span>
        {aside}
      </div>
      <div className="ui-group">{children}</div>
    </section>
  );
}

function Row({ title, desc, children }: { title: string; desc?: string; children: ReactNode }) {
  return (
    <div className="ui-row">
      <div className="min-w-0">
        <div className="ui-row-title">{title}</div>
        {desc && <div className="ui-row-desc">{desc}</div>}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

function FluentToggle({
  checked,
  onChange,
  label,
  desc,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
  desc?: string;
}) {
  return (
    <Row title={label} desc={desc}>
      <button
        type="button"
        role="switch"
        aria-label={label}
        aria-checked={checked}
        data-checked={checked ? "true" : "false"}
        onClick={() => onChange(!checked)}
        className="win-switch"
      >
        <span className="win-switch-thumb" />
      </button>
    </Row>
  );
}

/** Today: where the weather is for, and whether Today opens on the day's first look. */
function TodaySettingsGroup() {
  const [manual, setManual] = useState<Place | null>(null);
  const [onOpen, setOnOpen] = useState(true);
  const [detected, setDetected] = useState<PlaceInfo | null>(null);
  const [detectMsg, setDetectMsg] = useState("正在根据 IP 判断…");
  const [picking, setPicking] = useState(false);
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<Place[]>([]);
  const [searchMsg, setSearchMsg] = useState("");

  useEffect(() => {
    api.todaySettings().then((s) => {
      setManual(s.location);
      setOnOpen(s.today_on_open);
    });
    api
      .detectPlace()
      .then((p) => {
        setDetected(p);
        setDetectMsg("");
      })
      .catch((e) => setDetectMsg(String(e)));
  }, []);

  const search = async () => {
    if (!query.trim()) return;
    setSearchMsg("正在查找…");
    try {
      const found = await api.searchPlaces(query.trim());
      setResults(found);
      setSearchMsg(found.length ? "" : "没找到，换个写法试试，例如「苏州」或「Suzhou」");
    } catch (e) {
      setSearchMsg(String(e));
    }
  };

  const choose = async (place: Place | null) => {
    await api.setTodayLocation(place);
    setManual(place);
    setPicking(false);
    setResults([]);
    setQuery("");
  };

  const autoDesc = detected ? `根据 IP：${detected.name}${detected.region ? ` · ${detected.region}` : ""}` : detectMsg;

  return (
    <Group title="Today">
      <Row title="所在地" desc={manual ? `手动选择 · ${manual.region || manual.name}` : autoDesc}>
        <div className="flex items-center gap-1.5">
          <span className="text-[12px] text-[var(--text-primary)]">{manual ? manual.name : "自动"}</span>
          {manual && (
            <button type="button" onClick={() => choose(null)} className="h-7 px-2.5 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer">
              改回自动
            </button>
          )}
          <button
            type="button"
            onClick={() => setPicking((v) => !v)}
            className="h-7 px-2.5 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer"
          >
            {picking ? "收起" : "选择城市"}
          </button>
        </div>
      </Row>
      {picking && (
        <div className="ui-block space-y-1.5">
          <div className="flex items-center gap-1.5">
            <input
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && search()}
              placeholder="城市名，例如 杭州"
              className="ui-input flex-1 min-w-0"
            />
            <button type="button" onClick={search} disabled={!query.trim()} className="ui-btn-primary shrink-0">
              查找
            </button>
          </div>
          {searchMsg && <p className="text-[11px] text-[var(--text-muted)]">{searchMsg}</p>}
          {results.map((p) => (
            <button
              key={`${p.lat},${p.lon}`}
              type="button"
              onClick={() => choose(p)}
              className="w-full flex items-baseline gap-2 px-2 py-1.5 rounded-[6px] text-left hover:bg-[var(--bg-subtle)] cursor-pointer"
            >
              <span className="text-[12.5px] text-[var(--text-primary)]">{p.name}</span>
              <span className="text-[11px] text-[var(--text-muted)] truncate">{p.region}</span>
            </button>
          ))}
        </div>
      )}
      <FluentToggle
        label="每天第一次打开时显示 Today"
        desc="对话页顶栏的日历按钮或 /today 随时打开"
        checked={onOpen}
        onChange={(v) => {
          setOnOpen(v);
          api.setTodayOnOpen(v);
        }}
      />
    </Group>
  );
}

function meterLevel(pct: number): "ok" | "warn" | "danger" {
  return pct >= 90 ? "danger" : pct >= 70 ? "warn" : "ok";
}

function Meter({ label, used, limit, pct, format = (n: number) => n.toLocaleString("zh-CN") }: { label: string; used: number; limit: number; pct: number; format?: (n: number) => string }) {
  return (
    <div className="space-y-1.5">
      <div className="flex items-baseline justify-between text-[11px]">
        <span className="text-[var(--text-secondary)]">{label}</span>
        <span className="font-mono-num text-[var(--text-muted)]">
          <span className="text-[var(--text-primary)]">{format(used)}</span>
          {" / "}
          {format(limit)}
        </span>
      </div>
      <div className="ui-meter" data-level={meterLevel(pct)}>
        <span style={{ width: `${pct}%` }} />
      </div>
    </div>
  );
}

function snapshotConfig(c: ConfigView, procText: string, kwText: string): string {
  return JSON.stringify({
    mode: c.mode,
    model_tier: c.model_tier,
    provider: c.provider,
    base_url: c.base_url.trim(),
    light_model: c.light_model.trim(),
    deep_model: c.deep_model.trim(),
    daily_token_limit: Number(c.daily_token_limit) || 200000,
    daily_call_limit: Number(c.daily_call_limit) || 120,
    auto_downgrade_on_limit: c.auto_downgrade_on_limit,
    hotkey_summon: c.hotkey_summon.trim(),
    hotkey_stealth: c.hotkey_stealth.trim(),
    autostart_silent: c.autostart_silent,
    exclude_from_capture: c.exclude_from_capture,
    theme: c.theme,
    procText: procText.trim(),
    kwText: kwText.trim(),
    pause_trigger_secs: Number(c.pause_trigger_secs) || 4,
    proactive_cooldown_secs: Number(c.proactive_cooldown_secs) || 30,
    sound_enabled: c.sound_enabled,
    auto_memory_extract: c.auto_memory_extract,
    chat_per_hour: c.chat_per_hour,
    agent_workspace: c.agent_workspace.trim(),
    auto_agent_on_repeat: c.auto_agent_on_repeat,
  });
}

const CHAT_RATE_OPTIONS = [
  { v: 0, label: "关闭" },
  { v: 1, label: "1" },
  { v: 2, label: "2" },
  { v: 4, label: "4" },
] as const;

export function SettingsTab({ initialSection = "model" }: { initialSection?: SettingsSection }) {
  const { snap, refreshConfigMeta, updateInfo, refreshUpdateCheck } = usePanelStore();
  const [section, setSection] = useState<SettingsSection>(initialSection);
  const [cfg, setCfg] = useState<ConfigView | null>(null);
  const [usage, setUsage] = useState<UsageSummary | null>(null);
  const [version, setVersion] = useState("1.6.2");
  const [update, setUpdate] = useState<Awaited<ReturnType<typeof api.checkUpdate>> | null>(updateInfo);
  const [updateMsg, setUpdateMsg] = useState(() =>
    updateInfo?.newer ? `新版本 ${updateInfo.latest} 可以安装` : ""
  );
  const [updateBusy, setUpdateBusy] = useState(false);
  const [drawer, setDrawer] = useState<"update" | "shortcuts" | null>(null);
  const [voice, setVoice] = useState<VoiceDemoState>(getVoiceState);
  const [nativeFreeMb, setNativeFreeMb] = useState<number | null>(null);
  const [runtimeReady, setRuntimeReady] = useState(false);
  const [kwsRunning, setKwsRunning] = useState(false);
  const [kwsStatus, setKwsStatus] = useState("未开启");
  const [downloading, setDownloading] = useState<Record<string, number>>({});
  const [voiceFeedback, setVoiceFeedback] = useState("");
  useEffect(() => subscribeVoiceState(() => setVoice(getVoiceState())), []);
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let active = true;
    const applyView = (view: Awaited<ReturnType<typeof api.getVoiceStatus>>) => {
      if (!active) return;
      setNativeFreeMb(view.free_mb);
      setRuntimeReady(view.runtime_ready);
      setKwsRunning(view.kws_running);
      setKwsStatus(view.kws_status);
      patchVoiceState({
        wakeEnabled: view.config.wake_enabled,
        wakePhrases: view.config.wake_phrases,
        sensitivity: (view.config.sensitivity as WakeSensitivity) || "balanced",
        pttEnabled: view.config.ptt_enabled,
        pttHotkey: (view.config.ptt_hotkey as PttHotkey) || "Alt+V",
        asrIdleUnload: view.config.asr_idle_unload,
        autoPauseInMeeting: view.config.auto_pause_in_meeting,
        meetingPausedSim: view.meeting_paused,
        voiceSafeGuard: view.config.voice_safe_guard,
        modelDir: view.config.model_dir,
        activeKwsId: view.config.active_kws_id,
        activeAsrId: view.config.active_asr_id,
        installedIds: view.installed_ids,
      });
    };
    api.getVoiceStatus().then(applyView).catch(() => {});
    const unlisten = api.onVoiceDownload((ev) => {
      if (!active) return;
      if (ev.done) {
        setDownloading((prev) => {
          const next = { ...prev };
          delete next[ev.model_id];
          return next;
        });
        if (ev.error) {
          setVoiceFeedback(ev.error);
        } else {
          setVoiceFeedback("模型已下载并就绪");
          api.getVoiceStatus().then(applyView).catch(() => {});
        }
      } else {
        setDownloading((prev) => ({ ...prev, [ev.model_id]: ev.pct }));
      }
    });
    return () => {
      active = false;
      unlisten.then((fn) => fn());
    };
  }, []);
  useEffect(() => {
    if (!drawer) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      setDrawer(null);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [drawer]);
  useEffect(() => {
    if (updateInfo) {
      setUpdate(updateInfo);
      if (updateInfo.newer) {
        setUpdateMsg(`新版本 ${updateInfo.latest} 可以安装`);
      }
    }
  }, [updateInfo]);
  const checkUpdate = async () => {
    setUpdateBusy(true);
    setUpdateMsg("正在检查…");
    try {
      const info = await api.checkUpdate();
      setUpdate(info);
      setUpdateMsg(info.newer ? `新版本 ${info.latest} 可以安装` : `已是最新版本 ${info.current}`);
      await refreshUpdateCheck();
    } catch (e) {
      setUpdateMsg(String(e));
    } finally {
      setUpdateBusy(false);
    }
  };
  const installUpdate = async () => {
    if (!update?.installer_url) return;
    if (!isTauriRuntime()) {
      setUpdateMsg(`预览模式：已模拟触发更新到 ${update.latest}`);
      return;
    }
    setUpdateBusy(true);
    setUpdateMsg("正在下载安装包，完成后 Glimpse 会关闭并打开安装程序…");
    try {
      await api.installUpdate(update.installer_url);
    } catch (e) {
      setUpdateMsg(String(e));
      setUpdateBusy(false);
    }
  };
  useEffect(() => {
    if (isTauriRuntime()) {
      getVersion().then(setVersion).catch(() => {});
    }
  }, []);
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [procText, setProcText] = useState("");
  const [kwText, setKwText] = useState("");
  const [savedBaseline, setSavedBaseline] = useState("");
  const [saving, setSaving] = useState(false);
  const [savedMsg, setSavedMsg] = useState("");
  const [errMsg, setErrMsg] = useState("");

  useEffect(() => {
    api.getConfig().then((c) => {
      const p = c.blacklist_processes.join(", ");
      const k = c.blacklist_keywords.join(", ");
      setCfg(c);
      setProcText(p);
      setKwText(k);
      setSavedBaseline(snapshotConfig(c, p, k));
    });
    api.getTodayUsage().then(setUsage).catch(() => {});
  }, []);

  useEffect(() => {
    if (!snap) return;
    setCfg((prev) => {
      if (!prev) return prev;
      const updated = {
        ...prev,
        theme: snap.theme,
        mode: snap.mode,
        model_tier: snap.model_tier,
      };
      setSavedBaseline((base) => {
        if (!base) return base;
        try {
          const parsed = JSON.parse(base) as Record<string, unknown>;
          return JSON.stringify({
            ...parsed,
            theme: snap.theme,
            mode: snap.mode,
            model_tier: snap.model_tier,
          });
        } catch {
          return base;
        }
      });
      return updated;
    });
  }, [snap?.theme, snap?.mode, snap?.model_tier]);

  if (!cfg) {
    return <div className="p-4 text-xs text-[var(--text-muted)]">正在读取配置…</div>;
  }

  const isDirty =
    snapshotConfig(cfg, procText, kwText) !== savedBaseline || apiKeyInput.trim().length > 0;

  const handleProviderChange = (nextProvider: ProviderKind) => {
    const trimmed = cfg.base_url.trim();
    const shouldSwapUrl = !trimmed || BUILTIN_URLS.has(trimmed);
    setCfg({
      ...cfg,
      provider: nextProvider,
      base_url: shouldSwapUrl ? PROVIDER_DEFAULT_URLS[nextProvider] : cfg.base_url,
    });
  };

  const persist = async (clearKey = false) => {
    setSaving(true);
    setErrMsg("");
    setSavedMsg("");
    try {
      const saved = await api.saveConfig({
        mode: cfg.mode,
        model_tier: cfg.model_tier,
        provider: cfg.provider,
        base_url: cfg.base_url,
        light_model: cfg.light_model,
        deep_model: cfg.deep_model,
        api_key: apiKeyInput.trim() ? apiKeyInput.trim() : null,
        clear_api_key: clearKey,
        daily_token_limit: Number(cfg.daily_token_limit) || 200000,
        daily_call_limit: Number(cfg.daily_call_limit) || 120,
        auto_downgrade_on_limit: cfg.auto_downgrade_on_limit,
        hotkey_summon: cfg.hotkey_summon,
        hotkey_stealth: cfg.hotkey_stealth,
        autostart_silent: cfg.autostart_silent,
        exclude_from_capture: cfg.exclude_from_capture,
        theme: cfg.theme,
        blacklist_processes: procText
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
        blacklist_keywords: kwText
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
        pause_trigger_secs: Number(cfg.pause_trigger_secs) || 4,
        proactive_cooldown_secs: Number(cfg.proactive_cooldown_secs) || 30,
        sound_enabled: cfg.sound_enabled,
        auto_memory_extract: cfg.auto_memory_extract,
        chat_per_hour: cfg.chat_per_hour,
        agent_workspace: cfg.agent_workspace.trim(),
        auto_agent_on_repeat: cfg.auto_agent_on_repeat,
      });
      const p = saved.blacklist_processes.join(", ");
      const k = saved.blacklist_keywords.join(", ");
      setCfg(saved);
      setProcText(p);
      setKwText(k);
      setSavedBaseline(snapshotConfig(saved, p, k));
      setApiKeyInput("");
      refreshConfigMeta();
      setSavedMsg(clearKey ? "已清除密钥" : "已保存 · 热键即时生效");
      window.setTimeout(() => setSavedMsg(""), 2500);
    } catch (e) {
      setErrMsg(String(e));
    } finally {
      setSaving(false);
    }
  };

  const tokLimit = Math.max(1, Number(cfg.daily_token_limit) || 200000);
  const callLimit = Math.max(1, Number(cfg.daily_call_limit) || 120);
  const tokPct = usage ? Math.min(100, Math.round((usage.total_tokens / tokLimit) * 100)) : 0;
  const callPct = usage ? Math.min(100, Math.round((usage.vision_calls / callLimit) * 100)) : 0;

  const statusText = errMsg || savedMsg || (isDirty ? "有未保存的修改" : "所有设置已保存");

  return (
    <div className="relative h-full flex flex-col text-xs">
      <div className="px-3 py-2 border-b border-[var(--border-hairline)] shrink-0">
        <div className="ui-seg ui-seg-fill w-full">
          {SECTIONS.map((s) => (
            <button
              key={s.id}
              type="button"
              data-active={section === s.id}
              onClick={() => setSection(s.id)}
            >
              {s.label}
            </button>
          ))}
        </div>
      </div>

      <div className="flex-1 overflow-y-auto glass-scroll px-3 py-3 space-y-4">
        {section === "model" && (
          <>
            <Group title="多模态 Provider 与密钥">
              <div className="ui-block space-y-3">
                <div>
                  <span className="ui-label">Provider</span>
                  <div className="ui-seg ui-seg-fill w-full">
                    {PROVIDER_OPTIONS.map((opt) => (
                      <button
                        key={opt.v}
                        type="button"
                        data-active={cfg.provider === opt.v}
                        onClick={() => handleProviderChange(opt.v)}
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                </div>

                <label className="block">
                  <span className="ui-label">Base URL</span>
                  <input
                    type="text"
                    spellCheck={false}
                    value={cfg.base_url}
                    onChange={(e) => setCfg({ ...cfg, base_url: e.target.value })}
                    className="ui-input font-mono-num"
                  />
                </label>

                <div className="grid grid-cols-2 gap-2">
                  <label className="block">
                    <span className="ui-label">轻量档模型</span>
                    <input
                      type="text"
                      spellCheck={false}
                      value={cfg.light_model}
                      onChange={(e) => setCfg({ ...cfg, light_model: e.target.value })}
                      className="ui-input font-mono-num"
                    />
                  </label>
                  <label className="block">
                    <span className="ui-label">深度档模型</span>
                    <input
                      type="text"
                      spellCheck={false}
                      value={cfg.deep_model}
                      onChange={(e) => setCfg({ ...cfg, deep_model: e.target.value })}
                      className="ui-input font-mono-num"
                    />
                  </label>
                </div>
              </div>

              <div className="ui-block">
                <div className="flex items-center justify-between mb-1">
                  <span className="text-[11px] text-[var(--text-secondary)]">
                    API Key
                    <span className="ml-1.5 font-mono-num text-[var(--text-muted)]">
                      {cfg.has_api_key ? cfg.api_key_masked : "未设置"}
                    </span>
                  </span>
                  {cfg.has_api_key && (
                    <button
                      type="button"
                      onClick={() => persist(true)}
                      className="text-[11px] text-[var(--danger)] hover:underline cursor-pointer"
                    >
                      清除密钥
                    </button>
                  )}
                </div>
                <input
                  type="password"
                  value={apiKeyInput}
                  onChange={(e) => setApiKeyInput(e.target.value)}
                  placeholder={cfg.has_api_key ? "留空沿用当前密钥" : "密钥用 Windows DPAPI 加密，只保存在本机"}
                  className="ui-input font-mono-num"
                />
              </div>
            </Group>

            <Group
              title="每日用量保护"
              aside={
                usage && (
                  <span className="font-normal text-[10.5px] text-[var(--text-muted)]">今日实时</span>
                )
              }
            >
              {usage && (
                <div className="ui-block grid grid-cols-2 gap-4">
                  <Meter label="Token" used={usage.total_tokens} limit={tokLimit} pct={tokPct} format={formatM} />
                  <Meter label="视觉调用" used={usage.vision_calls} limit={callLimit} pct={callPct} />
                </div>
              )}
              <div className="ui-block grid grid-cols-2 gap-2">
                <label className="block">
                  <span className="ui-label">日 Token 上限（M）</span>
                  <input
                    type="number"
                    min={0.01}
                    step={0.1}
                    value={Number((cfg.daily_token_limit / 1_000_000).toFixed(3))}
                    onChange={(e) => setCfg({ ...cfg, daily_token_limit: Math.round(Number(e.target.value) * 1_000_000) })}
                    className="ui-input"
                  />
                </label>
                <label className="block">
                  <span className="ui-label">日视觉次数上限</span>
                  <input
                    type="number"
                    min={1}
                    value={cfg.daily_call_limit}
                    onChange={(e) => setCfg({ ...cfg, daily_call_limit: Number(e.target.value) })}
                    className="ui-input"
                  />
                </label>
              </div>
              <FluentToggle
                label="超限自动降级"
                desc="达到任一上限后平滑切换为「仅手动召唤」"
                checked={cfg.auto_downgrade_on_limit}
                onChange={(v) => setCfg({ ...cfg, auto_downgrade_on_limit: v })}
              />
            </Group>
          </>
        )}

        {section === "privacy" && (
          <>
            <TodaySettingsGroup />
            <Group title="全局热键">
              <div className="ui-block grid grid-cols-2 gap-2">
                <label className="block">
                  <span className="ui-label">唤出面板</span>
                  <input
                    type="text"
                    spellCheck={false}
                    value={cfg.hotkey_summon}
                    onChange={(e) => setCfg({ ...cfg, hotkey_summon: e.target.value })}
                    className="ui-input font-mono-num"
                  />
                </label>
                <label className="block">
                  <span className="ui-label">应急隐身</span>
                  <input
                    type="text"
                    spellCheck={false}
                    value={cfg.hotkey_stealth}
                    onChange={(e) => setCfg({ ...cfg, hotkey_stealth: e.target.value })}
                    className="ui-input font-mono-num"
                  />
                </label>
              </div>
            </Group>

            <Group title="主动感知节奏">
              <Row title="停顿触发" desc="键鼠静止多久后尝试主动扫描 · 2–30 秒">
                <input
                  type="number"
                  min={2}
                  max={30}
                  value={cfg.pause_trigger_secs}
                  onChange={(e) => setCfg({ ...cfg, pause_trigger_secs: Number(e.target.value) })}
                  className="ui-input !w-20 text-right"
                />
              </Row>
              <Row title="主动扫描冷却" desc="两次主动提示的最短间隔 · 5–300 秒">
                <input
                  type="number"
                  min={5}
                  max={300}
                  value={cfg.proactive_cooldown_secs}
                  onChange={(e) => setCfg({ ...cfg, proactive_cooldown_secs: Number(e.target.value) })}
                  className="ui-input !w-20 text-right"
                />
              </Row>
              <Row title="闲聊频率" desc="画面平静时随口聊几句 · 每小时上限，间隔随机">
                <div className="ui-seg">
                  {CHAT_RATE_OPTIONS.map((opt) => (
                    <button
                      key={opt.v}
                      type="button"
                      data-active={cfg.chat_per_hour === opt.v}
                      onClick={() => setCfg({ ...cfg, chat_per_hour: opt.v })}
                      className="font-mono-num"
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
              </Row>
            </Group>

            <Group title="系统与行为">
              <FluentToggle
                label="开机静默自启"
                desc="登录后静默启动，只显示角落小球 · 安装版生效"
                checked={cfg.autostart_silent}
                onChange={(v) => setCfg({ ...cfg, autostart_silent: v })}
              />
              <FluentToggle
                label="防止被录屏 / 截屏捕获"
                desc="截图、录屏和屏幕共享时自动隐藏 Glimpse"
                checked={cfg.exclude_from_capture}
                onChange={(v) => setCfg({ ...cfg, exclude_from_capture: v })}
              />
              <FluentToggle
                label="轻提示音"
                desc="后台任务完成或重要提醒时播放"
                checked={cfg.sound_enabled}
                onChange={(v) => setCfg({ ...cfg, sound_enabled: v })}
              />
              <FluentToggle
                label="自动提炼记忆"
                desc="从多轮对话和每半小时的窗口轨迹里整理进记忆本 · 轨迹只含应用名和窗口标题"
                checked={cfg.auto_memory_extract}
                onChange={(v) => setCfg({ ...cfg, auto_memory_extract: v })}
              />
            </Group>

            <Group title="隐私闭眼黑名单">
              <div className="ui-block space-y-3">
                <label className="block">
                  <span className="ui-label">进程名 · 逗号分隔</span>
                  <input
                    type="text"
                    spellCheck={false}
                    value={procText}
                    onChange={(e) => setProcText(e.target.value)}
                    placeholder="例如 KeePass.exe, WeChat.exe"
                    className="ui-input font-mono-num text-[11px]"
                  />
                </label>
                <label className="block">
                  <span className="ui-label">窗口标题关键词 · 逗号分隔</span>
                  <input
                    type="text"
                    value={kwText}
                    onChange={(e) => setKwText(e.target.value)}
                    placeholder="例如 银行, 密码, 隐私"
                    className="ui-input text-[11px]"
                  />
                </label>
              </div>
            </Group>
          </>
        )}

        {section === "voice" && (() => {
          const fp = computeVoiceFootprint({
            activeKwsId: voice.activeKwsId,
            activeAsrId: voice.activeAsrId,
            installedIds: voice.installedIds,
            asrIdleUnload: voice.asrIdleUnload,
            modelDir: voice.modelDir,
          });
          const effectiveFreeMb = nativeFreeMb ?? fp.freeMb;
          const lowSpace = effectiveFreeMb > 0 && effectiveFreeMb < 500;
          const updateVoice = (patch: Partial<VoiceDemoState>) => {
            const next = patchVoiceState(patch);
            if (isTauriRuntime()) {
              api
                .saveVoiceConfig({
                  wake_enabled: next.wakeEnabled,
                  wake_phrases: next.wakePhrases,
                  sensitivity: next.sensitivity,
                  ptt_enabled: next.pttEnabled,
                  ptt_hotkey: next.pttHotkey,
                  asr_idle_unload: next.asrIdleUnload,
                  auto_pause_in_meeting: next.autoPauseInMeeting,
                  voice_safe_guard: next.voiceSafeGuard,
                  model_dir: next.modelDir,
                  active_kws_id: next.activeKwsId,
                  active_asr_id: next.activeAsrId,
                })
                .then((v) => {
                  setNativeFreeMb(v.free_mb);
                  setRuntimeReady(v.runtime_ready);
                  setKwsRunning(v.kws_running);
                  setKwsStatus(v.kws_status);
                  window.setTimeout(() => {
                    api
                      .getVoiceStatus()
                      .then((latest) => {
                        setKwsRunning(latest.kws_running);
                        setKwsStatus(latest.kws_status);
                      })
                      .catch(() => {});
                  }, 600);
                })
                .catch((e) => setVoiceFeedback(String(e)));
            }
          };
          const startDownload = (id: string, sizeMb: number) => {
            if (downloading[id] !== undefined) return;
            if (effectiveFreeMb > 0 && effectiveFreeMb < sizeMb * 1.3) {
              setVoiceFeedback(`目标磁盘剩余 ${formatMb(effectiveFreeMb)} 不足，请切换到 D: 或 E: 盘`);
              return;
            }
            setVoiceFeedback("");
            if (isTauriRuntime()) {
              setDownloading((prev) => ({ ...prev, [id]: 1 }));
              api
                .downloadVoiceModel(id)
                .then((view) => {
                  setNativeFreeMb(view.free_mb);
                  patchVoiceState({
                    installedIds: view.installed_ids,
                    activeKwsId: view.config.active_kws_id,
                    activeAsrId: view.config.active_asr_id,
                  });
                  setVoiceFeedback("模型已下载并就绪");
                })
                .catch((e) => {
                  setDownloading((prev) => {
                    const next = { ...prev };
                    delete next[id];
                    return next;
                  });
                  setVoiceFeedback(String(e));
                });
              return;
            }
            setDownloading((prev) => ({ ...prev, [id]: 8 }));
            let pct = 8;
            const step = sizeMb > 300 ? 14 : 24;
            const timer = window.setInterval(() => {
              pct = Math.min(100, pct + step);
              if (pct >= 100) {
                window.clearInterval(timer);
                setDownloading((prev) => {
                  const next = { ...prev };
                  delete next[id];
                  return next;
                });
                const nextInstalled = voice.installedIds.includes(id)
                  ? voice.installedIds
                  : [...voice.installedIds, id];
                updateVoice(
                  id.startsWith("kws-")
                    ? { installedIds: nextInstalled, activeKwsId: id }
                    : { installedIds: nextInstalled, activeAsrId: id },
                );
                setVoiceFeedback("模型已下载并就绪");
              } else {
                setDownloading((prev) => ({ ...prev, [id]: pct }));
              }
            }, 140);
          };
          const uninstallModel = (id: string, kind: "kws" | "asr") => {
            if (isTauriRuntime()) {
              api
                .uninstallVoiceModel(id)
                .then((view) => {
                  setNativeFreeMb(view.free_mb);
                  patchVoiceState({
                    installedIds: view.installed_ids,
                    activeKwsId: view.config.active_kws_id,
                    activeAsrId: view.config.active_asr_id,
                  });
                })
                .catch((e) => setVoiceFeedback(String(e)));
              return;
            }
            const nextInstalled = voice.installedIds.filter((x) => x !== id);
            const fallback =
              kind === "kws"
                ? KWS_MODELS.find((m) => nextInstalled.includes(m.id))?.id ?? ""
                : ASR_MODELS.find((m) => nextInstalled.includes(m.id))?.id ?? "";
            updateVoice(
              kind === "kws"
                ? {
                    installedIds: nextInstalled,
                    activeKwsId: voice.activeKwsId === id ? fallback : voice.activeKwsId,
                  }
                : {
                    installedIds: nextInstalled,
                    activeAsrId: voice.activeAsrId === id ? fallback : voice.activeAsrId,
                  },
            );
          };

          return (
            <>
              <Group
                title="语音触发与防打扰"
                aside={
                  isTauriRuntime() ? (
                    <span
                      className={`font-mono-num text-[10.5px] ${
                        kwsRunning ? "text-[var(--accent)]" : "text-[var(--text-muted)]"
                      }`}
                    >
                      {kwsStatus}
                    </span>
                  ) : undefined
                }
              >
                <FluentToggle
                  label="离线语音唤醒"
                  desc="本地 Silero VAD + KWS 常驻监听，默认关闭麦克风，开启后音频永不上传"
                  checked={voice.wakeEnabled}
                  onChange={(v) => updateVoice({ wakeEnabled: v })}
                />
                <div className="ui-block space-y-2">
                  <label className="block">
                    <span className="ui-label">自定义唤醒词（逗号分隔，无需重新训练）</span>
                    <input
                      type="text"
                      value={voice.wakePhrases}
                      onChange={(e) => updateVoice({ wakePhrases: e.target.value })}
                      className="ui-input"
                    />
                  </label>
                  <Row title="唤醒灵敏度" desc="低误触适合机械键盘/嘈杂桌面">
                    <div className="ui-seg">
                      {(
                        [
                          { id: "strict", label: "低误触" },
                          { id: "balanced", label: "均衡" },
                          { id: "sensitive", label: "灵敏" },
                        ] as { id: WakeSensitivity; label: string }[]
                      ).map((opt) => (
                        <button
                          key={opt.id}
                          type="button"
                          data-active={voice.sensitivity === opt.id}
                          onClick={() => updateVoice({ sensitivity: opt.id })}
                        >
                          {opt.label}
                        </button>
                      ))}
                    </div>
                  </Row>
                </div>
                <FluentToggle
                  label="全局按住说话（PTT）"
                  desc="按住热键直接录音并在松开后转写，不依赖常驻唤醒词"
                  checked={voice.pttEnabled}
                  onChange={(v) => updateVoice({ pttEnabled: v })}
                />
                <Row title="PTT 快捷键">
                  <div className="ui-seg">
                    {(["Alt+V", "RightAlt", "Mouse4"] as PttHotkey[]).map((hk) => (
                      <button
                        key={hk}
                        type="button"
                        data-active={voice.pttHotkey === hk}
                        onClick={() => updateVoice({ pttHotkey: hk })}
                      >
                        {hk === "Mouse4" ? "侧键 4" : hk}
                      </button>
                    ))}
                  </div>
                </Row>
                <FluentToggle
                  label="空闲 5 分钟自动卸载 ASR"
                  desc="待机仅驻留 VAD + KWS（约 35–78 MB），唤醒时按需加载转写模型"
                  checked={voice.asrIdleUnload}
                  onChange={(v) => updateVoice({ asrIdleUnload: v })}
                />
                <FluentToggle
                  label="隐私 / 全屏 / 会议自动暂停拾音"
                  desc="进入闭眼隐私、全屏游戏或检测到会议进程时自动挂起麦克风"
                  checked={voice.autoPauseInMeeting}
                  onChange={(v) => updateVoice({ autoPauseInMeeting: v })}
                />
                <FluentToggle
                  label="语音触发文件修改先经审批"
                  desc="防止背景人声误触发直接改动本地文件或执行高危命令"
                  checked={voice.voiceSafeGuard}
                  onChange={(v) => updateVoice({ voiceSafeGuard: v })}
                />
              </Group>

              <Group
                title="自定义模型安装位置"
                aside={<span className="font-mono-num text-[10.5px] text-[var(--text-muted)]">零 C 盘缓存</span>}
              >
                <div className="ui-block space-y-2">
                  <div className="flex gap-1.5">
                    <input
                      type="text"
                      spellCheck={false}
                      value={voice.modelDir}
                      onChange={(e) => updateVoice({ modelDir: e.target.value })}
                      className="ui-input font-mono-num flex-1 min-w-0"
                    />
                    <button
                      type="button"
                      onClick={async () => {
                        if (isTauriRuntime()) {
                          const picked = await openDialog({
                            directory: true,
                            multiple: false,
                            defaultPath: voice.modelDir,
                            title: "选择本地语音模型安装目录",
                          });
                          if (typeof picked === "string") updateVoice({ modelDir: picked });
                        } else {
                          const idx = DRIVE_PRESETS.findIndex((d) => d.dir === voice.modelDir);
                          const next = DRIVE_PRESETS[(idx + 1) % DRIVE_PRESETS.length];
                          updateVoice({ modelDir: next.dir });
                        }
                      }}
                      className="h-8 px-2.5 shrink-0 win-btn text-[11.5px] text-[var(--text-primary)] flex items-center gap-1 cursor-pointer"
                    >
                      <FolderOpenIcon className="w-3.5 h-3.5" />
                      <span>选择目录</span>
                    </button>
                  </div>
                  {!isTauriRuntime() && (
                    <div className="flex flex-wrap gap-1">
                      {DRIVE_PRESETS.map((p) => (
                        <button
                          key={p.dir}
                          type="button"
                          data-active={voice.modelDir === p.dir}
                          onClick={() => updateVoice({ modelDir: p.dir })}
                          className="ui-chip text-[10.5px] h-6 px-2 font-mono-num"
                        >
                          {p.label} ({formatMb(p.freeMb)})
                        </button>
                      ))}
                    </div>
                  )}
                  <div className="space-y-1">
                    <div className="flex items-center justify-between text-[11px]">
                      <span className="text-[var(--text-secondary)] flex items-center gap-1">
                        <HardDriveIcon className="w-3 h-3" />
                        <span>目标盘可用 {formatMb(effectiveFreeMb)}</span>
                      </span>
                      <span className={`font-mono-num ${lowSpace ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
                        {lowSpace ? "空间不足" : `已安装 ${formatMb(fp.totalDiskMb)}`}
                      </span>
                    </div>
                    <div className="ui-meter" data-level={lowSpace ? "danger" : undefined}>
                      <span style={{ width: `${Math.min(100, Math.max(6, Math.round((fp.totalDiskMb / Math.max(effectiveFreeMb, 100)) * 100)))}%` }} />
                    </div>
                    <div className="text-[10.5px] font-mono-num text-[var(--text-muted)] truncate">
                      临时下载落盘：{fp.tempDir}
                    </div>
                  </div>
                  <div className="flex items-center justify-between gap-2 pt-0.5">
                    <span className={`text-[11px] truncate ${lowSpace ? "text-[var(--danger)]" : "text-[var(--accent)]"}`}>
                      {voiceFeedback || (lowSpace ? "当前盘符剩余空间过低，下载将被拦截" : "支持直接迁移已下载模型到新目录")}
                    </span>
                    <div className="flex items-center gap-1.5 shrink-0">
                      {isTauriRuntime() && (
                        <button
                          type="button"
                          onClick={() => api.openVoiceModelDir().catch((e) => setVoiceFeedback(String(e)))}
                          className="h-7 px-2.5 win-btn text-[11px] text-[var(--text-primary)] cursor-pointer"
                        >
                          打开目录
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={() => {
                          if (isTauriRuntime()) {
                            api
                              .migrateVoiceModels(voice.modelDir)
                              .then((view) => {
                                setNativeFreeMb(view.free_mb);
                                setVoiceFeedback(`已迁移 ${view.installed_ids.length} 个模型至 ${view.config.model_dir}`);
                              })
                              .catch((e) => setVoiceFeedback(String(e)));
                          } else {
                            setVoiceFeedback(`已校验并迁移 ${voice.installedIds.length} 个模型至 ${voice.modelDir}`);
                          }
                        }}
                        className="h-7 px-2.5 win-btn text-[11px] text-[var(--text-primary)] cursor-pointer"
                      >
                        迁移模型
                      </button>
                    </div>
                  </div>
                </div>
              </Group>

              <Group
                title="本地唤醒词模型（KWS · 3 档）"
                aside={
                  <span className="font-mono-num text-[10.5px] text-[var(--text-muted)]">
                    {isTauriRuntime() ? (runtimeReady ? "sherpa-onnx 已就绪" : "下载模型时自动安装运行时") : "含 22 MB 共享运行时"}
                  </span>
                }
              >
                {KWS_MODELS.map((m) => {
                  const installed = voice.installedIds.includes(m.id);
                  const active = voice.activeKwsId === m.id;
                  const pct = downloading[m.id];
                  return (
                    <Row
                      key={m.id}
                      title={`${m.name} · ${m.tier}`}
                      desc={`${m.sizeMb} MB · 常驻 ${m.standbyRamMb} MB · CPU ${m.idleCpuPct}% · ${m.summary}`}
                    >
                      {pct !== undefined ? (
                        <span className="font-mono-num text-[11px] text-[var(--accent)]">{pct}%</span>
                      ) : installed ? (
                        <div className="flex items-center gap-1">
                          <button
                            type="button"
                            onClick={() => updateVoice({ activeKwsId: m.id })}
                            className={`h-7 px-2.5 rounded-[6px] text-[11px] cursor-pointer ${
                              active
                                ? "bg-[var(--accent-soft)] text-[var(--accent)] font-medium"
                                : "win-btn text-[var(--text-primary)]"
                            }`}
                          >
                            {active ? "使用中" : "启用"}
                          </button>
                          {voice.installedIds.filter((x) => x.startsWith("kws-")).length > 1 && (
                            <button
                              type="button"
                              onClick={() => uninstallModel(m.id, "kws")}
                              className="h-7 px-2 win-btn text-[11px] text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer"
                            >
                              卸载
                            </button>
                          )}
                        </div>
                      ) : (
                        <button
                          type="button"
                          onClick={() => startDownload(m.id, m.sizeMb)}
                          className="h-7 px-2.5 win-btn text-[11px] text-[var(--text-primary)] cursor-pointer"
                        >
                          下载
                        </button>
                      )}
                    </Row>
                  );
                })}
              </Group>

              <Group
                title="本地转写模型（ASR · 4 档）"
                aside={
                  <span className="font-mono-num text-[10.5px] text-[var(--text-muted)]">
                    待机 {fp.standbyRamMb} MB · 峰值 {fp.peakRamMb} MB
                  </span>
                }
              >
                {ASR_MODELS.map((m) => {
                  const installed = voice.installedIds.includes(m.id);
                  const active = voice.activeAsrId === m.id;
                  const pct = downloading[m.id];
                  return (
                    <Row
                      key={m.id}
                      title={`${m.name} · ${m.tier}`}
                      desc={`${m.sizeMb} MB · 峰值 +${m.peakRamMb} MB · 5s 约 ${(m.latency5sMs / 1000).toFixed(2)}s · ${m.langs}`}
                    >
                      {pct !== undefined ? (
                        <span className="font-mono-num text-[11px] text-[var(--accent)]">{pct}%</span>
                      ) : installed ? (
                        <div className="flex items-center gap-1">
                          <button
                            type="button"
                            onClick={() => updateVoice({ activeAsrId: m.id })}
                            className={`h-7 px-2.5 rounded-[6px] text-[11px] cursor-pointer ${
                              active
                                ? "bg-[var(--accent-soft)] text-[var(--accent)] font-medium"
                                : "win-btn text-[var(--text-primary)]"
                            }`}
                          >
                            {active ? "使用中" : "启用"}
                          </button>
                          {voice.installedIds.filter((x) => x.startsWith("asr-")).length > 1 && (
                            <button
                              type="button"
                              onClick={() => uninstallModel(m.id, "asr")}
                              className="h-7 px-2 win-btn text-[11px] text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer"
                            >
                              卸载
                            </button>
                          )}
                        </div>
                      ) : (
                        <button
                          type="button"
                          onClick={() => startDownload(m.id, m.sizeMb)}
                          className="h-7 px-2.5 win-btn text-[11px] text-[var(--text-primary)] cursor-pointer"
                        >
                          下载
                        </button>
                      )}
                    </Row>
                  );
                })}
              </Group>
            </>
          );
        })()}

        {section === "agents" && (
          <>
            <Group title="工作区">
              <div className="ui-block space-y-2">
                <span className="ui-label">Auto 模式下，这个文件夹里的修改和命令直接执行，工作区外的先问你。命令默认在这里运行。</span>
                <span className="ui-label block">
                  根目录的 AGENTS.md（或 CLAUDE.md）是项目说明，每次自动读入；对 Agent 说「记住……」，它会写进这里。对话里输入 @ 引用文件。
                </span>
                <div className="flex items-center gap-1.5">
                  <input
                    type="text"
                    spellCheck={false}
                    value={cfg.agent_workspace}
                    onChange={(e) => setCfg({ ...cfg, agent_workspace: e.target.value })}
                    placeholder="D:\Work\Agent"
                    className="ui-input font-mono-num flex-1 min-w-0"
                  />
                  <button
                    type="button"
                    onClick={async () => {
                      const picked = await openDialog({
                        directory: true,
                        multiple: false,
                        defaultPath: cfg.agent_workspace || undefined,
                        title: "选择 Agents 工作区",
                      });
                      if (typeof picked === "string") setCfg({ ...cfg, agent_workspace: picked });
                    }}
                    className="h-8 px-3 shrink-0 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer"
                  >
                    选择文件夹
                  </button>
                </div>
              </div>
            </Group>
            <Group title="自动处理">
              <FluentToggle
                label="重复出现的问题交给 Agent"
                desc="扫屏第一次发现本机故障时记进记忆本；同一个问题再出现，就直接交给 Agent 处理（默认模式：修改和命令先问你）"
                checked={cfg.auto_agent_on_repeat}
                onChange={(v) => setCfg({ ...cfg, auto_agent_on_repeat: v })}
              />
            </Group>
            <Group title="权限模式说明">
              {AGENT_MODE_HELP.map((m) => (
                <Row key={m.label} title={m.label} desc={m.desc}>
                  <span />
                </Row>
              ))}
            </Group>
          </>
        )}

        {section === "lab" && (
          <>
            <Group title="外观">
              <Row title="主题">
                <div className="ui-seg">
                  {THEME_OPTIONS.map((opt) => (
                    <button
                      key={opt.v}
                      type="button"
                      data-active={cfg.theme === opt.v}
                      onClick={() => setCfg({ ...cfg, theme: opt.v })}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
              </Row>
              <Row title="版本" desc={updateMsg || undefined}>
                <div className="flex items-center gap-1.5">
                  <span className="font-mono-num text-[12px] text-[var(--text-secondary)]">{version}</span>
                  {update?.newer ? (
                    <>
                      <button
                        type="button"
                        onClick={() => setDrawer("update")}
                        className="h-7 px-2.5 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer"
                      >
                        详情
                      </button>
                      <button
                        type="button"
                        disabled={updateBusy || !update.installer_url}
                        onClick={installUpdate}
                        className="h-7 px-3 rounded-[6px] bg-[var(--accent)] text-[var(--accent-fg)] text-[12px] cursor-pointer disabled:opacity-60"
                      >
                        更新到 {update.latest}
                      </button>
                    </>
                  ) : (
                    <button
                      type="button"
                      disabled={updateBusy}
                      onClick={checkUpdate}
                      className="h-7 px-3 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer disabled:opacity-60"
                    >
                      检查更新
                    </button>
                  )}
                </div>
              </Row>
              <Row title="快捷键速查" desc="常用面板与全局操作键位">
                <button
                  type="button"
                  onClick={() => setDrawer("shortcuts")}
                  className="h-7 px-2.5 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer"
                >
                  查看
                </button>
              </Row>
            </Group>

            <Group
              title="液态边缘状态自测"
              aside={<span className="font-normal text-[10.5px] text-[var(--text-muted)]">点击时保留当前窗口焦点</span>}
            >
              <div className="ui-block flex flex-wrap gap-1">
                {PREVIEW_STATES.map((item) => (
                  <button
                    key={item.state}
                    type="button"
                    data-active={snap?.visual_state === item.state}
                    onClick={() => api.previewCapsuleState(item.state, item.phrase)}
                    className="ui-chip"
                  >
                    {item.label}
                  </button>
                ))}
              </div>
              <Row title="审批胶囊" desc="在液态边缘弹出一条模拟的批准 / 拒绝请求">
                <button
                  type="button"
                  onClick={() => api.previewApprovalProposal()}
                  className="h-7 px-3 win-btn text-[11px] text-[var(--text-primary)] cursor-pointer"
                >
                  发起测试
                </button>
              </Row>
            </Group>
          </>
        )}
      </div>

      <div className="h-11 px-3 border-t border-[var(--border-hairline)] bg-[var(--bg-surface)] flex items-center justify-between gap-2 shrink-0">
        <span
          className={`text-[11px] truncate ${
            errMsg
              ? "text-[var(--danger)]"
              : savedMsg || isDirty
              ? "text-[var(--accent)]"
              : "text-[var(--text-muted)]"
          }`}
        >
          {statusText}
        </span>
        <button
          type="button"
          disabled={saving || !isDirty}
          onClick={() => persist(false)}
          className="ui-btn-primary shrink-0"
        >
          {saving ? "保存中…" : "保存"}
        </button>
      </div>

      {drawer && (
        <div className="absolute inset-0 z-20 flex flex-col justify-end">
          <button
            type="button"
            aria-label="收起"
            onClick={() => setDrawer(null)}
            className="drawer-scrim flex-1 cursor-default"
          />
          <div className="today-drawer max-h-[78%] flex flex-col rounded-t-[10px] border-t border-[var(--border-hairline)]">
            <div className="h-11 shrink-0 pl-5 pr-2 flex items-center justify-between border-b border-[var(--border-hairline)]">
              <span className="text-[13px] font-semibold">
                {drawer === "update" ? `Glimpse ${update?.latest ?? ""} 更新详情` : "快捷键速查"}
              </span>
              <button
                type="button"
                title="收起 (Esc)"
                onClick={() => setDrawer(null)}
                className="ui-icon-btn !w-8 !h-8"
              >
                <CloseIcon className="w-4 h-4" />
              </button>
            </div>
            <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-5 py-3">
              {drawer === "update" && update ? (
                <div className="space-y-3">
                  <div className="font-mono-num text-[11px] text-[var(--text-muted)]">
                    当前 v{version} · 最新 v{update.latest}
                  </div>
                  <div className="text-[12.5px] leading-relaxed text-[var(--text-primary)]">
                    <MarkdownView content={update.notes || "暂无更新说明。"} />
                  </div>
                  <div className="pt-2.5 border-t border-[var(--border-hairline)] flex items-center justify-between gap-2">
                    {update.page_url ? (
                      <a
                        href={update.page_url}
                        target="_blank"
                        rel="noreferrer"
                        className="text-[11.5px] text-[var(--accent)] hover:underline"
                      >
                        Release 页面
                      </a>
                    ) : (
                      <span />
                    )}
                    <button
                      type="button"
                      disabled={updateBusy || !update.installer_url}
                      onClick={() => {
                        setDrawer(null);
                        void installUpdate();
                      }}
                      className="ui-btn-primary shrink-0"
                    >
                      更新到 {update.latest}
                    </button>
                  </div>
                </div>
              ) : (
                <ul className="divide-y divide-[var(--border-hairline)] text-[12px]">
                  {[
                    ["Ctrl+K", "打开全局快速搜索与指令面板"],
                    ["Ctrl+N", "新建对话"],
                    ["↑ / ↓", "空输入栏回溯历史提问"],
                    ["Shift+Enter", "输入框内换行"],
                    ["Esc", "逐层收起抽屉或面板"],
                    [cfg.hotkey_summon, "全局唤起或收起 Glimpse"],
                    [cfg.hotkey_stealth, "应急隐身切换"],
                  ].map(([k, desc]) => (
                    <li key={k} className="py-2 flex items-center justify-between gap-3">
                      <span className="font-mono-num text-[11.5px] text-[var(--text-primary)]">{k}</span>
                      <span className="text-[var(--text-secondary)] text-right">{desc}</span>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
