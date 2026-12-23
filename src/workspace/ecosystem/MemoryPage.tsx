import { MemoriesMore, MemoryForm, MemoryRow, useMemories } from "../../shared/memories";
import { SideRow } from "../../shared/panels";
import { EmptyState, SearchField } from "../../shared/ui";
import { PageActions } from "../shell/Page";

/** What Glimpse remembers about you, by kind; it goes along with every conversation it fits. */
export function MemoryPage() {
  const memories = useMemories();
  const { ready, load, category, setCategory, categories, query, setQuery, shown, says } = memories;
  return (
    <div className="page-columns">
      <PageActions>
        <MemoriesMore memories={memories} />
      </PageActions>
      <aside aria-label="分类" className="page-side">
        <SearchField label="搜索记忆" value={query} onChange={setQuery} className="mb-2" />
        <SideRow active={category === ""} onClick={() => setCategory("")} title="全部" />
        {categories.map((c) => (
          <SideRow key={c.id} active={category === c.id} onClick={() => setCategory(c.id)} title={c.id} count={c.count || undefined} />
        ))}
      </aside>
      <section aria-label="记忆" className="ui-panel ui-panel-rows flex-1 min-h-0 overflow-y-auto glass-scroll">
        <MemoryForm quiet category={category} onSaved={load} />
        <div className="pt-2">
          {ready && shown.length === 0 && <EmptyState>{says}</EmptyState>}
          {shown.map((m) => (
            <MemoryRow key={m.id} memory={m} named={!category} onChanged={load} />
          ))}
        </div>
      </section>
    </div>
  );
}
