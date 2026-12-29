import { useCallback, useEffect, useState, type FormEvent } from "react";
import { formatWhen } from "../../shared/format";
import { ChevronDownIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { MarkdownView } from "../../shared/MarkdownView";
import type { Backup, Place, PlaceInfo, ReleaseItem, UpdateCheckInfo } from "../../shared/types";
import { Choice, ConfirmDelete, MenuButton } from "../../shared/menu";
import { Unfold } from "../../shared/panels";
import { TOURS, type TourId } from "../Tour";
import { THEMES, type Theme } from "../shell/useTheme";
import { Group, Heading, Note, NumberField, Panel, Row, Toggle, type Preset } from "./fields";
import type { Config } from "./stored";

/** Where the weather is for: found from the IP address, or picked. */
function Location() {
  const [picked, setPicked] = useState<Place | null>(null);
  const [found, setFound] = useState<PlaceInfo | null>(null);
  const [searching, setSearching] = useState(false);
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<Place[] | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    api.todaySettings().then((s) => setPicked(s.location)).catch(() => {});
    api.detectPlace().then(setFound).catch((e) => setError(String(e)));
  }, []);
  const search = (e: FormEvent) => {
    e.preventDefault();
    setError("");
    api.searchPlaces(query.trim()).then(setResults).catch((err) => setError(String(err)));
  };
  const choose = (place: Place | null) => {
    void api
      .setTodayLocation(place)
      .then(() => {
        setPicked(place);
        setSearching(false);
        setResults(null);
        setQuery("");
      })
      .catch((e) => setError(String(e)));
  };
  const place = picked ?? found;
  return (
    <>
      <Row title="看哪里的天气" state={place ? !picked && "按 IP 判断的" : error} tone={place ? "muted" : "danger"}>
        <button type="button" aria-expanded={searching} title="换个城市" onClick={() => setSearching((v) => !v)} className="ui-trigger ui-choice shrink-0">
          {place?.name ?? (error ? "选个城市" : "正在判断")}
          <ChevronDownIcon className="w-3.5 h-3.5" />
        </button>
      </Row>
      <Unfold open={searching}>
        <div className="ui-block !pt-0">
          <form onSubmit={search} className="flex gap-1.5">
            <input autoFocus aria-label="城市" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="杭州" className="ui-input flex-1" />
            <button type="submit" disabled={!query.trim()} className="ui-btn-primary">
              查找
            </button>
          </form>
          {error && place && <p className="mt-2 text-ui text-[var(--danger)]">{error}</p>}
          {results?.length === 0 && <p className="mt-2 text-ui text-[var(--text-muted)]">没找到，换个写法，比如 Suzhou</p>}
          {results && results.length > 0 && (
            <div className="mt-2 -mx-row">
              {results.map((p) => (
                <button key={`${p.lat},${p.lon}`} type="button" onClick={() => choose(p)} className="side-item">
                  {p.name}
                  <span className="min-w-0 truncate font-normal text-ui text-[var(--text-muted)]">{p.region}</span>
                </button>
              ))}
            </div>
          )}
          {picked && (
            <button type="button" onClick={() => choose(null)} className="ui-link mt-2 text-ui">
              按 IP 自动判断
            </button>
          )}
        </div>
      </Unfold>
    </>
  );
}

const REASON: Record<string, string> = { "before-upgrade": "升级前", weekly: "每周", manual: "手动", "before-restore": "恢复前" };

/** Copies of conversations, memory and settings; restoring one restarts Glimpse. */
function Backups() {
  const [list, setList] = useState<Backup[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const fail = (e: unknown) => setError(String(e));
  const load = useCallback(() => api.listBackups().then(setList), []);
  useEffect(() => void load().catch((e) => setError(String(e))), [load]);
  const backUp = () => {
    setBusy(true);
    setError("");
    api
      .createBackup()
      .then(load)
      .catch(fail)
      .finally(() => setBusy(false));
  };
  return (
    <Group
      title="备份"
      value={error || (list && (list.length > 0 ? `最近一份 ${formatWhen(list[0].created_at)}` : "还没有"))}
      tone={error ? "danger" : "muted"}
      actions={
        <button type="button" disabled={busy} onClick={backUp} className="ui-link text-ui">
          {busy ? "正在备份" : "现在备份"}
        </button>
      }
    >
      {error && <Note>{error}</Note>}
      <Heading>对话、记忆和设置在升级前和每周各备份一次，留最近 8 份</Heading>
      {list?.map((b) => (
        <Row key={b.name} title={formatWhen(b.created_at)} state={`${REASON[b.reason] ?? b.reason} · ${(b.bytes / 1_048_576).toFixed(1)} MB`}>
          <span className="on-point flex items-center gap-2">
            <ConfirmDelete size="sm" label="删除这份备份" onConfirm={() => void api.deleteBackup(b.name).then(load).catch(fail)} />
            <MenuButton
              label="恢复这份备份"
              note="Glimpse 会重启，现在的数据先另存一份"
              className="ui-link text-ui"
              items={[{ label: "恢复并重启", tone: "danger", onPick: () => void api.restoreBackup(b.name).catch(fail) }, { label: "取消" }]}
            >
              恢复
            </MenuButton>
          </span>
        </Row>
      ))}
    </Group>
  );
}

function Release({ item: r, busy, onInstall }: { item: ReleaseItem; busy: boolean; onInstall: () => void }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Row
        title={<span className="font-mono-num">{r.version}</span>}
        state={[r.published_at.slice(0, 10), r.is_prerelease && "预览版", r.is_current && "正在用"].filter(Boolean).join(" · ")}
      >
        {!r.is_current && r.installer_url && (
          <button type="button" disabled={busy} onClick={onInstall} className={r.newer ? "ui-btn-primary" : "ui-link on-point pr-2 text-ui"}>
            {r.newer ? "更新" : "装这个版本"}
          </button>
        )}
        <button type="button" aria-expanded={open} onClick={() => setOpen((v) => !v)} className="ui-link text-ui">
          {open ? "收起" : "改了什么"}
        </button>
      </Row>
      <Unfold open={open}>
        <div className="ui-block">
          <MarkdownView content={r.notes || "没有写更新说明。"} />
          {r.page_url && (
            <a href={r.page_url} target="_blank" rel="noreferrer" className="ui-link mt-3 inline-block text-ui">
              在 GitHub 上看
            </a>
          )}
        </div>
      </Unfold>
    </>
  );
}

const FEW = 5;

/** Every version there is, the newest first. */
function Releases({ busy, onInstall }: { busy: boolean; onInstall: (url: string) => void }) {
  const [releases, setReleases] = useState<ReleaseItem[] | null>(null);
  const [error, setError] = useState("");
  const [all, setAll] = useState(false);
  useEffect(() => {
    api.listUpdateReleases().then(setReleases).catch((e) => setError(String(e)));
  }, []);
  if (error) return <Note>{error}</Note>;
  if (!releases) return <Heading>正在读取所有版本</Heading>;
  return (
    <>
      {releases.length > 0 && <Heading>所有版本</Heading>}
      {(all ? releases : releases.slice(0, FEW)).map((r) => (
        <Release key={r.version} item={r} busy={busy} onInstall={() => r.installer_url && onInstall(r.installer_url)} />
      ))}
      {releases.length > FEW && !all && (
        <button type="button" onClick={() => setAll(true)} className="ui-link block px-row py-2.5 text-ui">
          看全部 {releases.length} 个
        </button>
      )}
    </>
  );
}

const CHECKS: readonly Preset[] = [
  { value: 30, label: "30 分钟" },
  { value: 60, label: "1 小时" },
  { value: 360, label: "6 小时" },
  { value: 1440, label: "1 天" },
  { value: 0, label: "不自动检查" },
];

function Updates({ config: { cfg, update } }: { config: Config }) {
  const [info, setInfo] = useState<UpdateCheckInfo | null>(null);
  const [channelRound, setChannelRound] = useState(0);
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<{ text: string; failed: boolean } | null>(null);

  const attempt = async (saying: string, work: () => Promise<void>) => {
    setBusy(true);
    setSaid({ text: saying, failed: false });
    try {
      await work();
      setSaid(null);
    } catch (e) {
      setSaid({ text: String(e), failed: true });
    } finally {
      setBusy(false);
    }
  };
  const check = () => attempt("正在检查", async () => setInfo(await api.checkUpdate()));
  const install = (url: string) => attempt("正在下载，完成后 Glimpse 会关闭并打开安装程序", () => api.installUpdate(url));
  useEffect(() => void check(), []);

  const stands = info && (!info.newer ? "已经是最新" : info.installer_url ? `可以更新到 ${info.latest}` : `有 ${info.latest} 了，还没有安装包`);
  return (
    <Group
      title="更新"
      value={info ? (info.newer ? stands : `${info.current} · ${stands}`) : said?.failed ? "没能检查" : "正在检查"}
      tone={info?.newer ? "accent" : "muted"}
    >
      <Row title={info ? `现在是 ${info.current}` : "软件版本"} state={said?.text ?? stands} tone={said?.failed ? "danger" : info?.newer ? "accent" : "muted"}>
        <button type="button" disabled={busy} onClick={() => void check()} className="ui-btn">
          检查更新
        </button>
        {info?.newer && info.installer_url && (
          <button type="button" disabled={busy} onClick={() => void install(info.installer_url!)} className="ui-btn-primary">
            更新
          </button>
        )}
      </Row>
      <Toggle
        label="也收预览版"
        desc="先用上新功能，可能不够稳"
        checked={cfg.update_channel === "beta"}
        onChange={(on) =>
          void update({ update_channel: on ? "beta" : "stable" }).then((ok) => {
            if (!ok) return;
            setChannelRound((n) => n + 1);
            void check();
          })
        }
      />
      <Row title="多久自动检查一次" desc="有新版本时小球会说一声，装不装由你">
        <NumberField
          label="多久自动检查一次更新"
          min={0}
          max={10080}
          step={10}
          value={cfg.update_check_minutes}
          onCommit={(n) => void update({ update_check_minutes: Math.round(n) })}
          unit="分钟"
          none="不检查"
          presets={CHECKS}
        />
      </Row>
      <Releases key={channelRound} busy={busy} onInstall={(url) => void install(url)} />
    </Group>
  );
}

export function GeneralSection({ config, onTour }: { config: Config; onTour: (tour: TourId) => void }) {
  const { cfg, update } = config;
  const [todayFirst, setTodayFirst] = useState(false);
  useEffect(() => {
    api.todaySettings().then((s) => setTodayFirst(s.today_on_open)).catch(() => {});
  }, []);
  return (
    <>
      <Panel>
        <Row title="主题">
          <Choice label="主题" value={cfg.theme as Theme} options={THEMES} onChange={(theme) => void update({ theme })} />
        </Row>
        <Toggle label="开机时启动" desc="只出现角落的小球" checked={cfg.autostart_silent} onChange={(autostart_silent) => void update({ autostart_silent })} />
        <Toggle
          label="小窗每天第一次打开时先看 Today"
          checked={todayFirst}
          onChange={(on) => {
            setTodayFirst(on);
            void api.setTodayOnOpen(on);
          }}
        />
        <Location />
        <Row title="使用引导" desc="在真实的界面上走一遍各处在哪">
          <MenuButton label="选一套引导" align="end" className="ui-btn" items={TOURS.map((t) => ({ label: t.label, onPick: () => onTour(t.id) }))}>
            重走引导
          </MenuButton>
        </Row>
      </Panel>
      <Panel>
        <Updates config={config} />
        <Backups />
      </Panel>
    </>
  );
}
