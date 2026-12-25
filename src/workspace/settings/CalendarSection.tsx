import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { formatWhen } from "../../shared/format";
import { RefreshIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { CalendarSettings, SyncAccountView, SyncProvider } from "../../shared/types";
import { IconButton, Segmented } from "../../shared/ui";
import { Choice, ConfirmDelete } from "../../shared/menu";
import { Field, Group, inUnit, Note, NumberField, Panel, Row, type Preset } from "./fields";

const ALERTS: readonly Preset[] = [{ value: -1, label: "不提醒" }, { value: 0, label: "准时" }, ...inUnit("分钟", [5, 10, 15, 30]), { value: 60, label: "1 小时" }];
const SYNCS: readonly Preset[] = [...inUnit("分钟", [5, 15, 30]), { value: 60, label: "1 小时" }, { value: 0, label: "不自动同步" }];

const PROVIDERS: readonly { id: SyncProvider; label: string }[] = [
  { id: "google", label: "Google" },
  { id: "outlook", label: "Outlook" },
  { id: "icloud", label: "iCloud" },
];

const STATUS: Record<string, string> = { ok: "已同步", offline: "没连上，会自动重试", error: "同步出错", syncing: "正在同步" };

/** The page where Apple makes the password that stands in for a sign-in. */
const APPLE_PASSWORDS = "https://account.apple.com/account/manage";
const SIGN_INS: readonly { id: SyncProvider; label: string }[] = [
  { id: "google", label: "用 Google 登录" },
  { id: "outlook", label: "用 Microsoft 登录" },
  { id: "icloud", label: "接入 iCloud" },
];

/** Signs in to a calendar account: one click and the browser, or a form where there is something to fill in. */
function Connect({ onConnected, onCancel }: { onConnected: () => Promise<void>; onCancel?: () => void }) {
  const [oneClick, setOneClick] = useState<SyncProvider[] | null>(null);
  const [asking, setAsking] = useState<SyncProvider | null>(null);
  const [waiting, setWaiting] = useState(false);
  const [error, setError] = useState("");
  const [form, setForm] = useState({ id: "", secret: "", url: "", label: "" });
  // A sign-in you gave up on must not speak up later.
  const turn = useRef(0);
  useEffect(() => {
    api.oneClickSignIns().then(setOneClick).catch(() => setOneClick([]));
    return () => {
      if (turn.current > 0) void api.cancelOAuthConnect();
    };
  }, []);
  const run = async (op: () => Promise<SyncAccountView>) => {
    const mine = ++turn.current;
    setWaiting(true);
    setError("");
    try {
      await op();
      if (mine === turn.current) await onConnected();
    } catch (err) {
      if (mine === turn.current) setError(String(err));
    } finally {
      if (mine === turn.current) setWaiting(false);
    }
  };
  const stop = () => {
    turn.current += 1;
    setWaiting(false);
    void api.cancelOAuthConnect();
  };
  const ask = (provider: SyncProvider | null) => {
    setAsking(provider);
    setForm({ id: "", secret: "", url: "", label: "" });
    setError("");
  };
  const pick = (provider: SyncProvider) => {
    if (provider === "icloud" || !oneClick?.includes(provider)) ask(provider);
    else void run(() => api.startOAuthConnect(provider));
  };

  if (!asking)
    return (
      <div className="ui-block space-y-3">
        <div className="grid grid-cols-3 gap-2">
          {SIGN_INS.map((p) => (
            <button key={p.id} type="button" disabled={waiting || !oneClick} onClick={() => pick(p.id)} className="ui-btn">
              {p.label}
            </button>
          ))}
        </div>
        <div className="flex items-center gap-1.5">
          <span role="status" className={`flex-1 text-ui ${error ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
            {error || (waiting ? "在浏览器里登录，完成后会自动回来" : "登录信息加密后只存在本机")}
          </span>
          {waiting ? (
            <button type="button" onClick={stop} className="ui-btn">
              取消登录
            </button>
          ) : (
            <>
              {oneClick && oneClick.length > 0 && (
                <button type="button" onClick={() => ask("google")} className="ui-link text-ui">
                  用自己注册的应用
                </button>
              )}
              {onCancel && (
                <button type="button" onClick={onCancel} className="ui-btn">
                  取消
                </button>
              )}
            </>
          )}
        </div>
      </div>
    );

  const icloud = asking === "icloud";
  const connect = (e: FormEvent) => {
    e.preventDefault();
    const [id, secret, url, label] = [form.id, form.secret, form.url, form.label].map((v) => v.trim());
    void run(() => (icloud ? api.connectIcloudAccount(id, secret, url || undefined, label || undefined) : api.startOAuthConnect(asking, id, secret || undefined, label || undefined)));
  };
  const input = (key: keyof typeof form, label: string, hint = "", secret = false) => (
    <Field label={label}>
      <input aria-label={label} type={secret ? "password" : "text"} spellCheck={false} value={form[key]} placeholder={hint} onChange={(e) => setForm((f) => ({ ...f, [key]: e.target.value }))} className="ui-input" />
    </Field>
  );
  return (
    <form onSubmit={connect} className="ui-block space-y-4">
      {!icloud && <Segmented fill label="哪家的应用" value={asking} options={PROVIDERS.filter((p) => p.id !== "icloud")} onChange={ask} />}
      <div className="grid grid-cols-2 gap-3">
        {icloud ? (
          <>
            {input("id", "Apple ID", "name@icloud.com")}
            {input("secret", "App 专用密码", "xxxx-xxxx-xxxx-xxxx", true)}
            {input("url", "CalDAV 地址", "留空就用 iCloud")}
          </>
        ) : (
          <>
            {input("id", "Client ID", asking === "google" ? "Google Cloud 里桌面应用的 OAuth 客户端" : "Microsoft Entra 里注册的应用")}
            {asking === "google" && input("secret", "Client Secret", "没有就留空", true)}
          </>
        )}
        {input("label", "叫什么", "可以不填")}
      </div>
      <div className="flex items-center gap-1.5">
        <span role="status" className={`flex-1 text-ui ${error ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
          {error || (waiting && !icloud ? "在浏览器里登录，完成后会自动回来" : "")}
          {icloud && !error && (
            <button type="button" onClick={() => void api.browserOpenExternal(APPLE_PASSWORDS)} className="ui-link">
              去 Apple 生成专用密码
            </button>
          )}
        </span>
        <button
          type="button"
          onClick={() => {
            if (waiting) stop();
            else ask(null);
          }}
          className="ui-btn"
        >
          {waiting ? "取消登录" : "返回"}
        </button>
        <button type="submit" disabled={waiting || !form.id.trim() || (icloud && !form.secret.trim())} className="ui-btn-primary">
          {waiting ? "正在连接" : icloud ? "连接" : "去浏览器登录"}
        </button>
      </div>
    </form>
  );
}

/** One account: how its last sync went, and which of its calendars and lists take part. */
function Account({ account: a, onChanged, onRemoved, onError }: { account: SyncAccountView; onChanged: (a: SyncAccountView) => void; onRemoved: () => void; onError: (e: unknown) => void }) {
  const [busy, setBusy] = useState(false);
  const run = (op: Promise<SyncAccountView>) => {
    setBusy(true);
    op.then(onChanged)
      .catch(onError)
      .finally(() => setBusy(false));
  };
  const syncing = busy || a.sync_status === "syncing";
  // With nothing chosen, the first calendar and the first list are synced.
  const chosen = (kind: "calendar" | "tasks") => {
    const all = a.collections.filter((c) => c.kind === kind).map((c) => c.id);
    const picked = kind === "calendar" ? a.selected_calendar_ids : a.selected_task_list_ids;
    return picked.length > 0 ? picked : all.slice(0, 1);
  };
  const toggle = (kind: "calendar" | "tasks", id: string) => {
    const now = chosen(kind);
    const next = now.includes(id) ? now.filter((x) => x !== id) : [...now, id];
    run(api.updateSyncSelections(a.id, kind === "calendar" ? next : a.selected_calendar_ids, kind === "tasks" ? next : a.selected_task_list_ids));
  };
  return (
    <>
      <Row
        title={a.label}
        tone={a.last_error ? "danger" : "muted"}
        state={
          a.last_error ||
          [PROVIDERS.find((p) => p.id === a.provider)?.label, syncing ? STATUS.syncing : (STATUS[a.sync_status] ?? "还没同步"), a.last_synced_at && formatWhen(a.last_synced_at)]
            .filter(Boolean)
            .join(" · ")
        }
      >
        <span className={`flex items-center gap-1 ${syncing ? "" : "on-point"}`}>
          <IconButton size="sm" label="现在同步" disabled={syncing} onClick={() => run(api.syncExternalAccount(a.id))}>
            <RefreshIcon className={syncing ? "animate-spin" : ""} />
          </IconButton>
          <ConfirmDelete
            size="sm"
            label={`断开 ${a.label}`}
            note="同步到这台电脑的日程和待办会清掉，账号里的不变"
            confirm="断开"
            onConfirm={() => void api.disconnectSyncAccount(a.id).then(onRemoved).catch(onError)}
          />
        </span>
      </Row>
      {(a.collections.length > 0 || a.vtodo_note) && (
        <div className="ui-block !pt-0">
          <div className="flex flex-wrap gap-1.5">
            {a.collections.map((c) => {
              const kind = c.kind === "tasks" ? "tasks" : "calendar";
              const on = chosen(kind).includes(c.id);
              return (
                <button key={c.id} type="button" aria-pressed={on} data-active={on} disabled={syncing} onClick={() => toggle(kind, c.id)} className="ui-pick">
                  {c.name}
                  {kind === "tasks" ? " · 待办" : c.read_only ? " · 只读" : ""}
                </button>
              );
            })}
          </div>
          {!a.vtodo_supported && a.vtodo_note && <p className="mt-2 text-ui text-[var(--warning)]">{a.vtodo_note}</p>}
        </div>
      )}
    </>
  );
}

/** The accounts that are synced, and where a new event or to-do goes when nothing was said. */
function useAccounts() {
  const [accounts, setAccounts] = useState<SyncAccountView[]>([]);
  const [targets, setTargets] = useState<[string, string]>(["local", "local"]);
  const [error, setError] = useState("");
  const fail = useCallback((e: unknown) => setError(String(e)), []);
  const load = useCallback(async () => {
    const [list, [calendar, todo]] = await Promise.all([api.listSyncAccounts(), api.getDefaultSyncTargets()]);
    setAccounts(list);
    setTargets([calendar || "local", todo || "local"]);
  }, []);
  useEffect(() => {
    const again = () => void load().catch(fail);
    again();
    const un = api.onCalendarUpdated(again);
    return () => {
      un.then((fn) => fn());
    };
  }, [load, fail]);
  const aim = (next: [string, string]) => {
    setTargets(next);
    void api.setDefaultSyncTargets(...next).then(([calendar, todo]) => setTargets([calendar, todo])).catch(fail);
  };
  return { accounts, setAccounts, targets, aim, error, setError, fail, load };
}

function Accounts({ sync: { accounts, setAccounts, error, setError, fail, load } }: { sync: ReturnType<typeof useAccounts> }) {
  const [connecting, setConnecting] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const syncAll = () => {
    setSyncing(true);
    setError("");
    api
      .syncAllExternalAccounts()
      .then(setAccounts)
      .catch(fail)
      .finally(() => setSyncing(false));
  };
  const broken = accounts.find((a) => a.last_error);
  const last = Math.max(0, ...accounts.map((a) => a.last_synced_at ?? 0));
  return (
    <Group
      title="同步的账号"
      value={error || (broken ? `${broken.label} 没同步上` : [accounts.map((a) => a.label).join("、") || "还没有接入", last > 0 && `${formatWhen(last)}同步`].filter(Boolean).join(" · "))}
      tone={error || broken ? "danger" : "muted"}
      actions={
        accounts.length > 0 &&
        !connecting && (
          <>
            {accounts.length > 1 && (
              <button type="button" disabled={syncing} onClick={syncAll} className="ui-link text-ui">
                {syncing ? "正在同步" : "全部同步"}
              </button>
            )}
            <button type="button" onClick={() => setConnecting(true)} className="ui-link text-ui">
              再接入一个
            </button>
          </>
        )
      }
    >
      {accounts.map((a) => (
        <Account
          key={a.id}
          account={a}
          onChanged={(next) => {
            setError("");
            setAccounts((list) => list.map((x) => (x.id === next.id ? next : x)));
          }}
          onRemoved={() => void load().catch(fail)}
          onError={(e) => {
            fail(e);
            void load().catch(fail);
          }}
        />
      ))}
      {(connecting || accounts.length === 0) && (
        <Connect
          onConnected={async () => {
            setConnecting(false);
            await load();
          }}
          onCancel={accounts.length > 0 ? () => setConnecting(false) : undefined}
        />
      )}
      {error && <Note>{error}</Note>}
    </Group>
  );
}

/** Calendars that are only read: published addresses, refreshed every half hour. */
function Feeds({ settings, onChange }: { settings: CalendarSettings; onChange: (next: Promise<CalendarSettings>) => Promise<string | null> }) {
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const apply = async (change: Promise<CalendarSettings>) => {
    setBusy(true);
    const failed = await onChange(change);
    setError(failed ?? "");
    setBusy(false);
    return !failed;
  };
  const broken = settings.feeds.find((f) => f.error);
  return (
    <Group
      title="订阅的日历"
      value={broken ? `${broken.name} 没更新上` : settings.feeds.map((f) => f.name).join("、") || "还没有"}
      tone={broken ? "danger" : "muted"}
      actions={
        settings.feeds.length > 0 && (
          <button type="button" disabled={busy} onClick={() => void apply(api.refreshCalendarFeeds())} className="ui-link text-ui">
            现在更新
          </button>
        )
      }
    >
      {settings.feeds.map((f) => (
        <Row
          key={f.id}
          title={f.name}
          tone={f.error ? "danger" : "muted"}
          state={f.error || [f.host, f.checked_at > 0 && `${formatWhen(f.checked_at)}更新`].filter(Boolean).join(" · ")}
        >
          <span className="on-point">
            <ConfirmDelete size="sm" label={`取消订阅 ${f.name}`} confirm="取消订阅" disabled={busy} onConfirm={() => void apply(api.removeCalendarFeed(f.id))} />
          </span>
        </Row>
      ))}
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void apply(api.addCalendarFeed(url.trim(), name.trim())).then((ok) => {
            if (!ok) return;
            setUrl("");
            setName("");
          });
        }}
        className="ui-block"
      >
        <div className="flex items-center gap-1.5">
          <input aria-label="日历的订阅地址" spellCheck={false} value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https:// 或 webcal:// 地址" className="ui-input flex-1" />
          <input aria-label="日历的名字" value={name} onChange={(e) => setName(e.target.value)} placeholder="名字" className="ui-input !w-[140px]" />
          <button type="submit" disabled={busy || !url.trim()} className="ui-btn-primary">
            订阅
          </button>
        </div>
        {error && <p className="mt-2 text-ui text-[var(--danger)]">{error}</p>}
        {settings.feeds.length === 0 && (
          <dl className="mt-4 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-ui text-[var(--text-muted)]">
            <dt>Google</dt>
            <dd>设置 → 集成日历 → iCal 格式的私密地址</dd>
            <dt>Outlook</dt>
            <dd>设置 → 共享日历 → 发布日历 → ICS</dd>
            <dt>iCloud</dt>
            <dd>共享日历 → 公开日历</dd>
          </dl>
        )}
      </form>
    </Group>
  );
}

export function CalendarSection() {
  const [settings, setSettings] = useState<CalendarSettings | null>(null);
  const [error, setError] = useState("");
  const sync = useAccounts();
  useEffect(() => {
    api.calendarSettings().then(setSettings).catch((e) => setError(String(e)));
  }, []);
  const change = (next: Promise<CalendarSettings>) =>
    next.then(
      (s) => {
        setSettings(s);
        return null;
      },
      (e) => String(e)
    );
  if (!settings) return error ? <Note>{error}</Note> : null;
  const [calendar, todo] = sync.targets;
  const places: { id: string; label: string }[] = [
    { id: "local", label: "这台电脑" },
    ...PROVIDERS.filter((p) => p.id === calendar || p.id === todo || sync.accounts.some((a) => a.provider === p.id)),
  ];
  return (
    <>
      {error && <Note>{error}</Note>}
      <Panel>
        <Row title="日程开始前提醒">
          <NumberField
            label="日程开始前多久提醒"
            min={-1}
            max={1440}
            value={settings.alert_minutes}
            onCommit={(n) => void change(api.setCalendarAlert(Math.round(n))).then((failed) => setError(failed ?? ""))}
            unit="分钟"
            none="不提醒"
            noneAt={-1}
            presets={ALERTS}
          />
        </Row>
        <Row title="多久同步一次" desc="账号和订阅的日历">
          <NumberField
            label="日历多久同步一次"
            min={0}
            max={1440}
            step={5}
            value={settings.sync_minutes}
            onCommit={(n) => void change(api.setCalendarSync(Math.round(n))).then((failed) => setError(failed ?? ""))}
            unit="分钟"
            none="不自动"
            presets={SYNCS}
          />
        </Row>
        {places.length > 1 && (
          <>
            <Row title="新日程写到" desc="你没说放哪时">
              <Choice label="新日程写到" value={calendar} options={places} onChange={(v) => sync.aim([v, todo])} />
            </Row>
            <Row title="新待办写到" desc="你没说放哪时">
              <Choice label="新待办写到" value={todo} options={places} onChange={(v) => sync.aim([calendar, v])} />
            </Row>
          </>
        )}
      </Panel>
      <Panel>
        <Accounts sync={sync} />
        <Feeds settings={settings} onChange={change} />
      </Panel>
    </>
  );
}
