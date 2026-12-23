import { useCallback, useEffect, useState } from "react";
import { formatWhen } from "../../../shared/format";
import { api } from "../../../shared/ipc";
import type { McpCallLog } from "../../../shared/types";
import { EmptyState } from "../../../shared/ui";
import { Choice, MoreButton } from "../../../shared/menu";
import { PanelHead, Unfold } from "../../../shared/panels";
import { pretty } from "./servers";

const CODE = "ui-inset max-h-[240px] overflow-auto glass-scroll px-4 py-3 text-ui font-code leading-[1.7] whitespace-pre-wrap break-words";

function Call({ call: c }: { call: McpCallLog }) {
  const [open, setOpen] = useState(false);
  return (
    <div>
      <button type="button" aria-expanded={open} onClick={() => setOpen((v) => !v)} className="ui-line w-full flex items-center gap-4 text-left text-ui cursor-pointer">
        <span className="shrink-0 max-w-[50%] truncate font-code">
          {c.server} · {c.tool}
        </span>
        <span className="min-w-0 flex-1 truncate text-[var(--danger)]">{c.error}</span>
        <span className="shrink-0 text-[var(--text-muted)]">{[c.source === "workbench" && "试跑", formatWhen(c.created_at)].filter(Boolean).join(" · ")}</span>
      </button>
      <Unfold open={open}>
        <div className="px-row pt-1 pb-3 space-y-2">
          <pre className={`${CODE} text-[var(--text-secondary)]`}>{pretty(c.args_preview || "{}")}</pre>
          <pre className={`${CODE} ${c.ok ? "" : "text-[var(--danger)]"}`}>{c.ok ? pretty(c.output_preview) || "没有返回内容" : c.error}</pre>
          <p className="text-ui text-[var(--text-muted)]">用了 {c.elapsed_ms} 毫秒，密钥已隐去</p>
        </div>
      </Unfold>
    </div>
  );
}

/** What was asked of the servers lately, and what came back. */
export function CallLog({ names }: { names: string[] }) {
  const [server, setServer] = useState("");
  const [calls, setCalls] = useState<McpCallLog[] | null>(null);
  const load = useCallback(() => {
    api.mcpCallLogs(server || null, 120).then(setCalls).catch(() => {});
  }, [server]);
  useEffect(load, [load]);
  return (
    <section aria-label="调用记录" className="ui-panel flex-1 flex flex-col">
      <PanelHead title="调用记录">
        {names.length > 1 && (
          <Choice label="看哪个服务" value={server} options={[{ id: "", label: "全部服务" }, ...names.map((n) => ({ id: n, label: n }))]} onChange={setServer} />
        )}
        <MoreButton
          size="md"
          items={[
            { label: "刷新", onPick: load },
            {
              label: "清空",
              tone: "danger",
              apart: true,
              disabled: !calls?.length,
              ask: { confirm: server ? `清空 ${server} 的记录` : "清空全部记录" },
              onPick: () => void api.clearMcpCallLogs(server || null).then(load),
            },
          ]}
        />
      </PanelHead>
      <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-[7px] pb-2">
        {calls?.length === 0 && <EmptyState>对话、Agent 和试跑用到这些工具时，会记在这里</EmptyState>}
        {calls?.map((c) => (
          <Call key={c.id} call={c} />
        ))}
      </div>
    </section>
  );
}
