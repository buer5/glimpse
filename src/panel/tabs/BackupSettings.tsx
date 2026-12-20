import { useEffect, useState } from "react";
import { formatWhen } from "../../shared/format";
import { api } from "../../shared/ipc";
import type { Backup } from "../../shared/types";
import { Group } from "./settingsUi";

const REASON_LABEL: Record<string, string> = {
  "before-upgrade": "升级前",
  weekly: "每周",
  manual: "手动",
  "before-restore": "恢复前",
};

const size = (bytes: number) => `${(bytes / 1_048_576).toFixed(1)} MB`;

/** Backups of conversations, memory and settings: automatic before upgrades and weekly, or on request. */
export function BackupGroup() {
  const [list, setList] = useState<Backup[]>([]);
  const [restoring, setRestoring] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState("");
  const load = () => {
    api.listBackups().then(setList).catch((e) => setNote(String(e)));
  };
  useEffect(load, []);

  const backUpNow = () => {
    setBusy(true);
    api
      .createBackup()
      .then(() => {
        setNote("已备份");
        load();
      })
      .catch((e) => setNote(String(e)))
      .finally(() => setBusy(false));
  };

  return (
    <Group
      title="备份"
      aside={
        <button type="button" onClick={backUpNow} disabled={busy} className="text-[11.5px] text-[var(--accent)] hover:underline cursor-pointer disabled:opacity-50">
          {busy ? "备份中…" : "立即备份"}
        </button>
      }
    >
      <div className="ui-block !pb-1">
        <span className="ui-label">对话、记忆和设置在升级前和每周自动备份，保留最近 8 份。恢复会重启 Glimpse，恢复前的数据也会另存一份。</span>
      </div>
      {list.map((b) => (
        <div key={b.name} className="ui-row ui-list-item">
          <div className="min-w-0">
            <div className="ui-row-title font-mono-num">{formatWhen(b.created_at)}</div>
            <div className="ui-row-desc">{[REASON_LABEL[b.reason] ?? b.reason, size(b.bytes)].join(" · ")}</div>
          </div>
          <div className="flex items-center gap-2 shrink-0 text-[11.5px]">
            {restoring === b.name ? (
              <>
                <button
                  type="button"
                  onClick={() => api.restoreBackup(b.name).catch((e) => setNote(String(e)))}
                  className="text-[var(--danger)] hover:underline cursor-pointer"
                >
                  确认恢复并重启
                </button>
                <button type="button" onClick={() => setRestoring(null)} className="text-[var(--text-secondary)] cursor-pointer">
                  取消
                </button>
              </>
            ) : deleting === b.name ? (
              <>
                <button
                  type="button"
                  onClick={() => {
                    setDeleting(null);
                    api
                      .deleteBackup(b.name)
                      .then(() => {
                        setNote("已删除备份");
                        load();
                      })
                      .catch((e) => setNote(String(e)));
                  }}
                  className="text-[var(--danger)] hover:underline cursor-pointer"
                >
                  确认删除
                </button>
                <button type="button" onClick={() => setDeleting(null)} className="text-[var(--text-secondary)] cursor-pointer">
                  取消
                </button>
              </>
            ) : (
              <>
                <button
                  type="button"
                  onClick={() => {
                    setDeleting(null);
                    setRestoring(b.name);
                  }}
                  className="ui-list-actions text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer"
                >
                  恢复
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setRestoring(null);
                    setDeleting(b.name);
                  }}
                  className="ui-list-actions text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer"
                >
                  删除
                </button>
              </>
            )}
          </div>
        </div>
      ))}
      {list.length === 0 && (
        <div className="ui-block">
          <span className="ui-label">还没有备份</span>
        </div>
      )}
      {note && (
        <div className="ui-block !pt-0">
          <span className="ui-label">{note}</span>
        </div>
      )}
    </Group>
  );
}
