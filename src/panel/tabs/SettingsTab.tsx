import { formatM } from "../../shared/format";
import { BackupGroup } from "./BackupSettings";
import { LocalModelsGroup } from "./LocalModelsSettings";
import { ProjectsGroup } from "./ProjectSettings";
import { UseApiSettings } from "./UseApiSettings";
import { useEffect, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { CloseIcon } from "../../shared/icons";
import { CustomSelect } from "../../shared/CustomSelect";
import { api } from "../../shared/ipc";
import { isTauriRuntime } from "../../shared/lifePreview";
import { MarkdownView } from "../../shared/MarkdownView";
import { NumberInput } from "../../shared/Pickers";
import {
  getV180State,
  KOKORO_SPEAKERS,
  MIC_DEVICES,
  patchV180State,
  simulateMicCalibration,
  subscribeV180State,
  TECH_LEXICON_PACKS,
  TTS_SPEEDS,
  type V180DemoState,
} from "../../shared/v180Preview";
import type {
  ConfigView,
  MicCalibrationResult,
  Place,
  PlaceInfo,
  ProviderKind,
  StateSnapshot,
  UsageSummary,
  VoiceConfigPayload,
  VoiceModelEntry,
  VoiceStatusView,
} from "../../shared/types";
import { useOptionalPanelStore } from "../store";
import { ConnectionsSettings } from "./ConnectionsSettings";
import { PermissionsSettings } from "./PermissionsSettings";
import { SelectionMenuSettings } from "./SelectionMenuSettings";
import { PricingGroup, ProfilesBlock } from "./ModelExtras";
import { FluentToggle, Group, Row } from "./settingsUi";

export type SettingsSection = "model" | "privacy" | "voice" | "agents" | "permissions" | "connections" | "selection" | "shortcuts" | "lab";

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
  { id: "model", label: "模型", studioLabel: "模型与计费", desc: "Provider、UseAPI、本地模型与费用单价" },
  { id: "privacy", label: "感知", studioLabel: "感知与隐私", desc: "扫屏频率、黑名单与节电策略" },
  { id: "voice", label: "语音", studioLabel: "语音", desc: "唤醒词、离线识别与朗读音色" },
  { id: "agents", label: "Agents", studioLabel: "Agents 与权限", desc: "工作区、预算上限与三态 CRUD 权限矩阵" },
  { id: "connections", label: "连接", studioLabel: "连接与划词", desc: "日历/待办双向同步、iCal 与全局划词菜单" },
  { id: "shortcuts", label: "快捷键", studioLabel: "快捷键", desc: "全局热键自定义、冲突检测与恢复默认" },
  { id: "lab", label: "外观", studioLabel: "外观与更新", desc: "主题配色、预览版源与版本列表" },
] as const;

const DEFAULT_HOTKEYS = {
  hotkey_summon: "Alt+Space",
  hotkey_stealth: "Ctrl+Shift+H",
  hotkey_control: "Alt+Shift+C",
  ptt_hotkey: "Alt+V",
  hotkey_rewrite: "Alt+D",
  hotkey_duplex: "Alt+C",
  hotkey_transcript: "Alt+M",
};

function normHotkey(raw: string): string {
  return raw.trim().toLowerCase().replace(/\s+/g, "");
}

function keyFromEvent(e: React.KeyboardEvent<HTMLInputElement>): string | null {
  const code = e.code;
  if (code.startsWith("Key") && code.length === 4) return code.slice(3).toUpperCase();
  if (code.startsWith("Digit") && code.length === 6) return code.slice(5);
  if (/^F\d{1,2}$/.test(code)) return code;
  const codeMap: Record<string, string> = {
    Space: "Space",
    Minus: "-",
    Equal: "=",
    BracketLeft: "[",
    BracketRight: "]",
    Backslash: "\\",
    Semicolon: ";",
    Quote: "'",
    Comma: ",",
    Period: ".",
    Slash: "/",
    Backquote: "`",
    ArrowUp: "Up",
    ArrowDown: "Down",
    ArrowLeft: "Left",
    ArrowRight: "Right",
    Tab: "Tab",
    Enter: "Enter",
  };
  if (codeMap[code]) return codeMap[code];
  const k = e.key;
  if (!k || ["Process", "Dead", "Unidentified", "AltGraph", "Control", "Shift", "Alt", "Meta"].includes(k)) {
    return null;
  }
  return k.length === 1 ? k.toUpperCase() : k;
}

function captureKeyCombo(e: React.KeyboardEvent<HTMLInputElement>): string | null {
  if (["Control", "Shift", "Alt", "Meta", "AltGraph"].includes(e.key)) return null;
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Super");
  if (mods.length === 0) return null;
  const key = keyFromEvent(e);
  if (!key) return null;
  return [...mods, key].join("+");
}

/** Unified global shortcuts manager with live conflict detection, key capture, and one-click reset. */
function ShortcutsSection({
  cfg,
  onChangeGlobal,
  onSaveGlobal,
  onSyncSavedGlobal,
  onVoiceDirtyChange,
  externalSaveRef,
}: {
  cfg: ConfigView;
  onChangeGlobal: (patch: Partial<ConfigView>) => void;
  onSaveGlobal: () => Promise<{ ok: boolean; error?: string }>;
  onSyncSavedGlobal?: (saved: ConfigView) => void;
  onVoiceDirtyChange?: (dirty: boolean) => void;
  externalSaveRef?: { current: (() => Promise<boolean>) | null };
}) {
  const [voiceView, setVoiceView] = useState<VoiceStatusView | null>(null);
  const [voiceDraft, setVoiceDraft] = useState({
    ptt_hotkey: DEFAULT_HOTKEYS.ptt_hotkey,
    hotkey_rewrite: DEFAULT_HOTKEYS.hotkey_rewrite,
    hotkey_duplex: DEFAULT_HOTKEYS.hotkey_duplex,
    hotkey_transcript: DEFAULT_HOTKEYS.hotkey_transcript,
  });
  const [voiceBaseline, setVoiceBaseline] = useState("");
  const [savingVoice, setSavingVoice] = useState(false);
  const [msg, setMsg] = useState<{ tone: "ok" | "error"; text: string } | null>(null);

  useEffect(() => {
    api
      .getVoiceStatus()
      .then((v) => {
        setVoiceView(v);
        const init = {
          ptt_hotkey: v.config.ptt_hotkey || DEFAULT_HOTKEYS.ptt_hotkey,
          hotkey_rewrite: v.config.hotkey_rewrite || DEFAULT_HOTKEYS.hotkey_rewrite,
          hotkey_duplex: v.config.hotkey_duplex || DEFAULT_HOTKEYS.hotkey_duplex,
          hotkey_transcript: v.config.hotkey_transcript || DEFAULT_HOTKEYS.hotkey_transcript,
        };
        setVoiceDraft(init);
        setVoiceBaseline(JSON.stringify(init));
      })
      .catch(() => {});
  }, []);

  const voiceDirty = voiceBaseline !== "" && JSON.stringify(voiceDraft) !== voiceBaseline;
  useEffect(() => {
    onVoiceDirtyChange?.(voiceDirty);
  }, [voiceDirty, onVoiceDirtyChange]);

  const bindings = [
    { key: "hotkey_summon", label: "全局唤起 / 收起", desc: "任意应用中呼出或隐藏 Glimpse 面板", value: cfg.hotkey_summon, kind: "global" as const },
    { key: "hotkey_stealth", label: "应急隐身切换", desc: "一键隐藏所有浮窗并进入隐身状态", value: cfg.hotkey_stealth, kind: "global" as const },
    { key: "hotkey_control", label: "操控模式（Skydive）", desc: "唤出或关闭顶部 Skydive 桌面操控控制栏", value: cfg.hotkey_control ?? DEFAULT_HOTKEYS.hotkey_control, kind: "global" as const },
    { key: "ptt_hotkey", label: "按住说话 / 语音指令", desc: "按住说话松开发送，短按开始自由聆听", value: voiceDraft.ptt_hotkey, kind: "voice" as const },
    { key: "hotkey_rewrite", label: "划词改写 / 外部听写", desc: "对选中文本进行语音指令改写或听写", value: voiceDraft.hotkey_rewrite, kind: "voice" as const },
    { key: "hotkey_duplex", label: "自由语音对讲", desc: "开启或挂断免唤醒实时语音对话", value: voiceDraft.hotkey_duplex, kind: "voice" as const },
    { key: "hotkey_transcript", label: "实时会议转录", desc: "打开双路实时转写与说话人纪要面板", value: voiceDraft.hotkey_transcript, kind: "voice" as const },
  ];

  // Detect duplicate normalized hotkeys across all global + voice + built-in/system shortcuts.
  const counts = new Map<string, string[]>();
  for (const b of bindings) {
    const k = normHotkey(b.value);
    if (!k) continue;
    counts.set(k, [...(counts.get(k) ?? []), b.label]);
  }
  const builtInReserved = new Map<string, string>([
    ["ctrl+k", "大窗口命令面板（内置）"],
    ["ctrl+n", "新建对话（内置）"],
    ["alt+shift+space", "打开大窗口（系统保留）"],
    ["alt+shift+g", "扫一眼（系统保留）"],
  ]);
  const conflicts = new Set<string>();
  for (const [k, labels] of counts.entries()) {
    if (labels.length > 1 || builtInReserved.has(k)) conflicts.add(k);
  }
  const hasConflict = conflicts.size > 0;

  const saveAllHotkeys = async (): Promise<boolean> => {
    if (!voiceView || hasConflict) return false;
    setSavingVoice(true);
    setMsg(null);
    try {
      const globalRes = await onSaveGlobal();
      if (!globalRes.ok) {
        setMsg({
          tone: "error",
          text: globalRes.error
            ? `全局热键保存失败：${globalRes.error}`
            : "全局热键保存或系统注册失败，请更换组合键后重试。",
        });
        return false;
      }
      const nextVoicePayload = {
        ...voiceView.config,
        ptt_hotkey: voiceDraft.ptt_hotkey.trim(),
        hotkey_rewrite: voiceDraft.hotkey_rewrite.trim(),
        hotkey_duplex: voiceDraft.hotkey_duplex.trim(),
        hotkey_transcript: voiceDraft.hotkey_transcript.trim(),
      };
      const updated = await api.saveVoiceConfig(nextVoicePayload);
      setVoiceView(updated);
      const savedDraft = {
        ptt_hotkey: updated.config.ptt_hotkey ?? "",
        hotkey_rewrite: updated.config.hotkey_rewrite ?? "",
        hotkey_duplex: updated.config.hotkey_duplex ?? "",
        hotkey_transcript: updated.config.hotkey_transcript ?? "",
      };
      setVoiceDraft(savedDraft);
      setVoiceBaseline(JSON.stringify(savedDraft));
      const freshGlobal = await api.getConfig().catch(() => null);
      if (freshGlobal && onSyncSavedGlobal) {
        onSyncSavedGlobal(freshGlobal);
      }
      setMsg({ tone: "ok", text: "全部快捷键已保存并向系统重新注册生效。" });
      return true;
    } catch (e) {
      setMsg({ tone: "error", text: String(e) });
      return false;
    } finally {
      setSavingVoice(false);
    }
  };

  if (externalSaveRef) {
    externalSaveRef.current = saveAllHotkeys;
  }

  const resetDefaults = async () => {
    onChangeGlobal({
      hotkey_summon: DEFAULT_HOTKEYS.hotkey_summon,
      hotkey_stealth: DEFAULT_HOTKEYS.hotkey_stealth,
      hotkey_control: DEFAULT_HOTKEYS.hotkey_control,
    });
    const nextVoice = {
      ptt_hotkey: DEFAULT_HOTKEYS.ptt_hotkey,
      hotkey_rewrite: DEFAULT_HOTKEYS.hotkey_rewrite,
      hotkey_duplex: DEFAULT_HOTKEYS.hotkey_duplex,
      hotkey_transcript: DEFAULT_HOTKEYS.hotkey_transcript,
    };
    setVoiceDraft(nextVoice);
    if (!voiceView) return;
    setSavingVoice(true);
    setMsg(null);
    try {
      const updated = await api.saveVoiceConfig({ ...voiceView.config, ...nextVoice });
      setVoiceView(updated);
      setVoiceBaseline(JSON.stringify(nextVoice));
      const savedCfg = await api.saveConfig({
        mode: cfg.mode,
        model_tier: cfg.model_tier,
        provider: cfg.provider,
        base_url: cfg.base_url,
        light_model: cfg.light_model,
        deep_model: cfg.deep_model,
        voice_model: (cfg.voice_model ?? "").trim(),
        api_key: null,
        daily_token_limit: Number(cfg.daily_token_limit) || 200000,
        daily_call_limit: Number(cfg.daily_call_limit) || 120,
        auto_downgrade_on_limit: cfg.auto_downgrade_on_limit,
        hotkey_summon: DEFAULT_HOTKEYS.hotkey_summon,
        hotkey_stealth: DEFAULT_HOTKEYS.hotkey_stealth,
        hotkey_control: DEFAULT_HOTKEYS.hotkey_control,
        autostart_silent: cfg.autostart_silent,
        exclude_from_capture: cfg.exclude_from_capture,
        theme: cfg.theme,
        blacklist_processes: cfg.blacklist_processes,
        blacklist_keywords: cfg.blacklist_keywords,
        pause_trigger_secs: Number(cfg.pause_trigger_secs) || 4,
        proactive_cooldown_secs: Number(cfg.proactive_cooldown_secs) || 30,
        sound_enabled: cfg.sound_enabled,
        auto_memory_extract: cfg.auto_memory_extract,
        chat_per_hour: cfg.chat_per_hour,
        agent_workspace: cfg.agent_workspace.trim(),
        agent_worktree_isolation: cfg.agent_worktree_isolation,
        agent_max_tokens_per_run: Math.max(0, Math.round(Number(cfg.agent_max_tokens_per_run) || 0)),
        agent_max_cost_usd_per_run: Math.max(0, Number(cfg.agent_max_cost_usd_per_run) || 0),
        auto_agent_on_repeat: cfg.auto_agent_on_repeat,
        history_retention_days: cfg.history_retention_days,
        scan_other_desktops: cfg.scan_other_desktops,
        scan_saver: cfg.scan_saver,
        battery_saver: cfg.battery_saver,
        update_channel: cfg.update_channel ?? "stable",
      });
      if (onSyncSavedGlobal) {
        onSyncSavedGlobal(savedCfg);
      } else {
        onChangeGlobal({
          hotkey_summon: savedCfg.hotkey_summon,
          hotkey_stealth: savedCfg.hotkey_stealth,
          hotkey_control: savedCfg.hotkey_control,
        });
      }
      setMsg({ tone: "ok", text: "已恢复全部默认快捷键并生效。" });
    } catch (e) {
      setMsg({ tone: "error", text: String(e) });
    } finally {
      setSavingVoice(false);
    }
  };

  return (
    <>
      <Group
        title="全局快捷键"
        aside={
          <button
            type="button"
            onClick={() => void resetDefaults()}
            className="text-[11px] text-[var(--accent)] hover:underline cursor-pointer font-normal"
          >
            恢复默认快捷键
          </button>
        }
      >
        <div className="divide-y divide-[var(--border-hairline)]">
          {bindings.map((b) => {
            const norm = normHotkey(b.value);
            const isClash = norm !== "" && conflicts.has(norm);
            const clashNames = (counts.get(norm) ?? []).filter((n) => n !== b.label);
            if (builtInReserved.has(norm)) clashNames.push(builtInReserved.get(norm)!);
            return (
              <div key={b.key} className="ui-row gap-3">
                <div className="min-w-0 flex-1">
                  <div className="ui-row-title">{b.label}</div>
                  <div className="ui-row-desc">{b.desc}</div>
                  {isClash && (
                    <div className="mt-0.5 text-[11px] text-[var(--danger)]">
                      与「{clashNames.join("、")}」冲突，请更换组合键
                    </div>
                  )}
                </div>
                <input
                  type="text"
                  spellCheck={false}
                  aria-label={b.label}
                  placeholder="直接按下组合键"
                  value={b.value}
                  onKeyDown={(e) => {
                    if ((e.key === "Backspace" || e.key === "Delete") && !e.ctrlKey && !e.altKey && !e.metaKey) {
                      e.preventDefault();
                      if (b.kind === "global") {
                        onChangeGlobal({ [b.key]: "" });
                      } else {
                        setVoiceDraft((cur) => ({ ...cur, [b.key]: "" }));
                      }
                      return;
                    }
                    const combo = captureKeyCombo(e);
                    if (!combo) return;
                    e.preventDefault();
                    if (b.kind === "global") {
                      onChangeGlobal({ [b.key]: combo });
                    } else {
                      setVoiceDraft((cur) => ({ ...cur, [b.key]: combo }));
                    }
                  }}
                  onChange={(e) => {
                    const val = e.target.value;
                    if (b.kind === "global") {
                      onChangeGlobal({ [b.key]: val });
                    } else {
                      setVoiceDraft((cur) => ({ ...cur, [b.key]: val }));
                    }
                  }}
                  className={`ui-input font-mono-num !w-[168px] shrink-0 text-right ${
                    isClash ? "!border-[var(--danger)]" : ""
                  }`}
                />
              </div>
            );
          })}
        </div>
        <div className="ui-block flex items-center justify-between gap-2 pt-2">
          <span className={`text-[11px] ${msg?.tone === "error" ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
            {hasConflict ? "存在快捷键冲突，解决后才能保存" : (msg?.text ?? "点击输入框直接按下组合键，或手动编辑后保存生效。")}
          </span>
          <button
            type="button"
            disabled={savingVoice || hasConflict || !voiceView}
            onClick={() => void saveAllHotkeys()}
            className="h-7 px-3 win-btn text-[11.5px] text-[var(--text-primary)] cursor-pointer disabled:opacity-40 shrink-0"
          >
            {savingVoice ? "保存中…" : "保存并应用全部快捷键"}
          </button>
        </div>
      </Group>

      <Group title="应用内快捷键（内置）">
        <div className="divide-y divide-[var(--border-hairline)]">
          {[
            ["Alt+Shift+Space", "打开或前置大窗口"],
            ["Alt+Shift+G", "扫一眼屏幕"],
            ["Ctrl+K", "打开全局快速搜索与命令面板"],
            ["Ctrl+N", "新建对话"],
            ["↑ / ↓", "空输入栏回溯历史提问"],
            ["Shift+Enter", "输入框内换行"],
            ["Esc", "逐层收起抽屉、浮层或面板"],
          ].map(([k, desc]) => (
            <div key={k} className="ui-row">
              <span className="ui-row-title font-mono-num">{k}</span>
              <span className="text-[11.5px] text-[var(--text-secondary)]">{desc}</span>
            </div>
          ))}
        </div>
      </Group>
    </>
  );
}

/** Today: where the weather is for, and whether Today opens on the day's first look. */
function TodaySettingsGroup() {
  const [manual, setManual] = useState<Place | null>(null);
  const [onOpen, setOnOpen] = useState(false);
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

const PTT_KEYS = ["Alt+V", "Ctrl+Alt+V", "Ctrl+Shift+Space"];

const SENSITIVITY = [
  { id: "strict", label: "少误唤醒" },
  { id: "balanced", label: "均衡" },
  { id: "sensitive", label: "更灵敏" },
];

const TTS_VOICES = [
  { id: "zh-CN-XiaoxiaoNeural", label: "晓晓" },
  { id: "zh-CN-YunxiNeural", label: "云希" },
  { id: "zh-CN-XiaoyiNeural", label: "晓伊" },
  { id: "local", label: "本地模型" },
  { id: "sapi", label: "系统音" },
];

/** Voice: how to start talking, reading answers aloud, and the local models. */
function VoiceSettings({
  voiceModelLabel,
  onJumpToModel,
}: {
  voiceModelLabel: string;
  onJumpToModel: () => void;
}) {
  const [view, setView] = useState<VoiceStatusView | null>(null);
  const [phrases, setPhrases] = useState("");
  const [downloading, setDownloading] = useState<Record<string, number>>({});
  const [savingVoice, setSavingVoice] = useState(false);
  const [msg, setMsg] = useState<{ text: string; tone: "info" | "error" } | null>(null);
  const [v180, setV180] = useState<V180DemoState>(getV180State);
  const [calibrating, setCalibrating] = useState(false);
  const [calibResult, setCalibResult] = useState<{
    noiseFloor: number;
    speechPeak: number;
    snrDb: number;
    recommendedSensitivity: "strict" | "balanced" | "sensitive";
    summary: string;
  } | null>(null);
  const [micDevices, setMicDevices] = useState<string[]>(["系统默认麦克风"]);
  const [lexiconDraft, setLexiconDraft] = useState("");
  const tauri = isTauriRuntime();

  useEffect(() => subscribeV180State(() => setV180(getV180State())), []);

  useEffect(() => {
    if (!tauri) return;
    api
      .listMicDevices()
      .then((list) => setMicDevices(["系统默认麦克风", ...list]))
      .catch(() => {});
  }, [tauri]);

  const showInfo = (text: string) => setMsg({ text, tone: "info" });
  const showErr = (text: string) => setMsg({ text, tone: "error" });

  useEffect(() => {
    if (!msg || msg.tone !== "info") return;
    const t = window.setTimeout(() => setMsg((cur) => (cur?.text === msg.text ? null : cur)), 3500);
    return () => window.clearTimeout(t);
  }, [msg]);

  useEffect(() => {
    const apply = (v: VoiceStatusView) => {
      setView(v);
      setPhrases(v.config.wake_phrases);
      setLexiconDraft(v.config.lexicon_rules ?? "");
      setDownloading(v.active_downloads ?? {});
    };
    api.getVoiceStatus().then(apply).catch((e) => showErr(String(e)));
    const un = api.onVoiceDownload((ev) => {
      if (!ev.done) {
        setDownloading((d) => ({ ...d, [ev.model_id]: ev.pct }));
        return;
      }
      setDownloading((d) => {
        const next = { ...d };
        delete next[ev.model_id];
        return next;
      });
      if (ev.error) {
        showErr(ev.error);
      } else {
        api.getVoiceStatus().then((v) => {
          apply(v);
          const m = v.catalog.find((item) => item.id === ev.model_id);
          if (m) showInfo(`${m.name} 已就绪`);
        }).catch(() => {});
      }
    });
    return () => {
      un.then((fn) => fn());
    };
  }, []);

  if (!view) {
    return (
      <p className={`px-1 text-[12px] ${msg?.tone === "error" ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
        {msg?.text || "正在读取语音设置…"}
      </p>
    );
  }
  const cfg = view.config;
  const effectiveSpeed = tauri ? cfg.tts_speed ?? 1.0 : v180.ttsSpeed;
  const effectiveKokoro = tauri ? cfg.kokoro_speaker || "zf_xiaobei" : v180.kokoroSpeaker;
  const effectiveFollowUp = tauri ? cfg.follow_up_secs ?? 6 : v180.followUpSecs;
  const effectiveBargeIn = tauri ? cfg.barge_in_enabled ?? true : v180.bargeInEnabled;
  const effectiveAec = cfg.aec_enabled ?? true;
  const effectiveSilent = tauri ? cfg.silent_subtitle ?? false : v180.silentSubtitle;
  const effectiveVision = tauri ? cfg.screen_vision_auto ?? true : v180.screenVisionAuto;
  const effectiveMic = tauri ? cfg.mic_device || "系统默认麦克风" : v180.micDevice;
  const effectiveLexicon = tauri ? lexiconDraft : v180.lexiconRules;
  const deviceOptions = tauri ? micDevices : MIC_DEVICES;

  const save = (patch: Partial<VoiceConfigPayload>) => {
    const next = { ...cfg, ...patch };
    setView({ ...view, config: next });
    setMsg(null);
    setSavingVoice(true);
    api
      .saveVoiceConfig(next)
      .then((v) => {
        setView(v);
        setPhrases(v.config.wake_phrases);
      })
      .catch((e) => showErr(String(e)))
      .finally(() => setSavingVoice(false));
  };

  const download = (m: VoiceModelEntry) => {
    setMsg(null);
    setDownloading((d) => ({ ...d, [m.id]: 0 }));
    api
      .downloadVoiceModel(m.id)
      .then((v) => {
        setView(v);
        setDownloading(v.active_downloads ?? { [m.id]: 0 });
      })
      .catch((e) => {
        showErr(String(e));
        setDownloading((d) => {
          const next = { ...d };
          delete next[m.id];
          return next;
        });
      });
  };

  const modelRow = (m: VoiceModelEntry) => {
    const installed = view.installed_ids.includes(m.id);
    const outdated = view.outdated_ids.includes(m.id);
    const active =
      m.kind === "kws"
        ? cfg.active_kws_id === m.id
        : m.kind === "tts"
          ? cfg.active_tts_id === m.id
          : cfg.active_asr_id === m.id;
    const pct = downloading[m.id];
    return (
      <Row key={m.id} title={m.name} desc={`${m.note} · ${m.size_mb} MB${outdated ? " · 有新版本" : ""}`}>
        {pct !== undefined ? (
          <span className="font-mono-num text-[11.5px] text-[var(--accent)]">{pct}%</span>
        ) : !installed || outdated ? (
          <button type="button" onClick={() => download(m)} className="h-7 px-2.5 win-btn text-[11.5px] text-[var(--text-primary)] cursor-pointer">
            {outdated ? "更新" : "下载"}
          </button>
        ) : active ? (
          <span className="text-[11.5px] text-[var(--text-muted)]">使用中</span>
        ) : (
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={() =>
                save(
                  m.kind === "kws"
                    ? { active_kws_id: m.id }
                    : m.kind === "tts"
                      ? { active_tts_id: m.id, tts_voice: "local" }
                      : { active_asr_id: m.id }
                )
              }
              className="h-7 px-2.5 win-btn text-[11.5px] text-[var(--text-primary)] cursor-pointer"
            >
              使用
            </button>
            <button
              type="button"
              onClick={() => api.uninstallVoiceModel(m.id).then(setView).catch((e) => showErr(String(e)))}
              className="h-7 px-2 win-btn text-[11.5px] text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer"
            >
              删除
            </button>
          </div>
        )}
      </Row>
    );
  };

  const asrReady = view.installed_ids.includes(cfg.active_asr_id);
  const replyMode: "speak" | "silent" | "off" = !cfg.speak_replies
    ? "off"
    : effectiveSilent
      ? "silent"
      : "speak";
  const effectiveStreamTts = tauri ? cfg.sentence_streaming_tts ?? true : v180.sentenceStreamingTts;
  const effectiveFillerCleanup = tauri ? cfg.filler_cleanup ?? true : v180.fillerCleanup;
  const showKokoroSpeakers = cfg.tts_voice === "local" && (cfg.active_tts_id ?? "").includes("kokoro");

  return (
    <>
      {!asrReady && (
        <p className="px-1 text-[11.5px] text-[var(--text-secondary)]">
          先在下方下载 SenseVoice（155 MB），语音只在本机识别。
        </p>
      )}
      <Group
        title="说话与播报"
        aside={
          msg ? (
            <span className={`text-[10.5px] truncate max-w-[200px] ${msg.tone === "error" ? "text-[var(--danger)]" : "text-[var(--accent)]"}`}>
              {msg.text}
            </span>
          ) : undefined
        }
      >
        <Row title="语音档处理模型" desc={voiceModelLabel}>
          <button
            type="button"
            onClick={onJumpToModel}
            className="h-7 px-2.5 win-btn text-[11.5px] text-[var(--text-primary)] cursor-pointer shrink-0"
          >
            更改
          </button>
        </Row>
        <FluentToggle
          label="快捷键说话"
          desc={`按住 ${cfg.ptt_hotkey} 说话松开发送；轻按说完自动发送`}
          checked={cfg.ptt_enabled}
          onChange={(v) => save({ ptt_enabled: v })}
        />
        {cfg.ptt_enabled && (
          <div className="ui-block space-y-2">
            <div className="text-[12.5px] font-medium text-[var(--text-primary)]">说话快捷键</div>
            <div className="ui-seg ui-seg-fill w-full">
              {PTT_KEYS.map((k) => (
                <button
                  key={k}
                  type="button"
                  data-active={cfg.ptt_hotkey === k}
                  onClick={() => save({ ptt_hotkey: k })}
                  className="font-mono-num"
                >
                  {k}
                </button>
              ))}
            </div>
          </div>
        )}
        <FluentToggle
          label="唤醒词"
          desc="说出唤醒词后直接提问，音频仅在本机处理"
          checked={cfg.wake_enabled}
          onChange={(v) => save({ wake_enabled: v })}
        />
        {cfg.wake_enabled && (
          <div className="ui-block space-y-2">
            <input
              type="text"
              value={phrases}
              onChange={(e) => setPhrases(e.target.value)}
              onBlur={() => phrases !== cfg.wake_phrases && save({ wake_phrases: phrases })}
              onKeyDown={(e) => e.key === "Enter" && phrases !== cfg.wake_phrases && save({ wake_phrases: phrases })}
              placeholder="嗨闪念, Hey Glimpse"
              className="ui-input"
            />
            <div className="flex items-center justify-between gap-2">
              <span className={`text-[11px] truncate ${savingVoice ? "text-[var(--text-muted)]" : view.kws_running ? "text-[var(--text-secondary)]" : "text-[var(--danger)]"}`}>
                {savingVoice ? "正在应用…" : view.kws_status}
              </span>
              <div className="ui-seg shrink-0">
                {SENSITIVITY.map((o) => (
                  <button key={o.id} type="button" data-active={cfg.sensitivity === o.id} onClick={() => save({ sensitivity: o.id })}>
                    {o.label}
                  </button>
                ))}
              </div>
            </div>
          </div>
        )}
        <div className="ui-block space-y-2">
          <div className="flex items-center justify-between gap-2">
            <div className="min-w-0">
              <div className="text-[12.5px] font-medium text-[var(--text-primary)]">回复呈现</div>
              <div className="text-[11px] text-[var(--text-muted)] truncate">
                {replyMode === "speak"
                  ? "播报语音简答并显示悬浮字幕"
                  : replyMode === "silent"
                    ? "只显示悬浮字幕，不发出朗读音频"
                    : "仅保存对话内容，不播报也不显示字幕"}
              </div>
            </div>
          </div>
          <div className="ui-seg ui-seg-fill w-full">
            {(
              [
                { id: "speak", label: "语音播报" },
                { id: "silent", label: "仅静默字幕" },
                { id: "off", label: "关闭" },
              ] as const
            ).map((m) => (
              <button
                key={m.id}
                type="button"
                data-active={replyMode === m.id}
                onClick={() => {
                  const patch =
                    m.id === "speak"
                      ? { speak_replies: true, silent_subtitle: false }
                      : m.id === "silent"
                        ? { speak_replies: true, silent_subtitle: true }
                        : { speak_replies: false, silent_subtitle: false };
                  if (tauri) {
                    save(patch);
                  } else {
                    save({ speak_replies: patch.speak_replies });
                    patchV180State({ silentSubtitle: patch.silent_subtitle });
                  }
                }}
              >
                {m.label}
              </button>
            ))}
          </div>
        </div>
        {replyMode === "speak" && (
          <div className="ui-block space-y-2.5">
            <div className="flex items-center justify-between gap-2">
              <div className="min-w-0">
                <div className="text-[12.5px] font-medium text-[var(--text-primary)]">朗读音色</div>
                <div className="text-[11px] text-[var(--text-muted)] truncate">
                  {(() => {
                    const activeVoice = cfg.tts_voice || "zh-CN-XiaoxiaoNeural";
                    const hasLocalTts = view.catalog.some((m) => m.kind === "tts" && view.installed_ids.includes(m.id));
                    if (activeVoice === "local") {
                      return hasLocalTts
                        ? "使用本地模型，不可用时回退系统音"
                        : "需先下载本地朗读模型，未下载时回退系统音";
                    }
                    if (activeVoice === "sapi") {
                      return "仅使用 Windows 本地系统语音";
                    }
                    return "云端神经语音，云端异常或报错时自动回退本地模型 → 系统音";
                  })()}
                </div>
              </div>
              <button
                type="button"
                onClick={() => {
                  api.voicePreviewTts("你好，我是 Glimpse，随时帮你。").catch(() => {});
                  window.setTimeout(() => {
                    api.getVoiceStatus().then(setView).catch(() => {});
                  }, 900);
                }}
                className="h-7 px-2.5 win-btn text-[11.5px] text-[var(--text-primary)] cursor-pointer shrink-0"
              >
                试听
              </button>
            </div>
            <div className="ui-seg ui-seg-fill w-full">
              {TTS_VOICES.map((o) => (
                <button
                  key={o.id}
                  type="button"
                  data-active={(cfg.tts_voice || "zh-CN-XiaoxiaoNeural") === o.id}
                  onClick={() => save({ tts_voice: o.id })}
                >
                  {o.label}
                </button>
              ))}
            </div>
            <div className="space-y-1.5">
              <div className="text-[11px] text-[var(--text-muted)]">朗读倍速</div>
              <div className="ui-seg ui-seg-fill w-full">
                {TTS_SPEEDS.map((sp) => (
                  <button
                    key={sp}
                    type="button"
                    data-active={Math.abs(effectiveSpeed - sp) < 0.03}
                    onClick={() => (tauri ? save({ tts_speed: sp }) : patchV180State({ ttsSpeed: sp }))}
                    className="font-mono-num"
                  >
                    {sp}×
                  </button>
                ))}
              </div>
            </div>
            {showKokoroSpeakers && (
              <div className="space-y-1.5">
                <div className="text-[11px] text-[var(--text-muted)]">本地 Kokoro 音色</div>
                <div className="flex flex-wrap gap-1">
                  {KOKORO_SPEAKERS.map((spk) => (
                    <button
                      key={spk.id}
                      type="button"
                      data-active={effectiveKokoro === spk.id}
                      onClick={() => (tauri ? save({ kokoro_speaker: spk.id }) : patchV180State({ kokoroSpeaker: spk.id }))}
                      className="ui-chip !h-6 !px-2 text-[10.5px]"
                    >
                      {spk.label}
                    </button>
                  ))}
                </div>
              </div>
            )}
            {((view.tts_route && view.tts_route.last_route !== "idle") || (view.last_asr_ms ?? 0) > 0) && (
              <div className="pt-1 border-t border-[var(--border-hairline)] text-[10.5px] font-mono-num truncate">
                <span className={view.tts_route?.fallback_active ? "text-[var(--accent)]" : "text-[var(--text-muted)]"}>
                  {[
                    view.tts_route && view.tts_route.last_route !== "idle"
                      ? `当前通道：${
                          view.tts_route.last_route === "cloud"
                            ? "云端神经语音"
                            : view.tts_route.last_route === "local"
                              ? "本地模型"
                              : "Windows 系统音"
                        }${view.tts_route.fallback_active ? `（${view.tts_route.last_detail}）` : ""}`
                      : null,
                    (view.last_asr_ms ?? 0) > 0 ? `上次识别 ${view.last_asr_ms} ms` : null,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </div>
            )}
          </div>
        )}
      </Group>

      <Group title="对话增强">
        <div className="ui-block space-y-2">
          <div>
            <div className="text-[12.5px] font-medium text-[var(--text-primary)]">连续免唤醒追问窗</div>
            <div className="text-[11px] text-[var(--text-muted)]">播报结束后保持监听，无需重复唤醒</div>
          </div>
          <div className="ui-seg ui-seg-fill w-full">
            {[0, 4, 6, 10].map((sec) => (
              <button
                key={sec}
                type="button"
                data-active={effectiveFollowUp === sec}
                onClick={() => (tauri ? save({ follow_up_secs: sec }) : patchV180State({ followUpSecs: sec }))}
                className="font-mono-num"
              >
                {sec === 0 ? "关闭" : `${sec}s`}
              </button>
            ))}
          </div>
        </div>
        <FluentToggle
          label="说话即打断朗读 (Barge-In)"
          desc="播报回复时直接开口，立即停播并接收新指令"
          checked={effectiveBargeIn}
          onChange={(v) => (tauri ? save({ barge_in_enabled: v }) : patchV180State({ bargeInEnabled: v }))}
        />
        <FluentToggle
          label="回声消除 (AEC)"
          desc="外放朗读或双路会议转写时滤除扬声器回声，避免把自己的声音当成输入"
          checked={effectiveAec}
          onChange={(v) => save({ aec_enabled: v })}
        />
        <FluentToggle
          label="视觉意图自动看屏"
          desc="说出「看下屏幕」「这个报错」时自动附带当前窗口截图"
          checked={effectiveVision}
          onChange={(v) => (tauri ? save({ screen_vision_auto: v }) : patchV180State({ screenVisionAuto: v }))}
        />
        <FluentToggle
          label="分段流式朗读"
          desc="简答按句切分，首句完成即刻开始播报"
          checked={effectiveStreamTts}
          onChange={(v) => (tauri ? save({ sentence_streaming_tts: v }) : patchV180State({ sentenceStreamingTts: v }))}
        />
        <FluentToggle
          label="口语去水词"
          desc="自动清理句首及停顿中的「嗯 / 那个 / 就是说」"
          checked={effectiveFillerCleanup}
          onChange={(v) => (tauri ? save({ filler_cleanup: v }) : patchV180State({ fillerCleanup: v }))}
        />
        <FluentToggle
          label="隐私模式和会议时不听唤醒词"
          checked={cfg.auto_pause_in_meeting}
          onChange={(v) => save({ auto_pause_in_meeting: v })}
        />
      </Group>

      <Group title="麦克风与词典">
        <div className="ui-block space-y-2">
          <div className="flex items-center justify-between gap-2">
            <CustomSelect
              ariaLabel="选择麦克风"
              value={effectiveMic}
              options={deviceOptions.map((d) => ({ value: d, label: d }))}
              onChange={(val) => {
                setCalibResult(null);
                if (tauri) {
                  save({ mic_device: val === "系统默认麦克风" ? "" : val });
                } else {
                  patchV180State({ micDevice: val });
                }
              }}
              className="flex-1 min-w-0 !h-7 text-[11.5px]"
            />
            <button
              type="button"
              disabled={calibrating}
              onClick={() => {
                setCalibrating(true);
                if (tauri) {
                  api
                    .calibrateMicrophone(effectiveMic === "系统默认麦克风" ? "" : effectiveMic)
                    .then((res: MicCalibrationResult) => {
                      setCalibResult({
                        noiseFloor: res.noise_floor,
                        speechPeak: res.speech_peak,
                        snrDb: res.snr_db,
                        recommendedSensitivity: (res.recommended_sensitivity as "strict" | "balanced" | "sensitive") || "balanced",
                        summary: res.summary,
                      });
                    })
                    .catch((e) => showErr(String(e)))
                    .finally(() => setCalibrating(false));
                } else {
                  window.setTimeout(() => {
                    setCalibResult(simulateMicCalibration(v180.micDevice));
                    setCalibrating(false);
                  }, 650);
                }
              }}
              className="h-7 px-2.5 win-btn text-[11.5px] text-[var(--text-primary)] cursor-pointer shrink-0 disabled:opacity-50"
            >
              {calibrating ? "检测中…" : "声学自检"}
            </button>
          </div>
          {calibResult && (
            <div className="pt-1.5 border-t border-[var(--border-hairline)] space-y-1.5 text-[11px]">
              <div className="flex items-center justify-between font-mono-num text-[var(--text-secondary)]">
                <span>底噪 {calibResult.noiseFloor} · 峰值 {calibResult.speechPeak}</span>
                <span className="text-[var(--accent)]">SNR {calibResult.snrDb} dB</span>
              </div>
              <div className="flex items-center justify-between gap-2">
                <span className="text-[var(--text-muted)] truncate">{calibResult.summary}</span>
                <button
                  type="button"
                  onClick={() => {
                    save({ sensitivity: calibResult.recommendedSensitivity });
                    showInfo("已套用推荐灵敏度");
                  }}
                  className="text-[var(--accent)] hover:underline cursor-pointer shrink-0"
                >
                  套用推荐
                </button>
              </div>
            </div>
          )}
        </div>
        <div className="ui-block space-y-2">
          <div className="text-[12.5px] font-medium text-[var(--text-primary)]">个人语音词典</div>
          <textarea
            rows={3}
            value={effectiveLexicon}
            onChange={(e) => {
              if (tauri) {
                setLexiconDraft(e.target.value);
              } else {
                patchV180State({ lexiconRules: e.target.value });
              }
            }}
            onBlur={() => {
              if (tauri && lexiconDraft !== (cfg.lexicon_rules ?? "")) {
                save({ lexicon_rules: lexiconDraft });
              }
            }}
            placeholder="原词 => 目标词（每行一条）"
            className="ui-input !h-auto py-1.5 font-mono-num text-[11.5px]"
          />
          <div className="flex flex-wrap gap-1">
            {TECH_LEXICON_PACKS.map((p) => (
              <button
                key={p.id}
                type="button"
                onClick={() => {
                  const cur = effectiveLexicon.trim();
                  const next = cur ? `${cur}\n${p.rules}` : p.rules;
                  if (tauri) {
                    setLexiconDraft(next);
                    save({ lexicon_rules: next });
                  } else {
                    patchV180State({ lexiconRules: next });
                  }
                  showInfo(`已追加 ${p.label.replace("+ ", "")} 词典`);
                }}
                className="ui-chip !h-6 !px-2 text-[10.5px]"
              >
                {p.label}
              </button>
            ))}
          </div>
        </div>
      </Group>

      <Group title="本地模型与存储">
        <div className="px-3 pt-2.5 pb-1 text-[10.5px] font-medium text-[var(--text-muted)]">识别模型 · ASR</div>
        {view.catalog.filter((m) => m.kind === "asr").map(modelRow)}
        <div className="px-3 pt-2.5 pb-1 border-t border-[var(--border-hairline)] text-[10.5px] font-medium text-[var(--text-muted)]">唤醒模型 · KWS</div>
        {view.catalog.filter((m) => m.kind === "kws").map(modelRow)}
        <div className="px-3 pt-2.5 pb-1 border-t border-[var(--border-hairline)] text-[10.5px] font-medium text-[var(--text-muted)]">朗读模型 · TTS</div>
        {view.catalog.filter((m) => m.kind === "tts").map(modelRow)}
        <div className="px-3 pt-2.5 pb-1 border-t border-[var(--border-hairline)] text-[10.5px] font-medium text-[var(--text-muted)]">存储位置</div>
        <Row title={cfg.model_dir} desc={`所在磁盘还剩 ${(view.free_mb / 1024).toFixed(1)} GB`}>
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={async () => {
                const picked = await openDialog({ directory: true, multiple: false, defaultPath: cfg.model_dir, title: "选择语音模型的存放位置" });
                if (typeof picked === "string") {
                  showInfo("正在移动模型…");
                  api
                    .migrateVoiceModels(picked)
                    .then((v) => {
                      setView(v);
                      showInfo("模型位置已更新");
                    })
                    .catch((e) => showErr(String(e)));
                }
              }}
              className="h-7 px-2.5 win-btn text-[11.5px] text-[var(--text-primary)] cursor-pointer"
            >
              更改
            </button>
            <button
              type="button"
              onClick={() => api.openVoiceModelDir().catch((e) => showErr(String(e)))}
              className="h-7 px-2.5 win-btn text-[11.5px] text-[var(--text-primary)] cursor-pointer"
            >
              打开
            </button>
          </div>
        </Row>
        <FluentToggle
          label="闲置 15 分钟后释放识别模型"
          desc="省下约 300 MB 内存；下次说话时多等一两秒加载"
          checked={cfg.asr_idle_unload}
          onChange={(v) => save({ asr_idle_unload: v })}
        />
      </Group>
    </>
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
    voice_model: (c.voice_model ?? "").trim(),
    daily_token_limit: Number(c.daily_token_limit) || 200000,
    daily_call_limit: Number(c.daily_call_limit) || 120,
    auto_downgrade_on_limit: c.auto_downgrade_on_limit,
    hotkey_summon: c.hotkey_summon.trim(),
    hotkey_stealth: c.hotkey_stealth.trim(),
    hotkey_control: (c.hotkey_control ?? DEFAULT_HOTKEYS.hotkey_control).trim(),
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
    agent_worktree_isolation: c.agent_worktree_isolation,
    agent_max_tokens_per_run: Number(c.agent_max_tokens_per_run) || 0,
    agent_max_cost_usd_per_run: Number(c.agent_max_cost_usd_per_run) || 0,
    auto_agent_on_repeat: c.auto_agent_on_repeat,
    history_retention_days: c.history_retention_days,
    scan_other_desktops: c.scan_other_desktops,
    scan_saver: c.scan_saver,
    battery_saver: c.battery_saver,
    update_channel: c.update_channel ?? "stable",
  });
}

const CHAT_RATE_OPTIONS = [
  { v: 0, label: "关闭" },
  { v: 1, label: "1" },
  { v: 2, label: "2" },
  { v: 4, label: "4" },
] as const;

/** Matches `HISTORY_RETENTION_CHOICES` in storage/config.rs; 0 keeps every conversation. */
const HISTORY_RETENTION_OPTIONS = [
  { v: 3, label: "3 天" },
  { v: 7, label: "7 天" },
  { v: 30, label: "30 天" },
  { v: 90, label: "90 天" },
  { v: 0, label: "永久" },
] as const;

export function SettingsTab({
  initialSection = "model",
  layout = "panel",
  sectionRequest,
}: {
  initialSection?: SettingsSection;
  layout?: "panel" | "studio";
  sectionRequest?: { section: SettingsSection; n: number } | null;
}) {
  const panelStore = useOptionalPanelStore();
  const [localSnap, setLocalSnap] = useState<StateSnapshot | null>(null);
  useEffect(() => {
    if (panelStore) return;
    api.getState().then(setLocalSnap).catch(() => {});
    const un = api.onState(setLocalSnap);
    return () => {
      un.then((fn) => fn());
    };
  }, [panelStore]);
  const snap = panelStore ? panelStore.snap : localSnap;
  const updateInfo = panelStore ? panelStore.updateInfo : null;
  const [section, setSection] = useState<SettingsSection>(() =>
    initialSection === "permissions" ? "agents" : initialSection === "selection" ? "connections" : initialSection
  );
  const [agentsSub, setAgentsSub] = useState<"config" | "permissions">(() =>
    initialSection === "permissions" ? "permissions" : "config"
  );
  const [connectionsSub, setConnectionsSub] = useState<"sync" | "selection">(() =>
    initialSection === "selection" ? "selection" : "sync"
  );
  useEffect(() => {
    if (!sectionRequest) return;
    if (sectionRequest.section === "permissions") {
      setSection("agents");
      setAgentsSub("permissions");
    } else if (sectionRequest.section === "selection") {
      setSection("connections");
      setConnectionsSub("selection");
    } else {
      setSection(sectionRequest.section);
    }
  }, [sectionRequest]);
  const [cfg, setCfg] = useState<ConfigView | null>(null);
  const [usage, setUsage] = useState<UsageSummary | null>(null);
  const [version, setVersion] = useState("");
  const [update, setUpdate] = useState<Awaited<ReturnType<typeof api.checkUpdate>> | null>(updateInfo);
  const [updateMsg, setUpdateMsg] = useState(() =>
    updateInfo?.newer ? `新版本 ${updateInfo.latest} 可以安装` : ""
  );
  const [updateBusy, setUpdateBusy] = useState(false);
  const [releases, setReleases] = useState<Awaited<ReturnType<typeof api.listUpdateReleases>>>([]);
  const [releasesLoading, setReleasesLoading] = useState(false);
  const [releasesError, setReleasesError] = useState("");
  const [expandedVersions, setExpandedVersions] = useState<Record<string, boolean>>({});
  const [drawer, setDrawer] = useState<"update" | null>(null);
  const openReleasesDrawer = async () => {
    setDrawer("update");
    setReleasesLoading(true);
    setReleasesError("");
    try {
      const list = await api.listUpdateReleases();
      setReleases(list);
      if (list.length > 0) {
        setExpandedVersions({ [list[0].version]: true });
      }
    } catch (e) {
      setReleasesError(String(e));
    } finally {
      setReleasesLoading(false);
    }
  };
  const toggleReleaseExpanded = (ver: string) => {
    setExpandedVersions((prev) => ({ ...prev, [ver]: !prev[ver] }));
  };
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
      setUpdateMsg(
        info.newer
          ? `新版本 ${info.latest}${info.is_prerelease ? "（预览版）" : ""} 可以安装`
          : `已是最新版本 ${info.current}`
      );
      await panelStore?.refreshUpdateCheck();
    } catch (e) {
      setUpdateMsg(String(e));
    } finally {
      setUpdateBusy(false);
    }
  };
  const installUpdate = async (targetUrl?: string | null) => {
    const url = targetUrl ?? update?.installer_url;
    if (!url) return;
    if (!isTauriRuntime()) {
      setUpdateMsg("预览模式：已模拟触发更新安装");
      return;
    }
    setUpdateBusy(true);
    setUpdateMsg("正在下载安装包，完成后 Glimpse 会关闭并打开安装程序…");
    try {
      await api.installUpdate(url);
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
  const [voiceShortcutDirty, setVoiceShortcutDirty] = useState(false);
  const shortcutsSaveRef = useRef<(() => Promise<boolean>) | null>(null);

  const loadConfig = () =>
    api.getConfig().then((c) => {
      const p = c.blacklist_processes.join(", ");
      const k = c.blacklist_keywords.join(", ");
      setCfg(c);
      setProcText(p);
      setKwText(k);
      setSavedBaseline(snapshotConfig(c, p, k));
    });
  useEffect(() => {
    loadConfig();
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
    snapshotConfig(cfg, procText, kwText) !== savedBaseline ||
    apiKeyInput.trim().length > 0 ||
    (section === "shortcuts" && voiceShortcutDirty);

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
        voice_model: (cfg.voice_model ?? "").trim(),
        api_key: apiKeyInput.trim() ? apiKeyInput.trim() : null,
        clear_api_key: clearKey,
        daily_token_limit: Number(cfg.daily_token_limit) || 200000,
        daily_call_limit: Number(cfg.daily_call_limit) || 120,
        auto_downgrade_on_limit: cfg.auto_downgrade_on_limit,
        hotkey_summon: cfg.hotkey_summon,
        hotkey_stealth: cfg.hotkey_stealth,
        hotkey_control: cfg.hotkey_control ?? DEFAULT_HOTKEYS.hotkey_control,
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
        agent_worktree_isolation: cfg.agent_worktree_isolation,
        agent_max_tokens_per_run: Math.max(0, Math.round(Number(cfg.agent_max_tokens_per_run) || 0)),
        agent_max_cost_usd_per_run: Math.max(0, Number(cfg.agent_max_cost_usd_per_run) || 0),
        auto_agent_on_repeat: cfg.auto_agent_on_repeat,
        history_retention_days: cfg.history_retention_days,
        scan_other_desktops: cfg.scan_other_desktops,
        scan_saver: cfg.scan_saver,
        battery_saver: cfg.battery_saver,
        update_channel: cfg.update_channel ?? "stable",
      });
      const p = saved.blacklist_processes.join(", ");
      const k = saved.blacklist_keywords.join(", ");
      setCfg(saved);
      setProcText(p);
      setKwText(k);
      setSavedBaseline(snapshotConfig(saved, p, k));
      setApiKeyInput("");
      panelStore?.refreshConfigMeta();
      setSavedMsg(clearKey ? "已清除密钥" : "已保存 · 热键即时生效");
      window.setTimeout(() => setSavedMsg(""), 2500);
      return { ok: true };
    } catch (e) {
      const errText = String(e);
      setErrMsg(errText);
      return { ok: false, error: errText };
    } finally {
      setSaving(false);
    }
  };

  const tokLimit = Math.max(1, Number(cfg.daily_token_limit) || 200000);
  const callLimit = Math.max(1, Number(cfg.daily_call_limit) || 120);
  const tokPct = usage ? Math.min(100, Math.round((usage.total_tokens / tokLimit) * 100)) : 0;
  const callPct = usage ? Math.min(100, Math.round((usage.vision_calls / callLimit) * 100)) : 0;

  const statusText = errMsg || savedMsg || (isDirty ? "有未保存的修改" : "所有设置已保存");
  const currentSection = SECTIONS.find((s) => s.id === section) ?? SECTIONS[0];

  const isStudio = layout === "studio";

  return (
    <div className={`relative h-full flex ${isStudio ? "flex-row" : "flex-col"} text-xs`}>
      {isStudio ? (
        <aside className="w-[248px] shrink-0 border-r border-[var(--border-hairline)] flex flex-col">
          <header className="h-14 shrink-0 px-4 flex items-center justify-between border-b border-[var(--border-hairline)]">
            <h1 className="text-[15px] font-semibold tracking-tight">设置</h1>
            {version && <span className="font-mono-num text-[11px] text-[var(--text-muted)]">v{version}</span>}
          </header>
          <nav className="flex-1 overflow-y-auto glass-scroll px-2 py-2 space-y-0.5">
            {SECTIONS.map((s) => (
              <button
                key={s.id}
                type="button"
                onClick={() => setSection(s.id)}
                className={`w-full px-3 py-2 rounded-lg text-left cursor-pointer transition-colors ${
                  section === s.id ? "bg-[var(--bg-subtle)] text-[var(--text-primary)]" : "text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)]"
                }`}
              >
                <div className={`text-[13px] ${section === s.id ? "font-medium" : ""}`}>{s.studioLabel}</div>
                <div className="mt-0.5 text-[11px] text-[var(--text-muted)] truncate">{s.desc}</div>
              </button>
            ))}
          </nav>
        </aside>
      ) : (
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
      )}

      <div className="flex-1 min-w-0 flex flex-col">
      <div className={`flex-1 overflow-y-auto glass-scroll ${isStudio ? "px-10 py-8" : "px-3 py-3"} space-y-4`}>
        <div className={isStudio ? (section === "agents" && agentsSub === "permissions" ? "max-w-[980px] space-y-5" : "max-w-[740px] space-y-5") : "space-y-4"}>
        {isStudio && (
          <header className="pb-1 border-b border-[var(--border-hairline)] flex items-end justify-between gap-4">
            <div className="pb-3">
              <h2 className="text-[18px] font-semibold tracking-tight">{currentSection.studioLabel}</h2>
              <p className="mt-1 text-[12px] text-[var(--text-muted)]">{currentSection.desc}</p>
            </div>
            {section === "agents" && (
              <div className="pb-2.5 ui-seg shrink-0">
                <button type="button" data-active={agentsSub === "config"} onClick={() => setAgentsSub("config")}>
                  Agent 与项目
                </button>
                <button type="button" data-active={agentsSub === "permissions"} onClick={() => setAgentsSub("permissions")}>
                  权限矩阵
                </button>
              </div>
            )}
            {section === "connections" && (
              <div className="pb-2.5 ui-seg shrink-0">
                <button type="button" data-active={connectionsSub === "sync"} onClick={() => setConnectionsSub("sync")}>
                  日历与待办同步
                </button>
                <button type="button" data-active={connectionsSub === "selection"} onClick={() => setConnectionsSub("selection")}>
                  全局划词菜单
                </button>
              </div>
            )}
          </header>
        )}
        {section === "model" && (
          <>
            <Group title="多模态 Provider 与密钥">
              <ProfilesBlock dirty={isDirty} onSwitched={loadConfig} />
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

                <div className="grid grid-cols-2 gap-2 items-start">
                  <label className="block">
                    <span className="ui-label">语音档模型</span>
                    <input
                      type="text"
                      spellCheck={false}
                      value={cfg.voice_model ?? ""}
                      onChange={(e) => setCfg({ ...cfg, voice_model: e.target.value })}
                      placeholder="留空默认沿用轻量档"
                      className="ui-input font-mono-num"
                    />
                  </label>
                  <UseApiSettings />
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

            <LocalModelsGroup />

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
                  <NumberInput
                    min={0.01}
                    step={0.1}
                    value={Number((cfg.daily_token_limit / 1_000_000).toFixed(3))}
                    onChange={(v) => setCfg({ ...cfg, daily_token_limit: Math.round(Number(v) * 1_000_000) })}
                  />
                </label>
                <label className="block">
                  <span className="ui-label">日视觉次数上限</span>
                  <NumberInput
                    min={1}
                    value={cfg.daily_call_limit}
                    onChange={(v) => setCfg({ ...cfg, daily_call_limit: Number(v) })}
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

            <PricingGroup />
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
                <NumberInput
                  min={2}
                  max={30}
                  value={cfg.pause_trigger_secs}
                  onChange={(v) => setCfg({ ...cfg, pause_trigger_secs: Number(v) })}
                  className="!w-20"
                />
              </Row>
              <Row title="主动扫描冷却" desc="两次主动提示的最短间隔 · 5–300 秒">
                <NumberInput
                  min={5}
                  max={300}
                  value={cfg.proactive_cooldown_secs}
                  onChange={(v) => setCfg({ ...cfg, proactive_cooldown_secs: Number(v) })}
                  className="!w-20"
                />
              </Row>
              <FluentToggle
                label="留意其他桌面"
                desc="任务视图里其他桌面上的窗口有了结果（构建结束、Agent 在等你、出现报错）时看一眼，需要你回去处理才提醒 · 不会切换桌面"
                checked={cfg.scan_other_desktops}
                onChange={(v) => setCfg({ ...cfg, scan_other_desktops: v })}
              />
              <FluentToggle
                label="后台扫屏省流"
                desc="代码编辑器、终端和文档读窗口文字，不发截图；其他窗口的截图缩小后再发 · 你主动提问时照常发清晰截图"
                checked={cfg.scan_saver}
                onChange={(v) => setCfg({ ...cfg, scan_saver: v })}
              />
              <FluentToggle
                label="用电池时省电"
                desc="笔记本拔掉电源时，后台扫屏的间隔拉长到三倍；电量低于 20% 暂停后台扫屏 · 插上电自动恢复"
                checked={cfg.battery_saver}
                onChange={(v) => setCfg({ ...cfg, battery_saver: v })}
              />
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
              <Row title="对话保留" desc="未固定的对话多久没动就删除 · 固定的一直保留">
                <div className="ui-seg">
                  {HISTORY_RETENTION_OPTIONS.map((opt) => (
                    <button
                      key={opt.v}
                      type="button"
                      data-active={cfg.history_retention_days === opt.v}
                      onClick={() => setCfg({ ...cfg, history_retention_days: opt.v })}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
              </Row>
            </Group>

            <BackupGroup />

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

        {section === "voice" && (
          <VoiceSettings
            voiceModelLabel={
              cfg.voice_model?.trim()
                ? `独立语音档 · ${cfg.voice_model.trim()}`
                : `沿用轻量档 · ${cfg.light_model}`
            }
            onJumpToModel={() => setSection("model")}
          />
        )}

        {section === "agents" && agentsSub === "permissions" && <PermissionsSettings />}

        {section === "agents" && agentsSub === "config" && (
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
            <Group title="并行隔离与单次预算">
              <FluentToggle
                label="并行 Git Worktree 隔离"
                desc="每个可写 Agent 运行在独立 Git worktree 分支中，完成后自动合并回主工作区；遇冲突时保留独立分支并维持主目录原状"
                checked={cfg.agent_worktree_isolation}
                onChange={(v) => setCfg({ ...cfg, agent_worktree_isolation: v })}
              />
              <Row
                title="单次 Token 上限"
                desc="达到上限自动保存断点并暂停（0 为不限）；也可在对话前加 /budget 50k 临时指定"
              >
                <NumberInput
                  ariaLabel="单次 Token 上限"
                  min={0}
                  step={10000}
                  value={cfg.agent_max_tokens_per_run}
                  onChange={(v) => setCfg({ ...cfg, agent_max_tokens_per_run: Math.max(0, Number(v) || 0) })}
                  className="!w-[120px]"
                />
              </Row>
              <Row
                title="单次花费上限（USD）"
                desc="按模型单价实时累计，达到上限自动保存断点并暂停（0 为不限）；也可加 /budget $0.5 临时指定"
              >
                <NumberInput
                  ariaLabel="单次花费上限"
                  min={0}
                  step={0.1}
                  value={cfg.agent_max_cost_usd_per_run}
                  onChange={(v) => setCfg({ ...cfg, agent_max_cost_usd_per_run: Math.max(0, Number(v) || 0) })}
                  className="!w-[120px]"
                />
              </Row>
            </Group>
            <Group title="自动处理">
              <FluentToggle
                label="重复出现的问题交给 Agent"
                desc="扫屏第一次发现本机故障时记进记忆本；同一个问题再出现，就直接交给 Agent 处理（默认模式：修改和命令先问你）；检测到正在用其他 AI Agent 推进项目时自动避让"
                checked={cfg.auto_agent_on_repeat}
                onChange={(v) => setCfg({ ...cfg, auto_agent_on_repeat: v })}
              />
            </Group>
            <ProjectsGroup />
            <Group title="权限模式说明">
              {AGENT_MODE_HELP.map((m) => (
                <Row key={m.label} title={m.label} desc={m.desc}>
                  <span />
                </Row>
              ))}
            </Group>
          </>
        )}

        {section === "connections" && connectionsSub === "sync" && <ConnectionsSettings />}

        {section === "connections" && connectionsSub === "selection" && <SelectionMenuSettings />}

        {section === "shortcuts" && (
          <ShortcutsSection
            cfg={cfg}
            onChangeGlobal={(patch) => setCfg((prev) => (prev ? { ...prev, ...patch } : prev))}
            onSaveGlobal={async () => {
              const res = await persist(false);
              return typeof res === "boolean" ? { ok: res } : res;
            }}
            onSyncSavedGlobal={(saved) => {
              const p = saved.blacklist_processes.join(", ");
              const k = saved.blacklist_keywords.join(", ");
              setCfg(saved);
              setProcText(p);
              setKwText(k);
              setSavedBaseline(snapshotConfig(saved, p, k));
            }}
            onVoiceDirtyChange={setVoiceShortcutDirty}
            externalSaveRef={shortcutsSaveRef}
          />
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
            </Group>
            <Group title="更新">
              <FluentToggle
                label="开启预览版更新"
                desc="开启后抓取 GitHub 预览版（Pre-release，如 x.x.x-beta.x）"
                checked={(cfg.update_channel ?? "stable") === "beta"}
                onChange={async (on) => {
                  const channel = on ? "beta" : "stable";
                  const next = { ...cfg, update_channel: channel as "stable" | "beta" };
                  setCfg(next);
                  setUpdate(null);
                  setUpdateBusy(true);
                  setUpdateMsg(on ? "已开启预览版更新，正在检查…" : "已切回正式版更新，正在检查…");
                  try {
                    const saved = await api.saveConfig({
                      mode: next.mode,
                      model_tier: next.model_tier,
                      provider: next.provider,
                      base_url: next.base_url,
                      light_model: next.light_model,
                      deep_model: next.deep_model,
                      voice_model: (next.voice_model ?? "").trim(),
                      api_key: null,
                      daily_token_limit: Number(next.daily_token_limit) || 200000,
                      daily_call_limit: Number(next.daily_call_limit) || 120,
                      auto_downgrade_on_limit: next.auto_downgrade_on_limit,
                      hotkey_summon: next.hotkey_summon,
                      hotkey_stealth: next.hotkey_stealth,
                      hotkey_control: next.hotkey_control ?? DEFAULT_HOTKEYS.hotkey_control,
                      autostart_silent: next.autostart_silent,
                      exclude_from_capture: next.exclude_from_capture,
                      theme: next.theme,
                      blacklist_processes: procText.split(",").map((s) => s.trim()).filter(Boolean),
                      blacklist_keywords: kwText.split(",").map((s) => s.trim()).filter(Boolean),
                      pause_trigger_secs: Number(next.pause_trigger_secs) || 4,
                      proactive_cooldown_secs: Number(next.proactive_cooldown_secs) || 30,
                      sound_enabled: next.sound_enabled,
                      auto_memory_extract: next.auto_memory_extract,
                      chat_per_hour: next.chat_per_hour,
                      agent_workspace: next.agent_workspace.trim(),
                      agent_worktree_isolation: next.agent_worktree_isolation,
                      agent_max_tokens_per_run: Math.max(0, Math.round(Number(next.agent_max_tokens_per_run) || 0)),
                      agent_max_cost_usd_per_run: Math.max(0, Number(next.agent_max_cost_usd_per_run) || 0),
                      auto_agent_on_repeat: next.auto_agent_on_repeat,
                      history_retention_days: next.history_retention_days,
                      scan_other_desktops: next.scan_other_desktops,
                      scan_saver: next.scan_saver,
                      battery_saver: next.battery_saver,
                      update_channel: channel,
                    });
                    setCfg(saved);
                    const info = await api.checkUpdate();
                    setUpdate(info);
                    setUpdateMsg(
                      info.newer
                        ? `新版本 ${info.latest}${info.is_prerelease ? "（预览版）" : ""} 可以安装`
                        : `已是最新版本 ${info.current}`
                    );
                    await panelStore?.refreshUpdateCheck();
                  } catch (e) {
                    setUpdateMsg(String(e));
                  } finally {
                    setUpdateBusy(false);
                  }
                }}
              />
              <Row
                title="版本"
                desc={[version ? `当前 v${version}` : null, updateMsg || null].filter(Boolean).join(" · ") || undefined}
              >
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    disabled={updateBusy}
                    onClick={checkUpdate}
                    className="h-7 px-3 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer disabled:opacity-60"
                  >
                    检查更新
                  </button>
                  <button
                    type="button"
                    onClick={() => void openReleasesDrawer()}
                    className="text-[11px] text-[var(--accent)] hover:underline cursor-pointer shrink-0"
                  >
                    {update?.newer ? "版本列表 · 有更新" : "版本列表"}
                  </button>
                </div>
              </Row>
            </Group>
          </>
        )}
        </div>
      </div>

      {(section !== "voice" || isDirty) && (
      <div className={`h-11 ${isStudio ? "px-10" : "px-3"} border-t border-[var(--border-hairline)] bg-[var(--bg-surface)] flex items-center justify-between gap-2 shrink-0`}>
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
          onClick={() => {
            if (section === "shortcuts" && shortcutsSaveRef.current) {
              void shortcutsSaveRef.current();
            } else {
              void persist(false);
            }
          }}
          className="ui-btn-primary shrink-0"
        >
          {saving ? "保存中…" : "保存"}
        </button>
      </div>
      )}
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
                {`版本列表（${(cfg.update_channel ?? "stable") === "beta" ? "含预览版" : "仅正式版"}）`}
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
                <div className="space-y-2.5">
                  {releasesLoading && (
                    <p className="py-6 text-center text-[12px] text-[var(--text-muted)]">正在加载版本列表…</p>
                  )}
                  {!releasesLoading && releasesError && (
                    <p className="py-4 text-[12px] text-[var(--danger)]">{releasesError}</p>
                  )}
                  {!releasesLoading && !releasesError && releases.length === 0 && (
                    <p className="py-6 text-center text-[12px] text-[var(--text-muted)]">暂未找到可用版本</p>
                  )}
                  {!releasesLoading &&
                    !releasesError &&
                    releases.map((item, idx) => {
                      const open = Boolean(expandedVersions[item.version]);
                      const showChannelLabel = (cfg.update_channel ?? "stable") === "beta";
                      const dateStr = item.published_at ? item.published_at.slice(0, 10) : "";
                      return (
                        <div
                          key={item.version}
                          className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] overflow-hidden"
                        >
                          <div className="px-3.5 py-2.5 flex items-center gap-2">
                            <button
                              type="button"
                              aria-expanded={open}
                              onClick={() => toggleReleaseExpanded(item.version)}
                              className="flex-1 min-w-0 flex items-center gap-2 text-left cursor-pointer"
                            >
                              <span className="text-[11px] text-[var(--text-muted)] shrink-0">
                                {open ? "▾" : "▸"}
                              </span>
                              <span className="font-mono-num text-[13px] font-semibold text-[var(--text-primary)] truncate">
                                v{item.version}
                              </span>
                              {idx === 0 && (
                                <span className="text-[11px] text-[var(--accent)] shrink-0">最新</span>
                              )}
                              {showChannelLabel && (
                                <span className="text-[11px] text-[var(--text-secondary)] border border-[var(--border-hairline)] rounded px-1.5 py-px shrink-0">
                                  {item.is_prerelease ? "B测试版" : "正式版"}
                                </span>
                              )}
                              {item.is_current && (
                                <span className="text-[11px] text-[var(--text-muted)] shrink-0">当前</span>
                              )}
                              {dateStr && (
                                <span className="ml-auto font-mono-num text-[11px] text-[var(--text-muted)] shrink-0">
                                  {dateStr}
                                </span>
                              )}
                            </button>
                            {!item.is_current && item.installer_url && (
                              <button
                                type="button"
                                disabled={updateBusy}
                                onClick={() => {
                                  setDrawer(null);
                                  void installUpdate(item.installer_url);
                                }}
                                className={`h-7 px-2.5 rounded-[6px] text-[11.5px] shrink-0 cursor-pointer disabled:opacity-50 ${
                                  item.newer && idx === 0
                                    ? "bg-[var(--accent)] text-[var(--accent-fg)]"
                                    : "win-btn text-[var(--text-primary)]"
                                }`}
                              >
                                {item.newer ? "更新" : "安装"}
                              </button>
                            )}
                          </div>
                          {open && (
                            <div className="px-4 py-3 border-t border-[var(--border-hairline)] space-y-2.5">
                              <div className="text-[12.5px] leading-relaxed text-[var(--text-primary)]">
                                <MarkdownView content={item.notes || "暂无更新说明。"} />
                              </div>
                              <div className="flex items-center justify-between gap-2 pt-1 text-[11.5px]">
                                {item.page_url ? (
                                  <a
                                    href={item.page_url}
                                    target="_blank"
                                    rel="noreferrer"
                                    className="text-[var(--accent)] hover:underline"
                                  >
                                    查看 GitHub Release
                                  </a>
                                ) : (
                                  <span />
                                )}
                                {!item.installer_url && (
                                  <span className="text-[var(--text-muted)]">此版本未附带安装包</span>
                                )}
                              </div>
                            </div>
                          )}
                        </div>
                      );
                    })}
                </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
