import { useEffect, useState, type ReactNode } from "react";
import { ChevronRightIcon } from "../shared/icons";
import { patchPreviewState, togglePreviewUpdate } from "../shared/lifePreview";
import {
  ASR_MODELS,
  DRIVE_PRESETS,
  KWS_MODELS,
  computeVoiceFootprint,
  evaluateWakeScenario,
  formatMb,
  getVoiceState,
  patchVoiceState,
  subscribeVoiceState,
  type NoiseEnv,
  type VoiceDemoState,
  type WakeSensitivity,
} from "../shared/voiceCatalog";
import { CapsuleDemoDock } from "./CapsuleDemoDock";
import { usePanelStore } from "./store";

type ShowcaseKind = "all" | "visible" | "silent";

interface UpdateFeatureItem {
  id: string;
  kind: "visible" | "silent";
  area: string;
  title: string;
  desc: string;
  actionLabel: string;
  run: () => void;
  inspector?: {
    openLabel: string;
    closedLabel: string;
    render: () => ReactNode;
  };
}

export function PreviewShowcase({
  children,
  onOpenSettingsLab,
  onOpenSettingsVoice,
  onTriggerVoice,
}: {
  children: ReactNode;
  onOpenSettingsLab: () => void;
  onOpenSettingsVoice: () => void;
  onTriggerVoice: (mode: "wake" | "ptt", preset?: number) => void;
}) {
  const {
    isDark,
    tab,
    setTab,
    todayOpen,
    setTodayOpen,
    updateInfo,
    setPaletteOpen,
    setAgentEnabled,
    addNotice,
  } = usePanelStore();

  const [filter, setFilter] = useState<ShowcaseKind>("all");
  const [activeId, setActiveId] = useState<string | null>(null);
  const [openDrawers, setOpenDrawers] = useState<Record<string, boolean>>({});
  const [voice, setVoice] = useState<VoiceDemoState>(getVoiceState);

  const [simKwsId, setSimKwsId] = useState(voice.activeKwsId);
  const [simAsrId, setSimAsrId] = useState(voice.activeAsrId);
  const [simUnload, setSimUnload] = useState(voice.asrIdleUnload);
  const [simDir, setSimDir] = useState(voice.modelDir);
  const [simEnv, setSimEnv] = useState<NoiseEnv>("keyboard");
  const [simSens, setSimSens] = useState<WakeSensitivity>(voice.sensitivity);
  const [simPhrase, setSimPhrase] = useState("嗨闪念");

  useEffect(() => subscribeVoiceState(() => setVoice(getVoiceState())), []);

  const toggleDrawer = (id: string) =>
    setOpenDrawers((prev) => ({ ...prev, [id]: !prev[id] }));

  const triggerComposerDictation = (preset = 0) => {
    setTodayOpen(false);
    setAgentEnabled(false);
    setTab("chat");
    window.setTimeout(() => {
      window.dispatchEvent(new CustomEvent("glimpse:start-dictation", { detail: { preset } }));
    }, 30);
  };

  const footprint = computeVoiceFootprint({
    activeKwsId: simKwsId,
    activeAsrId: simAsrId,
    installedIds: Array.from(new Set([...voice.installedIds, simKwsId, simAsrId])),
    asrIdleUnload: simUnload,
    modelDir: simDir,
  });

  const wakeEval = evaluateWakeScenario({
    phrase: simPhrase,
    kwsId: simKwsId,
    sensitivity: simSens,
    noiseEnv: simEnv,
  });

  const items: UpdateFeatureItem[] = [
    {
      id: "01",
      kind: "visible",
      area: "可见升级 · 唤醒直发",
      title: "离线唤醒词 / 全局 PTT → 说完静音自动直发",
      desc: "语音唤醒或全局快捷键说话后，静音检测结束直接自动发送执行（仅保留取消按钮），无需手动再点发送。",
      actionLabel: "模拟唤醒直发",
      run: () => onTriggerVoice("wake", 0),
    },
    {
      id: "02",
      kind: "visible",
      area: "可见升级 · 输入框听写",
      title: "输入框语音键 → 先听写进草稿，编辑后再手动发送",
      desc: "点击输入栏麦克风键，语音实时流式写入输入框并保留已有草稿，可随时改字补全后再按 Enter 发送。",
      actionLabel: "试输入框听写",
      run: () => triggerComposerDictation(0),
    },
    {
      id: "03",
      kind: "visible",
      area: "可见升级 · 悬浮球联动",
      title: "左下角悬浮球语音态（三柱声波 + 声纹环 + 侧边字幕）",
      desc: "无论语音唤醒还是输入框听写，左下角悬浮球同步切为白色三柱动态声波并扩散声纹环，侧边气泡实时滚动字幕。",
      actionLabel: "切球体聆听态",
      run: () => onTriggerVoice("ptt", 1),
    },
    {
      id: "04",
      kind: "visible",
      area: "可见升级 · 多档模型",
      title: "3 档 KWS 唤醒词 + 4 档本地 ASR 模型中心",
      desc: "支持轻量中文、中英均衡、抗噪 Pro 与 Paraformer / SenseVoice / Whisper 多档按需下载与即时切换。",
      actionLabel: "打开模型中心",
      run: () => onOpenSettingsVoice(),
      inspector: {
        openLabel: "收起测算",
        closedLabel: "查看体积与性能",
        render: () => {
          const ramPct = Math.min(100, Math.round((footprint.peakRamMb / 1400) * 100));
          return (
            <>
              <div className="space-y-1.5">
                <div className="flex flex-wrap gap-1">
                  {KWS_MODELS.map((k) => (
                    <button
                      key={k.id}
                      type="button"
                      data-active={simKwsId === k.id}
                      onClick={() => setSimKwsId(k.id)}
                      className="ui-chip text-[10.5px] h-6 px-2"
                    >
                      {k.tier} ({k.sizeMb}MB)
                    </button>
                  ))}
                </div>
                <div className="flex flex-wrap items-center gap-1">
                  {ASR_MODELS.map((a) => (
                    <button
                      key={a.id}
                      type="button"
                      data-active={simAsrId === a.id}
                      onClick={() => setSimAsrId(a.id)}
                      className="ui-chip text-[10.5px] h-6 px-2"
                    >
                      {a.tier} ({a.sizeMb}MB)
                    </button>
                  ))}
                  <button
                    type="button"
                    data-active={simUnload}
                    onClick={() => setSimUnload((v) => !v)}
                    className="ui-chip text-[10.5px] h-6 px-2"
                  >
                    {simUnload ? "空闲卸载 ASR：开" : "常驻 ASR：开"}
                  </button>
                </div>
              </div>
              <div className="ui-meter" data-level={footprint.peakRamMb > 900 ? "warn" : undefined}>
                <span style={{ width: `${ramPct}%` }} />
              </div>
              <div className="grid grid-cols-4 gap-1.5 text-[10.5px]">
                <div>
                  <div className="text-[var(--text-muted)]">磁盘占用</div>
                  <div className="font-mono-num text-[var(--text-primary)]">{formatMb(footprint.totalDiskMb)}</div>
                </div>
                <div>
                  <div className="text-[var(--text-muted)]">待机内存</div>
                  <div className="font-mono-num text-[var(--text-primary)]">{footprint.standbyRamMb} MB</div>
                </div>
                <div>
                  <div className="text-[var(--text-muted)]">转写峰值</div>
                  <div className="font-mono-num text-[var(--text-primary)]">{footprint.peakRamMb} MB</div>
                </div>
                <div>
                  <div className="text-[var(--text-muted)]">5s 延迟</div>
                  <div className="font-mono-num text-[var(--accent)]">{footprint.latency5sMs} ms</div>
                </div>
              </div>
              <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] leading-relaxed font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
                {JSON.stringify(
                  {
                    kws: footprint.kws.name,
                    asr: footprint.asr.name,
                    idle_cpu: `${footprint.idleCpuPct}%`,
                    active_cpu: `${footprint.activeCpuPct}%`,
                    standby_ram_mb: footprint.standbyRamMb,
                  },
                  null,
                  2,
                )}
              </pre>
            </>
          );
        },
      },
    },
    {
      id: "05",
      kind: "visible",
      area: "可见升级 · 路径管理",
      title: "自定义模型安装目录 + 零 C 盘临时缓存保护",
      desc: "允许指定 D:/E: 任意目录存放模型与下载缓存，下载前校验剩余空间并拦截低容量盘符，支持一键迁移。",
      actionLabel: "看路径设置",
      run: () => onOpenSettingsVoice(),
      inspector: {
        openLabel: "收起路径",
        closedLabel: "查看路径策略",
        render: () => {
          const low = footprint.freeMb < 500;
          const usedPct = Math.min(100, Math.max(6, Math.round((footprint.totalDiskMb / Math.max(footprint.freeMb, 100)) * 100)));
          return (
            <>
              <div className="flex flex-wrap gap-1">
                {DRIVE_PRESETS.map((d) => (
                  <button
                    key={d.dir}
                    type="button"
                    data-active={simDir === d.dir}
                    onClick={() => setSimDir(d.dir)}
                    className="ui-chip text-[10.5px] h-6 px-2 font-mono-num"
                  >
                    {d.label} ({formatMb(d.freeMb)})
                  </button>
                ))}
              </div>
              <div className="ui-meter" data-level={low ? "danger" : undefined}>
                <span style={{ width: `${usedPct}%` }} />
              </div>
              <div className="grid grid-cols-3 gap-1.5 text-[10.5px]">
                <div>
                  <div className="text-[var(--text-muted)]">目标盘可用</div>
                  <div className={`font-mono-num ${low ? "text-[var(--danger)]" : "text-[var(--text-primary)]"}`}>
                    {formatMb(footprint.freeMb)}
                  </div>
                </div>
                <div>
                  <div className="text-[var(--text-muted)]">所需总空间</div>
                  <div className="font-mono-num text-[var(--text-primary)]">{formatMb(footprint.totalDiskMb)}</div>
                </div>
                <div>
                  <div className="text-[var(--text-muted)]">下载校验</div>
                  <div className={`font-mono-num ${low ? "text-[var(--danger)]" : "text-[var(--accent)]"}`}>
                    {low ? "拦截保护" : "允许落盘"}
                  </div>
                </div>
              </div>
              <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] leading-relaxed font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
                {`model_dir = "${simDir}"\ntemp_cache = "${footprint.tempDir}"\nstatus    = ${low ? "blocked (free < 1.3x model size)" : "ready"}`}
              </pre>
            </>
          );
        },
      },
    },
    {
      id: "06",
      kind: "silent",
      area: "静默增强 · 静音门控",
      title: "Silero VAD 静音门控 + KWS 抗噪灵敏度评分",
      desc: "无人声时不运行 KWS 推理（CPU < 0.5%）；支持按「低误触 / 均衡 / 灵敏」三档动态调节唤醒阈值。",
      actionLabel: "调灵敏度",
      run: () => onOpenSettingsVoice(),
      inspector: {
        openLabel: "收起评分",
        closedLabel: "查看唤醒评分",
        render: () => (
          <>
            <div className="flex flex-wrap items-center gap-1">
              {(
                [
                  { id: "quiet", label: "安静书房" },
                  { id: "keyboard", label: "机械键盘" },
                  { id: "chatter", label: "背景人声" },
                  { id: "meeting", label: "会议进程" },
                ] as { id: NoiseEnv; label: string }[]
              ).map((env) => (
                <button
                  key={env.id}
                  type="button"
                  data-active={simEnv === env.id}
                  onClick={() => setSimEnv(env.id)}
                  className="ui-chip text-[10.5px] h-6 px-2"
                >
                  {env.label}
                </button>
              ))}
            </div>
            <div className="flex flex-wrap items-center gap-1.5">
              {(
                [
                  { id: "strict", label: "低误触 0.72" },
                  { id: "balanced", label: "均衡 0.60" },
                  { id: "sensitive", label: "灵敏 0.48" },
                ] as { id: WakeSensitivity; label: string }[]
              ).map((s) => (
                <button
                  key={s.id}
                  type="button"
                  data-active={simSens === s.id}
                  onClick={() => setSimSens(s.id)}
                  className="ui-chip text-[10.5px] h-6 px-2 font-mono-num"
                >
                  {s.label}
                </button>
              ))}
              <input
                value={simPhrase}
                onChange={(e) => setSimPhrase(e.target.value)}
                placeholder="唤醒词…"
                className="ui-input !h-6 !text-[11px] flex-1 min-w-[110px]"
              />
            </div>
            <div className="ui-meter" data-level={!wakeEval.triggered ? "warn" : undefined}>
              <span style={{ width: `${Math.round(wakeEval.confidence * 100)}%` }} />
            </div>
            <div className="flex items-center justify-between gap-2 text-[10.5px]">
              <span className="text-[var(--text-secondary)] truncate">{wakeEval.verdict}</span>
              <span className="font-mono-num text-[var(--accent)] shrink-0">
                误唤醒风险：{wakeEval.falseWakeRisk}
              </span>
            </div>
            <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] leading-relaxed font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
              {wakeEval.telemetryJson}
            </pre>
          </>
        ),
      },
    },
    {
      id: "07",
      kind: "silent",
      area: "静默增强 · 内存回收",
      title: "ASR 懒加载与空闲 5 分钟自动卸载",
      desc: "大体积转写模型仅在唤醒瞬间加载；空闲 5 分钟自动释放回 32–78 MB 待机内存，兼顾低占用与隐私。",
      actionLabel: "切换卸载策略",
      run: () => {
        const next = !voice.asrIdleUnload;
        patchVoiceState({ asrIdleUnload: next });
        setSimUnload(next);
        setTodayOpen(false);
        setTab("chat");
        addNotice(
          next
            ? "已开启 ASR 空闲 5 分钟自动卸载：待机仅保留 VAD + KWS。"
            : "已切换为 ASR 常驻内存：唤醒零冷启动延迟。",
        );
      },
    },
    {
      id: "08",
      kind: "silent",
      area: "静默增强 · 防打扰联动",
      title: "隐私闭眼 / 全屏游戏 / 会议软件自动暂停拾音",
      desc: "检测到黑名单窗口或会议通话时自动挂起麦克风与 VAD，左下角悬浮球与状态栏同步显示「会议暂停」。",
      actionLabel: voice.meetingPausedSim ? "恢复待命" : "模拟会议暂停",
      run: () => {
        const next = !voice.meetingPausedSim;
        patchVoiceState({ wakeEnabled: true, autoPauseInMeeting: true, meetingPausedSim: next });
        setTodayOpen(false);
        setTab("chat");
        addNotice(
          next
            ? "模拟检测到会议进程：语音唤醒已自动挂起（悬浮球与底部状态同步暂停）。"
            : "会议结束：已自动恢复离线语音待命。",
        );
      },
    },
    {
      id: "09",
      kind: "silent",
      area: "静默增强 · 语音护栏",
      title: "语音触发文件修改强制经过审批 Diff",
      desc: "口述指令要求改文件或执行命令时，即使自动发送仍经默认审批栏展示红绿 Diff 后才落地。",
      actionLabel: "试语音改代码",
      run: () => onTriggerVoice("wake", 2),
    },
    {
      id: "10",
      kind: "visible",
      area: "可见保留 · 更新抽屉",
      title: "设置页「更新详情」底部抽屉 + Markdown 完整排版",
      desc: "版本行保持简洁，点击「详情」以不透明底部抽屉弹出完整 Markdown 更新日志并支持 Esc 收起。",
      actionLabel: "看更新抽屉",
      run: () => {
        if (!updateInfo?.newer) togglePreviewUpdate();
        onOpenSettingsLab();
      },
    },
  ];

  const visibleItems = items.filter((item) => filter === "all" || item.kind === filter);
  const visibleCount = items.filter((i) => i.kind === "visible").length;
  const silentCount = items.filter((i) => i.kind === "silent").length;

  return (
    <div
      className={`min-h-screen w-full flex items-center justify-center px-4 py-6 lg:px-8 ${
        isDark ? "bg-[#09090b] text-[#f4f4f5]" : "bg-[#e9e9e7] text-[#18181b]"
      }`}
    >
      <div className="w-full max-w-[1320px] grid grid-cols-1 xl:grid-cols-[268px_420px_minmax(0,1fr)] gap-5 items-start justify-items-center xl:justify-items-stretch">
        <CapsuleDemoDock
          onTriggerWake={() => onTriggerVoice("wake", 0)}
          onTriggerDictation={() => triggerComposerDictation(0)}
        />

        <div className="w-[420px] flex flex-col">
          <div className="h-[27px] pb-1.5 flex items-center justify-between gap-2 text-[11px] text-[var(--text-muted)]">
            <span className="font-mono-num">420 × 620 面板预览</span>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => {
                  setTodayOpen(false);
                  setTab("chat");
                }}
                className={`hover:text-[var(--text-primary)] cursor-pointer ${
                  !todayOpen && tab === "chat" ? "text-[var(--accent)] font-medium" : ""
                }`}
              >
                对话
              </button>
              <button
                type="button"
                onClick={onOpenSettingsVoice}
                className={`hover:text-[var(--text-primary)] cursor-pointer ${
                  !todayOpen && tab === "settings" ? "text-[var(--accent)] font-medium" : ""
                }`}
              >
                语音模型
              </button>
              <button
                type="button"
                onClick={() => onTriggerVoice("wake", 0)}
                className="text-[var(--accent)] hover:underline cursor-pointer"
              >
                唤醒直发
              </button>
              <button
                type="button"
                onClick={() => triggerComposerDictation(0)}
                className="hover:text-[var(--text-primary)] cursor-pointer"
              >
                框内听写
              </button>
              <button
                type="button"
                onClick={() => setPaletteOpen((v) => !v)}
                className="hover:text-[var(--text-primary)] font-mono-num cursor-pointer"
              >
                Ctrl+K
              </button>
              <button
                type="button"
                onClick={() => patchPreviewState({ theme: isDark ? "light" : "dark" })}
                className="hover:text-[var(--text-primary)] cursor-pointer"
              >
                {isDark ? "浅色" : "深色"}
              </button>
            </div>
          </div>
          <div className="relative w-[420px] h-[620px] rounded-[12px] border border-[var(--border-hairline)] shadow-[0_24px_64px_rgba(0,0,0,0.48)] overflow-hidden">
            {children}
          </div>
        </div>

        <aside className="w-full max-w-[420px] xl:max-w-none xl:mt-[27px] h-[540px] xl:h-[620px] rounded-[12px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] flex flex-col overflow-hidden">
          <div className="h-12 px-4 shrink-0 border-b border-[var(--border-hairline)] flex items-center justify-between gap-2">
            <div className="min-w-0 flex items-baseline gap-2">
              <h2 className="text-[13.5px] font-semibold tracking-tight text-[var(--text-primary)] truncate">
                Glimpse 1.6.0 语音唤醒预览
              </h2>
              <span className="text-[11px] font-mono-num text-[var(--text-muted)] shrink-0">
                {items.length} 项演进 · 全本地多档模型
              </span>
            </div>
            <div className="ui-seg shrink-0">
              <button type="button" data-active={filter === "all"} onClick={() => setFilter("all")}>
                全部 <span className="font-mono-num">{items.length}</span>
              </button>
              <button type="button" data-active={filter === "visible"} onClick={() => setFilter("visible")}>
                可见 <span className="font-mono-num">{visibleCount}</span>
              </button>
              <button type="button" data-active={filter === "silent"} onClick={() => setFilter("silent")}>
                静默 <span className="font-mono-num">{silentCount}</span>
              </button>
            </div>
          </div>

          <ul className="flex-1 min-h-0 overflow-y-auto glass-scroll divide-y divide-[var(--border-hairline)]">
            {visibleItems.map((item) => {
              const active = activeId === item.id;
              const open = Boolean(openDrawers[item.id]);
              return (
                <li
                  key={item.id}
                  className={`px-4 py-3 transition-colors ${
                    active ? "bg-[var(--accent-soft)]" : "hover:bg-[var(--bg-subtle)]"
                  }`}
                >
                  <div className="flex items-start justify-between gap-3">
                    <div className="min-w-0 flex-1 space-y-1">
                      <div className="flex items-center gap-2 text-[11px] text-[var(--text-muted)]">
                        <span className="font-mono-num">{item.id}</span>
                        <span>·</span>
                        <span>{item.area}</span>
                        {item.inspector && (
                          <button
                            type="button"
                            onClick={() => toggleDrawer(item.id)}
                            className="ml-1 text-[var(--accent)] hover:underline cursor-pointer"
                          >
                            {open ? item.inspector.openLabel : item.inspector.closedLabel}
                          </button>
                        )}
                      </div>
                      <div className="text-[13px] font-medium text-[var(--text-primary)] leading-snug">
                        {item.title}
                      </div>
                      <p className="text-[11.5px] leading-relaxed text-[var(--text-secondary)]">
                        {item.desc}
                      </p>
                      {item.inspector && open && (
                        <div className="mt-2 pt-2 border-t border-[var(--border-hairline)] space-y-2">
                          {item.inspector.render()}
                        </div>
                      )}
                    </div>
                    <button
                      type="button"
                      onClick={() => {
                        setActiveId(item.id);
                        item.run();
                      }}
                      className="mt-1 h-7 px-2.5 shrink-0 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[11.5px] text-[var(--text-primary)] hover:border-[var(--accent)] hover:text-[var(--accent)] flex items-center gap-1 transition-colors cursor-pointer"
                    >
                      <span>{item.actionLabel}</span>
                      <ChevronRightIcon className="w-3 h-3" />
                    </button>
                  </div>
                </li>
              );
            })}
          </ul>
        </aside>
      </div>
    </div>
  );
}
