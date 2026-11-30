import type { AgentMode } from "./types";

export interface KwsModelSpec {
  id: string;
  name: string;
  tier: string;
  sizeMb: number;
  standbyRamMb: number;
  idleCpuPct: number;
  activeCpuPct: number;
  langs: string;
  summary: string;
}

export interface AsrModelSpec {
  id: string;
  name: string;
  tier: string;
  sizeMb: number;
  peakRamMb: number;
  latency5sMs: number;
  langs: string;
  summary: string;
}

export interface DrivePreset {
  dir: string;
  label: string;
  freeMb: number;
}

export type WakeSensitivity = "strict" | "balanced" | "sensitive";
export type PttHotkey = "Alt+V" | "RightAlt" | "Mouse4";
export type NoiseEnv = "quiet" | "keyboard" | "chatter" | "meeting";

export interface VoiceDemoState {
  wakeEnabled: boolean;
  wakePhrases: string;
  sensitivity: WakeSensitivity;
  pttEnabled: boolean;
  pttHotkey: PttHotkey;
  asrIdleUnload: boolean;
  autoPauseInMeeting: boolean;
  meetingPausedSim: boolean;
  voiceSafeGuard: boolean;
  modelDir: string;
  activeKwsId: string;
  activeAsrId: string;
  installedIds: string[];
}

export const VOICE_RUNTIME = {
  name: "sherpa-onnx CPU + Silero VAD v5",
  sizeMb: 22,
};

export const KWS_MODELS: KwsModelSpec[] = [
  {
    id: "kws-tiny-zh",
    name: "Zipformer-KWS Tiny",
    tier: "轻量中文",
    sizeMb: 5.4,
    standbyRamMb: 32,
    idleCpuPct: 0.4,
    activeCpuPct: 1.1,
    langs: "中文唤醒词",
    summary: "极致省内存，适合安静桌面环境。",
  },
  {
    id: "kws-bilingual-std",
    name: "Zipformer-KWS Bilingual",
    tier: "中英均衡推荐",
    sizeMb: 11.8,
    standbyRamMb: 48,
    idleCpuPct: 0.5,
    activeCpuPct: 1.6,
    langs: "中英双语",
    summary: "支持自定义中文/英文唤醒词文本，无需重新训练。",
  },
  {
    id: "kws-pro-noise",
    name: "Zipformer-KWS Pro",
    tier: "抗噪增强",
    sizeMb: 24.5,
    standbyRamMb: 78,
    idleCpuPct: 0.7,
    activeCpuPct: 2.6,
    langs: "中英混读抗噪",
    summary: "针对机械键盘敲击与远场背景人声优化误唤醒抑制。",
  },
];

export const ASR_MODELS: AsrModelSpec[] = [
  {
    id: "asr-paraformer-mini",
    name: "Paraformer-zh Small (int8)",
    tier: "极速省空间",
    sizeMb: 86,
    peakRamMb: 190,
    latency5sMs: 250,
    langs: "中文",
    summary: "体积最小、出字极快，适合纯中文随手记与提醒。",
  },
  {
    id: "asr-sensevoice-small",
    name: "SenseVoice-Small (int8)",
    tier: "主力均衡推荐",
    sizeMb: 228,
    peakRamMb: 380,
    latency5sMs: 450,
    langs: "中/英/日/韩/粤",
    summary: "中英代码词混说识别准、自带标点，综合体验最优。",
  },
  {
    id: "asr-whisper-medium",
    name: "Whisper-Medium (int8)",
    tier: "双语高精度",
    sizeMb: 485,
    peakRamMb: 760,
    latency5sMs: 1100,
    langs: "多语种",
    summary: "英文技术名词、长句与口音适应性更强。",
  },
  {
    id: "asr-whisper-v3-turbo",
    name: "Whisper-large-v3-turbo (int8)",
    tier: "旗舰离线精度",
    sizeMb: 790,
    peakRamMb: 1150,
    latency5sMs: 1800,
    langs: "多语种",
    summary: "复杂专业术语与长指令最高识别率，推荐高配桌面使用。",
  },
];

export const DRIVE_PRESETS: DrivePreset[] = [
  { dir: "D:\\GlimpseModels", label: "D:\\GlimpseModels", freeMb: 131072 },
  { dir: "E:\\AI\\GlimpseVoice", label: "E:\\AI\\GlimpseVoice", freeMb: 419840 },
  { dir: "C:\\Users\\buer\\.glimpse\\models", label: "C: 盘演示", freeMb: 42 },
];

export const VOICE_UTTERANCE_PRESETS = [
  {
    label: "记随手记",
    text: "帮我记一条随手记：明天下午三点对一下 1.6.0 语音唤醒测试",
  },
  {
    label: "设提醒",
    text: "提醒我 45 分钟后提交周报并发给设计组",
  },
  {
    label: "查代码报错",
    text: "用 Agent 排查 sync.toml 超时报错并把 timeout_ms 改成 5000",
  },
  {
    label: "联网问天气",
    text: "帮我查一下今天北京晚高峰天气和出行建议",
  },
];

export const DICTATION_PRESETS = [
  {
    label: "Rust 借用报错",
    text: "帮我看一下这段 Rust 代码为什么借用检查报错，特别是生命周期这一块",
  },
  {
    label: "补日程草稿",
    text: "明天下午三点记得在日历里加上 1.6.0 语音联调",
  },
  {
    label: "模型对比",
    text: "顺便对比一下 SenseVoice-Small 和 Whisper-Medium 的延迟",
  },
];

export type VoiceLivePhase = "idle" | "listening" | "transcribing" | "sending" | "dictating";

export interface VoiceLiveState {
  phase: VoiceLivePhase;
  source: "wake" | "ptt" | "composer" | null;
  transcript: string;
  routeLabel: string;
  autoSendPct: number;
}

const DEFAULT_LIVE_STATE: VoiceLiveState = {
  phase: "idle",
  source: null,
  transcript: "",
  routeLabel: "",
  autoSendPct: 0,
};

let liveState: VoiceLiveState = { ...DEFAULT_LIVE_STATE };
const liveListeners = new Set<() => void>();

export function getVoiceLiveState(): VoiceLiveState {
  return liveState;
}

export function setVoiceLiveState(patch: Partial<VoiceLiveState>): VoiceLiveState {
  liveState = { ...liveState, ...patch };
  liveListeners.forEach((fn) => fn());
  return liveState;
}

export function resetVoiceLiveState(): VoiceLiveState {
  liveState = { ...DEFAULT_LIVE_STATE };
  liveListeners.forEach((fn) => fn());
  return liveState;
}

export function subscribeVoiceLiveState(cb: () => void): () => void {
  liveListeners.add(cb);
  return () => liveListeners.delete(cb);
}

const STORAGE_KEY = "glimpse.voice.preview.v1";

const DEFAULT_STATE: VoiceDemoState = {
  wakeEnabled: true,
  wakePhrases: "嗨闪念, Hey Glimpse",
  sensitivity: "balanced",
  pttEnabled: true,
  pttHotkey: "Alt+V",
  asrIdleUnload: true,
  autoPauseInMeeting: true,
  meetingPausedSim: false,
  voiceSafeGuard: true,
  modelDir: "D:\\GlimpseModels",
  activeKwsId: "kws-bilingual-std",
  activeAsrId: "asr-sensevoice-small",
  installedIds: ["kws-bilingual-std", "asr-sensevoice-small"],
};

function loadInitial(): VoiceDemoState {
  if (typeof window === "undefined") return { ...DEFAULT_STATE };
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return { ...DEFAULT_STATE };
    const parsed = JSON.parse(raw) as Partial<VoiceDemoState>;
    return {
      ...DEFAULT_STATE,
      ...parsed,
      installedIds:
        Array.isArray(parsed.installedIds) && parsed.installedIds.length > 0
          ? parsed.installedIds
          : [...DEFAULT_STATE.installedIds],
    };
  } catch {
    return { ...DEFAULT_STATE };
  }
}

let state: VoiceDemoState = loadInitial();
const listeners = new Set<() => void>();

export function getVoiceState(): VoiceDemoState {
  return state;
}

export function patchVoiceState(patch: Partial<VoiceDemoState>): VoiceDemoState {
  state = { ...state, ...patch };
  if (typeof window !== "undefined") {
    try {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
    } catch {
      // Ignore quota errors in preview mode.
    }
  }
  listeners.forEach((fn) => fn());
  return state;
}

export function subscribeVoiceState(cb: () => void): () => void {
  listeners.add(cb);
  return () => listeners.delete(cb);
}

export function getDriveFreeMb(dir: string): number {
  const norm = dir.trim().toLowerCase();
  if (norm.startsWith("c:")) return 42;
  if (norm.startsWith("e:")) return 419840;
  if (norm.startsWith("d:")) return 131072;
  return 65536;
}

export function formatMb(mb: number): string {
  if (mb >= 1024) return `${(mb / 1024).toFixed(mb >= 10240 ? 0 : 1)} GB`;
  return `${Math.round(mb * 10) / 10} MB`;
}

export function computeVoiceFootprint(input: {
  activeKwsId: string;
  activeAsrId: string;
  installedIds: string[];
  asrIdleUnload: boolean;
  modelDir: string;
}) {
  const kws = KWS_MODELS.find((m) => m.id === input.activeKwsId) ?? KWS_MODELS[1];
  const asr = ASR_MODELS.find((m) => m.id === input.activeAsrId) ?? ASR_MODELS[1];

  const installedKwsMb = KWS_MODELS.filter((m) => input.installedIds.includes(m.id)).reduce(
    (sum, m) => sum + m.sizeMb,
    0,
  );
  const installedAsrMb = ASR_MODELS.filter((m) => input.installedIds.includes(m.id)).reduce(
    (sum, m) => sum + m.sizeMb,
    0,
  );
  const totalDiskMb = Math.round((VOICE_RUNTIME.sizeMb + installedKwsMb + installedAsrMb) * 10) / 10;
  const standbyRamMb = input.asrIdleUnload
    ? kws.standbyRamMb
    : kws.standbyRamMb + Math.round(asr.peakRamMb * 0.72);
  const peakRamMb = kws.standbyRamMb + asr.peakRamMb;
  const freeMb = getDriveFreeMb(input.modelDir);
  const trimmedDir = input.modelDir.trim().replace(/[\\/]+$/, "") || "D:\\GlimpseModels";

  return {
    kws,
    asr,
    runtimeMb: VOICE_RUNTIME.sizeMb,
    installedKwsMb: Math.round(installedKwsMb * 10) / 10,
    installedAsrMb: Math.round(installedAsrMb * 10) / 10,
    totalDiskMb,
    standbyRamMb,
    peakRamMb,
    idleCpuPct: kws.idleCpuPct,
    activeCpuPct: kws.activeCpuPct,
    latency5sMs: asr.latency5sMs,
    freeMb,
    tempDir: `${trimmedDir}\\.downloads`,
  };
}

const THRESHOLD_MAP: Record<WakeSensitivity, number> = {
  strict: 0.72,
  balanced: 0.6,
  sensitive: 0.48,
};

export function evaluateWakeScenario(input: {
  phrase: string;
  kwsId: string;
  sensitivity: WakeSensitivity;
  noiseEnv: NoiseEnv;
}) {
  const kws = KWS_MODELS.find((m) => m.id === input.kwsId) ?? KWS_MODELS[1];
  const threshold = THRESHOLD_MAP[input.sensitivity];

  const baseScore =
    input.kwsId === "kws-pro-noise" ? 0.84 : input.kwsId === "kws-bilingual-std" ? 0.76 : 0.68;
  const envPenalty: Record<NoiseEnv, number> = {
    quiet: 0,
    keyboard: 0.08,
    chatter: 0.16,
    meeting: 0.22,
  };
  const proBonus = input.kwsId === "kws-pro-noise" && input.noiseEnv !== "quiet" ? 0.06 : 0;
  const vadTriggered = input.noiseEnv !== "meeting";
  const confidence = Math.max(
    0.15,
    Math.min(0.96, Number((baseScore - envPenalty[input.noiseEnv] + proBonus).toFixed(2))),
  );
  const triggered = vadTriggered && confidence >= threshold;

  const falseWakeRisk =
    input.noiseEnv === "meeting"
      ? "已自动静默（会议软件保护）"
      : input.sensitivity === "sensitive" && input.noiseEnv === "chatter"
        ? "偏高（建议切回「均衡」或使用 Pro 抗噪版）"
        : input.sensitivity === "strict"
          ? "极低"
          : "低";

  const verdict = !vadTriggered
    ? "检测到会议/通话进程，VAD 与拾音已自动挂起（CPU 0%）"
    : triggered
      ? `Silero VAD 放行 -> ${kws.name} 命中「${input.phrase || "嗨闪念"}」`
      : `置信度 ${confidence.toFixed(2)} 低于阈值 ${threshold.toFixed(2)}，判定为背景噪声并拦截`;

  const telemetryJson = JSON.stringify(
    {
      vad: vadTriggered ? "speech_detected" : "suspended_by_meeting_guard",
      kws_model: kws.id,
      phrase: input.phrase || "嗨闪念",
      confidence,
      threshold,
      triggered,
      standby_cpu_pct: vadTriggered ? kws.activeCpuPct : 0,
    },
    null,
    2,
  );

  return {
    vadTriggered,
    confidence,
    threshold,
    triggered,
    falseWakeRisk,
    verdict,
    telemetryJson,
  };
}

export function classifyVoiceUtterance(text: string): {
  route: "note" | "reminder" | "agent" | "chat";
  label: string;
  requiresConfirm: boolean;
  suggestedMode?: AgentMode;
} {
  const t = text.trim();
  if (/提醒|闹钟|分钟后|小时后|明天.*点/.test(t) && !/随手记/.test(t)) {
    return { route: "reminder", label: "路由：创建定时提醒", requiresConfirm: false };
  }
  if (/随手记|记一条|备忘|待办/.test(t)) {
    return { route: "note", label: "路由：写入随手记", requiresConfirm: false };
  }
  if (/agent|排查|修改|改成|重构|文件|代码|测试|sync\.toml/i.test(t)) {
    return {
      route: "agent",
      label: "路由：Agent（语音护栏 · 默认需审批 Diff）",
      requiresConfirm: true,
      suggestedMode: "Default",
    };
  }
  return { route: "chat", label: "路由：直接对话 / 联网查询", requiresConfirm: false };
}
