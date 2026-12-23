import { useState } from "react";
import { api } from "../../../shared/ipc";
import type { McpToolRule } from "../../../shared/types";
import { CopyButton, EmptyState, Switch } from "../../../shared/ui";
import { Choice, MoreButton } from "../../../shared/menu";
import { ACTIONS } from "../../settings/actions";
import { Fold, PanelHead, RowEnd } from "../../../shared/panels";
import { RULES, serverStatus, type Server } from "./servers";
import { ToolRunner } from "./ToolRunner";

const ruleLabel = (rule: McpToolRule) => RULES.find((r) => r.id === rule)!.label;

/** The longest tool name that still gets its full width, in characters. */
const NAME = 34;

/** One server: whether it runs, and its tools by what they do. A kind of tool has one rule; a tool that goes its own way
 *  says so. How it is started and what it logs fold away at the end. */
export function ServerPanel({ server: s, onChanged, onRemoved }: { server: Server; onChanged: () => Promise<void>; onRemoved: () => void }) {
  const [trying, setTrying] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Stopping a server takes seconds; the switch moves with the click.
  const [wanted, setWanted] = useState<boolean | null>(null);
  const [error, setError] = useState("");
  const status = serverStatus(s);
  const tool = s.tools.find((t) => t.name === trying);
  const nameWidth = `${Math.min(NAME, Math.max(0, ...s.tools.map((t) => t.name.length)))}ch`;

  const act = async (work: () => Promise<unknown>) => {
    setBusy(true);
    setError("");
    try {
      await work();
    } catch (e) {
      setError(String(e));
    }
    await onChanged();
    setWanted(null);
    setBusy(false);
  };
  // Why it did not come up is part of the server's own state.
  const restart = () => act(() => api.restartMcpServer(s.name).catch(() => {}));

  return (
    <>
      <section aria-label={s.name} className="ui-panel flex-1 flex flex-col">
        <PanelHead title={s.name} meta={error || status.line} tone={error ? "danger" : status.tone}>
          <div className="px-2">
            <Switch
              label={`启用 ${s.name}`}
              checked={wanted ?? s.enabled}
              onChange={(next) => {
                setWanted(next);
                void act(() => api.setMcpServerEnabled(s.name, next));
              }}
            />
          </div>
          <MoreButton
            size="md"
            items={[
              { label: s.running ? "重新启动" : "现在启动", disabled: busy || !s.enabled || s.starting, onPick: () => void restart() },
              s.running && { label: "停下，用到时再启动", disabled: busy, onPick: () => void act(() => api.stopMcpServer(s.name)) },
              {
                label: "移除",
                tone: "danger",
                apart: true,
                disabled: busy,
                ask: { note: "启动命令和保存的密钥会一起删掉。", confirm: "确认移除" },
                onPick: () => void act(() => api.removeMcpServer(s.name).then(onRemoved)),
              },
            ]}
          />
        </PanelHead>

        <div className="flex-1 min-h-0 overflow-y-auto glass-scroll px-[7px] pb-5 space-y-4">
          {s.error && !s.starting && (
            <pre className="mx-row px-4 py-3 rounded-xl bg-[var(--danger-soft)] text-ui font-code leading-[1.7] whitespace-pre-wrap break-words text-[var(--danger)]">
              {s.error}
            </pre>
          )}
          {s.tools.length > 0 ? (
            ACTIONS.map((action) => {
              const tools = s.tools.filter((t) => t.category === action.id);
              if (tools.length === 0) return null;
              const alike = tools.every((t) => t.rule === tools[0].rule);
              return (
                <section key={action.id} aria-label={action.label}>
                  <header className="flex items-center gap-3 min-h-[38px] pl-row pr-0.5">
                    <h2 className="flex-1 font-semibold">{action.label}</h2>
                    <Choice
                      label={`${action.label}类工具怎么用`}
                      value={alike ? tools[0].rule : null}
                      options={RULES}
                      onChange={(rule) => void act(() => api.setMcpServerCrudRules(s.name, action.id, rule))}
                    >
                      {alike ? undefined : "各不相同"}
                    </Choice>
                  </header>
                  {tools.map((t) => (
                    <div key={t.name} data-row data-active={t.name === trying} className="ui-line ui-list-item flex items-center gap-3">
                      <button
                        type="button"
                        title={t.description}
                        onClick={() => setTrying(t.name)}
                        className="min-w-0 flex-1 flex items-baseline gap-5 text-left text-ui cursor-pointer"
                      >
                        <span style={{ width: nameWidth }} className="shrink-0 truncate font-code">
                          {t.name}
                        </span>
                        <span className="min-w-0 flex-1 truncate text-[var(--text-muted)]">{t.description}</span>
                      </button>
                      <RowEnd
                        label={`${t.name} 怎么用`}
                        items={[
                          { label: "试跑", onPick: () => setTrying(t.name) },
                          ...RULES.map((r, i) => ({
                            label: r.label,
                            apart: i === 0,
                            checked: r.id === t.rule,
                            onPick: () => void act(() => api.setMcpToolRule(s.name, t.name, r.id)),
                          })),
                        ]}
                      >
                        {!alike && <span className="text-ui text-[var(--text-muted)]">{ruleLabel(t.rule)}</span>}
                      </RowEnd>
                    </div>
                  ))}
                </section>
              );
            })
          ) : (
            s.enabled &&
            !s.starting &&
            !s.error && (
              <EmptyState
                action={
                  <button type="button" disabled={busy} onClick={() => void restart()} className="ui-btn">
                    现在启动
                  </button>
                }
              >
                启动一次，就能看到它提供的工具
              </EmptyState>
            )
          )}
          <div>
            <Fold title="启动命令" value={s.command}>
              <div className="px-row pb-3 space-y-1.5 text-ui text-[var(--text-muted)]">
                <p className="font-code leading-[1.7] break-words text-[var(--text-secondary)]">{s.command}</p>
                {s.env.length > 0 && <p>保存了 {s.env.join("、")}</p>}
                {s.tokens > 0 && <p>每次对话多用约 {s.tokens} token</p>}
              </div>
            </Fold>
            {s.logs.length > 0 && (
              <Fold title="日志" value={s.logs[s.logs.length - 1]}>
                <div className="relative mx-row mb-3">
                  <pre className="ui-inset max-h-[300px] overflow-auto glass-scroll pl-4 pr-12 py-3 text-ui font-code leading-[1.7] whitespace-pre-wrap break-all text-[var(--text-secondary)]">
                    {s.logs.join("\n")}
                  </pre>
                  <CopyButton text={s.logs.join("\n")} label="复制日志" className="!absolute top-1.5 right-1.5" />
                </div>
              </Fold>
            )}
          </div>
        </div>
      </section>
      {tool && <ToolRunner key={tool.name} server={s.name} tool={tool} disabled={!s.enabled} onClose={() => setTrying(null)} />}
    </>
  );
}
