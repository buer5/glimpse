import { useCallback, useEffect, useMemo, useState, type Dispatch, type ReactNode, type SetStateAction } from "react";
import { api } from "../../shared/ipc";
import type { Artifact, Bot, BotThread, PendingCard, Routine, SkillPack, Team } from "../../shared/types";
import { beginRun, useRunning, useTurns } from "../chat/live";
import { TemplatePackDialog } from "../TemplatePackDialog";
import { BotForm, NEW_BOT } from "./BotForm";
import { BotList, type Selection } from "./BotList";
import { BotRoom } from "./BotRoom";
import { BotSide } from "./BotSide";
import { Inbox } from "./Inbox";
import { NewTeam } from "./NewTeam";
import { statusOf } from "./status";
import { TeamBoard } from "./TeamBoard";

/** What this page has open. Kept by the window, so it is still there after a look at another page. */
export interface BotsView {
  /** The first bot until you pick one. A team with an empty id is a new one. */
  picked: Selection | null;
  /** What a new team starts with. */
  seed: { projectId?: string | null };
  /** Shows the settings of the picked bot instead of its conversation. */
  editing?: boolean;
  /** Text for the box of the picked bot. */
  draft?: { text: string; n: number } | null;
}

/** Whether a bot's conversation is what the page shows. */
export const inRoom = (view: BotsView) => !view.editing && (view.picked === null || view.picked.kind === "bot");

const SEEN_KEY = "glimpse.bots.seen";
const SIDE_KEY = "glimpse.bots.panel";

/** When you last looked in on each bot, in unix seconds. */
function useSeen() {
  const [seen, setSeen] = useState<Record<string, number>>(() => JSON.parse(localStorage.getItem(SEEN_KEY) ?? "{}"));
  const mark = useCallback((id: string) => {
    setSeen((cur) => {
      const next = { ...cur, [id]: Math.floor(Date.now() / 1000) };
      localStorage.setItem(SEEN_KEY, JSON.stringify(next));
      return next;
    });
  }, []);
  return { seen, mark };
}

/** The bots: each has a conversation of its own, works by itself, and can be watched or taken over. */
export function BotsPage({
  view,
  onView,
  browser,
  onToggleBrowser,
}: {
  view: BotsView;
  onView: Dispatch<SetStateAction<BotsView>>;
  /** The built-in browser, beside the bot's conversation while it is open. */
  browser: ReactNode;
  onToggleBrowser: () => void;
}) {
  const { picked, seed, editing, draft } = view;
  const [packsOpen, setPacksOpen] = useState(false);
  const [sideOpen, setSideOpen] = useState(() => localStorage.getItem(SIDE_KEY) === "1");
  const [bots, setBots] = useState<Bot[]>([]);
  const [threads, setThreads] = useState<BotThread[]>([]);
  const [routines, setRoutines] = useState<Routine[]>([]);
  const [skills, setSkills] = useState<SkillPack[]>([]);
  const [made, setMade] = useState<Artifact[]>([]);
  const [pending, setPending] = useState<PendingCard[]>([]);
  const [teams, setTeams] = useState<Team[]>([]);
  const { seen, mark } = useSeen();

  const load = useCallback(() => {
    api.listBots().then(setBots).catch(() => {});
    api.listBotThreads().then(setThreads).catch(() => {});
    api.listRoutines().then(setRoutines).catch(() => {});
    api.listSkills().then(setSkills).catch(() => {});
    api.listArtifacts().then(setMade).catch(() => {});
    api.listPendingCards().then(setPending).catch(() => {});
    api.listTeams().then(setTeams).catch(() => {});
  }, []);
  const turns = useTurns();
  const running = useRunning();
  useEffect(() => {
    load();
    const subs = [api.onTeamUpdated(load), api.onLifeUpdated(load), api.onAgentEvent((ev) => ev.kind === "done" && load())];
    return () => {
      subs.forEach((un) => un.then((fn) => fn()));
    };
  }, [load]);

  const select = (next: Selection | null, start: BotsView["seed"] = {}) => onView({ picked: next, seed: start });
  const edit = (on: boolean) => onView((cur) => ({ ...cur, editing: on }));
  const draftTaken = useCallback(() => onView((cur) => ({ ...cur, draft: null })), [onView]);

  const threadOf = useMemo(() => new Map(threads.map((t) => [t.bot_id, t])), [threads]);
  const statuses = useMemo(
    () =>
      new Map(
        bots.map((bot) => {
          const thread = threadOf.get(bot.id);
          return [
            bot.id,
            statusOf({
              bot,
              thread,
              run: thread && turns[thread.session_id],
              running: thread !== undefined && running.has(thread.session_id),
              failed: routines.find((r) => r.bot_id === bot.id && r.last_failed),
              seenAt: seen[bot.id] ?? 0,
            }),
          ];
        })
      ),
    [bots, threadOf, routines, turns, running, seen]
  );

  const selection: Selection | null = picked ?? (bots.length > 0 ? { kind: "bot", id: bots[0].id } : null);
  const bot = selection?.kind === "bot" ? bots.find((b) => b.id === selection.id) : undefined;
  const thread = bot && threadOf.get(bot.id);

  // What it finishes while you watch counts as seen.
  const unseen = bot && statuses.get(bot.id)?.state === "done" ? bot.id : null;
  useEffect(() => {
    if (unseen) mark(unseen);
  }, [unseen, mark]);

  const ownRoutines = bot ? routines.filter((r) => r.bot_id === bot.id) : [];
  const beside = inRoom(view) && browser;
  // The browser takes the place of the panel about the bot.
  const about = sideOpen && !beside;
  const toggleAbout = () => {
    if (beside) onToggleBrowser();
    localStorage.setItem(SIDE_KEY, about ? "0" : "1");
    setSideOpen(!about);
  };

  return (
    <div className="page-columns" data-browser={Boolean(beside)}>
      <BotList
        bots={bots}
        statuses={statuses}
        teams={teams}
        waiting={pending.length}
        selection={selection}
        onSelect={select}
        onDeleteTeam={(id) =>
          void api.deleteTeam(id).then(() => {
            load();
            if (selection?.kind === "team" && selection.id === id) select(null);
          })
        }
        onPacks={() => setPacksOpen(true)}
      />

      {selection?.kind === "inbox" && <Inbox list={pending} />}

      {(selection?.kind === "newBot" || (bot && editing)) && (
        <BotForm
          key={bot?.id ?? "new"}
          bot={bot ?? NEW_BOT}
          onDone={(saved) => {
            load();
            if (saved) select({ kind: "bot", id: saved.id });
            else if (bot) edit(false);
            else select(null);
          }}
          onDeleted={() => {
            load();
            select(null);
          }}
        />
      )}

      {bot && !editing && (
        <>
          <BotRoom
            key={bot.id}
            bot={bot}
            thread={thread}
            status={statuses.get(bot.id)!}
            draft={draft ?? null}
            onDraftTaken={draftTaken}
            sideOpen={about}
            onToggleSide={toggleAbout}
            browsing={Boolean(beside)}
            onToggleBrowser={onToggleBrowser}
            onEdit={() => edit(true)}
            onTeam={() => select({ kind: "team", id: "" })}
            onStarted={(sid) => {
              beginRun(sid);
              load();
            }}
          />
          {about && (
            <BotSide
              bot={bot}
              routines={ownRoutines}
              unowned={routines.filter((r) => !r.bot_id)}
              skills={skills.filter((s) => s.bot_ids.includes(bot.id))}
              made={made.filter((a) => a.routine_id !== null && ownRoutines.some((r) => r.id === a.routine_id))}
              onChanged={load}
              onEdit={() => edit(true)}
              onClose={toggleAbout}
            />
          )}
          {beside}
        </>
      )}

      {selection?.kind === "team" &&
        (selection.id ? (
          <TeamBoard
            key={selection.id}
            teamId={selection.id}
            bots={bots}
            onStarted={(id) => {
              load();
              select({ kind: "team", id });
            }}
            onDeleted={() => {
              load();
              select(null);
            }}
          />
        ) : (
          bots.length > 0 && (
            <NewTeam
              key={seed.projectId ?? ""}
              bots={bots}
              projectId={seed.projectId}
              onStarted={(id) => {
                load();
                select({ kind: "team", id });
              }}
            />
          )
        ))}

      {packsOpen && <TemplatePackDialog onClose={() => setPacksOpen(false)} onImported={load} />}
    </div>
  );
}
