import { useState } from "react";
import { CloseIcon } from "../shared/icons";
import { api } from "../shared/ipc";
import type { TemplateImportReport } from "../shared/types";
import { IconButton } from "../shared/ui";
import { Row } from "./settings/fields";
import { Dialog } from "./shell/Dialog";
import { PanelHead } from "../shared/panels";

const PARTS = [
  { id: "skills", label: "技能包", count: "个技能包" },
  { id: "bots", label: "Bots", count: "个 Bot" },
  { id: "projects", label: "项目", count: "个项目" },
  { id: "routines", label: "例行任务", count: "条例行任务" },
] as const;

function outcome(r: TemplateImportReport): string {
  const added = PARTS.filter((p) => r[`${p.id}_imported`] > 0).map((p) => `${r[`${p.id}_imported`]} ${p.count}`);
  const skipped = PARTS.reduce((n, p) => n + r[`${p.id}_skipped`], 0);
  return [added.length > 0 ? `导入了 ${added.join("、")}` : "没有新的内容", skipped > 0 && `跳过 ${skipped} 项`].filter(Boolean).join("，");
}

/** Puts skill packs, bots, projects and routines into one file, or brings such a file in. */
export function TemplatePackDialog({ onClose, onImported }: { onClose: () => void; onImported: () => void }) {
  const [parts, setParts] = useState({ skills: true, bots: true, projects: true, routines: true });
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<{ text: string; failed: boolean } | null>(null);

  /** Runs one of the two; it returns what to say, or null if no file was picked. */
  const run = async (work: () => Promise<string | null>) => {
    setBusy(true);
    setSaid(null);
    try {
      const text = await work();
      if (text) setSaid({ text, failed: false });
    } catch (e) {
      setSaid({ text: String(e), failed: true });
    } finally {
      setBusy(false);
    }
  };
  const exportPack = () =>
    run(async () => {
      const path = await api.exportTemplatePack(parts);
      return path && `存到了 ${path}`;
    });
  const importPack = () =>
    run(async () => {
      const report = await api.importTemplatePack();
      if (!report) return null;
      onImported();
      return outcome(report);
    });

  return (
    <Dialog label="导入或导出" width={520} onClose={onClose}>
      <PanelHead title="导入或导出">
        <IconButton label="关闭" onClick={onClose}>
          <CloseIcon />
        </IconButton>
      </PanelHead>
      <div className="ui-panel-rows !pt-0">
        <Row title="导出" state="不带本机路径和密钥">
          <button type="button" disabled={busy || !PARTS.some((p) => parts[p.id])} onClick={() => void exportPack()} className="ui-btn-primary">
            存成文件
          </button>
        </Row>
        <div className="px-row pt-1 pb-3 flex flex-wrap gap-1.5">
          {PARTS.map((p) => (
            <button
              key={p.id}
              type="button"
              aria-pressed={parts[p.id]}
              data-active={parts[p.id]}
              onClick={() => setParts((now) => ({ ...now, [p.id]: !now[p.id] }))}
              className="ui-pick"
            >
              {p.label}
            </button>
          ))}
        </div>
        <Row title="导入" state="已经有的同名内容会跳过">
          <button type="button" disabled={busy} onClick={() => void importPack()} className="ui-btn">
            选择文件
          </button>
        </Row>
        {said && (
          <div role="status" className={`ui-block text-ui break-all ${said.failed ? "text-[var(--danger)]" : "text-[var(--text-secondary)]"}`}>
            {said.text}
          </div>
        )}
      </div>
    </Dialog>
  );
}
