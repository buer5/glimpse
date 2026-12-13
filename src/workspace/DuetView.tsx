import { useCallback, useEffect, useState, type ReactNode } from "react";
import { formatWhen } from "../shared/format";
import { useHost } from "../shared/host";
import { EditIcon, PlusIcon, TrashIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { ActivityPulse, Artifact, Bot, PendingCard, Routine, ScanDecision } from "../shared/types";
import { ArtifactsView } from "../panel/tabs/ArtifactsView";
import { RoutinesView } from "../panel/tabs/RoutinesView";
import { BOT_MODE_LABEL, BotForm, NEW_BOT } from "../panel/tabs/TeamSettings";

const DESKS = [
  { id: "routines", label: "例行任务" },
  { id: "made", label: "成品" },
  { id: "inbox", label: "待你确认" },
  { id: "pulse", label: "今日脉搏" },
] as const;
type DeskId = (typeof DESKS)[number]["id"];
/** A desk, a colleague by id, or a colleague being added. */
type Selection = { desk: DeskId } | { bot: string } | { newBot: true };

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

function botLine(b: Bot): string {
  return `${b.tier === "light" ? "轻量模型" : "深度模型"} · 权限上限 ${BOT_MODE_LABEL[b.mode]}`;
}

/** One colleague: who they are, what they answer for, and how to call on them. */
function BotDetail({ bot, onChanged }: { bot: Bot; onChanged: (deleted: boolean) => void }) {
  const [editing, setEditing] = useState(false);
  const [err, setErr] = useState("");
  useEffect(() => setEditing(false), [bot.id]);
  if (editing) {
    return (
      <div className="max-w-[560px]">
        <BotForm
          bot={bot}
          onDone={(saved) => {
            setEditing(false);
            if (saved) onChanged(false);
          }}
        />
      </div>
    );
  }
  return (
    <article className="max-w-[640px] space-y-5">
      <header className="flex items-start justify-between gap-4">
        <div className="min-w-0">
          <h2 className="text-[20px] font-semibold tracking-tight">
            <span className="font-mono-num">@{bot.handle}</span>
            <span className="ml-2 text-[var(--text-secondary)] font-normal">{bot.name}</span>
          </h2>
          <p className="mt-1 text-[12.5px] text-[var(--text-muted)]">
            {botLine(bot)}
            {bot.builtin ? " · 内置" : ""}
          </p>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          <button type="button" title="编辑" onClick={() => setEditing(true)} className="ui-icon-btn !w-8 !h-8">
            <EditIcon className="w-4 h-4" />
          </button>
          {!bot.builtin && (
            <button
              type="button"
              title="删除"
              data-tone="danger"
              onClick={() =>
                api
                  .deleteBot(bot.id)
                  .then(() => onChanged(true))
                  .catch((e) => setErr(String(e)))
              }
              className="ui-icon-btn !w-8 !h-8"
            >
              <TrashIcon className="w-4 h-4" />
            </button>
          )}
        </div>
      </header>
      <section className="space-y-1.5">
        <h3 className="text-[12px] text-[var(--text-muted)]">职责</h3>
        <p className="text-[13.5px] leading-[1.8] whitespace-pre-wrap">{bot.rules}</p>
      </section>
      <section className="space-y-1.5 border-t border-[var(--border-hairline)] pt-4">
        <h3 className="text-[12px] text-[var(--text-muted)]">怎么用</h3>
        <p className="text-[12.5px] leading-relaxed text-[var(--text-secondary)]">
          在 Agents 模式里以 <span className="font-mono-num">@{bot.handle}</span> 开头点名。回复最后一行写「@另一位 要做的事」会接着交给那位，最多接力 6 次；权限取同事上限和当前模式里更严的那个。
        </p>
      </section>
      {err && <p className="text-[12px] text-[var(--danger)]">{err}</p>}
    </article>
  );
}

function RosterButton({ active, onClick, title, meta }: { active: boolean; onClick: () => void; title: ReactNode; meta: string }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`w-full px-2.5 py-1.5 rounded-md text-left cursor-pointer ${active ? "bg-[var(--bg-subtle)]" : "hover:bg-[var(--bg-subtle)]"}`}
    >
      <div className={`truncate text-[13px] ${active ? "font-medium" : ""}`}>{title}</div>
      <div className="text-[11.5px] text-[var(--text-muted)] truncate">{meta}</div>
    </button>
  );
}

const startOfToday = () => {
  const d = new Date();
  d.setHours(0, 0, 0, 0);
  return Math.floor(d.getTime() / 1000);
};

/** Better24*7: the colleagues and the work that runs around the clock, in one roster. */
export function DuetView() {
  const [sel, setSel] = useState<Selection>({ desk: "routines" });
  const [bots, setBots] = useState<Bot[]>([]);
  const [routines, setRoutines] = useState<Routine[]>([]);
  const [made, setMade] = useState<Artifact[]>([]);
  const [pending, setPending] = useState<PendingCard[]>([]);
  const load = useCallback(() => {
    api.listBots().then(setBots).catch(() => {});
    api.listRoutines().then(setRoutines).catch(() => {});
    api.listArtifacts().then(setMade).catch(() => {});
    api.listPendingCards().then(setPending).catch(() => {});
  }, []);
  useEffect(load, [load]);

  const running = routines.filter((r) => r.running).length;
  const madeToday = made.filter((a) => a.created_at >= startOfToday()).length;
  const deskMeta: Record<DeskId, string> = {
    routines: running ? `${running} 项进行中 · 共 ${routines.length} 项` : `${routines.length} 项`,
    made: `今天 ${madeToday} 件 · 共 ${made.length} 件`,
    inbox: pending.length ? `${pending.length} 件` : "没有",
    pulse: "前台应用与扫屏判断",
  };
  const bot = "bot" in sel ? bots.find((b) => b.id === sel.bot) : undefined;
  const desk = "desk" in sel ? sel.desk : null;
  const pick = (next: Selection) => {
    setSel(next);
    load();
  };

  return (
    <div className="h-full flex flex-col">
      <header className="h-14 shrink-0 px-6 flex items-center justify-between gap-4 border-b border-[var(--border-hairline)]">
        <h1 className="text-[16px] font-semibold tracking-tight">Better24*7</h1>
        <p className="text-[12.5px] text-[var(--text-secondary)]">
          <span className="font-mono-num tabular-nums">{running}</span> 项进行中 ·{" "}
          <span className="font-mono-num tabular-nums">{pending.length}</span> 件待你确认 · 今天完成{" "}
          <span className="font-mono-num tabular-nums">{madeToday}</span> 件
        </p>
      </header>
      <div className="flex-1 min-h-0 flex">
        <nav className="w-[248px] shrink-0 border-r border-[var(--border-hairline)] overflow-y-auto glass-scroll px-2 py-3 space-y-4">
          <section className="space-y-0.5">
            <h2 className="px-2.5 pb-1 text-[11px] text-[var(--text-muted)]">工作台</h2>
            {DESKS.map((d) => (
              <RosterButton key={d.id} active={desk === d.id} onClick={() => pick({ desk: d.id })} title={d.label} meta={deskMeta[d.id]} />
            ))}
          </section>
          <section className="space-y-0.5">
            <h2 className="pl-2.5 pb-1 flex items-center justify-between text-[11px] text-[var(--text-muted)]">
              同事
              <button type="button" title="添加同事" onClick={() => setSel({ newBot: true })} className="ui-icon-btn !w-6 !h-6">
                <PlusIcon className="w-3.5 h-3.5" />
              </button>
            </h2>
            {bots.map((b) => (
              <RosterButton
                key={b.id}
                active={bot?.id === b.id}
                onClick={() => setSel({ bot: b.id })}
                title={
                  <>
                    <span className="font-mono-num">@{b.handle}</span>
                    <span className="ml-1.5 text-[var(--text-secondary)]">{b.name}</span>
                  </>
                }
                meta={botLine(b)}
              />
            ))}
          </section>
        </nav>
        <main className="flex-1 min-w-0 overflow-y-auto glass-scroll px-8 py-6">
          {"newBot" in sel && (
            <div className="max-w-[560px] space-y-3">
              <h2 className="text-[16px] font-semibold tracking-tight">添加同事</h2>
              <BotForm
                bot={NEW_BOT}
                onDone={(saved) => {
                  if (!saved) {
                    setSel({ desk: "routines" });
                    return;
                  }
                  api.listBots().then((list) => {
                    const added = list.find((b) => !bots.some((o) => o.id === b.id));
                    setBots(list);
                    setSel(added ? { bot: added.id } : { desk: "routines" });
                  });
                }}
              />
            </div>
          )}
          {bot && (
            <BotDetail
              bot={bot}
              onChanged={(deleted) => {
                if (deleted) setSel({ desk: "routines" });
                load();
              }}
            />
          )}
          {desk === "routines" && (
            <div className="max-w-[640px]">
              <RoutinesView />
            </div>
          )}
          {desk === "made" && (
            <div className="max-w-[720px]">
              <ArtifactsView />
            </div>
          )}
          {desk === "inbox" && (
            <div className="max-w-[720px]">
              <Inbox />
            </div>
          )}
          {desk === "pulse" && <Pulse />}
        </main>
      </div>
    </div>
  );
}
