import { useEffect, useState } from "react";
import { CloseIcon, DownloadIcon, UploadIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { TemplateImportReport } from "../shared/types";

/** Modal for exporting/importing portable JSON template packs (Skills, Bots, Projects, Routines). */
export function TemplatePackDialog({ onClose, onImported }: { onClose: () => void; onImported: () => void }) {
  const [includeSkills, setIncludeSkills] = useState(true);
  const [includeBots, setIncludeBots] = useState(true);
  const [includeProjects, setIncludeProjects] = useState(true);
  const [includeRoutines, setIncludeRoutines] = useState(true);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const [report, setReport] = useState<TemplateImportReport | null>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const doExport = async () => {
    if (!includeSkills && !includeBots && !includeProjects && !includeRoutines) return;
    setBusy(true);
    setError("");
    setNotice("");
    setReport(null);
    try {
      const saved = await api.exportTemplatePack({
        skills: includeSkills,
        bots: includeBots,
        projects: includeProjects,
        routines: includeRoutines,
      });
      if (saved) setNotice(`已导出模板包：${saved}`);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const doImport = async () => {
    setBusy(true);
    setError("");
    setNotice("");
    setReport(null);
    try {
      const res = await api.importTemplatePack();
      if (res) {
        setReport(res);
        onImported();
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const anySelected = includeSkills || includeBots || includeProjects || includeRoutines;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 px-4" onMouseDown={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label="模板包导入导出"
        onMouseDown={(e) => e.stopPropagation()}
        className="w-full max-w-[460px] rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-elevated)] shadow-[0_16px_48px_rgba(0,0,0,0.28)] overflow-hidden"
      >
        <header className="h-12 px-5 flex items-center justify-between border-b border-[var(--border-hairline)]">
          <h2 className="text-[14px] font-semibold tracking-tight">模板包导入与导出</h2>
          <button type="button" onClick={onClose} title="关闭" className="ui-icon-btn !w-7 !h-7">
            <CloseIcon className="w-4 h-4" />
          </button>
        </header>

        <div className="p-5 space-y-5 text-[12.5px]">
          <section className="space-y-2.5">
            <div className="text-[12px] font-medium text-[var(--text-secondary)]">导出为 JSON 模板包</div>
            <p className="text-[11.5px] leading-relaxed text-[var(--text-muted)]">
              自动剥离本机文件夹路径与疑似密钥，适合跨设备迁移或分享给他人复用。
            </p>
            <div className="space-y-1.5 pt-1">
              {[
                { label: "技能包（流程提示词、推荐工具与输出模板）", checked: includeSkills, set: setIncludeSkills },
                { label: "Bot 同事（称呼、职责、模型档位、权限、外观与已装技能）", checked: includeBots, set: setIncludeBots },
                { label: "项目模板（名称、说明与项目记忆，不含本机路径）", checked: includeProjects, set: setIncludeProjects },
                { label: "例行任务规则（不含本地文件夹监听任务）", checked: includeRoutines, set: setIncludeRoutines },
              ].map((item) => (
                <label key={item.label} className="flex items-center gap-2 cursor-pointer select-none">
                  <input
                    type="checkbox"
                    checked={item.checked}
                    onChange={(e) => item.set(e.target.checked)}
                    className="accent-[var(--accent)]"
                  />
                  <span>{item.label}</span>
                </label>
              ))}
            </div>
            <div className="pt-1">
              <button
                type="button"
                disabled={busy || !anySelected}
                onClick={() => void doExport()}
                className="ui-btn-primary !h-8 inline-flex items-center gap-1.5"
              >
                <DownloadIcon className="w-3.5 h-3.5" />
                导出模板包
              </button>
            </div>
          </section>

          <div className="h-px bg-[var(--border-hairline)]" />

          <section className="space-y-2.5">
            <div className="text-[12px] font-medium text-[var(--text-secondary)]">从 JSON 模板包导入</div>
            <p className="text-[11.5px] leading-relaxed text-[var(--text-muted)]">
              同名 Bot、项目或例行任务会自动跳过，不会覆盖你已有的配置。
            </p>
            <button
              type="button"
              disabled={busy}
              onClick={() => void doImport()}
              className="h-8 px-3 win-btn inline-flex items-center gap-1.5 text-[12.5px] cursor-pointer disabled:opacity-50"
            >
              <UploadIcon className="w-3.5 h-3.5" />
              选择模板包导入
            </button>
          </section>

          {notice && <p className="text-[12px] text-[var(--accent)] break-all">{notice}</p>}
          {report && (
            <div className="rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-subtle)] px-3.5 py-2.5 text-[12px] space-y-1 font-mono-num">
              <div className="font-sans font-medium text-[var(--text-primary)]">导入完成</div>
              <div className="text-[var(--text-secondary)]">
                技能包：导入 {report.skills_imported} · 跳过 {report.skills_skipped}
              </div>
              <div className="text-[var(--text-secondary)]">
                Bot：导入 {report.bots_imported} · 跳过 {report.bots_skipped}
              </div>
              <div className="text-[var(--text-secondary)]">
                项目：导入 {report.projects_imported} · 跳过 {report.projects_skipped}
              </div>
              <div className="text-[var(--text-secondary)]">
                例行任务：导入 {report.routines_imported} · 跳过 {report.routines_skipped}
              </div>
            </div>
          )}
          {error && <p className="text-[12px] text-[var(--danger)]">{error}</p>}
        </div>
      </div>
    </div>
  );
}
