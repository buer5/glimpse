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

export type WakeSensitivity = "strict" | "balanced" | "sensitive";
export type PttHotkey = "Alt+V" | "RightAlt" | "Mouse4";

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
