import { useEffect, useState } from "react";
import { SOURCE_LABEL } from "../../shared/format";
import { api } from "../../shared/ipc";
import { Segmented } from "../../shared/ui";
import { Choice, MoreButton } from "../../shared/menu";
import { Page, PageActions } from "../shell/Page";
import { SessionsDashboard } from "../token/SessionsDashboard";
import { hudTheme } from "../token/theme";
import { RANGES, UsageDashboard, type RangeId } from "../token/UsageDashboard";

const VIEWS = [
  { id: "usage", label: "总览" },
  { id: "sessions", label: "按会话" },
] as const;
type View = (typeof VIEWS)[number]["id"];

function useLightTheme(): boolean {
  const read = () => !document.documentElement.classList.contains("dark");
  const [light, setLight] = useState(read);
  useEffect(() => {
    const watch = new MutationObserver(() => setLight(read()));
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    return () => watch.disconnect();
  }, []);
  return light;
}

/** Tokens and money spent, over time and by conversation. */
export function UsagePage() {
  const [view, setView] = useState<View>("usage");
  const [range, setRange] = useState<RangeId>("7d");
  /** What the tokens were spent on; empty for everything. */
  const [source, setSource] = useState("");
  const [note, setNote] = useState("");
  const theme = hudTheme(useLightTheme());
  return (
    <>
      <PageActions>
        {note && (
          <span title={note} className="max-w-[320px] truncate text-ui text-[var(--text-muted)]">
            {note}
          </span>
        )}
        {view === "usage" && <Choice label="看哪段时间" value={range} options={RANGES} onChange={setRange} />}
        <Segmented label="怎么看" value={view} options={VIEWS} onChange={setView} />
        <MoreButton
          size="md"
          items={[
            {
              label: "只看一种用途",
              hint: SOURCE_LABEL[source],
              choices: [
                { label: "全部用途", checked: source === "", onPick: () => setSource("") },
                ...Object.entries(SOURCE_LABEL).map(([id, label]) => ({ label, checked: id === source, onPick: () => setSource(id) })),
              ],
            },
            {
              label: "导出 CSV",
              onPick: () =>
                void api
                  .exportLedgerCsv()
                  .then((path) => path && setNote(`已导出到 ${path}`))
                  .catch((e) => setNote(String(e))),
            },
          ]}
        />
      </PageActions>
      {view === "usage" ? (
        <Page>
          <UsageDashboard theme={theme} range={range} source={source} onSource={setSource} />
        </Page>
      ) : (
        <SessionsDashboard theme={theme} source={source} onSource={setSource} />
      )}
    </>
  );
}
