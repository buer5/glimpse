import { MemoriesMore, MemoryForm, MemoryRow, useMemories } from "../../shared/memories";
import { Choice } from "../../shared/menu";
import { EmptyState, SearchField } from "../../shared/ui";
import { PageHead } from "../shell/Header";

/** What Glimpse remembers about you; it goes along with every conversation it fits. */
export function MemoryPage() {
  const memories = useMemories();
  const { ready, load, category, setCategory, categories, query, setQuery, shown, says } = memories;
  return (
    <>
      <PageHead title="记忆本" actions={<MemoriesMore memories={memories} />} />
      <div className="panel-tools">
        <SearchField label="搜索记忆" value={query} onChange={setQuery}>
          <Choice
            label="哪类记忆"
            value={category}
            options={[{ id: "", label: "全部分类" }, ...categories.map((c) => ({ id: c.id, label: c.id, hint: String(c.count) }))]}
            onChange={setCategory}
          />
        </SearchField>
      </div>
      <div className="panel-page glass-scroll">
        {ready && shown.length === 0 && <EmptyState>{says}</EmptyState>}
        {shown.map((m) => (
          <MemoryRow key={m.id} memory={m} named={!category} onChanged={load} />
        ))}
      </div>
      <div className="panel-foot">
        <MemoryForm category={category} onSaved={load} />
      </div>
    </>
  );
}
