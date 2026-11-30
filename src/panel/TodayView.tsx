import { useCallback, useEffect, useState, type ReactNode } from "react";
import { api } from "../shared/ipc";
import { CloseIcon, MapPinIcon, RefreshIcon, WeatherIcon } from "../shared/icons";
import { daysUntil, formatDaysLeft } from "../shared/lifeParser";
import type { LifeOverview, TodayBrief, TodayInsight, TodayWeather } from "../shared/types";
import { usePanelStore } from "./store";
import { useReminders } from "./tabs/RemindersTab";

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
}: {
  lead: ReactNode;
  children: ReactNode;
  wrap?: boolean;
  onClick?: () => void;
  title?: string;
}) {
  return (
    <li
      className={`grid grid-cols-[40px_minmax(0,1fr)] gap-2 text-[12.5px] ${wrap ? "py-1.5 leading-relaxed" : "h-6 items-center"}`}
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
  onOpenReminders,
  onAskNews,
}: {
  onClose: () => void;
  onOpenSettings: () => void;
  onOpenLife?: () => void;
  onOpenReminders?: () => void;
  onAskNews?: (headline: string) => void;
}) {
  const { todayBriefCache, todayInsightCache, refreshTodayCache } = usePanelStore();
  const [brief, setBrief] = useState<TodayBrief | null>(todayBriefCache);
  const [insight, setInsight] = useState<TodayInsight | null>(todayInsightCache ?? todayBriefCache?.insight ?? null);
  const [insightBusy, setInsightBusy] = useState(false);
  const [loading, setLoading] = useState(false);
  const [drawer, setDrawer] = useState<DrawerKind | null>(null);
  const [now, setNow] = useState(() => new Date());
  const [life, setLife] = useState<LifeOverview | null>(null);
  const { list: reminders } = useReminders();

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
  const plan: { key: string; lead: string; text: string; onClick?: () => void; title?: string }[] = [
    ...todays.map((r) => ({
      key: r.id,
      lead: hm(r.due_at),
      text: r.text,
      onClick: onOpenReminders,
      title: "打开提醒列表",
    })),
    ...(nearCountdown
      ? [
          {
            key: `cd-${nearCountdown.id}`,
            lead: formatDaysLeft(nearCountdown.days),
            text: nearCountdown.title,
            onClick: onOpenLife,
            title: "打开随手记管理日子",
          },
        ]
      : []),
    ...(life && life.habits.length > 0
      ? [
          {
            key: "habits-progress",
            lead: "习惯",
            text: `已完成 ${life.habits.filter((h) => h.done_today).length}/${life.habits.length} 项`,
            onClick: onOpenLife,
            title: "打开习惯打卡",
          },
        ]
      : []),
    ...(insight?.tips ?? []).map((t) => ({
      key: t,
      lead: "建议",
      text: t,
      onClick: onOpenLife,
      title: "打开随手记",
    })),
  ];
  const openingLine =
    (now.getHours() >= 19 && life?.evening_summary?.line) || insight?.line || null;
  const news = brief?.news?.items ?? [];
  const history = brief?.history ?? [];
  const w = brief?.weather;
  const weatherMeta = w && [w.text, w.days[0] && `${t0(w.days[0].min)} / ${t0(w.days[0].max)}`, w.aqi_text && `空气${w.aqi_text}`].filter(Boolean).join(" · ");

  return (
    <div className="today-sheet absolute inset-0 z-20 flex flex-col">
      <header data-tauri-drag-region className="h-12 shrink-0 pl-5 pr-2 flex items-center justify-between gap-2 select-none">
        <span data-tauri-drag-region className="text-[13px] font-semibold tracking-tight">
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
            <p className="h-6 flex items-center text-[12px] text-[var(--text-muted)]">还没有安排，在对话里说「下午三点提醒我开会」就能加</p>
          ) : (
            <ul>
              {plan.slice(0, SHEET_ROWS).map((p) => (
                <Row key={p.key} lead={p.lead} onClick={p.onClick} title={p.title}>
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
              <Row key={p.key} lead={p.lead} wrap onClick={p.onClick} title={p.title}>
                {p.text}
              </Row>
            ))}
          </ul>
          {onOpenLife && (
            <button
              type="button"
              onClick={onOpenLife}
              className="mt-3 text-[11.5px] text-[var(--accent)] hover:underline cursor-pointer"
            >
              去随手记整理 →
            </button>
          )}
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
