export interface LocalVoiceCommandResult {
  matched: boolean;
  action: "privacy" | "pause-wake" | "focus" | "open-panel" | "new-chat" | "stop-tts" | "scan" | null;
  label: string;
  latencyMs: number;
  minutes?: number;
}

export function parseLocalVoiceCommand(text: string): LocalVoiceCommandResult {
  const t = text.trim();
  if (/^(彻底)?闭眼|隐私模式|进入隐私/.test(t)) {
    return { matched: true, action: "privacy", label: "本地指令：切换隐私闭眼模式", latencyMs: 18 };
  }
  if (/暂停唤醒|别听我|闭嘴|安静一下/.test(t)) {
    return { matched: true, action: "pause-wake", label: "本地指令：暂停唤醒拾音", latencyMs: 22 };
  }
  const focusMatch = /(?:开启?|开始)?专注\s*(\d+)?\s*(?:分钟|min)?/.exec(t);
  if (focusMatch && t.length <= 16) {
    const minutes = Math.max(1, Math.min(180, Number(focusMatch[1]) || 25));
    return { matched: true, action: "focus", label: `本地指令：开启 ${minutes} 分钟专注`, latencyMs: 24, minutes };
  }
  if (/^(打开|展开)(主)?面板|回到对话/.test(t)) {
    return { matched: true, action: "open-panel", label: "本地指令：展开 Glimpse 面板", latencyMs: 16 };
  }
  if (/^(新建|开始)新?对话/.test(t)) {
    return { matched: true, action: "new-chat", label: "本地指令：新建空白对话", latencyMs: 19 };
  }
  if (/^(别念了|停止朗读|闭麦|停)$/.test(t)) {
    return { matched: true, action: "stop-tts", label: "本地指令：立即停止朗读", latencyMs: 12 };
  }
  if (/^(扫屏|截屏扫描|扫描屏幕)$/.test(t)) {
    return { matched: true, action: "scan", label: "本地指令：触发单次扫屏", latencyMs: 26 };
  }
  return { matched: false, action: null, label: "常规语义请求：交由云端 LLM 回答", latencyMs: 1840 };
}

export function detectScreenVisionIntent(text: string): {
  attachScreen: boolean;
  matchedCue: string | null;
  route: string;
} {
  const m = /(看下屏幕|看屏幕|这个报错|当前页面|屏幕上|帮我看这个|这行报错)/.exec(text);
  if (m) {
    return {
      attachScreen: true,
      matchedCue: m[1],
      route: "自动截取前景窗口并附带视觉上下文",
    };
  }
  return {
    attachScreen: false,
    matchedCue: null,
    route: "纯文本对话（未附带屏幕截图）",
  };
}

export function stripWakePrefix(
  raw: string,
  wakePhrases: string,
): { stripped: string; removedPrefix: string | null } {
  const phrases = wakePhrases
    .split(/[,，;；、\n]/)
    .map((s) => s.trim())
    .filter(Boolean)
    .sort((a, b) => b.length - a.length);
  const trimmed = raw.trim();
  const lower = trimmed.toLowerCase();
  for (const p of phrases) {
    if (lower.startsWith(p.toLowerCase())) {
      const rest = trimmed.slice(p.length).replace(/^[\s,，。、：:；;!！?？]+/, "").trim();
      return {
        stripped: rest || trimmed,
        removedPrefix: p,
      };
    }
  }
  return { stripped: trimmed, removedPrefix: null };
}

export function applyPersonalLexicon(
  text: string,
  rulesText: string,
): { output: string; hits: Array<{ from: string; to: string }> } {
  let output = text;
  const hits: Array<{ from: string; to: string }> = [];
  for (const line of rulesText.split(/\r?\n/)) {
    const clean = line.trim();
    if (!clean) continue;
    const sep = clean.includes("=>") ? "=>" : clean.includes("=") ? "=" : null;
    if (!sep) continue;
    const [rawFrom, rawTo] = clean.split(sep, 2);
    const from = rawFrom.trim();
    const to = (rawTo ?? "").trim();
    if (!from || !to || from === to) continue;
    if (output.includes(from)) {
      output = output.split(from).join(to);
      hits.push({ from, to });
    }
  }
  return { output, hits };
}

export function cleanFillerWords(text: string): { output: string; removed: string[] } {
  const fillers = ["就是说", "然后呢", "那个", "呃", "嗯"];
  let output = text.trim();
  const removed: string[] = [];
  for (const f of fillers) {
    const re = new RegExp(`(^|[\\s，,、])(${f})(?=[\\s，,、]|$)`, "g");
    if (re.test(output)) {
      removed.push(f);
      output = output.replace(re, "$1");
    }
  }
  output = output
    .replace(/^[\s，,、]+/, "")
    .replace(/([，,、])\1+/g, "$1")
    .replace(/\s{2,}/g, " ")
    .trim();
  if (output && !/[。！？.!?]$/.test(output)) {
    output += "。";
  }
  return { output, removed };
}

export function splitTtsSentences(text: string): {
  sentences: string[];
  firstAudioMs: number;
  waitAllMs: number;
  savedMs: number;
} {
  const clean = text.replace(/\s+/g, " ").trim();
  if (!clean) {
    return { sentences: [], firstAudioMs: 0, waitAllMs: 0, savedMs: 0 };
  }
  const sentences = clean
    .split(/(?<=[。！？!?])\s*|(?<![\dA-Za-z])\.\s+/)
    .map((s) => s.trim())
    .filter(Boolean);
  const firstLen = sentences[0]?.length ?? 0;
  const totalLen = clean.length;
  const firstAudioMs = Math.min(780, Math.max(240, Math.round(180 + firstLen * 11)));
  const waitAllMs = Math.max(firstAudioMs + 180, Math.round(220 + totalLen * 13));
  return {
    sentences,
    firstAudioMs,
    waitAllMs,
    savedMs: Math.max(0, waitAllMs - firstAudioMs),
  };
}

/** Safe recursive-descent arithmetic evaluator supporting +, -, *, /, parentheses, and decimals. */
export function evaluatePaletteMath(expr: string): {
  valid: boolean;
  expression: string;
  result: string | null;
} {
  const raw = expr.trim().replace(/^=\s*/, "");
  if (!raw || !/^[\d+\-*/().\s]+$/.test(raw)) {
    return { valid: false, expression: raw, result: null };
  }
  let pos = 0;
  const skipWs = () => {
    while (pos < raw.length && raw[pos] === " ") pos++;
  };
  const parseExpr = (): number | null => {
    let left = parseTerm();
    if (left === null) return null;
    while (true) {
      skipWs();
      const op = raw[pos];
      if (op !== "+" && op !== "-") break;
      pos++;
      const right = parseTerm();
      if (right === null) return null;
      left = op === "+" ? left + right : left - right;
    }
    return left;
  };
  const parseTerm = (): number | null => {
    let left = parseFactor();
    if (left === null) return null;
    while (true) {
      skipWs();
      const op = raw[pos];
      if (op !== "*" && op !== "/") break;
      pos++;
      const right = parseFactor();
      if (right === null || (op === "/" && right === 0)) return null;
      left = op === "*" ? left * right : left / right;
    }
    return left;
  };
  const parseFactor = (): number | null => {
    skipWs();
    if (raw[pos] === "+") {
      pos++;
      return parseFactor();
    }
    if (raw[pos] === "-") {
      pos++;
      const v = parseFactor();
      return v === null ? null : -v;
    }
    if (raw[pos] === "(") {
      pos++;
      const inner = parseExpr();
      skipWs();
      if (raw[pos] !== ")") return null;
      pos++;
      return inner;
    }
    const start = pos;
    let dots = 0;
    while (pos < raw.length && (/\d/.test(raw[pos]) || raw[pos] === ".")) {
      if (raw[pos] === ".") dots++;
      if (dots > 1) return null;
      pos++;
    }
    if (pos === start) return null;
    const num = Number(raw.slice(start, pos));
    return Number.isFinite(num) ? num : null;
  };

  const val = parseExpr();
  skipWs();
  if (val === null || pos !== raw.length || !Number.isFinite(val)) {
    return { valid: false, expression: raw, result: null };
  }
  const rounded = Math.round(val * 1_000_000) / 1_000_000;
  return { valid: true, expression: raw, result: String(rounded) };
}

export function classifyClipboardSnippet(text: string): {
  kind: "error" | "url" | "english" | "plain";
  label: string;
  prompt: string;
  preview: string;
} {
  const clean = text.trim();
  const preview = clean.length > 52 ? `${clean.slice(0, 52)}…` : clean;
  if (/error\[E\d+\]|Exception|Traceback|TypeError|panic:|FAILED|ENOENT/i.test(clean)) {
    return {
      kind: "error",
      label: "检测到报错堆栈 · 一键诊断原因",
      prompt: `请分析这段报错的根因并给出修复步骤：\n\`\`\`\n${clean}\n\`\`\``,
      preview,
    };
  }
  if (/^https?:\/\/\S+$/i.test(clean)) {
    return {
      kind: "url",
      label: "检测到网页链接 · 总结核心内容",
      prompt: `请联网读取并总结这个链接的核心内容与结论：${clean}`,
      preview,
    };
  }
  const asciiLetters = (clean.match(/[A-Za-z]/g) ?? []).length;
  if (asciiLetters > 24 && asciiLetters >= clean.length * 0.5) {
    return {
      kind: "english",
      label: "检测到英文片段 · 翻译并提炼重点",
      prompt: `请把下面这段英文翻译成自然简体中文，并提炼 2 条要点：\n${clean}`,
      preview,
    };
  }
  return {
    kind: "plain",
    label: "剪贴板文本 · 直接追问",
    prompt: clean,
    preview,
  };
}

export function simulateMicCalibration(deviceId: string): {
  device: string;
  noiseFloor: number;
  speechPeak: number;
  snrDb: number;
  vadReady: boolean;
  recommendedSensitivity: "strict" | "balanced" | "sensitive";
  summary: string;
} {
  const lower = deviceId.toLowerCase();
  if (lower.includes("shure") || lower.includes("usb")) {
    return {
      device: deviceId,
      noiseFloor: 0.004,
      speechPeak: 0.34,
      snrDb: 38.6,
      vadReady: true,
      recommendedSensitivity: "strict",
      summary: "高信噪比桌面麦：建议「少误唤醒」档，兼顾抗误触与清晰断句",
    };
  }
  if (lower.includes("airpods") || lower.includes("蓝牙")) {
    return {
      device: deviceId,
      noiseFloor: 0.015,
      speechPeak: 0.14,
      snrDb: 19.4,
      vadReady: true,
      recommendedSensitivity: "balanced",
      summary: "蓝牙免提带宽窄、底噪略高：建议「均衡」档 + Silero VAD 独立门控",
    };
  }
  if (lower.includes("阵列")) {
    return {
      device: deviceId,
      noiseFloor: 0.009,
      speechPeak: 0.11,
      snrDb: 21.7,
      vadReady: true,
      recommendedSensitivity: "sensitive",
      summary: "远场笔记本阵列偏轻：建议「更灵敏」档，KwsAgc 自动补偿 2.5× 增益",
    };
  }
  return {
    device: deviceId,
    noiseFloor: 0.006,
    speechPeak: 0.21,
    snrDb: 30.9,
    vadReady: true,
    recommendedSensitivity: "balanced",
    summary: "声学底噪正常：推荐「均衡」档，无削波风险",
  };
}

export function evaluatePaletteUnitOrCurrency(expr: string): {
  valid: boolean;
  label: string;
  result: string | null;
} {
  const clean = expr.trim().replace(/^=\s*/, "");
  const unitMatch = /^(\d+(?:\.\d+)?)\s*(gb|mb|kb|km|m|kg|lb|c|f)$/i.exec(clean);
  if (unitMatch) {
    const val = Number(unitMatch[1]);
    const unit = unitMatch[2].toLowerCase();
    if (!Number.isFinite(val)) return { valid: false, label: "", result: null };
    if (unit === "gb") return { valid: true, label: `${val} GB 换算`, result: `${(val * 1024).toFixed(0)} MB` };
    if (unit === "mb") return { valid: true, label: `${val} MB 换算`, result: `${(val / 1024).toFixed(2)} GB` };
    if (unit === "kb") return { valid: true, label: `${val} KB 换算`, result: `${(val / 1024).toFixed(2)} MB` };
    if (unit === "km") return { valid: true, label: `${val} km 换算`, result: `${(val * 1000).toFixed(0)} m` };
    if (unit === "m") return { valid: true, label: `${val} m 换算`, result: `${(val / 1000).toFixed(3)} km` };
    if (unit === "kg") return { valid: true, label: `${val} kg 换算`, result: `${(val * 2.20462).toFixed(2)} lb` };
    if (unit === "lb") return { valid: true, label: `${val} lb 换算`, result: `${(val / 2.20462).toFixed(2)} kg` };
    if (unit === "c") return { valid: true, label: `${val} °C 换算`, result: `${((val * 9) / 5 + 32).toFixed(1)} °F` };
    if (unit === "f") return { valid: true, label: `${val} °F 换算`, result: `${(((val - 32) * 5) / 9).toFixed(1)} °C` };
  }
  const fxMatch = /^(\d+(?:\.\d+)?)\s*(usd|eur|jpy|hkd)\s*(?:to\s*cny)?$/i.exec(clean);
  if (fxMatch) {
    const val = Number(fxMatch[1]);
    const cur = fxMatch[2].toUpperCase();
    const rates: Record<string, number> = { USD: 7.24, EUR: 7.82, JPY: 0.048, HKD: 0.93 };
    const rate = rates[cur];
    if (Number.isFinite(val) && rate) {
      return {
        valid: true,
        label: `${val} ${cur} ≈ 人民币（参考汇率 ${rate}）`,
        result: `¥${(val * rate).toFixed(2)}`,
      };
    }
  }
  return { valid: false, label: "", result: null };
}

export function simulateVoiceRewrite(
  selectedText: string,
  instruction: string,
): { before: string; after: string; appName: string; modeLabel: string } {
  const src = selectedText.trim();
  const cmd = instruction.trim();
  if (/英文|english|translate|邮件/i.test(cmd)) {
    return {
      appName: "Outlook / 邮件",
      modeLabel: "地道英文商务改写",
      before: src || "明天下午的语音评审会我们改到三点半吧，我这边还在跑最后一组测试。",
      after: "Could we push tomorrow's voice review to 3:30 PM? I'm wrapping up the final test suite on my end.",
    };
  }
  if (/ts|typescript|类型|代码|重构/i.test(cmd) || /function\s+\w+\(/.test(src)) {
    return {
      appName: "VS Code",
      modeLabel: "TypeScript 类型重构",
      before: src || "function sum(a, b) { return a + b; }",
      after: "function sum(a: number, b: number): number {\n  return a + b;\n}",
    };
  }
  return {
    appName: "微信",
    modeLabel: "委婉礼貌沟通润色",
    before: src || "这个需求今天做不完，明天再说",
    after: "收到，这个需求我今天先把核心链路联调完，细节明天上午一早同步给你。",
  };
}

export const TECH_LEXICON_PACKS = [
  { id: "rust", label: "+ Rust / Tauri", rules: "塔里 => Tauri\n鲁斯特 => Rust\n卡狗 => Cargo\n塞尔德 => serde" },
  { id: "react", label: "+ 前端 / React", rules: "瑞艾克特 => React\n太普 => TypeScript\n维特 => Vite\n泰尔温德 => Tailwind" },
  { id: "voice", label: "+ AI / 语音", rules: "考扣 => Kokoro\n森斯 => SenseVoice\n赛乐柔 => Silero VAD\n雪帕 => sherpa-onnx" },
] as const;

export const LIVE_TRANSCRIPT_SCRIPT = [
  { time: "00:04", speaker: "系统音频" as const, text: "这次 1.8.0 语音更新最核心的是减少打断感，让用户说话像打电话一样连续。" },
  { time: "00:11", speaker: "我" as const, text: "同意，特别是播报结束保留 6 秒免唤醒追问窗，不用每次都喊嗨闪念。" },
  { time: "00:19", speaker: "系统音频" as const, text: "还有全系统选区改写，比如在微信或 VS Code 里选中文字按 Alt+D 直接口头提要求。" },
  { time: "00:28", speaker: "我" as const, text: "待办：今天下午三点前把 Silero VAD 门控和实时转录导出到随手记的链路联调完。" },
  { time: "00:36", speaker: "系统音频" as const, text: "另外麦克风自检也很实用，能直接测出笔记本阵列麦和 USB 麦的底噪信噪比。" },
  { time: "00:45", speaker: "我" as const, text: "待办：周五前补充 1.8.0 快捷键冲突检查与 Kokoro 多音色切换说明。" },
];

export const APP_AWARE_PROFILES = [
  {
    app: "VS Code / Cursor",
    rule: "自动加载 Rust/TS 技术词典 + 语音提问默认附带当前代码窗",
    sensitivity: "balanced" as const,
  },
  {
    app: "腾讯会议 / Zoom",
    rule: "自动挂起唤醒防误触 + 悬浮球提示一键开启「双路实时转录」",
    sensitivity: "strict" as const,
  },
  {
    app: "全屏视频 / 游戏",
    rule: "自动切至静默隐身并禁用语音弹窗与提示音",
    sensitivity: "strict" as const,
  },
] as const;

export const KOKORO_SPEAKERS = [
  { id: "zf_xiaobei", label: "小北 · 清亮女声" },
  { id: "zf_xiaoni", label: "小妮 · 柔和女声" },
  { id: "zm_yunjian", label: "云健 · 沉稳男声" },
  { id: "zm_yunxi", label: "云希 · 自然男声" },
  { id: "af_heart", label: "Heart · 英文自然" },
] as const;

export const TTS_SPEEDS = [0.85, 1.0, 1.15, 1.3] as const;

export const MIC_DEVICES = [
  "系统默认麦克风 (Realtek Audio)",
  "笔记本内置阵列麦克风",
  "USB 桌面电容麦 (Shure MV7)",
  "蓝牙耳机免提 (AirPods Hands-Free)",
] as const;

export const DEFAULT_LEXICON_RULES = [
  "闪念 => Glimpse",
  "鲁斯特 => Rust",
  "塔里 => Tauri",
  "考扣 => Kokoro",
  "森斯 => SenseVoice",
].join("\n");

export type IslandCardState =
  | { kind: "followup"; title: string; body?: string; meta?: string }
  | { kind: "barge-in"; title: string; body?: string; meta?: string }
  | { kind: "reply-card"; title: string; body?: string; meta?: string }
  | { kind: "receipt"; title: string; body?: string; meta?: string }
  | { kind: "retry"; title: string; body?: string; meta?: string }
  | { kind: "focus-done"; title: string; body?: string; meta?: string }
  | { kind: "hot-swap"; title: string; body?: string; meta?: string }
  | { kind: "rewrite"; title: string; appName: string; before: string; after: string; meta?: string }
  | { kind: "agent-approval"; title: string; file: string; diff: string[]; meta?: string };

export interface V180DemoState {
  followUpSecs: number;
  followUpLeft: number;
  bargeInEnabled: boolean;
  bargeInSpeaking: boolean;
  silentSubtitle: boolean;
  screenVisionAuto: boolean;
  sentenceStreamingTts: boolean;
  ttsSpeed: number;
  kokoroSpeaker: string;
  lexiconRules: string;
  fillerCleanup: boolean;
  micDevice: string;
  orbAnchor: "bottom-left" | "bottom-right" | "mid-left";
  voiceHotkeys: {
    ptt: string;
    rewrite: string;
    duplex: string;
    transcript: string;
  };
  duplexActive: boolean;
  duplexPhase: "listening" | "speaking" | "interrupted";
  duplexTurns: number;
  transcriptOpen: boolean;
  activeAppProfile: string;
  islandCard: IslandCardState | null;
  clipboardBanner: { kind: string; label: string; preview: string; prompt: string } | null;
  mruActions: string[];
}

const V180_STORAGE_KEY = "glimpse.v180.demo";

const DEFAULT_V180_STATE: V180DemoState = {
  followUpSecs: 6,
  followUpLeft: 0,
  bargeInEnabled: true,
  bargeInSpeaking: false,
  silentSubtitle: false,
  screenVisionAuto: true,
  sentenceStreamingTts: true,
  ttsSpeed: 1.0,
  kokoroSpeaker: "zf_xiaobei",
  lexiconRules: DEFAULT_LEXICON_RULES,
  fillerCleanup: true,
  micDevice: MIC_DEVICES[0],
  orbAnchor: "bottom-left",
  voiceHotkeys: {
    ptt: "Alt+V",
    rewrite: "Alt+D",
    duplex: "Alt+C",
    transcript: "Alt+M",
  },
  duplexActive: false,
  duplexPhase: "listening",
  duplexTurns: 0,
  transcriptOpen: false,
  activeAppProfile: APP_AWARE_PROFILES[0].app,
  islandCard: null,
  clipboardBanner: null,
  mruActions: ["act-voice-wake", "act-focus", "act-new"],
};

function loadV180Initial(): V180DemoState {
  if (typeof window === "undefined") return { ...DEFAULT_V180_STATE };
  try {
    const raw = window.localStorage.getItem(V180_STORAGE_KEY);
    if (!raw) return { ...DEFAULT_V180_STATE };
    const parsed = JSON.parse(raw) as Partial<V180DemoState>;
    return {
      ...DEFAULT_V180_STATE,
      ...parsed,
      islandCard: null,
      followUpLeft: 0,
      bargeInSpeaking: false,
      duplexActive: false,
      duplexPhase: "listening",
      duplexTurns: 0,
      transcriptOpen: false,
      clipboardBanner: null,
      mruActions:
        Array.isArray(parsed.mruActions) && parsed.mruActions.length > 0
          ? parsed.mruActions
          : [...DEFAULT_V180_STATE.mruActions],
    };
  } catch {
    return { ...DEFAULT_V180_STATE };
  }
}

let v180State: V180DemoState = loadV180Initial();
const v180Listeners = new Set<() => void>();

export function getV180State(): V180DemoState {
  return v180State;
}

export function patchV180State(patch: Partial<V180DemoState>): V180DemoState {
  v180State = { ...v180State, ...patch };
  if (typeof window !== "undefined") {
    try {
      const {
        islandCard: _ic,
        followUpLeft: _fl,
        bargeInSpeaking: _bi,
        duplexActive: _da,
        duplexPhase: _dp,
        duplexTurns: _dt,
        transcriptOpen: _to,
        clipboardBanner: _cb,
        ...persisted
      } = v180State;
      window.localStorage.setItem(V180_STORAGE_KEY, JSON.stringify(persisted));
    } catch {
      // Ignore storage quota errors in browser preview.
    }
  }
  v180Listeners.forEach((fn) => fn());
  return v180State;
}

export function subscribeV180State(cb: () => void): () => void {
  v180Listeners.add(cb);
  return () => v180Listeners.delete(cb);
}
