import { useState } from "react";
import { PlusIcon } from "../../../shared/icons";
import { IconButton } from "../../../shared/ui";
import { SideHeading, SideRow } from "../../../shared/panels";
import { AddServer } from "./AddServer";
import { CallLog } from "./CallLog";
import { ServerPanel } from "./ServerPanel";
import { serverStatus, useServers } from "./servers";

type View = { kind: "server"; name: string } | { kind: "add" } | { kind: "calls" };

/** MCP: programs that lend the model their tools. A server has a second line only while something is up with it. */
export function McpPage() {
  const { servers, load, error } = useServers();
  const [view, setView] = useState<View | null>(null);
  const server = view === null ? servers?.[0] : view.kind === "server" ? servers?.find((s) => s.name === view.name) : undefined;
  const adding = view?.kind === "add" || (servers?.length === 0 && view?.kind !== "calls");

  return (
    <div className="page-columns">
      <aside aria-label="MCP 服务" className="page-side overflow-y-auto glass-scroll">
        <SideHeading
          actions={
            <IconButton label="接入一个服务" size="sm" active={adding} onClick={() => setView({ kind: "add" })}>
              <PlusIcon />
            </IconButton>
          }
        >
          服务
        </SideHeading>
        {servers?.map((s) => {
          const { line, tone } = serverStatus(s);
          return (
            <SideRow
              key={s.name}
              active={s === server}
              onClick={() => setView({ kind: "server", name: s.name })}
              title={s.name}
              meta={s.starting ? "正在启动" : tone === "muted" && s.enabled ? undefined : line}
              tone={tone}
            />
          );
        })}
        <div className="pt-4">
          <SideRow active={view?.kind === "calls"} onClick={() => setView({ kind: "calls" })} title="调用记录" />
        </div>
        {error && <p className="px-row py-2 text-ui text-[var(--danger)]">{error}</p>}
      </aside>
      {server && <ServerPanel key={server.name} server={server} onChanged={load} onRemoved={() => setView(null)} />}
      {adding && (
        <AddServer
          installed={servers?.map((s) => s.name) ?? []}
          onAdded={(name) => {
            void load();
            setView(name ? { kind: "server", name } : null);
          }}
        />
      )}
      {view?.kind === "calls" && <CallLog names={servers?.map((s) => s.name) ?? []} />}
    </div>
  );
}
