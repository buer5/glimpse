import type { ReminderRepeat } from "./types";

export const REPEAT_LABEL: Record<ReminderRepeat, string> = {
  daily: "每天",
  workdays: "工作日",
  weekly: "每周",
  monthly: "每月",
};

export const REPEAT_CYCLE: (ReminderRepeat | null)[] = [null, "daily", "workdays", "weekly", "monthly"];

export type ParsedQuickEntry =
  | { kind: "habit"; title: string; hint: string }
  | { kind: "countdown"; title: string; targetDate: string; hint: string }
  | { kind: "reminder"; when: string; text: string; repeat?: ReminderRepeat | null; hint: string }
  | { kind: "note"; content: string; hint: null };

export function todayKey(now = new Date()): string {
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, "0");
  const d = String(now.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

export function addDaysKey(offset: number, now = new Date()): string {
  const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() + offset);
  return todayKey(d);
}

export function daysUntil(targetDate: string, now = new Date()): number {
  const [y, m, d] = targetDate.split("-").map(Number);
  if (!y || !m || !d) return 0;
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const target = new Date(y, m - 1, d).getTime();
  return Math.round((target - today) / 86400000);
}

export function formatDaysLeft(days: number): string {
  if (days === 0) return "今天";
  if (days === 1) return "明天";
  if (days === 2) return "后天";
  if (days > 2) return `${days} 天后`;
  return `已过 ${Math.abs(days)} 天`;
}

export function shortMonthDay(targetDate: string): string {
  const parts = targetDate.split("-");
  return parts.length === 3 ? `${parts[1]}-${parts[2]}` : targetDate;
}

/** Picks the next reasonable daytime slot so evening notes never schedule a past hour. */
export function smartReminderSlot(now = new Date()): { when: string; label: string } {
  const h = now.getHours();
  if (h < 13) return { when: "14:00", label: "今天 14:00" };
  if (h < 18) return { when: "19:00", label: "今天 19:00" };
  if (h < 21) return { when: "21:30", label: "今天 21:30" };
  return { when: "明天 09:30", label: "明天 09:30" };
}

const WEEKDAY_MAP: Record<string, number> = {
  一: 1,
  二: 2,
  三: 3,
  四: 4,
  五: 5,
  六: 6,
  日: 0,
  天: 0,
};

function resolveDateToken(token: string, now: Date): string | null {
  let m = token.match(/^(\d{4})-(\d{1,2})-(\d{1,2})$/);
  if (m) {
    return `${m[1]}-${m[2].padStart(2, "0")}-${m[3].padStart(2, "0")}`;
  }
  m = token.match(/^(\d{1,2})月(\d{1,2})[日号]?$/);
  if (m) {
    const month = Number(m[1]);
    const day = Number(m[2]);
    if (month < 1 || month > 12 || day < 1 || day > 31) return null;
    const year = now.getFullYear();
    let cand = new Date(year, month - 1, day);
    const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
    if (cand.getTime() < today.getTime()) {
      cand = new Date(year + 1, month - 1, day);
    }
    return todayKey(cand);
  }
  m = token.match(/^(本周|下周|周|星期)([一二三四五六日天])$/);
  if (m) {
    const targetDow = WEEKDAY_MAP[m[2]];
    const currDow = now.getDay();
    let diff = (targetDow - currDow + 7) % 7;
    if (m[1] === "下周") {
      diff = diff === 0 ? 7 : diff + (targetDow <= currDow ? 0 : 7);
    } else if (diff === 0) {
      diff = 7;
    }
    return addDaysKey(diff, now);
  }
  m = token.match(/^(\d{1,3})\s*天后$/);
  if (m) {
    return addDaysKey(Number(m[1]), now);
  }
  return null;
}

function normalizeHourMinute(
  dayWord: string | undefined,
  rawHour: string,
  rawMin: string | undefined,
  now: Date
): { when: string; display: string } | null {
  let h = Number(rawHour);
  if (Number.isNaN(h) || h > 23) return null;
  if ((dayWord === "今晚" || dayWord === "晚上" || dayWord === "下午") && h < 12) h += 12;
  const min = rawMin === "半" ? 30 : rawMin ? Number(rawMin) : 0;
  if (Number.isNaN(min) || min > 59) return null;
  const hm = `${String(h).padStart(2, "0")}:${String(min).padStart(2, "0")}`;
  if (dayWord === "明早" || dayWord === "明天" || dayWord === "明日") {
    return { when: `明天 ${hm}`, display: `明天 ${hm}` };
  }
  if (dayWord === "后天") {
    return { when: `后天 ${hm}`, display: `后天 ${hm}` };
  }
  if (dayWord === "今晚" || dayWord === "今天" || dayWord === "下午" || dayWord === "晚上") {
    const cand = new Date(now.getFullYear(), now.getMonth(), now.getDate(), h, min);
    if (cand.getTime() <= now.getTime()) {
      return { when: `明天 ${hm}`, display: `明天 ${hm}` };
    }
    return { when: hm, display: `今天 ${hm}` };
  }
  const cand = new Date(now.getFullYear(), now.getMonth(), now.getDate(), h, min);
  if (cand.getTime() <= now.getTime()) {
    return { when: `明天 ${hm}`, display: `明天 ${hm}` };
  }
  return { when: hm, display: `今天 ${hm}` };
}

export function extractReminderRepeat(raw: string): { repeat: ReminderRepeat | null; rest: string } {
  const s = raw.trim();
  const patterns: [RegExp, ReminderRepeat][] = [
    [/^(?:每个?工作日|工作日|周一[至到]周五)\s*(.+)$/, "workdays"],
    [/^(?:每天|每日)\s*(.+)$/, "daily"],
    [/^(?:每周[一二三四五六日天]?|每星期[一二三四五六日天]?)\s*(.+)$/, "weekly"],
    [/^(?:每月)\s*(.+)$/, "monthly"],
  ];
  for (const [re, repeat] of patterns) {
    const m = s.match(re);
    if (m && m[1]?.trim()) {
      return { repeat, rest: m[1].trim() };
    }
  }
  return { repeat: null, rest: s };
}

/** Normalizes loose model/user time expressions into `reminders::parse_when`-compatible strings. */
export function normalizeReminderWhen(raw: string, now = new Date()): string {
  const s = raw.trim().replace(/：/g, ":").replace(/\s+/g, " ");
  if (!s) return smartReminderSlot(now).when;
  if (/^半小时后?$/.test(s)) return "30m";
  if (/^(?:一个半|1个半|1\.5)小时后?$/.test(s)) return "90m";
  if (/^(?:明早|明天早上|明日早)$/.test(s)) return "明天 09:00";
  if (/^\+?\d+(?:\.\d+)?\s*(?:s|m|min|h|d|秒|分|分钟|小时|天)$/i.test(s)) {
    return s.replace(/分钟|分/, "m").replace(/小时|个小时/, "h").replace(/\s+/g, "");
  }
  if (/^(\d{4}-\d{2}-\d{2}\s+\d{1,2}:\d{2}|(今天|明天|后天)\s+\d{1,2}:\d{2}|\d{1,2}:\d{2})$/.test(s)) {
    if (s.startsWith("今天 ")) return s.slice(3).trim();
    return s;
  }
  const rel = s.match(/(\d+)\s*(分钟|分|小时|个小时|天)后?/);
  if (rel) {
    const unit = rel[2].includes("小时") ? "h" : rel[2] === "天" ? "d" : "m";
    return `${rel[1]}${unit}`;
  }
  const wdClock = s.match(/^(本周|下周|周|星期)([一二三四五六日天])\s*(上午|早上|中午|下午|晚上)?\s*(\d{1,2})\s*(?:[:点](\d{1,2}|半))?$/);
  if (wdClock) {
    const dateKey = resolveDateToken(`${wdClock[1]}${wdClock[2]}`, now);
    if (dateKey) {
      let h = Number(wdClock[4]);
      const period = wdClock[3] || "";
      if ((period === "下午" || period === "晚上") && h < 12) h += 12;
      if (period === "中午" && h < 11) h += 12;
      const min = wdClock[5] === "半" ? 30 : wdClock[5] ? Number(wdClock[5]) : 0;
      const hm = `${String(Math.min(23, h)).padStart(2, "0")}:${String(Math.min(59, min)).padStart(2, "0")}`;
      return `${dateKey} ${hm}`;
    }
  }
  const cn = s.match(/(今天|明天|明日|明早|明晚|后天|今晚)?\s*(上午|早上|中午|下午|晚上)?\s*(\d{1,2})\s*(?:[:点](\d{1,2}|半))?/);
  if (cn) {
    let h = Number(cn[3]);
    const period = cn[2] || (cn[1] === "今晚" || cn[1] === "明晚" ? "晚上" : "");
    if ((period === "下午" || period === "晚上") && h < 12) h += 12;
    if (period === "中午" && h < 11) h += 12;
    const min = cn[4] === "半" ? 30 : cn[4] ? Number(cn[4]) : 0;
    const hm = `${String(Math.min(23, h)).padStart(2, "0")}:${String(Math.min(59, min)).padStart(2, "0")}`;
    if (cn[1] === "明天" || cn[1] === "明日" || cn[1] === "明早" || cn[1] === "明晚") return `明天 ${hm}`;
    if (cn[1] === "后天") return `后天 ${hm}`;
    return hm;
  }
  return s;
}

export function parseQuickEntry(raw: string, now = new Date()): ParsedQuickEntry {
  const input = raw.trim();
  if (!input) return { kind: "note", content: "", hint: null };

  // 0. 周期提醒前缀（如「每天 09:30 站会」「工作日 18:00 提交日报」）
  const { repeat, rest: afterRepeat } = extractReminderRepeat(input);
  if (repeat) {
    const clockInRepeat = afterRepeat.match(
      /^(?:上午|早上|中午|下午|晚上)?\s*(\d{1,2})\s*(?:[:：点](\d{1,2}|半)?)\s*(?:提醒我?)?\s*(.+)$/
    );
    if (clockInRepeat) {
      const period = afterRepeat.match(/^(上午|早上|中午|下午|晚上)/)?.[1];
      const slot = normalizeHourMinute(period, clockInRepeat[1], clockInRepeat[2], now);
      const text = clockInRepeat[3].trim();
      if (slot && text) {
        return {
          kind: "reminder",
          when: slot.when,
          text,
          repeat,
          hint: `回车设为${REPEAT_LABEL[repeat]}提醒 · ${slot.display} ${text}`,
        };
      }
    }
  }

  // 1. 习惯：「每天…」「每日…」「坚持…」
  const habitMatch = input.match(/^(?:每天|每日|坚持)\s*(.+)$/);
  if (habitMatch) {
    const title = habitMatch[1].trim();
    if (title) {
      return { kind: "habit", title, hint: `回车记入习惯 · ${title}` };
    }
  }

  // 2. 相对时间提醒：「半小时后拿快递」「30分钟后拿快递」「2小时后提醒我开会」
  if (/^(?:提醒我\s*)?(?:半|一个半|1个半|1\.5)\s*小时后/.test(input)) {
    const text = input
      .replace(/^(?:提醒我\s*)?(?:半|一个半|1个半|1\.5)\s*小时后\s*(?:提醒我?)?\s*/, "")
      .trim();
    const when = input.includes("半小时") && !input.includes("一个半") && !input.includes("1个半") ? "30m" : "90m";
    if (text) {
      return {
        kind: "reminder",
        when,
        text,
        hint: `回车设为提醒 · ${when === "30m" ? "30 分钟后" : "90 分钟后"} ${text}`,
      };
    }
  }
  const relMatch = input.match(/^(?:提醒我\s*)?(\d{1,3})\s*(分钟|分|m|小时|h)后?\s*(?:提醒我?)?\s*(.+)$/i);
  if (relMatch) {
    const num = Number(relMatch[1]);
    const unit = relMatch[2].toLowerCase().startsWith("h") || relMatch[2].includes("小时") ? "h" : "m";
    const text = relMatch[3].trim();
    if (num > 0 && text) {
      const when = `${num}${unit}`;
      return {
        kind: "reminder",
        when,
        text,
        hint: `回车设为提醒 · ${num}${unit === "h" ? " 小时后" : " 分钟后"} ${text}`,
      };
    }
  }

  // 3. 明确钟点提醒：「明早9点带身份证」「18:30 开会」「提醒我今晚8点半吃药」「周五 17:00 对齐」
  const wdClockMatch = input.match(
    /^(?:提醒我\s*)?(本周|下周|周|星期)([一二三四五六日天])\s*(上午|早上|中午|下午|晚上)?\s*(\d{1,2})\s*(?:[:：点](\d{1,2}|半)?)\s*(?:提醒我?)?\s*(.+)$/
  );
  if (wdClockMatch) {
    const dateKey = resolveDateToken(`${wdClockMatch[1]}${wdClockMatch[2]}`, now);
    const text = wdClockMatch[6].trim();
    if (dateKey && text) {
      const slot = normalizeHourMinute(wdClockMatch[3], wdClockMatch[4], wdClockMatch[5], now);
      if (slot) {
        const hm = slot.when.split(" ").pop() ?? slot.when;
        return {
          kind: "reminder",
          when: `${dateKey} ${hm}`,
          text,
          hint: `回车设为提醒 · ${shortMonthDay(dateKey)} ${hm} ${text}`,
        };
      }
    }
  }

  const clockMatch = input.match(
    /^(?:提醒我\s*)?(今晚|明早|明晚|明天|明日|后天|今天|下午|晚上)?\s*(?:上午|早上|中午|下午|晚上)?\s*(\d{1,2})\s*(?:[:：点](\d{1,2}|半)?)\s*(?:提醒我?)?\s*(.+)$/
  );
  if (clockMatch) {
    const text = clockMatch[4].trim();
    const dayHint = clockMatch[1] === "明晚" ? "明天" : clockMatch[1];
    const hourShift = clockMatch[1] === "明晚" ? "晚上" : dayHint;
    const slot = normalizeHourMinute(hourShift, clockMatch[2], clockMatch[3], now);
    if (slot && text) {
      const when = clockMatch[1] === "明晚" ? `明天 ${slot.when.split(" ").pop()}` : slot.when;
      const display = clockMatch[1] === "明晚" ? `明天 ${slot.when.split(" ").pop()}` : slot.display;
      return {
        kind: "reminder",
        when,
        text,
        hint: `回车设为提醒 · ${display} ${text}`,
      };
    }
  }

  // 4. 含「提醒我」但只有日期（如「提醒我明天交房租」）或未写时间
  if (/提醒我/.test(input)) {
    const stripped = input.replace(/提醒我/g, "").trim() || input;
    if (/^(明天|明日|明早)/.test(stripped)) {
      const text = stripped.replace(/^(明天|明日|明早)\s*/, "").trim() || stripped;
      return {
        kind: "reminder",
        when: "明天 09:00",
        text,
        hint: `回车设为提醒 · 明天 09:00 ${text}`,
      };
    }
    if (/^后天/.test(stripped)) {
      const text = stripped.replace(/^后天\s*/, "").trim() || stripped;
      return {
        kind: "reminder",
        when: "后天 09:00",
        text,
        hint: `回车设为提醒 · 后天 09:00 ${text}`,
      };
    }
    const slot = smartReminderSlot(now);
    return {
      kind: "reminder",
      when: slot.when,
      text: stripped,
      hint: `回车设为提醒 · ${slot.label} ${stripped}`,
    };
  }

  // 5. 日期 → 倒数日（日期在前或在后均可）
  const datePattern = /(\d{4}-\d{1,2}-\d{1,2}|\d{1,2}月\d{1,2}[日号]?|(?:本周|下周|周|星期)[一二三四五六日天]|\d{1,3}\s*天后)/;
  const dm = input.match(datePattern);
  if (dm && dm.index !== undefined) {
    const targetDate = resolveDateToken(dm[1], now);
    if (targetDate) {
      const title = (input.slice(0, dm.index) + " " + input.slice(dm.index + dm[0].length))
        .replace(/\s+/g, " ")
        .trim();
      if (title) {
        const left = formatDaysLeft(daysUntil(targetDate, now));
        return {
          kind: "countdown",
          title,
          targetDate,
          hint: `回车记入日子 · ${shortMonthDay(targetDate)} ${title}（${left}）`,
        };
      }
    }
  }

  return { kind: "note", content: input, hint: null };
}
