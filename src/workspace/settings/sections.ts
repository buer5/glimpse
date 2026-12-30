/** The parts of the settings, in the order they are listed. */
export const SETTINGS_SECTIONS = [
  { id: "model", label: "模型与计费", keywords: "model api key 模型 接口 本地 费用 上限 useapi" },
  { id: "privacy", label: "感知与隐私", keywords: "privacy scan 扫屏 黑名单 截图 记忆 对话保留 闲聊 主动提醒 打扰" },
  { id: "voice", label: "语音", keywords: "voice stt tts 语音 说话 朗读 唤醒词 麦克风" },
  { id: "agents", label: "Agents 与权限", keywords: "agent permission 权限 命令 工作区 操控 预算 skydive bots 主动 聊天" },
  { id: "calendar", label: "日历与同步", keywords: "calendar feed email 日历 订阅 邮件 同步 飞书 outlook" },
  { id: "notify", label: "通知", keywords: "notification toast 通知 提醒 提示音 声音 完成 勿扰" },
  { id: "selection", label: "划词菜单", keywords: "selection 划词 翻译 解释" },
  { id: "shortcuts", label: "快捷键", keywords: "shortcut hotkey 快捷键 热键" },
  { id: "general", label: "通用", keywords: "theme update beta backup 主题 深色 外观 更新 预览版 备份 开机启动 天气 城市 引导" },
] as const;

export type SettingsSection = (typeof SETTINGS_SECTIONS)[number]["id"];

/** Section names other windows still ask for. */
const ALIASES: Record<string, SettingsSection> = {
  connections: "calendar",
  permissions: "agents",
  lab: "general",
};

export function settingsSection(name: string): SettingsSection {
  return ALIASES[name] ?? SETTINGS_SECTIONS.find((s) => s.id === name)?.id ?? "model";
}
