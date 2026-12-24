import { useState } from "react";
import { BOT_STATE_LABEL, BotAvatar } from "../../shared/BotAvatar";
import { PlusIcon } from "../../shared/icons";
import type { Bot, Team } from "../../shared/types";
import { ConfirmDelete, MenuButton } from "../../shared/menu";
import { SideHeading, SideRow } from "../../shared/panels";
import { IconButton } from "../../shared/ui";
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
  onDeleteTeam,
  onPacks,
}: {
  bots: Bot[];
  statuses: Map<string, BotStatus>;
  teams: Team[];
  /** Changes waiting for a yes, across all conversations. */
  waiting: number;
  selection: Selection | null;
  onSelect: (next: Selection) => void;
  onDeleteTeam: (id: string) => void;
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
      <div data-tour="bots" className="rounded-[var(--r-row)]">
        <SideHeading
          actions={
            <MenuButton
              label="新建"
              size="sm"
              items={[
                { label: "新建 Bot", onPick: () => onSelect({ kind: "newBot" }) },
                bots.length > 0 && { label: "新建 Team", onPick: () => onSelect({ kind: "team", id: "" }) },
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
      </div>
      {bots.length > 0 && (
        <div data-tour="team" className="mt-5 rounded-[var(--r-row)]">
          <SideHeading
            actions={
              teams.length > 0 && (
                <IconButton label="新建 Team" size="sm" onClick={() => onSelect({ kind: "team", id: "" })}>
                  <PlusIcon />
                </IconButton>
              )
            }
          >
            Team
          </SideHeading>
          {teams.length === 0 && (
            <SideRow
              active={selection?.kind === "team"}
              onClick={() => onSelect({ kind: "team", id: "" })}
              lead={
                <span className="flex -space-x-2.5">
                  {bots.slice(0, 3).map((b) => (
                    <BotAvatar key={b.id} bot={b} state="idle" size={24} frozen />
                  ))}
                </span>
              }
              title="让几个 Bot 一起聊、一起做"
            />
          )}
          {(allTeams ? teams : teams.slice(0, TEAMS)).map((t) => (
            <div key={t.id} className="side-more">
              <SideRow
                active={selection?.kind === "team" && selection.id === t.id}
                onClick={() => onSelect({ kind: "team", id: t.id })}
                lead={
                  <span className="flex -space-x-2.5">
                    {bots
                      .filter((b) => t.members.includes(b.id))
                      .slice(0, 3)
                      .map((b) => (
                        <BotAvatar key={b.id} bot={b} state={teamLive(t) ? "working" : "idle"} size={24} frozen={!teamLive(t)} />
                      ))}
                  </span>
                }
                title={teamTitle(t)}
                meta={t.status === "done" ? undefined : TEAM_STATUS_LABEL[t.status]}
                tone={toneOf(teamLive(t) ? "waiting" : t.status === "failed" ? "blocked" : "idle")}
              />
              <ConfirmDelete size="xs" label={`删除 ${teamTitle(t)}`} onConfirm={() => onDeleteTeam(t.id)} />
            </div>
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
