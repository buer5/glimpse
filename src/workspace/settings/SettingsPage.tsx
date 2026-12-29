import { useEffect, useRef, useState } from "react";
import type { PageId } from "../shell/routes";
import { SideRow } from "../../shared/panels";
import type { TourId } from "../Tour";
import type { Request } from "../WorkspaceApp";
import { AgentsSection } from "./AgentsSection";
import { CalendarSection } from "./CalendarSection";
import { GeneralSection } from "./GeneralSection";
import { ModelSection } from "./ModelSection";
import { NotifySection } from "./NotifySection";
import { PrivacySection } from "./PrivacySection";
import { SelectionSection } from "./SelectionSection";
import { SETTINGS_SECTIONS, type SettingsSection } from "./sections";
import { ShortcutsSection } from "./ShortcutsSection";
import { useConfig } from "./stored";
import { VoiceSection } from "./VoiceSection";

/** Every setting there is, saved the moment it changes; only the model connection waits for its own 保存. The first
 *  panel of a part holds what is changed most, the others fold down to a line. */
export function SettingsPage({ request, onGo, onTour }: { request: Request<{ section: SettingsSection }> | null; onGo: (page: PageId) => void; onTour: (tour: TourId) => void }) {
  const [section, setSection] = useState<SettingsSection>(request?.section ?? "model");
  const { cfg, error, load, update } = useConfig();
  const [unsaved, setUnsaved] = useState(false);
  const scroller = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (request) setSection(request.section);
  }, [request]);
  useEffect(() => {
    scroller.current?.scrollTo({ top: 0 });
  }, [section]);

  const config = cfg && { cfg, error, load, update };
  return (
    <div className="page-columns">
      <nav aria-label="设置" className="page-side !w-[216px] overflow-y-auto glass-scroll">
        {SETTINGS_SECTIONS.map((s) => (
          <SideRow
            key={s.id}
            active={section === s.id}
            onClick={() => setSection(s.id)}
            title={s.label}
            {...(s.id === "model" && unsaved && section !== "model" && { meta: "有修改还没保存", tone: "accent" as const })}
          />
        ))}
      </nav>
      <div ref={scroller} role="region" aria-label={SETTINGS_SECTIONS.find((s) => s.id === section)!.label} className="flex-1 min-w-0 -mb-2 overflow-y-auto glass-scroll">
        <div className="mx-auto max-w-[776px] px-2 pb-10">
          {error && (
            <p role="alert" className="sticky top-0 z-10 px-5 py-2 bg-[var(--bg-canvas)] text-[var(--danger)]">
              没保存上：{error}
            </p>
          )}
          {config && (
            <>
              {/* Kept while another part shows: what is typed here is not saved yet. */}
              <div hidden={section !== "model"} className="space-y-2">
                <ModelSection config={config} onDirty={setUnsaved} />
              </div>
              <div key={section} className="space-y-2">
                {section === "privacy" && <PrivacySection config={config} />}
                {section === "voice" && <VoiceSection />}
                {section === "agents" && <AgentsSection config={config} onOpenMcp={() => onGo("mcp")} />}
                {section === "calendar" && <CalendarSection />}
                {section === "notify" && <NotifySection config={config} />}
                {section === "selection" && <SelectionSection />}
                {section === "shortcuts" && <ShortcutsSection config={config} />}
                {section === "general" && <GeneralSection config={config} onTour={onTour} />}
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
