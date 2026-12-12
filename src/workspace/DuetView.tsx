import { useEffect, useState } from "react";
import { formatWhen } from "../shared/format";
import { useHost } from "../shared/host";
import { api } from "../shared/ipc";
import type { ActivityPulse, PendingCard, ScanDecision } from "../shared/types";
import { ArtifactsView } from "../panel/tabs/ArtifactsView";
import { RoutinesView } from "../panel/tabs/RoutinesView";

const TABS = [
  { id: "routines", label: "例行任务" },
  { id: "made", label: "成品" },
  { id: "inbox", label: "待你确认" },
  { id: "pulse", label: "今日脉搏" },
] as const;
type TabId = (typeof TABS)[number]["id"];

const DECISION_LABEL: Record<ScanDecision["decision"], string> = {
  tip: "提醒",
  chat: "闲聊",
  silent: "安静",
  held: "想说但忍住了",
  privacy: "隐私内容，闭眼",
  error: "出错",
};

function duration(secs: number): string {
  const m = Math.round(secs / 60);
  return m >= 60 ? `${Math.floor(m / 60)} 小时${m % 60 ? ` ${m % 60} 分` : ""}` : `${m} 分`;
}

function Inbox() {
  const { openSession } = useHost();
  const [list, setList] = useState<PendingCard[] | null>(null);
  useEffect(() => {
    api.listPendingCards().then(setList).catch(() => setList([]));
  }, []);
  if (list === null) return null;
  if (list.length === 0) return <p className="text-[12.5px] text-[var(--text-muted)]">没有等你确认的事。</p>;
  return (
    <ul className="divide-y divide-[var(--border-hairline)] border-y border-[var(--border-hairline)]">
      {list.map((c) => (
        <li key={c.card.id}>
          <button type="button" onClick={() => openSession(c.session_id)} className="w-full py-2.5 text-left hover:bg-[var(--bg-subtle)] cursor-pointer">
            <div className="text-[13px]">{c.card.summary}</div>
            <div className="text-[11.5px] text-[var(--text-muted)]">
              {c.session_title} · <span className="font-mono-num">{formatWhen(c.written_at)}</span>
            </div>
          </button>
        </li>
      ))}
    </ul>
  );
}

function Pulse() {
  const [pulse, setPulse] = useState<ActivityPulse | null>(null);
  const [scans, setScans] = useState<ScanDecision[]>([]);
  useEffect(() => {
    const midnight = new Date();
    midnight.setHours(0, 0, 0, 0);
    const from = Math.floor(midnight.getTime() / 1000);
    api.activityPulse(from, Math.floor(Date.now() / 1000)).then(setPulse).catch(() => {});
    api.scanDecisions(30).then(setScans).catch(() => {});
  }, []);
  const top = pulse?.apps.slice(0, 8) ?? [];
  const max = Math.max(1, ...top.map((a) => a.secs));
  return (
    <div className="grid grid-cols-2 gap-10">
      <section className="space-y-2">
        <h2 className="text-[13px] font-medium">
          今天在电脑前 <span className="font-mono-num">{pulse ? duration(pulse.active_secs) : "—"}</span>
        </h2>
        {top.length === 0 ? (
          <p className="text-[12px] text-[var(--text-muted)]">还没有记录。只记前台应用名和时长，不截图。</p>
        ) : (
          <ul className="space-y-1.5">
            {top.map((a) => (
              <li key={a.app} className="text-[12.5px]">
                <div className="flex justify-between gap-2">
                  <span className="truncate">{a.app}</span>
                  <span className="font-mono-num text-[var(--text-muted)] shrink-0">{duration(a.secs)}</span>
                </div>
                <div className="mt-1 h-1 rounded-full bg-[var(--bg-subtle)]">
                  <div className="h-1 rounded-full bg-[var(--accent)]" style={{ width: `${(a.secs / max) * 100}%` }} />
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
      <section className="space-y-2">
        <h2 className="text-[13px] font-medium">最近的扫屏判断</h2>
        {scans.length === 0 ? (
          <p className="text-[12px] text-[var(--text-muted)]">还没有扫屏记录。</p>
        ) : (
          <ul className="divide-y divide-[var(--border-hairline)] border-y border-[var(--border-hairline)]">
            {scans.map((s) => (
              <li key={`${s.ts}-${s.app}`} className="py-1.5 text-[12.5px]">
                <div className="flex justify-between gap-2">
                  <span className="truncate">{s.app}</span>
                  <span className="text-[var(--text-muted)] shrink-0">
                    {DECISION_LABEL[s.decision]} · <span className="font-mono-num">{formatWhen(s.ts)}</span>
                  </span>
                </div>
                {s.note && <div className="text-[11.5px] text-[var(--text-muted)] truncate">{s.note}</div>}
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

/** Better24*7: routines, what they made, what waits for the user and today's pulse. */
export function DuetView() {
  const [tab, setTab] = useState<TabId>("routines");
  return (
    <div className="max-w-[1080px] mx-auto px-8 py-6 space-y-5">
      <header className="flex items-center gap-4">
        <h1 className="text-[18px] font-semibold tracking-tight">Better24*7</h1>
        <div className="flex rounded-md border border-[var(--border-hairline)] p-0.5">
          {TABS.map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => setTab(t.id)}
              className={`h-7 px-3 rounded text-[12.5px] cursor-pointer ${
                tab === t.id ? "bg-[var(--bg-subtle)] text-[var(--text-primary)] font-medium" : "text-[var(--text-secondary)]"
              }`}
            >
              {t.label}
            </button>
          ))}
        </div>
      </header>
      {tab === "routines" && (
        <div className="max-w-[640px]">
          <RoutinesView />
        </div>
      )}
      {tab === "made" && (
        <div className="max-w-[720px]">
          <ArtifactsView />
        </div>
      )}
      {tab === "inbox" && <Inbox />}
      {tab === "pulse" && <Pulse />}
    </div>
  );
}
