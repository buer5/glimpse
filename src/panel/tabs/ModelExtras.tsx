import { useEffect, useState } from "react";
import { DEFAULT_USD_CNY, setUsdToCny, usdToCny } from "../../shared/currency";
import { CustomSelect } from "../../shared/CustomSelect";
import { EditIcon, PlusIcon, TrashIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { ModelPricing, ModelProfileView } from "../../shared/types";
import { Group } from "./settingsUi";

/** Saved model setups: pick one to put it in use, or save the one in use under a name. */
export function ProfilesBlock({ dirty, onSwitched }: { dirty: boolean; onSwitched: () => void }) {
  const [profiles, setProfiles] = useState<ModelProfileView[]>([]);
  const [naming, setNaming] = useState<string | null>(null);
  const [err, setErr] = useState("");
  useEffect(() => {
    api.listModelProfiles().then(setProfiles).catch(() => {});
  }, []);
  const run = (op: Promise<ModelProfileView[]>, after?: () => void) =>
    op
      .then((next) => {
        setProfiles(next);
        setErr("");
        after?.();
      })
      .catch((e) => setErr(String(e)));
  const active = profiles.find((p) => p.active);
  const options = [
    ...(active ? [] : [{ value: "", label: "当前设置（未保存为配置）" }]),
    ...profiles.map((p) => ({ value: p.id, label: p.name, description: `${p.deep_model} · ${p.light_model}` })),
  ];

  return (
    <div className="ui-block space-y-1.5">
      <div className="flex items-center gap-2">
        <span className="ui-label !mb-0 shrink-0">配置</span>
        {naming === null ? (
          <>
            <CustomSelect
              ariaLabel="切换模型配置"
              className="min-w-0 flex-1"
              value={active?.id ?? ""}
              options={options}
              disabled={profiles.length === 0}
              onChange={(id) => id && run(api.switchModelProfile(id), onSwitched)}
            />
            {active && (
              <button
                type="button"
                title={`删除配置「${active.name}」，当前设置保持不变`}
                onClick={() => run(api.deleteModelProfile(active.id))}
                className="ui-icon-btn shrink-0"
              >
                <TrashIcon className="w-3.5 h-3.5" />
              </button>
            )}
            <button
              type="button"
              disabled={dirty}
              title={dirty ? "先保存当前修改，再存为配置" : "把当前的 Provider、地址、模型和密钥存成一套配置"}
              onClick={() => setNaming(active?.name ?? "")}
              className="shrink-0 h-7 px-2.5 rounded-[6px] text-[11.5px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] cursor-pointer disabled:opacity-40 disabled:pointer-events-none"
            >
              存为配置
            </button>
          </>
        ) : (
          <form
            className="min-w-0 flex-1 flex items-center gap-1.5"
            onSubmit={(e) => {
              e.preventDefault();
              run(api.saveModelProfile(naming), () => setNaming(null));
            }}
          >
            <input
              autoFocus
              value={naming}
              maxLength={20}
              onChange={(e) => setNaming(e.target.value)}
              onKeyDown={(e) => e.key === "Escape" && setNaming(null)}
              placeholder="如：主力深度、日常省钱、公司中转"
              className="ui-input min-w-0 flex-1"
            />
            <button type="submit" className="ui-btn-primary !h-7 !px-3 shrink-0">
              保存
            </button>
          </form>
        )}
      </div>
      {err && <div className="text-[11px] text-[var(--danger)]">{err}</div>}
    </div>
  );
}

const PRICE_FIELDS: { key: keyof Omit<ModelPricing, "model">; label: string }[] = [
  { key: "input_micros", label: "输入" },
  { key: "cache_write_micros", label: "缓存写" },
  { key: "cache_read_micros", label: "缓存命中" },
  { key: "output_micros", label: "输出" },
];

const dollars = (micros: number) => String(Number((micros / 1e6).toFixed(4)));
const micros = (text: string) => Math.max(0, Math.round(Number(text) * 1e6) || 0);

/** Per-model prices in dollars per million tokens, for `/cost`; reasoning is billed as output. */
export function PricingGroup() {
  const [prices, setPrices] = useState<ModelPricing[]>([]);
  const [builtin, setBuiltin] = useState<ModelPricing[]>([]);
  const [draft, setDraft] = useState<Record<string, string>>({ model: "" });
  const [rate, setRate] = useState(() => String(usdToCny()));
  const [msg, setMsg] = useState("");
  const reload = () => api.listPricing().then(setPrices).catch((e) => setMsg(String(e)));
  useEffect(() => {
    reload();
    api.builtinPricing().then(setBuiltin).catch(() => {});
  }, []);
  const own = new Set(prices.map((p) => p.model.toLowerCase()));
  const shownBuiltin = builtin.filter((p) => !own.has(p.model));
  const editFrom = (p: ModelPricing) =>
    setDraft({
      model: p.model,
      ...Object.fromEntries(PRICE_FIELDS.map((f) => [f.key, dollars(p[f.key])])),
    });
  const add = () => {
    const pricing: ModelPricing = {
      model: (draft.model ?? "").trim(),
      input_micros: micros(draft.input_micros ?? ""),
      cache_write_micros: micros(draft.cache_write_micros ?? ""),
      cache_read_micros: micros(draft.cache_read_micros ?? ""),
      output_micros: micros(draft.output_micros ?? ""),
    };
    api
      .upsertPricing(pricing)
      .then(() => {
        setDraft({ model: "" });
        setMsg("");
        return reload();
      })
      .catch((e) => setMsg(String(e)));
  };

  return (
    <Group
      title="单价"
      aside={<span className="font-normal text-[10.5px] text-[var(--text-muted)]">美元 / 百万 token · 推理按输出计</span>}
    >
      <div className="ui-block space-y-1.5 text-[11.5px]">
        <div className="grid grid-cols-[1fr_repeat(4,3.6rem)_1.5rem] gap-1.5 text-[10.5px] text-[var(--text-muted)]">
          <span>模型</span>
          {PRICE_FIELDS.map((f) => (
            <span key={f.key} className="text-right">
              {f.label}
            </span>
          ))}
          <span />
        </div>
        {prices.map((p) => (
          <div key={p.model} className="grid grid-cols-[1fr_repeat(4,3.6rem)_1.5rem] gap-1.5 items-center">
            <span className="truncate font-mono-num">{p.model}</span>
            {PRICE_FIELDS.map((f) => (
              <span key={f.key} className="text-right font-mono-num tabular-nums">
                {dollars(p[f.key])}
              </span>
            ))}
            <button type="button" title="删除" onClick={() => api.deletePricing(p.model).then(reload)} className="ui-icon-btn !w-6 !h-6">
              <TrashIcon className="w-3 h-3" />
            </button>
          </div>
        ))}
        {shownBuiltin.map((p) => (
          <div
            key={p.model}
            title="内置价格（厂商官网标价）"
            className="grid grid-cols-[1fr_repeat(4,3.6rem)_1.5rem] gap-1.5 items-center text-[var(--text-muted)]"
          >
            <span className="truncate font-mono-num">{p.model}</span>
            {PRICE_FIELDS.map((f) => (
              <span key={f.key} className="text-right font-mono-num tabular-nums">
                {dollars(p[f.key])}
              </span>
            ))}
            <button type="button" title="改成自己的价格" onClick={() => editFrom(p)} className="ui-icon-btn !w-6 !h-6">
              <EditIcon className="w-3 h-3" />
            </button>
          </div>
        ))}
        <form
          className="grid grid-cols-[1fr_repeat(4,3.6rem)_1.5rem] gap-1.5 items-center"
          onSubmit={(e) => {
            e.preventDefault();
            add();
          }}
        >
          <input
            value={draft.model ?? ""}
            onChange={(e) => setDraft({ ...draft, model: e.target.value })}
            placeholder="模型名，或 claude-* 这样的前缀"
            spellCheck={false}
            className="ui-input !h-7 font-mono-num"
          />
          {PRICE_FIELDS.map((f) => (
            <input
              key={f.key}
              type="number"
              min={0}
              step="any"
              value={draft[f.key] ?? ""}
              onChange={(e) => setDraft({ ...draft, [f.key]: e.target.value })}
              className="ui-input !h-7 !px-1.5 text-right font-mono-num"
            />
          ))}
          <button type="submit" title="添加或更新这个模型的单价" disabled={!draft.model?.trim()} className="ui-icon-btn !w-6 !h-6 disabled:opacity-40">
            <PlusIcon className="w-3.5 h-3.5" />
          </button>
        </form>
        <div className="flex items-center justify-between gap-2 pt-1">
          <label className="flex items-center gap-1.5 text-[var(--text-secondary)]">
            汇率 1 美元 =
            <input
              type="number"
              min={0.01}
              step="any"
              value={rate}
              onChange={(e) => {
                setRate(e.target.value);
                setUsdToCny(Number(e.target.value));
              }}
              placeholder={String(DEFAULT_USD_CNY)}
              className="ui-input !h-7 !w-16 text-right font-mono-num"
            />
            元
          </label>
          <button
            type="button"
            onClick={() =>
              api
                .exportLedgerCsv()
                .then((path) => path && setMsg(`已导出到 ${path}`))
                .catch((e) => setMsg(String(e)))
            }
            className="h-7 px-2.5 rounded-[6px] text-[11.5px] text-[var(--text-secondary)] hover:bg-[var(--bg-subtle)] hover:text-[var(--text-primary)] cursor-pointer"
          >
            导出近 31 天明细
          </button>
        </div>
        {msg && <div className="text-[11px] text-[var(--text-muted)] break-all">{msg}</div>}
      </div>
    </Group>
  );
}
