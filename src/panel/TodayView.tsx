import { useCallback, useEffect, useState, type ReactNode } from "react";
import { api } from "../shared/ipc";
import { CheckIcon, CloseIcon, MapPinIcon, RefreshIcon, WeatherIcon } from "../shared/icons";
import { daysUntil, formatDaysLeft, todayKey } from "../shared/lifeParser";
import { compareOrder, eventLead, eventPlace, isAllDay, momentKey, useCalendarEvents } from "../shared/schedule";
import type { LifeOverview, ScheduleView, TodayBrief, TodayInsight, TodayWeather } from "../shared/types";
import { usePanelStore } from "./store";
import { useReminders } from "./tabs/RemindersView";

const WEEKDAY = ["星期日", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六"];
const LUNAR_DAY_TENS = ["初", "十", "廿", "三"];
const LUNAR_DIGITS = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九", "十"];
const SERIF = '"Source Serif 4", "Source Han Serif SC", "Noto Serif SC", "SimSun", serif';
/** Rows each list shows on the sheet; the rest is in its drawer. */
const SHEET_ROWS = 3;

type DrawerKind = "today" | "weather" | "news" | "history";

/** `十月廿一`, from the Chinese calendar the WebView's ICU provides. */
function lunarDate(d: Date): string | null {
  try {
    const parts = new Intl.DateTimeFormat("zh-CN-u-ca-chinese", { month: "long", day: "numeric" }).formatToParts(d);
    const get = (t: string) => parts.find((p) => p.type === t)?.value ?? "";
    const n = Number(get("day"));
    if (!n) return null;
    const day =
      n === 10 ? "初十" : n === 20 ? "二十" : n === 30 ? "三十" : `${LUNAR_DAY_TENS[Math.floor(n / 10)]}${LUNAR_DIGITS[n % 10]}`;
    return `${get("month")}${day}`;
  } catch {
    return null;
  }
}

function greeting(h: number): string {
  if (h < 5) return "夜深了";
  if (h < 11) return "早上好";
  if (h < 13) return "中午好";
  if (h < 18) return "下午好";
  return "晚上好";
}

const t0 = (n: number) => `${Math.round(n)}°`;
const isDayHour = (hm: string) => {
  const h = Number(hm.slice(0, 2));
  return h >= 6 && h < 18;
};

/** One block of the sheet: a hairline on top, a title row, then the content. */
function Section({ title, more, onMore, children }: { title: string; more?: string; onMore?: () => void; children: ReactNode }) {
  return (
    <section className="py-2.5 border-t border-[var(--border-hairline)]">
      <div className="h-[18px] mb-1 flex items-center justify-between gap-2">
        <h3 className="text-[11px] font-semibold tracking-wide text-[var(--text-secondary)]">{title}</h3>
        {more && onMore && (
          <button type="button" onClick={onMore} className="text-[11px] text-[var(--text-muted)] hover:text-[var(--accent)] cursor-pointer">
            {more}
          </button>
        )}
      </div>
      {children}
    </section>
  );
}

/** A list row with a fixed-width lead column, so every list lines up. `wrap` shows the whole text. */
function Row({
  lead,
  children,
  wrap = false,
  onClick,
  title,
  right,
}: {
  lead: ReactNode;
  children: ReactNode;
  wrap?: boolean;
  onClick?: () => void;
  title?: string;
  right?: ReactNode;
}) {
  return (
    <li
      className={`grid grid-cols-[40px_minmax(0,1fr)_auto] items-center gap-2 text-[12.5px] ${
        wrap ? "py-1.5 leading-relaxed items-start" : "h-6"
      }`}
    >
      <span className={`tabular-nums text-[11.5px] text-[var(--text-muted)] ${wrap ? "pt-[1px]" : ""}`}>{lead}</span>
      {onClick ? (
        <button
          type="button"
          onClick={onClick}
          title={title}
          className={`text-left hover:text-[var(--accent)] transition-colors cursor-pointer ${wrap ? "" : "truncate"}`}
        >
          {children}
        </button>
      ) : (
        <span className={wrap ? "" : "truncate"}>{children}</span>
      )}
      {right ? <div className="shrink-0">{right}</div> : <span />}
    </li>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0 py-1.5">
      <div className="text-[10.5px] text-[var(--text-muted)]">{label}</div>
      <div className="mt-0.5 text-[12.5px] tabular-nums truncate">{value}</div>
    </div>
  );
}

function HourStrip({ w, step }: { w: TodayWeather; step: number }) {
  const hours = w.hours.filter((_, i) => i % step === 0).slice(0, 6);
  return (
    <div className="grid grid-cols-6 rounded-[6px] bg-[var(--bg-subtle)] py-1.5">
      {hours.map((h, i) => (
        <div key={h.time} className="flex flex-col items-center gap-0.5">
          <span className="text-[10.5px] tabular-nums text-[var(--text-muted)]">{i === 0 ? "现在" : h.time}</span>
          <WeatherIcon code={h.code} day={isDayHour(h.time)} className="w-4 h-4 text-[var(--text-secondary)]" />
          <span className="text-[12px] tabular-nums">{t0(h.temp)}</span>
        </div>
      ))}
    </div>
  );
}

function Drawer({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
  return (
    <div className="absolute inset-0 z-10 flex flex-col justify-end">
      <button type="button" aria-label="收起" onClick={onClose} className="drawer-scrim flex-1 cursor-default" />
      <div className="today-drawer max-h-[78%] flex flex-col rounded-t-[10px] border-t border-[var(--border-hairline)]">
        <div className="h-11 shrink-0 pl-5 pr-2 flex items-center justify-between">
          <span className="text-[13px] font-semibold">{title}</span>
          <button type="button" title="收起" onClick={onClose} className="ui-icon-btn !w-8 !h-8">
            <CloseIcon className="w-4 h-4" />
          </button>
        </div>
        <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-5 pb-4">{children}</div>
      </div>
    </div>
  );
}

function WeatherDrawer({ w }: { w: TodayWeather }) {
  const stats: [string, string][] = [
    ["体感", t0(w.feels)],
    ["湿度", `${Math.round(w.humidity)}%`],
    ["风速", `${Math.round(w.wind)} km/h`],
    ["空气", w.aqi != null ? `${w.aqi_text} ${w.aqi}` : "—"],
    ["PM2.5", w.pm25 != null ? `${Math.round(w.pm25)}` : "—"],
    ["紫外线", w.uv_max != null ? `${Math.round(w.uv_max)}` : "—"],
    ["日出", w.sunrise ?? "—"],
    ["日落", w.sunset ?? "—"],
  ];
  return (
    <>
      <div className="grid grid-cols-4 gap-x-3">
        {stats.map(([l, v]) => (
          <Stat key={l} label={l} value={v} />
        ))}
      </div>
      <h4 className="mt-3 mb-1.5 text-[11px] font-semibold text-[var(--text-secondary)]">接下来 12 小时</h4>
      <HourStrip w={w} step={2} />
      <h4 className="mt-3 mb-1 text-[11px] font-semibold text-[var(--text-secondary)]">三天</h4>
      <ul>
        {w.days.map((d, i) => (
          <li key={d.date} className="h-7 grid grid-cols-[40px_16px_minmax(0,1fr)_auto_auto] items-center gap-2 text-[12.5px]">
            <span className="text-[11.5px] text-[var(--text-muted)]">{["今天", "明天", "后天"][i] ?? d.date.slice(5)}</span>
            <WeatherIcon code={d.code} className="w-3.5 h-3.5 text-[var(--text-secondary)]" />
            <span className="truncate">{d.text}</span>
            <span className="text-[11px] tabular-nums text-[var(--text-muted)]">{d.rain ? `降水 ${d.rain}%` : ""}</span>
            <span className="tabular-nums w-[64px] text-right">
              {t0(d.min)} / {t0(d.max)}
            </span>
          </li>
        ))}
      </ul>
    </>
  );
}

export function TodayView({
  onClose,
  onOpenSettings,
  onOpenLife,
  onOpenSchedule,
  onAskNews,
  onAskTodayPlan,
}: {
  onClose: () => void;
  onOpenSettings: () => void;
  onOpenLife?: () => void;
  onOpenSchedule?: (view: ScheduleView) => void;
  onAskNews?: (headline: string) => void;
  onAskTodayPlan?: (summary: string) => void;
}) {
  const { todayBriefCache, todayInsightCache, refreshTodayCache } = usePanelStore();
  const [brief, setBrief] = useState<TodayBrief | null>(todayBriefCache);
  const [insight, setInsight] = useState<TodayInsight | null>(todayInsightCache ?? todayBriefCache?.insight ?? null);
  const [insightBusy, setInsightBusy] = useState(false);
  const [loading, setLoading] = useState(false);
  const [drawer, setDrawer] = useState<DrawerKind | null>(null);
  const [now, setNow] = useState(() => new Date());
  const [life, setLife] = useState<LifeOverview | null>(null);
  const { list: reminders, refresh: refreshReminders } = useReminders();
  const today = todayKey(now);
  const events = useCalendarEvents(today, 1);

  useEffect(() => {
    if (todayBriefCache) setBrief(todayBriefCache);
  }, [todayBriefCache]);

  useEffect(() => {
    if (todayInsightCache) setInsight(todayInsightCache);
  }, [todayInsightCache]);

  const loadInsight = useCallback(async (force: boolean) => {
    const cfg = await api.getConfig().catch(() => null);
    if (!cfg?.has_api_key) return;
    setInsightBusy(true);
    try {
      setInsight(await api.todayInsight(force));
    } catch {
      // The rest of Today stands on its own; the refresh button asks again.
    } finally {
      setInsightBusy(false);
    }
  }, []);

  const load = useCallback(
    async (force: boolean) => {
      if (force || !todayBriefCache) setLoading(true);
      setNow(new Date());
      try {
        if (force) {
          await refreshTodayCache(true);
        } else if (!todayBriefCache) {
          const b = await api.todayBrief(false);
          setBrief(b);
          if (b.insight) setInsight(b.insight);
          else loadInsight(false);
        }
      } finally {
        setLoading(false);
      }
    },
    [loadInsight, refreshTodayCache, todayBriefCache]
  );

  useEffect(() => {
    load(false);
    const loadLife = () => api.getLifeOverview().then(setLife).catch(() => {});
    loadLife();
    const un = api.onLifeUpdated(loadLife);
    return () => {
      un.then((fn) => fn());
    };
  }, [load]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopImmediatePropagation();
      if (drawer) setDrawer(null);
      else onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onClose, drawer]);

  const lunar = lunarDate(now);
  const endOfDay = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime() / 1000;
  const todays = reminders.filter((r) => r.due_at < endOfDay);
  const hm = (ts: number) =>
    new Date(ts * 1000).toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit", hour12: false });
  const nearCountdown =
    life?.countdowns
      .map((c) => ({ ...c, days: daysUntil(c.target_date, now) }))
      .filter((c) => c.days >= 0)
      .sort((a, b) => a.days - b.days)[0] ?? null;
  const handleToggleHabit = useCallback(async (id: string) => {
    const habits = await api.toggleHabit(id);
    setLife((prev) => (prev ? { ...prev, habits } : prev));
  }, []);

  const handleCompleteReminder = useCallback(
    async (id: string) => {
      await api.completeReminder(id);
      refreshReminders();
    },
    [refreshReminders]
  );

  type PlanRow = {
    key: string;
    /** When it is on, for the order among things with a time. */
    at?: string;
    lead: string;
    text: string;
    onClick?: () => void;
    title?: string;
    right?: ReactNode;
  };

  const eventRows: PlanRow[] = events
    .filter((e) => isAllDay(e) || e.end > momentKey(now))
    .map((e) => ({
      key: `${e.id}@${e.start}`,
      at: isAllDay(e) ? "" : eventLead(e, today),
      lead: eventLead(e, today),
      text: [e.title, eventPlace(e)].filter(Boolean).join(" · "),
      onClick: onOpenSchedule && (() => onOpenSchedule("events")),
      title: "打开日程",
    }));

  const todoRows: PlanRow[] = (life?.notes ?? [])
    .filter((n) => !n.done && n.due_date && n.due_date <= today)
    .map((n) => ({
      key: n.id,
      at: n.due_date === today && n.due_time ? n.due_time : "~",
      lead: n.due_date! < today ? "过期" : n.due_time ?? "待办",
      text: n.content,
      onClick: onOpenLife,
      title: "打开随手记",
      right: (
        <button
          type="button"
          title="完成待办"
          onClick={() => void api.toggleLifeNote(n.id).then((notes) => setLife((prev) => (prev ? { ...prev, notes } : prev)))}
          className="w-5 h-5 rounded-[4px] flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--accent)] hover:bg-[var(--bg-subtle)] cursor-pointer"
        >
          <CheckIcon className="w-3 h-3" />
        </button>
      ),
    }));

  const reminderRows: PlanRow[] =
    todays.map((r) => ({
      key: r.id,
      at: hm(r.due_at),
      lead: hm(r.due_at),
      text: r.text,
      onClick: onOpenSchedule && (() => onOpenSchedule("reminders")),
      title: "打开提醒列表",
      right: (
        <button
          type="button"
          title={r.repeat ? "完成本次并顺延下一周期" : "完成提醒"}
          onClick={() => void handleCompleteReminder(r.id)}
          className="w-5 h-5 rounded-[4px] flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--accent)] hover:bg-[var(--bg-subtle)] cursor-pointer"
        >
          <CheckIcon className="w-3 h-3" />
        </button>
      ),
    }));

  const habitRows: PlanRow[] =
    (life?.habits ?? [])
      .slice()
      .sort((a, b) => Number(a.done_today) - Number(b.done_today))
      .map((h) => ({
        key: `habit-${h.id}`,
        lead: h.done_today ? "已打卡" : "习惯",
        text: h.title,
        onClick: () => void handleToggleHabit(h.id),
        title: h.done_today ? "点击撤销今日打卡" : "点击完成今日打卡",
        right: (
          <span className={`text-[10.5px] font-mono-num ${h.done_today ? "text-[var(--accent)]" : "text-[var(--text-muted)]"}`}>
            {h.streak > 0 ? `${h.streak}天` : ""}
          </span>
        ),
      }));

  const countdownRows: PlanRow[] = nearCountdown
    ? [
        {
          key: `cd-${nearCountdown.id}`,
          lead: formatDaysLeft(nearCountdown.days),
          text: nearCountdown.title,
          onClick: onOpenLife,
          title: "打开随手记管理日子",
        },
      ]
    : [];

  const tipRows: PlanRow[] = (insight?.tips ?? []).map((t) => ({
    key: t,
    lead: "建议",
    text: t,
    onClick: onOpenLife,
    title: "打开随手记",
  }));

  const due = [...eventRows, ...reminderRows, ...todoRows].sort((a, b) => compareOrder(a.at!, b.at!));
  const plan: PlanRow[] = [...due, ...countdownRows, ...habitRows, ...tipRows];
  // The sheet leads with what is due and keeps a line for a habit and the nearest day.
  const sheetPlan: PlanRow[] = [
    ...due.slice(0, 2),
    ...habitRows.slice(0, 1),
    ...countdownRows.slice(0, 1),
    ...due.slice(2),
    ...habitRows.slice(1),
    ...tipRows,
  ].slice(0, SHEET_ROWS);
  const openingLine =
    (now.getHours() >= 19 && life?.evening_summary?.line) || insight?.line || null;
  const news = brief?.news?.items ?? [];
  const history = brief?.history ?? [];
  const w = brief?.weather;
  const weatherMeta = w && [w.text, w.days[0] && `${t0(w.days[0].min)} / ${t0(w.days[0].max)}`, w.aqi_text && `空气${w.aqi_text}`].filter(Boolean).join(" · ");

  return (
    <div className="today-sheet absolute inset-0 z-20 flex flex-col">
      <header data-tauri-drag-region="deep" className="h-12 shrink-0 pl-5 pr-2 flex items-center justify-between gap-2 select-none">
        <span className="text-[13px] font-semibold tracking-tight">
          Today
        </span>
        <div className="flex items-center gap-0.5">
          <button type="button" title="刷新" disabled={loading} onClick={() => load(true)} className="ui-icon-btn !w-8 !h-8 disabled:opacity-50">
            <RefreshIcon className={`w-4 h-4 ${loading ? "animate-spin" : ""}`} />
          </button>
          <button type="button" title="关闭 (Esc)" onClick={onClose} className="ui-icon-btn !w-8 !h-8">
            <CloseIcon className="w-4 h-4" />
          </button>
        </div>
      </header>

      <div className="flex-1 min-h-0 flex flex-col px-5 pb-3 overflow-hidden">
        {/* Date on the left, the weather right now on the right. */}
        <div className="pb-3 flex items-end justify-between gap-3">
          <div className="min-w-0">
            <div className="text-[11.5px] text-[var(--text-muted)]">{greeting(now.getHours())}</div>
            <div className="mt-0.5 text-[22px] leading-tight font-semibold tracking-tight tabular-nums">
              {now.getMonth() + 1} 月 {now.getDate()} 日
            </div>
            <div className="mt-1 flex items-center gap-1 text-[11.5px] text-[var(--text-muted)] whitespace-nowrap">
              <span>{WEEKDAY[now.getDay()]}</span>
              {lunar && <span>· 农历{lunar}</span>}
              {brief?.place && (
                <button
                  type="button"
                  title="在设置里修改所在地"
                  onClick={onOpenSettings}
                  className="flex items-center gap-0.5 hover:text-[var(--text-primary)] cursor-pointer"
                >
                  · <MapPinIcon className="w-3 h-3" />
                  {brief.place.name}
                </button>
              )}
            </div>
          </div>
          {w && (
            <button type="button" title="天气详情" onClick={() => setDrawer("weather")} className="shrink-0 text-right cursor-pointer group">
              <div className="flex items-center justify-end gap-2">
                <WeatherIcon code={w.code} day={w.is_day} className="w-7 h-7 text-[var(--accent)]" />
                <span className="tabular-nums text-[28px] leading-none font-medium">{t0(w.temp)}</span>
              </div>
              <div className="mt-1.5 text-[11.5px] text-[var(--text-muted)] whitespace-nowrap group-hover:text-[var(--text-primary)]">{weatherMeta}</div>
            </button>
          )}
        </div>

        <p className="pb-3 text-[15px] leading-[1.7] line-clamp-2 min-h-[1.7em]" style={{ fontFamily: SERIF }}>
          {openingLine || (
            <span className="text-[12px] text-[var(--text-muted)]">{insightBusy ? "正在写今天的一句话…" : brief?.quote?.text ?? ""}</span>
          )}
        </p>

        <Section
          title="今天"
          more={plan.length > SHEET_ROWS ? `全部 ${plan.length} 项` : onOpenLife ? "随手记" : undefined}
          onMore={() => (plan.length > SHEET_ROWS ? setDrawer("today") : onOpenLife?.())}
        >
          {plan.length === 0 ? (
            <p className="h-6 flex items-center text-[12px] text-[var(--text-muted)]">还没有安排，在对话里说「下午三点开会」就能加</p>
          ) : (
            <ul>
              {sheetPlan.map((p) => (
                <Row key={p.key} lead={p.lead} onClick={p.onClick} title={p.title} right={p.right}>
                  {p.text}
                </Row>
              ))}
            </ul>
          )}
        </Section>

        <Section title="天气" more={w ? "详情" : undefined} onMore={() => setDrawer("weather")}>
          {w ? (
            <HourStrip w={w} step={2} />
          ) : (
            <p className="h-6 flex items-center text-[12px] text-[var(--text-muted)]">
              {brief ? brief.place_error ?? "天气暂时取不到，稍后点右上角刷新" : "正在获取…"}
            </p>
          )}
        </Section>

        {news.length > 0 && (
          <Section title="新闻" more={`全部 ${news.length} 条`} onMore={() => setDrawer("news")}>
            <ul>
              {news.slice(0, SHEET_ROWS).map((n, i) => (
                <Row
                  key={n}
                  lead={String(i + 1).padStart(2, "0")}
                  onClick={onAskNews ? () => onAskNews(n) : undefined}
                  title={onAskNews ? "点击在对话中联网解读" : undefined}
                >
                  {n}
                </Row>
              ))}
            </ul>
          </Section>
        )}

        {history.length > 0 && (
          <Section title="历史上的今天" more={`全部 ${history.length} 条`} onMore={() => setDrawer("history")}>
            <ul>
              <Row lead={history[0].year}>{history[0].title}</Row>
            </ul>
          </Section>
        )}

        {brief?.quote && openingLine && (
          <div className="mt-auto pt-2.5 border-t border-[var(--border-hairline)] text-[12px] text-[var(--text-secondary)] truncate" style={{ fontFamily: SERIF }} title={`${brief.quote.text} ${brief.quote.from}`}>
            {brief.quote.text}
            {brief.quote.from && <span className="text-[var(--text-muted)]"> · {brief.quote.from}</span>}
          </div>
        )}
      </div>

      {drawer === "today" && (
        <Drawer title="今天" onClose={() => setDrawer(null)}>
          <ul>
            {plan.map((p) => (
              <Row key={p.key} lead={p.lead} wrap onClick={p.onClick} title={p.title} right={p.right}>
                {p.text}
              </Row>
            ))}
          </ul>
          <div className="mt-3 flex items-center gap-4">
            {onAskTodayPlan && (
              <button
                type="button"
                onClick={() => {
                  const summary = plan.slice(0, 6).map((p) => `${p.lead} ${p.text}`).join("；");
                  onAskTodayPlan(summary || "帮我规划今天的节奏");
                }}
                className="text-[11.5px] text-[var(--accent)] hover:underline cursor-pointer"
              >
                让 Glimpse 帮我安排今天 →
              </button>
            )}
            {onOpenLife && (
              <button
                type="button"
                onClick={onOpenLife}
                className="text-[11.5px] text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
              >
                去随手记整理 →
              </button>
            )}
          </div>
        </Drawer>
      )}
      {drawer === "weather" && w && (
        <Drawer title={`天气 · ${brief?.place?.name ?? ""}`} onClose={() => setDrawer(null)}>
          <WeatherDrawer w={w} />
        </Drawer>
      )}
      {drawer === "news" && brief?.news && (
        <Drawer title="新闻" onClose={() => setDrawer(null)}>
          <ul>
            {news.map((n, i) => (
              <Row
                key={n}
                lead={String(i + 1).padStart(2, "0")}
                wrap
                onClick={onAskNews ? () => onAskNews(n) : undefined}
                title={onAskNews ? "点击在对话中联网解读" : undefined}
              >
                {n}
              </Row>
            ))}
          </ul>
          <div className="mt-2 text-[11px] text-[var(--text-muted)]">
            {brief.news.link ? (
              <a href={brief.news.link} target="_blank" rel="noreferrer" className="hover:text-[var(--accent)]">
                来源 · {brief.news.source}
              </a>
            ) : (
              `来源 · ${brief.news.source}`
            )}
          </div>
        </Drawer>
      )}
      {drawer === "history" && (
        <Drawer title="历史上的今天" onClose={() => setDrawer(null)}>
          <ul>
            {history.map((h) => (
              <Row key={`${h.year}-${h.title}`} lead={h.year} wrap>
                {h.link ? (
                  <a href={h.link} target="_blank" rel="noreferrer" className="hover:text-[var(--accent)]">
                    {h.title}
                  </a>
                ) : (
                  h.title
                )}
              </Row>
            ))}
          </ul>
        </Drawer>
      )}
    </div>
  );
}
