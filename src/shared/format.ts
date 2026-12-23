/** Token counts are shown in millions everywhere: `0.00359M`, `1.25M`, `12.5M`. */
export function formatM(n: number): string {
  const m = n / 1_000_000;
  if (m === 0) return "0M";
  return `${m >= 10 ? Number(m.toFixed(1)) : m >= 1 ? Number(m.toFixed(2)) : Number(m.toPrecision(3))}M`;
}

/** When something happened: `刚刚`, `12 分钟前`, `今天 09:30`, `昨天 18:05`, `12/03 10:00`. */
export function formatWhen(unixSecs: number): string {
  const d = new Date(unixSecs * 1000);
  const diffMin = Math.floor((Date.now() - d.getTime()) / 60000);
  if (diffMin < 1) return "刚刚";
  if (diffMin < 60) return `${diffMin} 分钟前`;
  const now = new Date();
  const hm = d.toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" });
  if (d.toDateString() === now.toDateString()) return `今天 ${hm}`;
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (d.toDateString() === yesterday.toDateString()) return `昨天 ${hm}`;
  return `${d.toLocaleDateString("zh-CN", { month: "2-digit", day: "2-digit" })} ${hm}`;
}

export function greeting(now: Date): string {
  const h = now.getHours();
  if (h < 5) return "夜深了";
  if (h < 11) return "早上好";
  if (h < 13) return "中午好";
  if (h < 18) return "下午好";
  return "晚上好";
}

/** A length of time in hours and minutes: `42 分`, `2 小时 44 分`. */
export function formatDuration(secs: number): string {
  const m = Math.round(secs / 60);
  if (m < 60) return `${m} 分`;
  return `${Math.floor(m / 60)} 小时${m % 60 ? ` ${m % 60} 分` : ""}`;
}

/** What a ledger entry was spent on (`storage::ledger::source`). */
export const SOURCE_LABEL: Record<string, string> = {
  chat: "对话",
  agent: "Agent",
  scan: "扫屏",
  voice: "语音",
  routine: "例行任务",
  computer_use: "操控模式",
  selection: "划词菜单",
  upkeep: "整理",
};
