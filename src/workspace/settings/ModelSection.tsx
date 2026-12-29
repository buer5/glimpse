import { useEffect, useState, type ReactNode } from "react";
import { DEFAULT_USD_CNY, setUsdToCny, usdToCny } from "../../shared/currency";
import { formatM } from "../../shared/format";
import { ChevronDownIcon, EditIcon, PlusIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { NumberInput } from "../../shared/Pickers";
import type {
  ConfigView,
  HardwareProfile,
  LocalEndpointProbe,
  LocalModelSpec,
  ModelPricing,
  ModelProfileView,
  ProviderKind,
  UsageSummary,
  UseApiConfigView,
  UseApiRoutingMode,
} from "../../shared/types";
import { IconButton, InlineEdit } from "../../shared/ui";
import { Choice, ConfirmDelete, MenuButton } from "../../shared/menu";
import { Unfold } from "../../shared/panels";
import { Group, inUnit, Note, NumberField, Panel, Row, Toggle } from "./fields";
import { useControl, type Config } from "./stored";

const PROVIDERS: readonly { id: ProviderKind; label: string }[] = [
  { id: "OpenAiCompatible", label: "OpenAI 兼容" },
  { id: "Gemini", label: "Gemini" },
  { id: "Claude", label: "Claude" },
];

const PROVIDER_URL: Record<ProviderKind, string> = {
  OpenAiCompatible: "https://api.openai.com/v1",
  Gemini: "https://generativelanguage.googleapis.com",
  Claude: "https://api.anthropic.com",
};

/** Fields that only make sense together, so they wait for 保存. `dirty` until then. */
function useDraft<T extends Record<string, string>>(stored: T) {
  const [draft, setDraft] = useState(stored);
  const key = JSON.stringify(stored);
  // What was saved here or elsewhere replaces the draft.
  useEffect(() => setDraft(JSON.parse(key)), [key]);
  return {
    draft,
    set: (patch: Partial<T>) => setDraft((d) => ({ ...d, ...patch })),
    reset: () => setDraft(stored),
    dirty: Object.keys(stored).some((k) => draft[k].trim() !== stored[k]),
  };
}

/** Keeps or drops what was changed; there only while something was. */
function DraftActions({ dirty, busy, onReset }: { dirty: boolean; busy: boolean; onReset: () => void }) {
  return (
    <Unfold open={dirty}>
      <div className="px-row pt-2 pb-2.5 flex justify-end gap-1.5">
        <button type="button" onClick={onReset} className="ui-btn">
          放弃修改
        </button>
        <button type="submit" disabled={busy} className="ui-btn-primary">
          保存
        </button>
      </div>
    </Unfold>
  );
}

function TextRow({ title, desc, value, placeholder, onChange }: { title: string; desc?: string; value: string; placeholder?: string; onChange: (v: string) => void }) {
  return (
    <Row title={title} desc={desc}>
      <input aria-label={title} title={value || undefined} spellCheck={false} value={value} placeholder={placeholder} onChange={(e) => onChange(e.target.value)} className="ui-input font-code !w-[320px]" />
    </Row>
  );
}

/** The key is write-only: what is stored shows masked, and typing replaces it. */
function KeyRow({
  value,
  masked,
  empty = "还没填",
  onChange,
  onClear,
}: {
  value: string;
  masked: string | null;
  /** Says what happens while there is no key. */
  empty?: string;
  onChange: (v: string) => void;
  onClear: () => void;
}) {
  return (
    <Row title="API Key" desc="加密后只存在本机">
      {masked && (
        <span className="on-point">
          <ConfirmDelete size="sm" label="清除密钥" confirm="清除这个密钥" onConfirm={onClear} />
        </span>
      )}
      <input
        type="password"
        aria-label="API Key"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={masked ? `已保存 ${masked}` : empty}
        className="ui-input font-code !w-[260px]"
      />
    </Row>
  );
}

/** Saved model setups: pick one to put it in use, or save the one in use under a name. */
function Profiles({ dirty, onSwitched }: { dirty: boolean; onSwitched: () => void }) {
  const [profiles, setProfiles] = useState<ModelProfileView[]>([]);
  const [naming, setNaming] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    api.listModelProfiles().then(setProfiles).catch(() => {});
  }, []);
  const run = (op: Promise<ModelProfileView[]>, after?: () => void) =>
    void op
      .then((next) => {
        setProfiles(next);
        setError("");
        after?.();
      })
      .catch((e) => setError(String(e)));
  const active = profiles.find((p) => p.active);
  const others = profiles.filter((p) => !p.active);
  const backup = others.find((p) => p.backup);
  return (
    <>
      <Row title="配置" desc="把接口、模型和密钥存成一套，随时换" state={error} tone="danger">
        {naming ? (
          <div className="w-[260px]">
            <InlineEdit
              label="配置的名字"
              value={active?.name ?? ""}
              onSave={(name) => run(api.saveModelProfile(name), () => setNaming(false))}
              onCancel={() => setNaming(false)}
            />
          </div>
        ) : (
          <MenuButton
            label="切换配置"
            className="ui-trigger ui-choice shrink-0"
            items={[
              ...profiles.map((p) => ({ label: p.name, hint: p.deep_model, checked: p.active, onPick: () => !p.active && run(api.switchModelProfile(p.id), onSwitched) })),
              { label: "把现在的存成一套", hint: dirty ? "先保存修改" : undefined, apart: profiles.length > 0, disabled: dirty, onPick: () => setNaming(true) },
              active && {
                label: "删除这一套",
                tone: "danger",
                ask: { note: "正在用的接口和模型不变。", confirm: `删除「${active.name}」` },
                onPick: () => run(api.deleteModelProfile(active.id)),
              },
            ]}
          >
            {active?.name ?? "还没存"}
            <ChevronDownIcon className="w-3.5 h-3.5" />
          </MenuButton>
        )}
      </Row>
      <Row title="备用" desc="接口限流、余额用完或连不上时，自动换这一套接着回答，两分钟后再试原来的">
        <MenuButton
          label="备用配置"
          className="ui-trigger ui-choice shrink-0"
          items={[
            { label: "不用备用", checked: !backup, onPick: () => backup && run(api.setBackupProfile(null)) },
            ...others.map((p) => ({ label: p.name, hint: p.deep_model, checked: p === backup, onPick: () => p !== backup && run(api.setBackupProfile(p.id)) })),
            others.length === 0 && { label: "先在上面存两套配置", apart: true, disabled: true, onPick: () => {} },
          ]}
        >
          {backup?.name ?? "没有"}
          <ChevronDownIcon className="w-3.5 h-3.5" />
        </MenuButton>
      </Row>
    </>
  );
}

const MODELS = [
  { key: "deep_model", label: "深度档模型", desc: "深度回答、Agent 和 Bot 用", empty: "还没填" },
  { key: "light_model", label: "轻量档模型", desc: "快速回答、看屏幕、翻译和整理记忆用", empty: "还没填" },
  { key: "voice_model", label: "语音档模型", desc: "语音对话用", empty: "跟轻量档一样" },
] as const;

function Endpoint({ config: { cfg, update, load }, onDirty }: { config: Config; onDirty: (dirty: boolean) => void }) {
  const { draft, set, reset, dirty } = useDraft({
    provider: cfg.provider as string,
    base_url: cfg.base_url,
    deep_model: cfg.deep_model,
    light_model: cfg.light_model,
    voice_model: cfg.voice_model ?? "",
    key: "",
  });
  const [busy, setBusy] = useState(false);
  useEffect(() => onDirty(dirty), [dirty, onDirty]);
  const save = async () => {
    setBusy(true);
    const ok = await update({
      provider: draft.provider as ProviderKind,
      base_url: draft.base_url.trim(),
      deep_model: draft.deep_model.trim(),
      light_model: draft.light_model.trim(),
      voice_model: draft.voice_model.trim(),
      ...(draft.key.trim() && { api_key: draft.key.trim() }),
    });
    setBusy(false);
    if (ok) set({ key: "" });
  };
  return (
    <Panel>
      <Profiles dirty={dirty} onSwitched={load} />
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
        className="contents"
      >
        <Row title="接口类型">
          <Choice
            label="接口类型"
            value={draft.provider as ProviderKind}
            options={PROVIDERS}
            onChange={(provider) => {
              const builtin = !draft.base_url.trim() || Object.values(PROVIDER_URL).includes(draft.base_url.trim());
              set({ provider, ...(builtin && { base_url: PROVIDER_URL[provider] }) });
            }}
          />
        </Row>
        <TextRow title="地址" value={draft.base_url} placeholder="还没填" onChange={(base_url) => set({ base_url })} />
        <KeyRow
          value={draft.key}
          masked={cfg.has_api_key ? (cfg.api_key_masked ?? "") : null}
          onChange={(key) => set({ key })}
          onClear={() => void update({ clear_api_key: true })}
        />
        {MODELS.map((m) => (
          <TextRow key={m.key} title={m.label} desc={m.desc} value={draft[m.key]} placeholder={m.empty} onChange={(v) => set({ [m.key]: v })} />
        ))}
        <DraftActions dirty={dirty} busy={busy} onReset={reset} />
      </form>
    </Panel>
  );
}

const ROUTES: readonly { id: UseApiRoutingMode; label: string }[] = [
  { id: "cloud_only", label: "云端" },
  { id: "local_only", label: "本机" },
  { id: "hybrid", label: "先本机，卡住换云端" },
];

type ControlProps = { control: UseApiConfigView; update: ReturnType<typeof useControl>["update"] };

/** The model that looks at the screen and works the desktop: the deep one, unless another is named here. */
function ControlModel({ control: c, update }: ControlProps) {
  const own = c.enabled || Boolean(c.cloud_model || c.local_model);
  const [open, setOpen] = useState(own);
  return (
    <Group title="操控桌面用的模型" value={own ? [c.cloud_model, c.local_model].filter(Boolean).join("、") : "跟轻量档一样"}>
      <Toggle
        label="单独指定"
        desc="不指定就用轻量档模型，反应快"
        checked={open}
        onChange={(on) => {
          setOpen(on);
          if (!on && own) void update({ enabled: false, cloud_model: "", local_model: "" });
        }}
      />
      {open && <ControlEndpoint control={c} update={update} />}
    </Group>
  );
}

function ControlEndpoint({ control: c, update }: ControlProps) {
  const { draft, set, reset, dirty } = useDraft({
    routing_mode: (c.cloud_model || c.local_model ? c.routing_mode : "cloud_only") as string,
    cloud_provider: c.cloud_provider as string,
    cloud_base_url: c.cloud_base_url,
    cloud_model: c.cloud_model,
    local_base_url: c.local_base_url,
    local_model: c.local_model,
    key: "",
  });
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<{ text: string; failed: boolean } | null>(null);
  const local = draft.routing_mode !== "cloud_only";
  const cloud = draft.routing_mode !== "local_only";
  const save = async () => {
    setBusy(true);
    setSaid(null);
    const ok = await update({
      enabled: Boolean(draft.cloud_model.trim() || draft.local_model.trim()),
      // Which of the two 测试连接 tries.
      backend: cloud ? "cloud" : "local",
      routing_mode: draft.routing_mode as UseApiRoutingMode,
      cloud_provider: draft.cloud_provider as ProviderKind,
      cloud_base_url: draft.cloud_base_url.trim(),
      cloud_model: draft.cloud_model.trim(),
      local_base_url: draft.local_base_url.trim(),
      local_model: draft.local_model.trim(),
      ...(draft.key.trim() && { cloud_api_key: draft.key.trim() }),
    });
    setBusy(false);
    if (ok) set({ key: "" });
  };
  const test = () => {
    setBusy(true);
    setSaid({ text: "正在连接", failed: false });
    api
      .testUseApiConnection()
      .then((text) => setSaid({ text, failed: false }))
      .catch((e) => setSaid({ text: String(e), failed: true }))
      .finally(() => setBusy(false));
  };
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
      className="contents"
    >
      <Row title="用哪边的">
        <Choice label="用哪边的模型" value={draft.routing_mode as UseApiRoutingMode} options={ROUTES} onChange={(routing_mode) => set({ routing_mode })} />
      </Row>
      {cloud && (
        <>
          <TextRow title={local ? "云端模型" : "模型"} desc="填实时模型（Realtime、Live）时保持连接，反应最快" value={draft.cloud_model} placeholder="还没填" onChange={(cloud_model) => set({ cloud_model })} />
          <Row title="接口类型">
            <Choice label="操控模型的接口类型" value={draft.cloud_provider as ProviderKind} options={PROVIDERS} onChange={(cloud_provider) => set({ cloud_provider })} />
          </Row>
          <TextRow title="地址" value={draft.cloud_base_url} placeholder="跟上面一样" onChange={(cloud_base_url) => set({ cloud_base_url })} />
          <KeyRow
            value={draft.key}
            masked={c.has_cloud_api_key ? (c.cloud_api_key_masked ?? "") : null}
            empty="跟上面一样"
            onChange={(key) => set({ key })}
            onClear={() => void update({ clear_cloud_api_key: true })}
          />
        </>
      )}
      {local && (
        <>
          <TextRow title={cloud ? "本机模型" : "模型"} value={draft.local_model} placeholder="还没填" onChange={(local_model) => set({ local_model })} />
          <TextRow title="本机服务地址" value={draft.local_base_url} placeholder="http://127.0.0.1:11434/v1" onChange={(local_base_url) => set({ local_base_url })} />
        </>
      )}
      {c.enabled && !dirty && (
        <Row title="能不能连上" state={said?.text} tone={said?.failed ? "danger" : "muted"}>
          <button type="button" disabled={busy} onClick={test} className="ui-btn">
            测一下
          </button>
        </Row>
      )}
      <DraftActions dirty={dirty} busy={busy} onReset={reset} />
    </form>
  );
}

/** How much of today's share is gone. */
function Used({ text, used, limit }: { text: string; used: number; limit: number }) {
  const pct = Math.min(100, Math.round((used / Math.max(1, limit)) * 100));
  return (
    <span className="flex items-center gap-3">
      {text}
      <span className="ui-meter block w-[96px]" data-level={pct >= 90 ? "danger" : "ok"}>
        <span style={{ width: `${pct}%` }} />
      </span>
    </span>
  );
}

function Limits({ config: { cfg, update } }: { config: Config }) {
  const [usage, setUsage] = useState<UsageSummary | null>(null);
  useEffect(() => {
    api.getTodayUsage().then(setUsage).catch(() => {});
  }, []);
  const spent = usage && (usage.total_tokens >= cfg.daily_token_limit || usage.vision_calls >= cfg.daily_call_limit);
  return (
    <Group
      title="每天的上限"
      value={usage && (spent ? "今天到上限了" : `今天用了 ${formatM(usage.total_tokens)} token，看了 ${usage.vision_calls} 次屏幕`)}
      tone={spent ? "danger" : "muted"}
    >
      <Row title="Token" state={usage && <Used text={`今天用了 ${formatM(usage.total_tokens)}`} used={usage.total_tokens} limit={cfg.daily_token_limit} />}>
        <NumberField
          label="每天的 token 上限，单位百万"
          min={0.01}
          step={0.1}
          value={Number((cfg.daily_token_limit / 1e6).toFixed(3))}
          onCommit={(m) => void update({ daily_token_limit: Math.round(m * 1e6) })}
          unit="百万"
          presets={inUnit("百万", [0.5, 2, 5, 20])}
        />
      </Row>
      <Row title="看屏幕" state={usage && <Used text={`今天看了 ${usage.vision_calls} 次`} used={usage.vision_calls} limit={cfg.daily_call_limit} />}>
        <NumberField label="每天看屏幕的次数上限" min={1} value={cfg.daily_call_limit} onCommit={(n) => void update({ daily_call_limit: Math.round(n) })} unit="次" presets={inUnit("次", [50, 120, 300, 1000])} />
      </Row>
      <Toggle
        label="到上限后停止主动看屏幕"
        desc="你主动问的照常回答"
        checked={cfg.auto_downgrade_on_limit}
        onChange={(auto_downgrade_on_limit) => void update({ auto_downgrade_on_limit })}
      />
    </Group>
  );
}

const PRICE_FIELDS: { key: keyof Omit<ModelPricing, "model">; label: string; hint?: string }[] = [
  { key: "input_micros", label: "输入" },
  { key: "cache_write_micros", label: "缓存写入" },
  { key: "cache_read_micros", label: "缓存命中" },
  { key: "output_micros", label: "输出", hint: "推理也按输出算" },
];
const PRICE_GRID = "grid grid-cols-[minmax(0,1fr)_repeat(4,84px)_34px] items-center gap-x-2";

const dollars = (micros: number) => String(Number((micros / 1e6).toFixed(4)));
const micros = (text: string | undefined) => Math.max(0, Math.round(Number(text) * 1e6) || 0);

function PriceLine({ price, children }: { price: ModelPricing; children: ReactNode }) {
  return (
    <div data-point className={`${PRICE_GRID} min-h-9`}>
      <span title={price.model} className="truncate font-code text-ui">
        {price.model}
      </span>
      {PRICE_FIELDS.map((f) => (
        <span key={f.key} className="text-right font-mono-num text-ui">
          {dollars(price[f.key])}
        </span>
      ))}
      <span className="on-point">{children}</span>
    </div>
  );
}

/** Per-model prices in dollars per million tokens; reasoning is billed as output. */
function Prices() {
  const [prices, setPrices] = useState<ModelPricing[]>([]);
  const [builtin, setBuiltin] = useState<ModelPricing[]>([]);
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState<Record<string, string> | null>(null);
  const [rate, setRate] = useState(() => String(usdToCny()));
  const [error, setError] = useState("");
  const load = () => api.listPricing().then(setPrices);
  const attempt = (op: Promise<unknown>) =>
    op
      .then(() => {
        setError("");
        return load();
      })
      .catch((e) => setError(String(e)));
  useEffect(() => {
    void attempt(Promise.resolve());
    api.builtinPricing().then(setBuiltin).catch(() => {});
  }, []);
  const own = new Set(prices.map((p) => p.model.toLowerCase()));
  const known = builtin.filter((p) => !own.has(p.model));
  const edit = (p: ModelPricing) => setDraft({ model: p.model, ...Object.fromEntries(PRICE_FIELDS.map((f) => [f.key, dollars(p[f.key])])) });
  const add = (d: Record<string, string>) =>
    attempt(
      api
        .upsertPricing({
          model: d.model.trim(),
          input_micros: micros(d.input_micros),
          cache_write_micros: micros(d.cache_write_micros),
          cache_read_micros: micros(d.cache_read_micros),
          output_micros: micros(d.output_micros),
        })
        .then(() => setDraft(null))
    );
  return (
    <Group title="单价" value={prices.length > 0 ? `${prices.length} 个模型用自己填的` : "用内置的"}>
      <div className="ui-block !pt-1">
        {(prices.length > 0 || open || draft) && (
          <div className={`${PRICE_GRID} pb-1 text-ui text-[var(--text-muted)]`}>
            <span>美元 / 百万 token</span>
            {PRICE_FIELDS.map((f) => (
              <span key={f.key} title={f.hint} className="text-right">
                {f.label}
              </span>
            ))}
          </div>
        )}
        {prices.map((p) => (
          <PriceLine key={p.model} price={p}>
            <ConfirmDelete label={`删除 ${p.model} 的单价`} onConfirm={() => void attempt(api.deletePricing(p.model))} />
          </PriceLine>
        ))}
        {open &&
          known.map((p) => (
            <PriceLine key={p.model} price={p}>
              <IconButton label="改成自己的单价" onClick={() => edit(p)}>
                <EditIcon />
              </IconButton>
            </PriceLine>
          ))}
        {draft && (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void add(draft);
            }}
            onKeyDown={(e) => e.key === "Escape" && setDraft(null)}
            className={`${PRICE_GRID} mt-2`}
          >
            <input
              autoFocus
              aria-label="模型名"
              value={draft.model}
              onChange={(e) => setDraft({ ...draft, model: e.target.value })}
              placeholder="模型名，或 claude-* 这样的前缀"
              spellCheck={false}
              className="ui-input font-code"
            />
            {PRICE_FIELDS.map((f) => (
              <NumberInput key={f.key} ariaLabel={f.label} min={0} step={0.1} value={draft[f.key] ?? ""} onChange={(v) => setDraft({ ...draft, [f.key]: v })} />
            ))}
            <button type="submit" title="添加" aria-label="添加单价" data-size="md" disabled={!draft.model.trim()} className="ui-icon-btn">
              <PlusIcon />
            </button>
          </form>
        )}
        <div className="pt-2 flex gap-5 text-ui">
          {!draft && (
            <button type="button" onClick={() => setDraft({ model: "" })} className="ui-link">
              填一个模型的单价
            </button>
          )}
          {known.length > 0 && (
            <button type="button" aria-expanded={open} onClick={() => setOpen((v) => !v)} className="ui-link">
              {open ? "收起内置单价" : `看 ${known.length} 个内置单价`}
            </button>
          )}
        </div>
      </div>
      {error && <Note>{error}</Note>}
      <Row title="1 美元等于">
        <NumberInput
          ariaLabel="1 美元等于多少元"
          min={0.01}
          step={0.01}
          unit="元"
          value={rate}
          onChange={(v) => {
            setRate(v);
            setUsdToCny(Number(v));
          }}
          placeholder={String(DEFAULT_USD_CNY)}
          className="!w-[104px]"
        />
      </Row>
    </Group>
  );
}

const KIND: Record<LocalModelSpec["kind"], string> = { kws: "唤醒", asr: "识别", tts: "朗读", vision: "看图", control: "操控" };
const gigabytes = (mb: number) => (mb >= 1024 ? `${(mb / 1024).toFixed(1)} GB` : `${Math.round(mb)} MB`);
const Says = ({ children }: { children: ReactNode }) => <span className="text-ui text-[var(--text-muted)]">{children}</span>;

/** What this computer can run by itself, and which model servers are up. */
function LocalFindings() {
  const [found, setFound] = useState<{ hw: HardwareProfile; models: LocalModelSpec[]; services: LocalEndpointProbe[] } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const look = () => {
    setBusy(true);
    setError("");
    Promise.all([api.detectHardware(), api.listLocalModels(), api.probeLocalModelEndpoints()])
      .then(([hw, models, services]) => setFound({ hw, models, services }))
      .catch((e) => setError(String(e)))
      .finally(() => setBusy(false));
  };
  useEffect(look, []);
  const hw = found?.hw;
  return (
    <>
      <Row
        title="这台电脑"
        tone={error ? "danger" : "muted"}
        state={
          error ||
          (busy
            ? "正在看"
            : hw && [`${hw.total_ram_gb.toFixed(0)} GB 内存`, `${hw.cpu_cores} 核`, hw.gpu_name, hw.vram_gb !== null && `${hw.vram_gb.toFixed(0)} GB 显存`].filter(Boolean).join(" · "))
        }
      >
        <button type="button" disabled={busy} onClick={look} className="ui-link on-point text-ui">
          再看一次
        </button>
      </Row>
      {found?.services.map((s) => (
        <Row key={s.base_url} title={s.service} desc={[s.base_url, s.online && s.models.length > 0 && s.models.slice(0, 4).join("、")].filter(Boolean).join(" · ")}>
          <Says>{s.online ? `开着 · ${s.latency_ms} 毫秒` : "没有开"}</Says>
        </Row>
      ))}
      {found?.models.map((m) => (
        <Row
          key={m.id}
          title={m.name}
          desc={[KIND[m.kind], gigabytes(m.size_mb), `要 ${m.min_ram_gb} GB 内存${m.min_vram_gb > 0 ? `、${m.min_vram_gb} GB 显存` : ""}`].join(" · ")}
        >
          <Says>{m.recommendation}</Says>
        </Row>
      ))}
    </>
  );
}

export function ModelSection({ config, onDirty }: { config: Config & { cfg: ConfigView }; onDirty: (dirty: boolean) => void }) {
  const { control, error, update } = useControl();
  return (
    <>
      <Endpoint config={config} onDirty={onDirty} />
      <Panel>
        {error && <Note>{error}</Note>}
        {control && <ControlModel control={control} update={update} />}
        <Limits config={config} />
        <Prices />
        <Group title="在本机跑模型" value="看看这台电脑跑得动哪些">
          <LocalFindings />
        </Group>
      </Panel>
    </>
  );
}
