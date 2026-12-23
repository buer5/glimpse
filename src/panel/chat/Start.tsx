import { useEffect, useState } from "react";
import { AssistantAvatar } from "../../shared/AgentCloud";
import { CheckIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { daysUntil, formatDaysLeft, todayKey } from "../../shared/lifeParser";
import { reminderTime, useReminders } from "../../shared/planner/reminders";
import { WEEKDAY, isAllDay, useCalendarEvents } from "../../shared/schedule";
import type { LifeOverview, PendingCard } from "../../shared/types";
import { usePanelStore } from "../store";

/** Things to ask about whatever is on the screen. */
const ASKS = [
  { label: "解释报错", prompt: "请结合当前屏幕内容，定位报错原因并给出修复步骤。" },
  { label: "总结这一页", prompt: "请提炼当前窗口的核心内容与关键要点。" },
  { label: "理出待办", prompt: "请根据当前上下文帮我梳理接下来的可执行待办。" },
];
const SHOWN = 3;
const SOON_DAYS = 7;

function greeting(): string {
  const h = new Date().getHours();
  if (h < 5) return "夜深了";
  if (h < 11) return "早上好";
  if (h < 13) return "中午好";
  if (h < 18) return "下午好";
  return "晚上好";
}

interface Line {
  key: string;
  lead: string;
  /** Waits for you. */
  calls?: boolean;
  text: string;
  /** Ticks something off rather than going somewhere. */
  ticks?: boolean;
  onClick: () => void;
}

/** What needs you today, the most pressing first. */
function useDay(): Line[] {
  const { setTab, openSession, openSchedule } = usePanelStore();
  const { list: reminders } = useReminders();
  const events = useCalendarEvents(todayKey(), 2);
  const [life, setLife] = useState<LifeOverview | null>(null);
  const [waiting, setWaiting] = useState<PendingCard[]>([]);
  useEffect(() => {
    const loadLife = () => void api.getLifeOverview().then(setLife).catch(() => {});
    const loadWaiting = () => void api.listPendingCards().then(setWaiting).catch(() => {});
    loadLife();
    loadWaiting();
    const un = [api.onLifeUpdated(loadLife), api.onSessionUpdated(loadWaiting)];
    return () => un.forEach((p) => void p.then((fn) => fn()));
  }, []);

  const care = life?.auto_care[0];
  const date = life?.countdowns
    .map((c) => ({ ...c, days: daysUntil(c.target_date) }))
    .filter((c) => c.days >= 0 && c.days <= SOON_DAYS)
    .sort((a, b) => a.days - b.days)[0];
  const habit = life?.habits.find((h) => !h.done_today);
  const next = [
    ...events
      .filter((e) => !isAllDay(e) && e.start_at * 1000 > Date.now())
      .map((e) => ({ key: `${e.id}@${e.start}`, at: e.start_at, text: e.title, view: "events" as const })),
    ...reminders.map((r) => ({ key: r.id, at: r.due_at, text: r.text, view: "reminders" as const })),
  ]
    .sort((a, b) => a.at - b.at)
    .slice(0, care ? 1 : 2);

  const lines: Line[] = [];
  if (waiting.length > 0) {
    const { session_id, card } = waiting[0];
    lines.push({
      key: "waiting",
      lead: waiting.length > 1 ? `等你同意 ${waiting.length}` : "等你同意",
      calls: true,
      text: card.summary,
      onClick: () => openSession(session_id),
    });
  }
  if (care) lines.push({ key: care.id, lead: "替你留心", calls: true, text: care.title, onClick: () => setTab("life") });
  for (const n of next) lines.push({ key: n.key, lead: reminderTime(n.at), text: n.text, onClick: () => openSchedule(n.view) });
  if (date) lines.push({ key: date.id, lead: formatDaysLeft(date.days), text: date.title, onClick: () => setTab("life") });
  if (habit) {
    lines.push({
      key: habit.id,
      lead: "今天还没",
      text: habit.title,
      ticks: true,
      onClick: () => void api.toggleHabit(habit.id).then((habits) => setLife((cur) => cur && { ...cur, habits })),
    });
  }
  return lines.slice(0, SHOWN);
}

/** Before the first message: the day at a glance, and what can be asked about the screen. */
export function Start() {
  const { snap, agentEnabled, todayBriefCache, setTodayOpen, setAttachScreen, sendMessage } = usePanelStore();
  const day = useDay();
  const now = new Date();
  const weather = todayBriefCache?.weather;
  return (
    <div className="flex-1 min-h-0 overflow-y-auto glass-scroll">
      <div className="chat-column min-h-full flex flex-col pt-6">
        <AssistantAvatar size={40} agent={agentEnabled ? "idle" : null} />
        <h1 className="mt-4 text-display font-semibold tracking-tight">{greeting()}</h1>
        <button type="button" title="看今天的天气、安排和新闻" onClick={() => setTodayOpen(true)} className="ui-link mt-0.5 self-start !text-[var(--text-muted)]">
          {now.getMonth() + 1}月{now.getDate()}日 周{WEEKDAY[now.getDay()]}
          {weather && ` · ${weather.text} ${Math.round(weather.temp)}°`}
        </button>

        {day.length > 0 && (
          <div className="ui-panel ui-panel-rows mt-7 -mx-[20px]">
            {day.map((l) => (
              <button
                key={l.key}
                type="button"
                role={l.ticks ? "checkbox" : undefined}
                aria-checked={l.ticks ? false : undefined}
                title={l.text}
                onClick={l.onClick}
                className="day-line"
              >
                <span data-calls={l.calls} className="day-lead">
                  {l.lead}
                </span>
                <span className="min-w-0 flex-1 truncate">{l.text}</span>
                {l.ticks && (
                  <span className="ui-check">
                    <CheckIcon strokeWidth={2.75} />
                  </span>
                )}
              </button>
            ))}
          </div>
        )}

        <div className="mt-auto -mx-[10px] pt-6 pb-1 flex flex-wrap">
          <button
            type="button"
            title="说说当前窗口有什么值得注意，Alt Shift G。截图用完就删"
            disabled={snap?.visual_state === "Scanning"}
            onClick={() => void api.triggerManualScan()}
            className="ui-chip"
          >
            看一眼屏幕
          </button>
          {ASKS.map((a) => (
            <button
              key={a.label}
              type="button"
              title={a.prompt}
              onClick={() => {
                setAttachScreen(true);
                void sendMessage(a.prompt, true);
              }}
              className="ui-chip"
            >
              {a.label}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
