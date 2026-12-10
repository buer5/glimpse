import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { CustomSelect } from "../../shared/CustomSelect";
import { formatWhen } from "../../shared/format";
import { RefreshIcon, TrashIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { CalendarSettings, KnowledgeSource, KnowledgeView } from "../../shared/types";
import { Group, Row } from "./settingsUi";

const DOCUMENT_EXTENSIONS = ["pdf", "docx", "pptx", "xlsx", "md", "txt", "html", "csv", "json", "log"];

function sourceStatus(source: KnowledgeSource, view: KnowledgeView): string {
  const progress = view.progress?.source_id === source.id ? view.progress : null;
  if (progress) return `正在读取 ${progress.done + 1} / ${progress.total}`;
  if (!source.indexed_at) return source.error ? "" : "等待读取";
  const parts = [`${source.docs} 个文档`];
  if (source.without_text > 0) parts.push(`${source.without_text} 个读不出文字`);
  if (source.note) parts.push(source.note);
  parts.push(`${formatWhen(source.indexed_at)}更新`);
  return parts.join(" · ");
}

/** Folders and files Glimpse can look things up in. */
function KnowledgeGroup() {
  const [view, setView] = useState<KnowledgeView>({ sources: [], progress: null });
  const [error, setError] = useState("");

  useEffect(() => {
    api.knowledgeView().then(setView).catch((e) => setError(String(e)));
    const un = api.onKnowledge(setView);
    return () => {
      un.then((fn) => fn());
    };
  }, []);

  const apply = (change: Promise<KnowledgeView>) => {
    setError("");
    change.then(setView).catch((e) => setError(String(e)));
  };

  const add = async (directory: boolean) => {
    const picked = await openDialog({
      directory,
      multiple: true,
      title: directory ? "选择要加入知识库的文件夹" : "选择要加入知识库的文件",
      filters: directory ? undefined : [{ name: "文档", extensions: DOCUMENT_EXTENSIONS }],
    });
    if (picked && picked.length > 0) apply(api.addKnowledgeSources(picked));
  };

  return (
    <Group
      title="知识库"
      aside={
        view.sources.length > 0 && (
          <button
            type="button"
            title="现在检查新增和改动的文件"
            disabled={view.progress !== null}
            onClick={() => api.refreshKnowledge()}
            className="ui-icon-btn !w-6 !h-6 disabled:opacity-40"
          >
            <RefreshIcon className="w-3 h-3" />
          </button>
        )
      }
    >
      {view.sources.map((source) => {
        const name = source.path.split("\\").filter(Boolean).pop() ?? source.path;
        const status = sourceStatus(source, view);
        return (
          <Row
            key={source.id}
            title={name}
            desc={
              <>
                <span className="block truncate font-mono-num" title={source.path}>
                  {source.path}
                </span>
                {status && <span className="block">{status}</span>}
                {source.error && (
                  <span className="block text-[var(--danger)]">
                    {source.error}
                    {source.docs > 0 && "，之前读到的内容仍能查到"}
                  </span>
                )}
              </>
            }
          >
            <button
              type="button"
              title="移出知识库，文件本身不受影响"
              data-tone="danger"
              onClick={() => apply(api.removeKnowledgeSource(source.id))}
              className="ui-icon-btn"
            >
              <TrashIcon className="w-3.5 h-3.5" />
            </button>
          </Row>
        );
      })}
      <div className="ui-block space-y-2">
        {view.sources.length === 0 && (
          <p className="ui-label">
            加入放笔记、合同、论文的文件夹，聊天时就能问里面的内容。支持 PDF、Word、Excel、PPT、Markdown 和文本；索引只存在本机，回答时用到的片段会发给模型。
          </p>
        )}
        <div className="flex items-center gap-1.5">
          <button type="button" onClick={() => add(true)} className="h-7 px-3 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer">
            添加文件夹
          </button>
          <button type="button" onClick={() => add(false)} className="h-7 px-3 win-btn text-[12px] text-[var(--text-primary)] cursor-pointer">
            添加文件
          </button>
          {error && <span className="min-w-0 text-[11px] text-[var(--danger)]">{error}</span>}
        </div>
      </div>
    </Group>
  );
}

const ALERT_OPTIONS = [
  { value: "-1", label: "不提醒" },
  { value: "0", label: "准时" },
  { value: "5", label: "5 分钟" },
  { value: "10", label: "10 分钟" },
  { value: "15", label: "15 分钟" },
  { value: "30", label: "30 分钟" },
  { value: "60", label: "1 小时" },
];

/** Calendars kept elsewhere that show next to the user's own events, and when events are announced. */
function CalendarGroup() {
  const [settings, setSettings] = useState<CalendarSettings | null>(null);
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    api.calendarSettings().then(setSettings).catch((e) => setError(String(e)));
  }, []);

  const apply = async (change: Promise<CalendarSettings>): Promise<boolean> => {
    setError("");
    setBusy(true);
    try {
      setSettings(await change);
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const add = async () => {
    if (!(await apply(api.addCalendarFeed(url.trim(), name.trim())))) return;
    setUrl("");
    setName("");
  };

  if (!settings) return error ? <p className="text-[11px] text-[var(--danger)]">{error}</p> : null;
  return (
    <Group
      title="日历"
      aside={
        settings.feeds.length > 0 && (
          <button
            type="button"
            title="现在更新订阅的日历"
            disabled={busy}
            onClick={() => void apply(api.refreshCalendarFeeds())}
            className="ui-icon-btn !w-6 !h-6 disabled:opacity-40"
          >
            <RefreshIcon className="w-3 h-3" />
          </button>
        )
      }
    >
      <Row title="日程开始前提醒">
        <CustomSelect
          ariaLabel="日程开始前多久提醒"
          value={String(settings.alert_minutes)}
          options={ALERT_OPTIONS}
          onChange={(v) => void apply(api.setCalendarAlert(Number(v)))}
          className="!w-[104px]"
        />
      </Row>
      {settings.feeds.map((feed) => (
        <Row
          key={feed.id}
          title={feed.name}
          desc={
            <>
              <span className="block truncate">
                {[feed.host, feed.checked_at > 0 && `${formatWhen(feed.checked_at)}更新`].filter(Boolean).join(" · ")}
              </span>
              {feed.error && <span className="block text-[var(--danger)]">{feed.error}</span>}
            </>
          }
        >
          <button
            type="button"
            title="取消订阅"
            data-tone="danger"
            disabled={busy}
            onClick={() => void apply(api.removeCalendarFeed(feed.id))}
            className="ui-icon-btn"
          >
            <TrashIcon className="w-3.5 h-3.5" />
          </button>
        </Row>
      ))}
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void add();
        }}
        className="ui-block space-y-2"
      >
        {settings.feeds.length === 0 && (
          <p className="ui-label">
            粘贴日历的 iCal 订阅地址，日程就会一起显示、提前叫你，每 30 分钟更新一次。地址在这里找：Google 日历的「设置 → 集成日历 → iCal
            格式的私密地址」，Outlook 的「设置 → 共享日历 → 发布日历 → ICS」，iCloud 的「共享日历 → 公开日历」。
          </p>
        )}
        <div className="flex items-center gap-1.5">
          <input
            aria-label="日历订阅地址"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder="https:// 或 webcal:// 地址"
            className="ui-input flex-1 min-w-0"
          />
          <input
            aria-label="日历名称"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="名称"
            className="ui-input !w-[84px] shrink-0"
          />
          <button type="submit" disabled={busy || !url.trim()} className="ui-btn-primary shrink-0">
            订阅
          </button>
        </div>
        {error && <p className="text-[11px] text-[var(--danger)]">{error}</p>}
      </form>
    </Group>
  );
}

/** Where Glimpse gets more to work with: the user's calendars and documents. */
export function ConnectionsSettings() {
  return (
    <>
      <CalendarGroup />
      <KnowledgeGroup />
    </>
  );
}
