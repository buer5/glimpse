import { useCallback, useEffect, useState, type ReactNode } from "react";
import { greeting } from "../../shared/format";
import { MapPinIcon, RefreshIcon, WeatherIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { daysUntil, formatDaysLeft, todayKey } from "../../shared/lifeParser";
import { Unfold } from "../../shared/panels";
import { useReminders } from "../../shared/planner/reminders";
import { compareOrder, eventLead, eventPlace, isAllDay, momentKey, useCalendarEvents, WEEKDAY } from "../../shared/schedule";
import type { LifeOverview, ScheduleView, TodayBrief, TodayInsight, TodayWeather } from "../../shared/types";
import { Checkbox, IconButton } from "../../shared/ui";
import { PageHead } from "../shell/Header";
import { usePanelStore } from "../store";

const LUNAR_DAY_TENS = ["初", "十", "廿", "三"];
const LUNAR_DIGITS = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九", "十"];
const SERIF = '"Source Serif 4", "Source Han Serif SC", "Noto Serif SC", "SimSun", serif';
/** Lines a part shows before it is opened. */
const SHOWN = 3;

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

const degrees = (n: number) => `${Math.round(n)}°`;
const isDayHour = (hm: string) => {
  const h = Number(hm.slice(0, 2));
  return h >= 6 && h < 18;
};

/** Every other hour of the next twelve. */
function Hours({ w }: { w: TodayWeather }) {
  return (
    <div className="today-hours">
      {w.hours
        .filter((_, i) => i % 2 === 0)
        .slice(0, 6)
        .map((h, i) => (
          <div key={h.time} className="flex flex-col items-center gap-[2px]">
            <span className="text-caption tabular-nums text-[var(--text-muted)]">{i === 0 ? "现在" : h.time}</span>
            <WeatherIcon code={h.code} day={isDayHour(h.time)} className="w-4 h-4 text-[var(--text-secondary)]" />
            <span className="tabular-nums">{degrees(h.temp)}</span>
          </div>
        ))}
    </div>
  );
}

/** How it feels outside, and three days. */
function Outlook({ w }: { w: TodayWeather }) {
  const facts: [string, string | null][] = [
    ["体感", degrees(w.feels)],
    ["湿度", `${Math.round(w.humidity)}%`],
    ["风速", `${Math.round(w.wind)} km/h`],
    ["空气", w.aqi != null ? `${w.aqi_text} ${w.aqi}` : null],
    ["PM2.5", w.pm25 != null ? `${Math.round(w.pm25)}` : null],
    ["紫外线", w.uv_max != null ? `${Math.round(w.uv_max)}` : null],
    ["日出", w.sunrise],
    ["日落", w.sunset],
  ];
  return (
    <div className="pt-2 pb-1 space-y-2">
      <dl className="grid grid-cols-4 gap-x-3 gap-y-1.5">
        {facts.map(([name, value]) => (
          <div key={name} className="min-w-0">
            <dt className="text-caption text-[var(--text-muted)]">{name}</dt>
            <dd className="tabular-nums truncate">{value ?? "没有"}</dd>
          </div>
        ))}
      </dl>
      <ul>
        {w.days.map((d, i) => (
          <li key={d.date} className="h-[26px] grid grid-cols-[40px_16px_minmax(0,1fr)_auto_64px] items-center gap-[8px]">
            <span className="text-ui text-[var(--text-muted)]">{["今天", "明天", "后天"][i] ?? d.date.slice(5)}</span>
            <WeatherIcon code={d.code} className="w-4 h-4 text-[var(--text-secondary)]" />
            <span className="truncate">{d.text}</span>
            <span className="text-ui tabular-nums text-[var(--text-muted)]">{d.rain ? `降水 ${d.rain}%` : ""}</span>
            <span className="tabular-nums text-right">
              {degrees(d.min)} / {degrees(d.max)}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** A line of the day: `lead` keeps the same width in every list. */
function Line({
  lead,
  title,
  whole,
  onClick,
  href,
  end,
  children,
}: {
  lead: string;
  title?: string;
  /** Goes on in a second line rather than being cut off. */
  whole: boolean;
  onClick?: () => void;
  href?: string | null;
  end?: ReactNode;
  children: string;
}) {
  const text = (
    <>
      <span className="shrink-0 min-w-[40px] text-ui leading-none tabular-nums whitespace-nowrap text-[var(--text-muted)]">{lead}</span>
      <span className={`min-w-0 flex-1 ${whole ? "" : "truncate"}`}>{children}</span>
    </>
  );
  const body = "min-w-0 flex-1 flex items-baseline gap-[8px] text-left after:absolute after:inset-0 after:rounded-[inherit]";
  return (
    <li className={`today-line ${onClick || href ? "ui-list-item" : ""}`}>
      {onClick ? (
        <button type="button" title={title} onClick={onClick} className={`${body} cursor-pointer`}>
          {text}
        </button>
      ) : href ? (
        <a href={href} target="_blank" rel="noreferrer" className={body}>
          {text}
        </a>
      ) : (
        <span className="min-w-0 flex-1 flex items-baseline gap-[8px]">{text}</span>
      )}
      {end && <span className="relative z-[1] shrink-0 h-[18px] flex items-center gap-[8px]">{end}</span>}
    </li>
  );
}

/** A part of the sheet, under a hairline of its own. */
function Part({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="today-part">
      <header>
        <h2>{title}</h2>
        {action}
      </header>
      {children}
    </section>
  );
}

/** Shows the rest of a part in the same place, or folds it away again. */
function More({ open, onClick, children }: { open: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" aria-expanded={open} onClick={onClick} className="ui-link">
      {open ? "收起" : children}
    </button>
  );
}

/** A part made of lines: a few of them, then all. */
function Lines<T>({
  title,
  items,
  unit = "条",
  first = SHOWN,
  foot,
  children,
}: {
  title: string;
  items: T[];
  unit?: string;
  first?: number;
  /** Comes with the rest. */
  foot?: ReactNode;
  children: (item: T, whole: boolean, index: number) => ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const more = items.length > first ? `全部 ${items.length} ${unit}` : foot && "更多";
  return (
    <Part
      title={title}
      action={
        more && (
          <More open={open} onClick={() => setOpen((v) => !v)}>
            {more}
          </More>
        )
      }
    >
      <ul>{items.slice(0, first).map((item, i) => children(item, open, i))}</ul>
      <Unfold open={open}>
        <ul>{items.slice(first).map((item, i) => children(item, true, first + i))}</ul>
        {foot && <div className="pt-1 pb-0.5 text-ui">{foot}</div>}
      </Unfold>
    </Part>
  );
}

interface Plan {
  key: string;
  /** When it is on, for the order among things with a time. */
  at?: string;
  lead: string;
  text: string;
  title?: string;
  onClick: () => void;
  end?: ReactNode;
}

/** The day on one sheet: what is due, the weather, the news, and what happened on this day. */
export function TodayPage({
  onClose,
  onOpenSettings,
  onOpenLife,
  onOpenSchedule,
  onAskNews,
  onAskTodayPlan,
}: {
  onClose: () => void;
  onOpenSettings: () => void;
  onOpenLife: () => void;
  onOpenSchedule: (view: ScheduleView) => void;
  onAskNews: (headline: string) => void;
  onAskTodayPlan: (summary: string) => void;
}) {
  const { todayBriefCache, todayInsightCache, refreshTodayCache } = usePanelStore();
  const [brief, setBrief] = useState<TodayBrief | null>(todayBriefCache);
  const [insight, setInsight] = useState<TodayInsight | null>(todayInsightCache ?? todayBriefCache?.insight ?? null);
  const [loading, setLoading] = useState(false);
  const [writing, setWriting] = useState(false);
  const [sky, setSky] = useState(false);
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

  const loadInsight = useCallback(async () => {
    const cfg = await api.getConfig().catch(() => null);
    if (!cfg?.has_api_key) return;
    setWriting(true);
    // The rest of the page stands on its own; the refresh button asks again.
    await api.todayInsight(false).then(setInsight).catch(() => {});
    setWriting(false);
  }, []);
  const load = useCallback(
    async (force: boolean) => {
      setNow(new Date());
      if (!force && todayBriefCache) return;
      setLoading(true);
      try {
        if (force) await refreshTodayCache(true);
        else {
          const b = await api.todayBrief(false);
          setBrief(b);
          if (b.insight) setInsight(b.insight);
          else void loadInsight();
        }
      } finally {
        setLoading(false);
      }
    },
    [loadInsight, refreshTodayCache, todayBriefCache]
  );
  useEffect(() => {
    void load(false);
    const loadLife = () => void api.getLifeOverview().then(setLife).catch(() => {});
    loadLife();
    const un = api.onLifeUpdated(loadLife);
    return () => {
      un.then((fn) => fn());
    };
  }, [load]);

  const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime() / 1000;
  const clock = (ts: number) => new Date(ts * 1000).toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit", hour12: false });

  const due: Plan[] = [
    ...events
      .filter((e) => isAllDay(e) || e.end > momentKey(now))
      .map((e) => ({
        key: `${e.id}@${e.start}`,
        at: isAllDay(e) ? "" : eventLead(e, today),
        lead: eventLead(e, today),
        text: [e.title, eventPlace(e)].filter(Boolean).join(" · "),
        title: "打开日程",
        onClick: () => onOpenSchedule("events"),
      })),
    ...reminders
      .filter((r) => r.due_at < midnight)
      .map((r) => ({
        key: r.id,
        at: clock(r.due_at),
        lead: clock(r.due_at),
        text: r.text,
        title: "打开提醒",
        onClick: () => onOpenSchedule("reminders"),
        end: (
          <Checkbox
            checked={false}
            label={r.repeat ? `完成本次，顺延到下一周期：${r.text}` : `完成：${r.text}`}
            onChange={() => void api.completeReminder(r.id).then(refreshReminders)}
          />
        ),
      })),
    ...(life?.notes ?? [])
      .filter((n) => !n.done && n.due_date && n.due_date <= today)
      .map((n) => ({
        key: n.id,
        at: n.due_date === today && n.due_time ? n.due_time : "~",
        lead: n.due_date! < today ? "过期" : (n.due_time ?? "待办"),
        text: n.content,
        title: "打开随手记",
        onClick: onOpenLife,
        end: (
          <Checkbox
            checked={false}
            label={`完成：${n.content}`}
            onChange={() => void api.toggleLifeNote(n.id).then((notes) => setLife((prev) => prev && { ...prev, notes }))}
          />
        ),
      })),
  ].sort((a, b) => compareOrder(a.at, b.at));
  const nearest = (life?.countdowns ?? [])
    .map((c) => ({ ...c, days: daysUntil(c.target_date, now) }))
    .filter((c) => c.days >= 0)
    .sort((a, b) => a.days - b.days)[0];
  const dates: Plan[] = nearest
    ? [{ key: nearest.id, lead: formatDaysLeft(nearest.days), text: nearest.title, title: "打开随手记", onClick: onOpenLife }]
    : [];
  const habits: Plan[] = [...(life?.habits ?? [])]
    .sort((a, b) => Number(a.done_today) - Number(b.done_today))
    .map((h) => {
      const tick = () => void api.toggleHabit(h.id).then((list) => setLife((prev) => prev && { ...prev, habits: list }));
      return {
        key: h.id,
        lead: "习惯",
        text: h.title,
        title: h.streak > 0 ? `连续 ${h.streak} 天` : undefined,
        onClick: tick,
        end: (
          <>
            {h.streak > 0 && <span className="text-caption tabular-nums text-[var(--text-muted)]">{h.streak} 天</span>}
            <Checkbox checked={h.done_today} label={`今天完成：${h.title}`} onChange={tick} />
          </>
        ),
      };
    });
  const tips: Plan[] = (insight?.tips ?? []).map((t) => ({ key: t, lead: "建议", text: t, title: "打开随手记", onClick: onOpenLife }));
  // What is due comes first, with a line kept for a habit and the nearest day.
  const plan = [...due.slice(0, 2), ...habits.slice(0, 1), ...dates, ...due.slice(2), ...habits.slice(1), ...tips];

  const lunar = lunarDate(now);
  const says = (now.getHours() >= 19 && life?.evening_summary?.line) || insight?.line || null;
  const w = brief?.weather;
  const news = brief?.news;
  const history = brief?.history ?? [];
  const missing = brief && [!news?.items.length && "新闻", !history.length && "历史上的今天"].filter(Boolean).join("和");
  const quote = brief?.quote;
  const saying = quote && (
    <>
      {quote.text}
      {quote.from && <span className="text-[var(--text-muted)]"> · {quote.from}</span>}
    </>
  );

  return (
    <div className="panel-sheet today">
      <PageHead
        title="Today"
        onBack={onClose}
        actions={
          <IconButton label="刷新天气和新闻" disabled={loading} onClick={() => void load(true)}>
            <RefreshIcon className={loading ? "animate-spin" : ""} />
          </IconButton>
        }
      />
      <div className="panel-page glass-scroll">
        <div className="flex items-end justify-between gap-4 pb-[8px]">
          <div className="min-w-0">
            <p className="text-ui text-[var(--text-muted)]">{greeting(now)}</p>
            <h2 className="mt-[2px] text-heading leading-tight font-semibold tracking-tight tabular-nums">
              {now.getMonth() + 1} 月 {now.getDate()} 日
            </h2>
            <p className="mt-[4px] flex items-center text-ui text-[var(--text-muted)] whitespace-nowrap">
              星期{WEEKDAY[now.getDay()]}
              {lunar && ` · 农历${lunar}`}
              {brief?.place && (
                <button
                  type="button"
                  title="在设置里换个地方"
                  onClick={onOpenSettings}
                  className="ui-link min-w-0 -my-[6px] py-[6px] flex items-center overflow-hidden"
                >
                  &nbsp;· <MapPinIcon className="w-3 h-3 mx-0.5 shrink-0" />
                  <span className="truncate">{brief.place.name}</span>
                </button>
              )}
            </p>
          </div>
          {w && (
            <button type="button" title="天气详情" aria-expanded={sky} onClick={() => setSky((v) => !v)} className="sky">
              <span className="flex items-center justify-end gap-[8px] text-display font-medium leading-none tabular-nums">
                <WeatherIcon code={w.code} day={w.is_day} className="w-[28px] h-[28px] text-[var(--accent)]" />
                {degrees(w.temp)}
              </span>
              <span className="block mt-[6px] text-ui text-[var(--text-muted)] whitespace-nowrap">
                {[w.text, w.days[0] && `${degrees(w.days[0].min)} / ${degrees(w.days[0].max)}`, w.aqi_text && `空气${w.aqi_text}`]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
            </button>
          )}
        </div>

        {(says || writing || quote || !brief) && (
          <p className="today-says" style={{ fontFamily: SERIF }}>
            {says ?? <span className="text-ui text-[var(--text-muted)]">{writing ? "正在写今天的一句话" : saying}</span>}
          </p>
        )}

        {plan.length === 0 ? (
          <Part title="今天">
            <p className="text-[var(--text-muted)]">还没有安排，在对话里说“下午三点开会”就能加</p>
          </Part>
        ) : (
          <Lines
            title="今天"
            items={plan}
            unit="项"
            foot={
              <span className="flex gap-4">
                <button
                  type="button"
                  data-tone="accent"
                  onClick={() => onAskTodayPlan(plan.slice(0, 6).map((p) => `${p.lead} ${p.text}`).join("；"))}
                  className="ui-link"
                >
                  让 Glimpse 排个先后
                </button>
                <button type="button" onClick={onOpenLife} className="ui-link">
                  去随手记整理
                </button>
              </span>
            }
          >
            {(p, whole) => (
              <Line key={p.key} lead={p.lead} title={p.title} whole={whole} onClick={p.onClick} end={p.end}>
                {p.text}
              </Line>
            )}
          </Lines>
        )}

        <Part
          title="天气"
          action={
            w ? (
              <More open={sky} onClick={() => setSky((v) => !v)}>
                详情
              </More>
            ) : (
              brief?.place_error && (
                <button type="button" onClick={onOpenSettings} className="ui-link">
                  去设置
                </button>
              )
            )
          }
        >
          {w ? (
            <>
              <Hours w={w} />
              <Unfold open={sky}>
                <Outlook w={w} />
              </Unfold>
            </>
          ) : (
            <p className="text-[var(--text-muted)]">
              {!brief ? "正在看天气和新闻" : (brief.place_error ?? "天气暂时取不到，过一会儿再刷新")}
            </p>
          )}
        </Part>

        {news && news.items.length > 0 && (
          <Lines
            title="新闻"
            items={news.items}
            foot={
              news.link ? (
                <a href={news.link} target="_blank" rel="noreferrer" className="ui-link">
                  来自 {news.source}
                </a>
              ) : (
                <span className="text-[var(--text-muted)]">来自 {news.source}</span>
              )
            }
          >
            {(n, whole, i) => (
              <Line key={n} lead={String(i + 1).padStart(2, "0")} title="问问来龙去脉" whole={whole} onClick={() => onAskNews(n)}>
                {n}
              </Line>
            )}
          </Lines>
        )}

        {history.length > 0 && (
          <Lines title="历史上的今天" items={history} first={1}>
            {(h, whole) => (
              <Line key={`${h.year}-${h.title}`} lead={h.year} whole={whole} href={h.link}>
                {h.title}
              </Line>
            )}
          </Lines>
        )}

        {missing && (
          <section className="today-part">
            <header>
              <p className="flex-1 text-ui text-[var(--text-muted)]">{missing}暂时取不到</p>
              <button type="button" disabled={loading} onClick={() => void load(true)} className="ui-link">
                {loading ? "正在取" : "再试一次"}
              </button>
            </header>
          </section>
        )}

        {quote && says && (
          <p className="today-quote" title={`${quote.text} ${quote.from}`.trim()} style={{ fontFamily: SERIF }}>
            {saying}
          </p>
        )}
      </div>
    </div>
  );
}
