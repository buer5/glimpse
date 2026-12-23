import { useCallback, useEffect, useState } from "react";
import { PlusIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { Bot, SkillPack } from "../../shared/types";
import { MenuButton } from "../../shared/menu";
import { SideHeading, SideRow } from "../../shared/panels";
import { SearchField } from "../../shared/ui";
import { TemplatePackDialog } from "../TemplatePackDialog";
import { SkillEditor } from "./SkillEditor";

/** A list this long is searched rather than read. */
const LONG = 8;

/** Skill packs: ways of working that the agent and the bots can be given. */
export function SkillsPage({ packRequest }: { /** Changes when the import and export dialog is asked for. */ packRequest: number }) {
  const [skills, setSkills] = useState<SkillPack[] | null>(null);
  const [bots, setBots] = useState<Bot[]>([]);
  const [query, setQuery] = useState("");
  /** An empty id is a new one; `null` is the first there is. */
  const [picked, setPicked] = useState<string | null>(null);
  const [packsOpen, setPacksOpen] = useState(false);
  const load = useCallback(() => {
    api.listSkills().then(setSkills).catch(() => {});
    api.listBots().then(setBots).catch(() => {});
  }, []);
  useEffect(load, [load]);
  useEffect(() => {
    if (packRequest) setPacksOpen(true);
  }, [packRequest]);

  const q = query.trim().toLowerCase();
  const shown = skills?.filter((s) => [s.name, s.slug, s.description, ...s.tools].some((t) => t.toLowerCase().includes(q))) ?? [];
  const skill = picked === "" ? null : (skills?.find((s) => s.id === picked) ?? skills?.[0] ?? null);

  return (
    <div className="page-columns">
      <aside aria-label="技能包" className="page-side">
        {(skills?.length ?? 0) > LONG && <SearchField label="搜索技能包" value={query} onChange={setQuery} className="mb-2" />}
        <SideHeading
          actions={
            <MenuButton
              label="新建"
              size="sm"
              items={[
                { label: "新建技能包", onPick: () => setPicked("") },
                { label: "导入或导出", apart: true, onPick: () => setPacksOpen(true) },
              ]}
            >
              <PlusIcon />
            </MenuButton>
          }
        >
          技能包
        </SideHeading>
        <div className="flex-1 min-h-0 overflow-y-auto glass-scroll flex flex-col">
          {shown.map((s) => (
            <SideRow key={s.id} active={s === skill} onClick={() => setPicked(s.id)} title={s.name} />
          ))}
          {q && shown.length === 0 && <p className="px-row py-2 text-ui text-[var(--text-muted)]">没有找到</p>}
        </div>
      </aside>
      {skills && (
        <SkillEditor
          key={skill?.id ?? "new"}
          skill={skill}
          bots={bots}
          onSaved={(id) =>
            void api.listSkills().then((list) => {
              setSkills(list);
              setPicked(id);
            })
          }
          onChanged={load}
          onRemoved={() => {
            setPicked(null);
            load();
          }}
        />
      )}
      {packsOpen && <TemplatePackDialog onClose={() => setPacksOpen(false)} onImported={load} />}
    </div>
  );
}
