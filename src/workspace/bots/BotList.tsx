import { useState } from "react";
import { BOT_STATE_LABEL, BotAvatar } from "../../shared/BotAvatar";
import { PlusIcon } from "../../shared/icons";
import type { Bot, Team } from "../../shared/types";
import { MenuButton } from "../../shared/menu";
import { SideHeading, SideRow } from "../../shared/panels";
import { TEAM_STATUS_LABEL, teamLive, teamTitle, toneOf, type BotStatus } from "./status";

/** What the page shows: a bot, a team, a form for either, or what waits for you. An empty team id starts one. */
export type Selection = { kind: "bot"; id: string } | { kind: "newBot" } | { kind: "team"; id: string } | { kind: "inbox" };

const TEAMS = 4;

/** Who works for you, what they do together, and what waits for your word. A bot has a second line only while there is
 *  something to say about it. */
export function BotList({
  bots,
  statuses,
  teams,
  waiting,
  selection,
  onSelect,
  onPacks,
}: {
  bots: Bot[];
  statuses: Map<string, BotStatus>;
  teams: Team[];
  /** Changes waiting for a yes, across all conversations. */
  waiting: number;
  selection: Selection | null;
  onSelect: (next: Selection) => void;
  onPacks: () => void;
}) {
  const [allTeams, setAllTeams] = useState(false);
  return (
    <aside aria-label="Bots" className="page-side overflow-y-auto glass-scroll">
      {waiting > 0 && (
        <div className="pb-3">
          <SideRow active={selection?.kind === "inbox"} onClick={() => onSelect({ kind: "inbox" })} title="等你确认" meta={`${waiting} 件`} tone="accent" />
        </div>
      )}
      <SideHeading
        actions={
          <MenuButton
            label="新建"
            size="sm"
            items={[
              { label: "新建 Bot", onPick: () => onSelect({ kind: "newBot" }) },
              bots.length > 0 && { label: "让几个 Bot 一起做", onPick: () => onSelect({ kind: "team", id: "" }) },
              { label: "导入或导出", apart: true, onPick: onPacks },
            ]}
          >
            <PlusIcon />
          </MenuButton>
        }
      >
        Bots
      </SideHeading>
      {bots.map((b) => {
        const st = statuses.get(b.id)!;
        return (
          <SideRow
            key={b.id}
            active={selection?.kind === "bot" && selection.id === b.id}
            onClick={() => onSelect({ kind: "bot", id: b.id })}
            lead={<BotAvatar bot={b} state={st.state} size={32} title={BOT_STATE_LABEL[st.state]} />}
            title={
              <>
                <span className="font-semibold">{b.handle}</span>
                <span className="ml-2 font-normal text-[var(--text-muted)]">{b.name}</span>
              </>
            }
            meta={st.state === "idle" ? undefined : st.line}
            tone={toneOf(st.state)}
          />
        );
      })}
      {teams.length > 0 && (
        <div className="pt-5">
          <SideHeading>一起做的事</SideHeading>
          {(allTeams ? teams : teams.slice(0, TEAMS)).map((t) => (
            <SideRow
              key={t.id}
              active={selection?.kind === "team" && selection.id === t.id}
              onClick={() => onSelect({ kind: "team", id: t.id })}
              title={teamTitle(t)}
              meta={t.status === "done" ? undefined : TEAM_STATUS_LABEL[t.status]}
              tone={toneOf(teamLive(t) ? "waiting" : t.status === "failed" ? "blocked" : "idle")}
            />
          ))}
          {teams.length > TEAMS && !allTeams && (
            <button type="button" onClick={() => setAllTeams(true)} className="ui-link px-row py-2 text-ui">
              更早的 {teams.length - TEAMS} 件
            </button>
          )}
        </div>
      )}
    </aside>
  );
}
