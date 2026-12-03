import { useEffect, useState, type ReactNode } from "react";
import { ChevronRightIcon, CloseIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import { patchPreviewState, togglePreviewUpdate } from "../shared/lifePreview";
import {
  APP_AWARE_PROFILES,
  applyPersonalLexicon,
  classifyClipboardSnippet,
  cleanFillerWords,
  detectScreenVisionIntent,
  evaluatePaletteMath,
  evaluatePaletteUnitOrCurrency,
  getV180State,
  KOKORO_SPEAKERS,
  MIC_DEVICES,
  parseLocalVoiceCommand,
  patchV180State,
  simulateMicCalibration,
  simulateVoiceRewrite,
  splitTtsSentences,
  stripWakePrefix,
  subscribeV180State,
  TTS_SPEEDS,
  type V180DemoState,
} from "../shared/v180Preview";
import {
  getVoiceState,
  setVoiceLiveState,
  subscribeVoiceState,
  type VoiceDemoState,
} from "../shared/voiceCatalog";
import { CapsuleDemoDock } from "./CapsuleDemoDock";
import { usePanelStore } from "./store";

type ShowcaseKind = "all" | "voice-core" | "workspace" | "global";

interface UpdateFeatureItem {
  id: string;
  kind: Exclude<ShowcaseKind, "all">;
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

const SCREEN_VISION_SAMPLES = [
  "看下屏幕这个报错怎么解决",
  "当前页面的英文文档帮我总结下",
  "明天上午十点提醒我交周报",
];

const LOCAL_CMD_SAMPLES = ["闭眼", "专注 25 分钟", "打开设置", "新建对话", "帮我查今天天气"];

const CLIPBOARD_SAMPLES = [
  {
    label: "报错堆栈",
    text: "error[E0308]: mismatched types in src/win/tts.rs:293 expected i16, found &i16",
  },
  {
    label: "网页链接",
    text: "https://github.com/k2-fsa/sherpa-onnx/releases/tag/v2.0.3",
  },
  {
    label: "英文长句",
    text: "Silero VAD gates the streaming keyword spotter so idle CPU stays below half a percent.",
  },
];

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
    setAttachScreen,
    setDraft,
    startNewChat,
    startFocus,
    sendMessage,
    addNotice,
    submitAssistantEntry,
  } = usePanelStore();

  const [filter, setFilter] = useState<ShowcaseKind>("all");
  const [activeId, setActiveId] = useState<string | null>(null);
  const [openDrawers, setOpenDrawers] = useState<Record<string, boolean>>({});
  const [voice, setVoice] = useState<VoiceDemoState>(getVoiceState);
  const [v180, setV180] = useState<V180DemoState>(getV180State);

  // Live inspector inputs
  const [visionInput, setVisionInput] = useState(SCREEN_VISION_SAMPLES[0]);
  const [localCmdInput, setLocalCmdInput] = useState("专注 25 分钟");
  const [oneShotInput, setOneShotInput] = useState("嗨闪念，今天下午三点提醒我开会");
  const [lexiconInput, setLexiconInput] = useState("帮我把闪念的塔里窗口用鲁斯特和考扣优化一下");
  const [fillerInput, setFillerInput] = useState("嗯那个就是说帮我看一下这个报错，然后呢给个修复方案");
  const [ttsInput, setTtsInput] = useState("已查明原因，是音频尾端缺少淡出。我已在本地加上 5 毫秒淡入淡出和静音填充。");
  const [rewriteSrc, setRewriteSrc] = useState("这个需求今天做不完，明天再说");
  const [rewriteCmd, setRewriteCmd] = useState("帮我回得委婉礼貌一点");
  const [clipInput, setClipInput] = useState(CLIPBOARD_SAMPLES[0].text);
  const [mathInput, setMathInput] = useState("100 usd");

  useEffect(() => subscribeVoiceState(() => setVoice(getVoiceState())), []);
  useEffect(() => subscribeV180State(() => setV180(getV180State())), []);

  useEffect(() => {
    if (v180.followUpLeft <= 0) return;
    const id = window.setInterval(() => {
      const cur = getV180State();
      if (cur.followUpLeft <= 1) {
        patchV180State({ followUpLeft: 0, islandCard: null });
      } else {
        patchV180State({ followUpLeft: cur.followUpLeft - 1 });
      }
    }, 1000);
    return () => window.clearInterval(id);
  }, [v180.followUpLeft > 0]);

  const toggleDrawer = (id: string) => setOpenDrawers((prev) => ({ ...prev, [id]: !prev[id] }));

  const triggerComposerDictation = (preset = 0) => {
    setTodayOpen(false);
    setAgentEnabled(false);
    setTab("chat");
    window.setTimeout(() => {
      window.dispatchEvent(new CustomEvent("glimpse:start-dictation", { detail: { preset } }));
    }, 30);
  };

  // Pure helper evaluations
  const visionEval = detectScreenVisionIntent(visionInput);
  const localCmdEval = parseLocalVoiceCommand(localCmdInput);
  const oneShotEval = stripWakePrefix(oneShotInput, voice.wakePhrases);
  const lexiconEval = applyPersonalLexicon(lexiconInput, v180.lexiconRules);
  const fillerEval = cleanFillerWords(fillerInput);
  const ttsEval = splitTtsSentences(ttsInput);
  const rewriteEval = simulateVoiceRewrite(rewriteSrc, rewriteCmd);
  const micEval = simulateMicCalibration(v180.micDevice);
  const clipEval = classifyClipboardSnippet(clipInput);
  const mathEval = evaluatePaletteMath(mathInput);
  const unitEval = !mathEval.valid ? evaluatePaletteUnitOrCurrency(mathInput) : { valid: false, label: "", result: null };

  const items: UpdateFeatureItem[] = [
    // ---------- 语音颠覆 (01-12) ----------
    {
      id: "01",
      kind: "voice-core",
      area: "语音颠覆 · 全双工对讲",
      title: "自由语音对讲模式（Alt+C 免唤醒连续通话）",
      desc: "一键进入对话页顶部的自由对讲栏，像打电话一样连续多轮问答，支持随时开口打断与挂断。",
      actionLabel: v180.duplexActive ? "关闭对讲" : "开启对讲",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        patchV180State({
          duplexActive: !v180.duplexActive,
          duplexPhase: "listening",
        });
      },
      inspector: {
        openLabel: "收起参数",
        closedLabel: "调追问窗",
        render: () => (
          <>
            <div className="flex flex-wrap gap-1">
              {[0, 4, 6, 10].map((sec) => (
                <button
                  key={sec}
                  type="button"
                  data-active={v180.followUpSecs === sec}
                  onClick={() => patchV180State({ followUpSecs: sec })}
                  className="ui-chip text-[10.5px] h-6 px-2 font-mono-num"
                >
                  {sec === 0 ? "关闭" : `${sec} 秒`}
                </button>
              ))}
            </div>
            <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
              {JSON.stringify(
                {
                  duplex_active: v180.duplexActive,
                  follow_up_window_secs: v180.followUpSecs,
                  barge_in_enabled: v180.bargeInEnabled,
                },
                null,
                2,
              )}
            </pre>
          </>
        ),
      },
    },
    {
      id: "02",
      kind: "voice-core",
      area: "语音颠覆 · 全系统改写",
      title: "选中即说 · 任意软件语音改写（Alt+D）",
      desc: "在微信、VS Code 或邮件里选中文字后按 Alt+D 口头下指令（润色/译英文/加类型），悬浮球预览并一键写回。",
      actionLabel: "试选区改写",
      run: () => {
        patchV180State({
          islandCard: {
            kind: "rewrite",
            title: rewriteEval.modeLabel,
            appName: rewriteEval.appName,
            before: rewriteEval.before,
            after: rewriteEval.after,
            meta: `口令：${rewriteCmd}`,
          },
        });
      },
      inspector: {
        openLabel: "收起测试",
        closedLabel: "测改写场景",
        render: () => (
          <>
            <div className="flex flex-wrap gap-1">
              {[
                { label: "微信润色", src: "这个需求今天做不完，明天再说", cmd: "帮我回得委婉礼貌一点" },
                { label: "英文邮件", src: "明天下午的语音评审会我们改到三点半吧", cmd: "翻译成地道英文邮件" },
                { label: "TS 重构", src: "function sum(a, b) { return a + b; }", cmd: "改成 TypeScript 带类型" },
              ].map((p) => (
                <button
                  key={p.label}
                  type="button"
                  onClick={() => {
                    setRewriteSrc(p.src);
                    setRewriteCmd(p.cmd);
                  }}
                  className="ui-chip text-[10.5px] h-6 px-2"
                >
                  {p.label}
                </button>
              ))}
            </div>
            <input value={rewriteSrc} onChange={(e) => setRewriteSrc(e.target.value)} className="ui-input !h-7 !text-[11px]" />
            <input value={rewriteCmd} onChange={(e) => setRewriteCmd(e.target.value)} className="ui-input !h-7 !text-[11px]" />
            <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
              {JSON.stringify(rewriteEval, null, 2)}
            </pre>
          </>
        ),
      },
    },
    {
      id: "03",
      kind: "voice-core",
      area: "语音颠覆 · 说话打断",
      title: "说话即打断朗读（Barge-In Interrupt）",
      desc: "Glimpse 正在朗读回答时直接开口说话，40ms 内停播当前 TTS 并立即进入新语音指令采集。",
      actionLabel: "模拟打断",
      run: () => {
        patchV180State({
          bargeInSpeaking: true,
          islandCard: {
            kind: "barge-in",
            title: "正在朗读（可随时开口打断）",
            body: "「当前 D 盘还剩 12.5 GB 可用空间，SenseVoice 与 Kokoro 模型均已就绪…」",
            meta: "VAD 打断检测开启 · 阈值 0.52",
          },
        });
      },
    },
    {
      id: "04",
      kind: "voice-core",
      area: "语音颠覆 · 视觉直连",
      title: "一句话直连当前屏幕（语音视觉意图识别）",
      desc: "说出「看下屏幕」「这个报错」等触发词时自动附带当前前景窗口截图一并提问。",
      actionLabel: "试语音看屏",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        setAttachScreen(true);
        addNotice(`视觉意图命中「${visionEval.matchedCue ?? "看下屏幕"}」：已自动附带当前屏幕画面。`);
        void sendMessage(visionInput, true);
      },
      inspector: {
        openLabel: "收起意图",
        closedLabel: "测视觉触发",
        render: () => (
          <>
            <div className="flex flex-wrap gap-1">
              {SCREEN_VISION_SAMPLES.map((s) => (
                <button
                  key={s}
                  type="button"
                  data-active={visionInput === s}
                  onClick={() => setVisionInput(s)}
                  className="ui-chip text-[10.5px] h-6 px-2"
                >
                  {s.slice(0, 8)}…
                </button>
              ))}
            </div>
            <input value={visionInput} onChange={(e) => setVisionInput(e.target.value)} className="ui-input !h-7 !text-[11px]" />
            <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
              {JSON.stringify(visionEval, null, 2)}
            </pre>
          </>
        ),
      },
    },
    {
      id: "05",
      kind: "voice-core",
      area: "语音颠覆 · 本地直达",
      title: "本地零延迟语音快捷指令（< 30ms 本地执行）",
      desc: "「闭眼」「专注 25 分钟」「打开设置」「新建对话」等控制词跳过云端 LLM，本地毫秒级执行。",
      actionLabel: "执行本地指令",
      run: () => {
        const res = parseLocalVoiceCommand(localCmdInput);
        setTodayOpen(false);
        if (res.action === "privacy") {
          void api.previewCapsuleState("PrivacyClosed", null);
          addNotice("本地指令已执行：切换至彻底闭眼模式（18ms）。");
        } else if (res.action === "focus") {
          setTab("chat");
          startFocus(res.minutes ?? 25, "语音专注");
        } else if (res.action === "open-panel") {
          onOpenSettingsVoice();
        } else if (res.action === "new-chat") {
          startNewChat();
          setTab("chat");
        } else {
          setTab("chat");
          addNotice(`${res.label}（耗时 ${res.latencyMs} ms）`);
        }
      },
      inspector: {
        openLabel: "收起指令",
        closedLabel: "试本地指令",
        render: () => {
          const pct = Math.min(100, Math.round((localCmdEval.latencyMs / 1840) * 100));
          return (
            <>
              <div className="flex flex-wrap gap-1">
                {LOCAL_CMD_SAMPLES.map((s) => (
                  <button
                    key={s}
                    type="button"
                    data-active={localCmdInput === s}
                    onClick={() => setLocalCmdInput(s)}
                    className="ui-chip text-[10.5px] h-6 px-2"
                  >
                    {s}
                  </button>
                ))}
              </div>
              <input value={localCmdInput} onChange={(e) => setLocalCmdInput(e.target.value)} className="ui-input !h-7 !text-[11px]" />
              <div className="ui-meter" data-level={localCmdEval.matched ? undefined : "warn"}>
                <span style={{ width: `${Math.max(4, pct)}%` }} />
              </div>
              <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
                {JSON.stringify(localCmdEval, null, 2)}
              </pre>
            </>
          );
        },
      },
    },
    {
      id: "06",
      kind: "voice-core",
      area: "语音颠覆 · 一口气连说",
      title: "唤醒词 + 指令一口气连说（免停顿剥离前导词）",
      desc: "喊「嗨闪念今天下午三点提醒我开会」无需等提示音停顿，自动回溯保留完整指令并剥离唤醒前缀。",
      actionLabel: "试连说直发",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        const clean = oneShotEval.stripped;
        addNotice(`连说前缀「${oneShotEval.removedPrefix ?? "嗨闪念"}」已剥离 -> ${clean}`);
        void submitAssistantEntry({ source: "reminders", target: "reminder", rawText: clean });
      },
      inspector: {
        openLabel: "收起剥离",
        closedLabel: "测前导剥离",
        render: () => (
          <>
            <input value={oneShotInput} onChange={(e) => setOneShotInput(e.target.value)} className="ui-input !h-7 !text-[11px]" />
            <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
              {JSON.stringify(oneShotEval, null, 2)}
            </pre>
          </>
        ),
      },
    },
    {
      id: "07",
      kind: "voice-core",
      area: "语音颠覆 · 语音审批",
      title: "语音口头审批 Agent 代码 Diff",
      desc: "Agent 请求改文件时，在悬浮球直接弹出红绿 Diff，说「同意执行」或「取消」即可放行或撤回。",
      actionLabel: "试口头审批",
      run: () => {
        patchV180State({
          islandCard: {
            kind: "agent-approval",
            title: "Agent 想修改文件（可口头审批）",
            file: "src-tauri/src/win/tts.rs",
            diff: [
              "- const LOCAL_TTS_IDLE: Duration = Duration::from_secs(300);",
              "+ const LOCAL_TTS_IDLE: Duration = Duration::from_secs(900);",
              "+ let pcm = prepare_pcm_for_playback(pcm, sample_rate, channels);",
            ],
            meta: "等待口头指令：「同意执行」/「取消」",
          },
        });
      },
    },
    {
      id: "08",
      kind: "voice-core",
      area: "语音颠覆 · 个人热词",
      title: "个人词汇表 & 中英技术词热词纠正",
      desc: "支持配置「原词 => 目标词」及一键追加 Rust/React/AI 词典包，在语音设置页可直接编辑生效。",
      actionLabel: "去编辑词典",
      run: () => {
        onOpenSettingsVoice();
        setDraft(lexiconEval.output);
        addNotice(`词典替换预览（${lexiconEval.hits.length} 处）：${lexiconEval.output}`);
      },
      inspector: {
        openLabel: "收起词表",
        closedLabel: "测词典替换",
        render: () => (
          <>
            <input value={lexiconInput} onChange={(e) => setLexiconInput(e.target.value)} className="ui-input !h-7 !text-[11px]" />
            <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
              {JSON.stringify(lexiconEval, null, 2)}
            </pre>
          </>
        ),
      },
    },
    {
      id: "09",
      kind: "voice-core",
      area: "语音颠覆 · 分段流式",
      title: "语音分段流式朗读（首句即播 < 0.8s）",
      desc: "按句号/问号/感叹号切片并行合成与播放，第一句说完立即出声，显著缩短长回复等待首音延迟。",
      actionLabel: "试分段播报",
      run: () => {
        patchV180State({
          islandCard: {
            kind: "reply-card",
            title: "分段流式朗读中",
            body: ttsInput,
            meta: `共 ${ttsEval.sentences.length} 句 · 首音 ${ttsEval.firstAudioMs} ms（提速 ${ttsEval.savedMs} ms）`,
          },
        });
      },
      inspector: {
        openLabel: "收起切片",
        closedLabel: "看延迟对比",
        render: () => {
          const ratioPct = Math.min(100, Math.round((ttsEval.firstAudioMs / Math.max(1, ttsEval.waitAllMs)) * 100));
          return (
            <>
              <input value={ttsInput} onChange={(e) => setTtsInput(e.target.value)} className="ui-input !h-7 !text-[11px]" />
              <div className="ui-meter">
                <span style={{ width: `${ratioPct}%` }} />
              </div>
              <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
                {JSON.stringify(ttsEval, null, 2)}
              </pre>
            </>
          );
        },
      },
    },
    {
      id: "10",
      kind: "voice-core",
      area: "语音颠覆 · 音色语速",
      title: "朗读语速（0.85×–1.3×）与 Kokoro 精选音色",
      desc: "设置页直接调节朗读倍速并切换 Kokoro 24kHz 多音色，同时支持对话每条回复一键单独朗读。",
      actionLabel: "去调语速音色",
      run: () => {
        onOpenSettingsVoice();
        addNotice(`当前朗读：${v180.kokoroSpeaker} · ${v180.ttsSpeed}×`);
      },
      inspector: {
        openLabel: "收起音色",
        closedLabel: "调倍速音色",
        render: () => (
          <>
            <div className="flex flex-wrap gap-1">
              {TTS_SPEEDS.map((sp) => (
                <button
                  key={sp}
                  type="button"
                  data-active={v180.ttsSpeed === sp}
                  onClick={() => patchV180State({ ttsSpeed: sp })}
                  className="ui-chip text-[10.5px] h-6 px-2 font-mono-num"
                >
                  {sp}×
                </button>
              ))}
            </div>
            <div className="flex flex-wrap gap-1">
              {KOKORO_SPEAKERS.map((spk) => (
                <button
                  key={spk.id}
                  type="button"
                  data-active={v180.kokoroSpeaker === spk.id}
                  onClick={() => patchV180State({ kokoroSpeaker: spk.id })}
                  className="ui-chip text-[10.5px] h-6 px-2"
                >
                  {spk.label}
                </button>
              ))}
            </div>
          </>
        ),
      },
    },
    {
      id: "11",
      kind: "voice-core",
      area: "语音颠覆 · 声学自检",
      title: "麦克风设备指定 + 3 秒实时声学自检",
      desc: "在设置页绑定特定麦克风（如 USB 麦/蓝牙耳机），实测底噪、峰值与 SNR 并一键套用推荐灵敏度。",
      actionLabel: "去声学自检",
      run: () => {
        onOpenSettingsVoice();
        addNotice(`${micEval.device} · SNR ${micEval.snrDb} dB · ${micEval.summary}`);
      },
      inspector: {
        openLabel: "收起校准",
        closedLabel: "测设备 SNR",
        render: () => (
          <>
            <div className="flex flex-wrap gap-1">
              {MIC_DEVICES.map((dev) => (
                <button
                  key={dev}
                  type="button"
                  data-active={v180.micDevice === dev}
                  onClick={() => patchV180State({ micDevice: dev })}
                  className="ui-chip text-[10.5px] h-6 px-2"
                >
                  {dev.split(" ")[0]}
                </button>
              ))}
            </div>
            <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
              {JSON.stringify(micEval, null, 2)}
            </pre>
          </>
        ),
      },
    },
    {
      id: "12",
      kind: "voice-core",
      area: "语音颠覆 · 场景自适应",
      title: "应用感知语音策略（编码 / 会议 / 全屏自动切换）",
      desc: "识别当前前台窗口自动切换词典与拾音策略：编码时加载技术热词，开会时挂起唤醒并提示实时转录。",
      actionLabel: "切换前台场景",
      run: () => {
        const idx = APP_AWARE_PROFILES.findIndex((p) => p.app === v180.activeAppProfile);
        const next = APP_AWARE_PROFILES[(idx + 1) % APP_AWARE_PROFILES.length];
        patchV180State({ activeAppProfile: next.app });
        addNotice(`已切换场景「${next.app}」：${next.rule}`);
      },
    },

    // ---------- 实时工作台 (13-18) ----------
    {
      id: "13",
      kind: "workspace",
      area: "实时工作台 · 双路转录",
      title: "会议 / 视频双路实时转录面板（Alt+M）",
      desc: "独立「实时转录」工作台同时采集麦克风与系统音频，滚动字幕标星、AI 实时提炼待办并一键存入随手记。",
      actionLabel: "打开实时转录",
      run: () => {
        setTodayOpen(false);
        patchV180State({ transcriptOpen: true });
      },
    },
    {
      id: "14",
      kind: "workspace",
      area: "实时工作台 · 胶囊操作",
      title: "语音胶囊快捷操作（重播 / 复制 / 追问 / 看全文）",
      desc: "悬浮球回答卡片底栏直接提供重播、复制、免唤醒追问与跳入完整对话，无需先打开主面板。",
      actionLabel: "展开胶囊卡片",
      run: () => {
        patchV180State({
          islandCard: {
            kind: "reply-card",
            title: "语音回复卡片",
            body: "已完成检查：Kokoro 24kHz 本地朗读与 SenseVoice 均已就绪。",
            meta: "点击下方按钮可重播、复制或继续追问",
          },
        });
      },
    },
    {
      id: "15",
      kind: "workspace",
      area: "实时工作台 · 静默字幕",
      title: "静默字幕模式（只出字不出声）",
      desc: "在图书馆、会议室等场合一键切换为只显示悬浮球简答字幕，完全不发出朗读音频。",
      actionLabel: v180.silentSubtitle ? "切回有声" : "切静默字幕",
      run: () => {
        const next = !v180.silentSubtitle;
        patchV180State({
          silentSubtitle: next,
          islandCard: {
            kind: "reply-card",
            title: next ? "已开启静默字幕" : "已恢复有声朗读",
            body: next ? "当前只在悬浮球上方展示精简字幕，完全静音。" : "已恢复语音回答自动朗读。",
          },
        });
      },
    },
    {
      id: "16",
      kind: "workspace",
      area: "实时工作台 · 口语整理",
      title: "口语去水词与智能标点整理",
      desc: "自动剔除「嗯」「呃」「那个」「就是说」等口头禅并补全句末标点，填入输入框更干净。",
      actionLabel: "试去水词",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        setDraft(fillerEval.output);
        addNotice(`已清理口语水词（${fillerEval.removed.join("、") || "无"}），填入整理后文本。`);
      },
      inspector: {
        openLabel: "收起对比",
        closedLabel: "测水词过滤",
        render: () => (
          <>
            <input value={fillerInput} onChange={(e) => setFillerInput(e.target.value)} className="ui-input !h-7 !text-[11px]" />
            <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
              {JSON.stringify(fillerEval, null, 2)}
            </pre>
          </>
        ),
      },
    },
    {
      id: "17",
      kind: "workspace",
      area: "实时工作台 · 轻量回执",
      title: "免弹窗生活回执与失败一键重译（30s 内存缓冲）",
      desc: "语音设提醒只在角落展示带「撤销」的单行回执；识别失败时纯内存暂存 30 秒 PCM，点「一键重译」免重说。",
      actionLabel: "试重译回执",
      run: () => {
        patchV180State({
          islandCard: {
            kind: "retry",
            title: "刚才没听清",
            body: "最近一段 3.2 秒录音已在内存暂存，点「一键重译」即可重新解码。",
          },
        });
      },
    },
    {
      id: "18",
      kind: "workspace",
      area: "实时工作台 · 热插拔重连",
      title: "耳机拔插 / 休眠唤醒麦克风自动重连",
      desc: "监听系统默认音频设备变更与睡眠唤醒事件，自动重建 waveIn 句柄并无缝恢复唤醒待命。",
      actionLabel: "模拟设备重连",
      run: () => {
        patchV180State({
          islandCard: {
            kind: "hot-swap",
            title: "音频设备已切换 · 自动重连",
            body: `已无缝切换至「${v180.micDevice}」，唤醒词持续待命中。`,
            meta: "waveIn 重建耗时 42 ms",
          },
        });
      },
    },

    // ---------- 全局重构 (19-24) ----------
    {
      id: "19",
      kind: "global",
      area: "全局重构 · 快捷面板",
      title: "Ctrl+K 面板：最近指令置顶 + 行内即算 / 汇率换算",
      desc: "打开 Ctrl+K 置顶最近常用动作；输入 `128 * 3.5`、`100 usd` 或 `2 gb` 实时出结果并回车复制。",
      actionLabel: "打开 Ctrl+K",
      run: () => {
        setTodayOpen(false);
        setPaletteOpen(true);
      },
      inspector: {
        openLabel: "收起计算",
        closedLabel: "测即算换算",
        render: () => (
          <>
            <input
              value={mathInput}
              onChange={(e) => setMathInput(e.target.value)}
              placeholder="试试 100 usd、2 gb、= 128 * 3.5"
              className="ui-input !h-7 !text-[11px] font-mono-num"
            />
            <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
              {JSON.stringify(mathEval.valid ? mathEval : unitEval, null, 2)}
            </pre>
          </>
        ),
      },
    },
    {
      id: "20",
      kind: "global",
      area: "全局重构 · 剪贴板感知",
      title: "剪贴板智能感知浮条（报错 / 链接 / 英文一键处理）",
      desc: "复制报错堆栈、URL 或大段英文后打开面板，顶部出现轻量一键处理浮条，点「立即处理」直接发起诊断。",
      actionLabel: "试剪贴板浮条",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        patchV180State({ clipboardBanner: clipEval });
      },
      inspector: {
        openLabel: "收起识别",
        closedLabel: "测剪贴板识别",
        render: () => (
          <>
            <div className="flex flex-wrap gap-1">
              {CLIPBOARD_SAMPLES.map((s) => (
                <button
                  key={s.label}
                  type="button"
                  data-active={clipInput === s.text}
                  onClick={() => setClipInput(s.text)}
                  className="ui-chip text-[10.5px] h-6 px-2"
                >
                  {s.label}
                </button>
              ))}
            </div>
            <input value={clipInput} onChange={(e) => setClipInput(e.target.value)} className="ui-input !h-7 !text-[11px]" />
            <pre className="p-2 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[10.5px] font-mono-num text-[var(--text-secondary)] whitespace-pre-wrap">
              {JSON.stringify(clipEval, null, 2)}
            </pre>
          </>
        ),
      },
    },
    {
      id: "21",
      kind: "global",
      area: "全局重构 · 对话增强",
      title: "关键回复标星置顶跳转 + 单条朗读 + 长代码折叠",
      desc: "对话每条回复支持「标星置顶」（顶部生成 #1 #2 锚点条）、「单条朗读」与超 14 行代码块一键折叠。",
      actionLabel: "去对话页体验",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        addNotice("已切至对话页：将鼠标移到任意助手回复底部，可点击 Pin 标星置顶或麦克风朗读该条。");
      },
    },
    {
      id: "22",
      kind: "global",
      area: "全局重构 · 历史整理",
      title: "历史会话按今天/昨天分组 + 多选批量 Pin/导出/清理",
      desc: "历史页按时间线清晰分组，点击右上角「整理」进入多选模式，支持批量 Pin、合并导出 Markdown 与批量删除。",
      actionLabel: "去历史页整理",
      run: () => {
        setTodayOpen(false);
        setTab("history");
      },
    },
    {
      id: "23",
      kind: "global",
      area: "全局重构 · 悬浮球吸附",
      title: "悬浮球自定义贴边位置与吸附记忆",
      desc: "支持把悬浮球自由切换至左下、右下或左侧居中边缘，自动记忆锚点并自适应胶囊展开方向。",
      actionLabel: "切换贴边位置",
      run: () => {
        const next =
          v180.orbAnchor === "bottom-left"
            ? "bottom-right"
            : v180.orbAnchor === "bottom-right"
              ? "mid-left"
              : "bottom-left";
        patchV180State({ orbAnchor: next });
      },
    },
    {
      id: "24",
      kind: "global",
      area: "全局重构 · 专注收尾",
      title: "专注番茄钟结束播报 + 延续/休息快捷条",
      desc: "专注计时结束时温和语音播报提醒，并在悬浮球卡片直接提供「+5 分钟」与「休息 5 分钟」操作。",
      actionLabel: "试专注结束",
      run: () => {
        setTodayOpen(false);
        setTab("chat");
        startFocus(25, "深度编码");
        patchV180State({
          islandCard: {
            kind: "focus-done",
            title: "专注「深度编码」已完成",
            body: "已连续专注 25 分钟，要继续延展还是休息一会儿？",
          },
        });
      },
    },
  ];

  const visibleItems = items.filter((item) => filter === "all" || item.kind === filter);
  const counts = {
    all: items.length,
    "voice-core": items.filter((i) => i.kind === "voice-core").length,
    workspace: items.filter((i) => i.kind === "workspace").length,
    global: items.filter((i) => i.kind === "global").length,
  };

  return (
    <div
      className={`min-h-screen w-full flex items-center justify-center px-4 py-6 lg:px-8 ${
        isDark ? "bg-[#09090b] text-[#f4f4f5]" : "bg-[#e9e9e7] text-[#18181b]"
      }`}
    >
      <div className="w-full max-w-[1320px] grid grid-cols-1 xl:grid-cols-[268px_420px_minmax(0,1fr)] gap-5 items-start justify-items-center xl:justify-items-stretch">
        <CapsuleDemoDock
          onTriggerWake={() => {
            setVoiceLiveState({ phase: "listening", source: "wake", transcript: "" });
            onTriggerVoice("wake", 0);
          }}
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
                onClick={() => {
                  setTodayOpen(false);
                  patchV180State({ transcriptOpen: true });
                }}
                className={`hover:text-[var(--text-primary)] cursor-pointer ${
                  v180.transcriptOpen ? "text-[var(--accent)] font-medium" : ""
                }`}
              >
                实时转录
              </button>
              <button
                type="button"
                onClick={onOpenSettingsVoice}
                className={`hover:text-[var(--text-primary)] cursor-pointer ${
                  !todayOpen && tab === "settings" ? "text-[var(--accent)] font-medium" : ""
                }`}
              >
                语音设置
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
                onClick={() => {
                  if (!updateInfo?.newer) togglePreviewUpdate();
                  onOpenSettingsLab();
                }}
                className="hover:text-[var(--text-primary)] cursor-pointer"
              >
                更新详情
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

          <div className="relative w-[420px] h-[620px] rounded-[12px] border border-[var(--border-hairline)] overflow-hidden">
            {children}

            {v180.clipboardBanner && (
              <div className="absolute left-3 right-3 top-14 z-30 rounded-[8px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-3 py-2 flex items-center justify-between gap-2 shadow-[0_8px_20px_rgba(0,0,0,0.18)]">
                <div className="min-w-0 flex-1">
                  <div className="text-[11.5px] font-medium text-[var(--accent)] truncate">
                    {v180.clipboardBanner.label}
                  </div>
                  <div className="text-[11px] text-[var(--text-muted)] font-mono-num truncate">
                    {v180.clipboardBanner.preview}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => {
                    const b = v180.clipboardBanner;
                    patchV180State({ clipboardBanner: null });
                    if (b) {
                      setTodayOpen(false);
                      setTab("chat");
                      void sendMessage(b.prompt, false);
                    }
                  }}
                  className="h-6 px-2 rounded-[5px] bg-[var(--accent)] text-white text-[11px] shrink-0 cursor-pointer"
                >
                  立即处理
                </button>
                <button
                  type="button"
                  title="关闭"
                  onClick={() => patchV180State({ clipboardBanner: null })}
                  className="ui-icon-btn !w-6 !h-6 shrink-0"
                >
                  <CloseIcon className="w-3 h-3" />
                </button>
              </div>
            )}
          </div>
        </div>

        <aside className="w-full max-w-[420px] xl:max-w-none xl:mt-[27px] h-[540px] xl:h-[620px] rounded-[12px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] flex flex-col overflow-hidden">
          <div className="h-12 px-4 shrink-0 border-b border-[var(--border-hairline)] flex items-center justify-between gap-2">
            <div className="min-w-0 flex items-baseline gap-2">
              <h2 className="text-[13.5px] font-semibold tracking-tight text-[var(--text-primary)] truncate">
                Glimpse 1.8.0 · 语音重构 Demo
              </h2>
              <span className="text-[11px] font-mono-num text-[var(--text-muted)] shrink-0">
                {items.length} 项深度升级 · 实机可交互
              </span>
            </div>
            <div className="ui-seg shrink-0">
              {(
                [
                  { id: "all", label: "全部" },
                  { id: "voice-core", label: "语音颠覆" },
                  { id: "workspace", label: "实时工作台" },
                  { id: "global", label: "全局重构" },
                ] as { id: ShowcaseKind; label: string }[]
              ).map((f) => (
                <button key={f.id} type="button" data-active={filter === f.id} onClick={() => setFilter(f.id)}>
                  {f.label} <span className="font-mono-num">{counts[f.id]}</span>
                </button>
              ))}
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
